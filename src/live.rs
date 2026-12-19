//! 邊聽邊輸入的判斷邏輯（不碰鍵盤，方便測試）。
//!
//! Whisper 每一輪都可能修改最後幾個字，所以只輸入「連續兩輪都一樣的開頭部分」
//! （LocalAgreement 策略），已輸入的字不會因為下一輪改字而跳動。
//! 停止時拿最終結果比對，只退格修正「已輸入但與最終結果不同」的尾巴。

/// 聽寫過程中，最多往回退格修正幾個字。
/// 不能太小：每 10 秒確認一段文字時，確認版可能和先前打出去的字不同（例如 llama.cpp → LamaCPP），
/// 確認版之後不會再變，差異若超過上限就永遠對不上，後面完全不再輸入（實測 37.9 秒音檔卡了 17 秒）。
/// 兩輪辨識一致才會修正，所以大幅修正只發生在內容穩定時。
pub const MAX_LIVE_FIX: usize = 80;

#[derive(Default)]
pub struct LiveTyper {
    /// 已經打進游標位置的文字
    pub typed: String,
    prev: String,
}

/// 動作：先退格 `backspaces` 個字，再打 `text`
#[derive(Debug, PartialEq)]
pub struct Edit {
    pub backspaces: usize,
    pub text: String,
}

impl LiveTyper {
    /// 每一輪預覽結果進來時呼叫；回傳這一輪要做的修改（可能沒有）。
    pub fn on_hypothesis(&mut self, cur: &str) -> Option<Edit> {
        let agreed = common_prefix(&self.prev, cur);
        // 句尾的標點先不打：Whisper 常把暫時的結尾標成「。」，下一輪接上新字後又改成「，」
        let agreed = agreed.trim_end_matches(is_punct).to_string();
        self.prev = cur.to_string();
        if agreed.chars().count() <= self.typed.chars().count() {
            return None; // 穩定的部分還沒有比已輸入的多
        }
        let common = common_prefix(&self.typed, &agreed).len();
        let backspaces = self.typed[common..].chars().count();
        // 已輸入的字跟新的穩定結果不同（例如先聽成「Git、Hub」後改成「GitHub」）：
        // 差異不大就當場退格修正；差太多先不動，避免一次刪掉一大段
        if backspaces > MAX_LIVE_FIX {
            return None;
        }
        let text = agreed[common..].to_string();
        self.typed = agreed;
        Some(Edit { backspaces, text })
    }

    /// 除錯用：(上一輪結果, 已輸入)
    pub fn debug(&self) -> (&str, &str) {
        (&self.prev, &self.typed)
    }

    /// 停止時呼叫：算出要退格幾個字、再補打什麼，讓游標處的文字等於最終結果。
    pub fn finish(&mut self, final_text: &str) -> Edit {
        let common = common_prefix(&self.typed, final_text);
        let backspaces = self.typed[common.len()..].chars().count();
        let text = final_text[common.len()..].to_string();
        self.typed = final_text.to_string();
        Edit { backspaces, text }
    }
}

fn is_punct(c: char) -> bool {
    matches!(c, '，' | '。' | '、' | '？' | '！' | '：' | '；' | ',' | '.' | '?' | '!' | ':' | ';' | ' ' | '…')
}

/// 兩個字串相同的開頭（以字元為單位，不會切到中文字的一半）
pub fn common_prefix<'a>(a: &'a str, b: &str) -> &'a str {
    let mut end = 0;
    for ((i, ca), cb) in a.char_indices().zip(b.chars()) {
        if ca != cb {
            break;
        }
        end = i + ca.len_utf8();
    }
    &a[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_only_agreed_prefix_and_never_retracts() {
        let mut t = LiveTyper::default();
        assert_eq!(t.on_hypothesis("今天下午"), None); // 第一輪還沒有可比對的
        assert_eq!(t.on_hypothesis("今天下午3點要"), Some(Edit { backspaces: 0, text: "今天下午".into() }));
        // 下一輪改了尾巴：一致的部分沒有變長 → 不打字
        assert_eq!(t.on_hypothesis("今天下午三點要跟"), None);
        assert_eq!(t.on_hypothesis("今天下午三點要跟客戶"), Some(Edit { backspaces: 0, text: "三點要跟".into() }));
        assert_eq!(t.typed, "今天下午三點要跟");
    }

    /// 句尾標點等確定了才打
    #[test]
    fn holds_back_trailing_punctuation() {
        let mut t = LiveTyper::default();
        t.on_hypothesis("整理成表格。");
        assert_eq!(t.on_hypothesis("整理成表格。"), Some(Edit { backspaces: 0, text: "整理成表格".into() }));
        t.on_hypothesis("整理成表格，中午");
        assert_eq!(t.on_hypothesis("整理成表格，中午之後"), Some(Edit { backspaces: 0, text: "，中午".into() }));
    }

    /// 打錯的字在聽寫中就修正，不會卡住後面的輸入
    #[test]
    fn fixes_small_mistakes_while_dictating() {
        let mut t = LiveTyper { typed: "檢查Git、Hub".into(), prev: String::new() };
        t.on_hypothesis("檢查GitHub專案的環境");
        let e = t.on_hypothesis("檢查GitHub專案的環境設定");
        assert_eq!(e, Some(Edit { backspaces: 4, text: "Hub專案的環境".into() }));
        assert_eq!(t.typed, "檢查GitHub專案的環境");
    }

    #[test]
    fn finish_fixes_only_the_differing_tail() {
        let mut t = LiveTyper { typed: "還有Olama跟Lama".into(), prev: String::new() };
        let e = t.finish("還有Ollama跟llama.cpp的效能比較。");
        // 共同開頭「還有Ol」，退格「ama跟Lama」8 個字，再補打正確的尾巴
        assert_eq!(e, Edit { backspaces: 8, text: "lama跟llama.cpp的效能比較。".into() });
    }

    #[test]
    fn finish_appends_when_typed_is_prefix() {
        let mut t = LiveTyper { typed: "請幫我".into(), prev: String::new() };
        assert_eq!(t.finish("請幫我開會"), Edit { backspaces: 0, text: "開會".into() });
    }
}
