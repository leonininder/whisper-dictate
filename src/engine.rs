//! Whisper 推論（whisper.cpp + Metal GPU）與「滑動視窗」即時串流邏輯。

use anyhow::{Context, Result};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

use crate::audio::{WHISPER_RATE, rms};
use crate::i18n::{self, Lang, t};

pub struct Segment {
    pub t0_ms: i64,
    pub text: String,
}

pub struct Engine {
    state: WhisperState,
    /// 中文模式的自訂提示詞（config 的 prompt=）；None＝用語言預設值
    prompt_zh: Option<String>,
    /// 英文模式的自訂提示詞（config 的 prompt_en=）
    prompt_en: Option<String>,
}

impl Engine {
    pub fn load(model: &str, prompt_zh: Option<String>, prompt_en: Option<String>) -> Result<Self> {
        if !std::path::Path::new(model).is_file() {
            anyhow::bail!(
                "{}",
                t(
                    &format!("Model file not found: {model}\nDownload it as described in the README (\"Download a model\"), or set model=PATH in ~/.config/whisper-dictate/config.txt, then restart."),
                    &format!("找不到模型檔：{model}\n請依 README「下載模型」一節下載，或在 ~/.config/whisper-dictate/config.txt 用 model=路徑 指定模型位置，再重新啟動。"),
                    &format!("找不到模型文件：{model}\n请按 README「下载模型」一节下载，或在 ~/.config/whisper-dictate/config.txt 用 model=路径 指定模型位置，再重新启动。"),
                )
            );
        }
        let mut cp = WhisperContextParameters::default();
        cp.use_gpu(true);
        let ctx = WhisperContext::new_with_params(model, cp)
            .with_context(|| format!("{}{model}", t("Failed to load model: ", "載入模型失敗：", "加载模型失败：")))?;
        let state = ctx.create_state().context("建立 Whisper state 失敗")?;
        Ok(Self { state, prompt_zh, prompt_en })
    }

    /// `accurate = false`：即時預覽用（greedy，快）；`true`：放開按鍵後的最終結果（beam search，準）。
    pub fn transcribe(&mut self, pcm16k: &[f32], accurate: bool) -> Result<Vec<Segment>> {
        let fast = !accurate && std::env::var_os("WD_FULL_CTX").is_none();
        let segs = self.run(pcm16k, accurate, fast)?;
        // 縮短視窗偶爾會陷入「討論、討論、討論…」的重複迴圈：偵測到就用完整視窗重跑這一輪
        let secs = pcm16k.len() as f32 / WHISPER_RATE as f32;
        let all: String = segs.iter().map(|s| s.text.as_str()).collect();
        if (fast || accurate) && looks_broken(&all, secs, i18n::lang()) {
            let retry = self.run(pcm16k, accurate, false)?;
            let all2: String = retry.iter().map(|s| s.text.as_str()).collect();
            if !looks_broken(&all2, secs, i18n::lang()) {
                return Ok(retry);
            }
            return Ok(Vec::new());
        }
        Ok(segs)
    }

    fn run(&mut self, pcm16k: &[f32], accurate: bool, short_ctx: bool) -> Result<Vec<Segment>> {
        let strategy = if accurate {
            SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 }
        } else {
            SamplingStrategy::Greedy { best_of: 1 }
        };
        let mut p = FullParams::new(strategy);
        let lang = i18n::lang();
        let prompt = match lang {
            Lang::En => self.prompt_en.as_deref(),
            _ => self.prompt_zh.as_deref(),
        }
        .unwrap_or(lang.default_prompt());
        p.set_language(Some(lang.whisper()));
        p.set_initial_prompt(prompt);
        p.set_n_threads(4);
        p.set_no_context(true);
        p.set_suppress_blank(true);
        p.set_suppress_nst(true);
        p.set_no_speech_thold(0.6);
        p.set_print_special(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        if !accurate {
            // 預覽不做溫度回退重試，避免某一輪卡太久
            p.set_temperature_inc(0.0);
            // 編碼器預設一律處理 30 秒（1500 格）；預覽時只處理實際長度 + 餘裕，速度快很多。
            // 可用環境變數 WD_FULL_CTX=1 關掉這個加速。
            if short_ctx {
                let secs = pcm16k.len() as f32 / WHISPER_RATE as f32;
                let ctx = ((secs + 1.5) / 30.0 * 1500.0).ceil() as i32;
                p.set_audio_ctx(ctx.clamp(128, 1500));
                // 中文每秒很少超過 8 字，限制 token 數也能擋住失控的重複輸出
                p.set_max_tokens(((secs * 10.0) as i32 + 16).min(224));
            }
        }

        // Whisper 至少要 1 秒音訊，不足就補靜音
        let mut audio = pcm16k.to_vec();
        if audio.len() < WHISPER_RATE as usize {
            audio.resize(WHISPER_RATE as usize + 1600, 0.0);
        }
        self.state.full(p, &audio).context("Whisper 推論失敗")?;

        let mut out = Vec::new();
        for i in 0..self.state.full_n_segments() {
            if let Some(seg) = self.state.get_segment(i) {
                let text = seg.to_str_lossy().map(|s| s.trim().to_string()).unwrap_or_default();
                if !text.is_empty() {
                    // whisper.cpp 時間戳單位是 10 ms
                    out.push(Segment { t0_ms: seg.start_timestamp() * 10, text });
                }
            }
        }
        Ok(out)
    }
}

/// 即時串流：每一輪把「尚未定稿」的音訊整段重新辨識。
/// 未定稿音訊超過 `commit_after_s` 秒時，把除了最後一段以外的句子「定稿」，
/// 之後只辨識剩下的部分，讓每一輪的耗時維持穩定。
pub struct Streamer {
    pub committed: String,
    pub partial: String,
    offset: usize,
    commit_after: usize,
}

const SILENCE_RMS: f32 = 0.004;

impl Streamer {
    pub fn new(commit_after_s: f32) -> Self {
        Self {
            committed: String::new(),
            partial: String::new(),
            offset: 0,
            commit_after: (commit_after_s * WHISPER_RATE as f32) as usize,
        }
    }

    /// 錄音中呼叫：傳入「從開始到現在」的全部 16 kHz 音訊。
    pub fn step(&mut self, engine: &mut Engine, all: &[f32]) -> Result<()> {
        let pending = &all[self.offset.min(all.len())..];
        if pending.len() < WHISPER_RATE as usize / 2 || rms(pending) < SILENCE_RMS {
            return Ok(());
        }
        let segs = engine.transcribe(pending, false)?;
        if pending.len() > self.commit_after && segs.len() >= 2 {
            let last = segs.last().unwrap();
            let cut = (last.t0_ms as usize * WHISPER_RATE as usize / 1000).min(pending.len());
            if cut > 0 {
                for s in &segs[..segs.len() - 1] {
                    self.committed = join(&self.committed, &polish(&s.text));
                }
                self.offset += cut;
                self.partial = polish(&last.text);
                return Ok(());
            }
        }
        self.partial = polish(&segs.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" "));
        Ok(())
    }

    /// 放開按鍵後呼叫：用 beam search 把剩下的音訊辨識一次，回傳完整文字。
    pub fn finish(&mut self, engine: &mut Engine, all: &[f32]) -> Result<String> {
        let pending = &all[self.offset.min(all.len())..];
        if pending.len() >= WHISPER_RATE as usize / 4 && rms(pending) >= SILENCE_RMS {
            let segs = engine.transcribe(pending, true)?;
            for s in segs {
                self.committed = join(&self.committed, &polish(&s.text));
            }
        }
        self.partial.clear();
        Ok(self.committed.clone())
    }

    pub fn display(&self) -> String {
        join(&self.committed, &self.partial)
    }
}

/// 判斷輸出是否「壞掉」：同一段文字連續重複，或字數遠超過這段音訊可能講的量。
/// 英文每秒的字母數比中文字多很多，上限放寬。
pub fn looks_broken(text: &str, secs: f32, lang: Lang) -> bool {
    let c: Vec<char> = text.chars().filter(|ch| !ch.is_whitespace()).collect();
    let per_sec = if lang == Lang::En { 30.0 } else { 12.0 };
    if c.len() as f32 > secs * per_sec + 20.0 {
        return true;
    }
    for n in 1..=16usize {
        let reps = if n == 1 { 6 } else if n <= 3 { 4 } else { 3 };
        if c.len() < n * reps {
            break;
        }
        for i in 0..=c.len() - n * reps {
            if (1..reps).all(|k| c[i..i + n] == c[i + k * n..i + (k + 1) * n]) {
                return true;
            }
        }
    }
    false
}

/// 接起兩段文字。英文模式一律用空白分隔（標點開頭除外）；
/// 中文模式只有兩邊都是英數字才補空白（中英混排）。
fn join(a: &str, b: &str) -> String {
    join_with(a, b, i18n::lang())
}

fn join_with(a: &str, b: &str, lang: Lang) -> String {
    if a.is_empty() {
        return b.to_string();
    }
    if b.is_empty() {
        return a.to_string();
    }
    let need_space = if lang == Lang::En {
        !a.ends_with(char::is_whitespace) && !b.starts_with(|c: char| c.is_whitespace() || ",.?!:;'".contains(c))
    } else {
        a.chars().last().is_some_and(|c| c.is_ascii_alphanumeric())
            && b.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
    };
    if need_space { format!("{a} {b}") } else { format!("{a}{b}") }
}

/// 後處理：依語言轉成正體（台灣用語）或簡體，把中文字旁邊的半形標點換成全形，再套用替換字典。
/// 英文模式不做字體轉換。
pub fn polish(text: &str) -> String {
    let mut out = polish_with(text, i18n::lang());
    for (from, to) in replacements() {
        out = out.replace(from.as_str(), to);
    }
    sanitize(&out)
}

/// 把控制字元（換行、Enter、ESC…）與雙向覆寫字元換成空白。
/// 辨識結果會被打進任何 app，包括終端機：一個換行就可能讓終端機執行指令。
fn sanitize(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}') { ' ' } else { c })
        .collect()
}

fn polish_with(text: &str, lang: Lang) -> String {
    let t = match lang {
        Lang::En => return text.trim().to_string(),
        Lang::ZhHant => zhconv::zhconv(text.trim(), zhconv::Variant::ZhTW),
        Lang::ZhHans => zhconv::zhconv(text.trim(), zhconv::Variant::ZhCN),
    };
    let chars: Vec<char> = t.chars().collect();
    let is_cjk = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{3400}'..='\u{4dbf}').contains(&c);
    let mut out = String::with_capacity(t.len());
    for (i, &c) in chars.iter().enumerate() {
        // 前一個字是中文，或後面（跳過空白）接中文，就視為中文句子的標點
        let next_cjk = chars[i + 1..].iter().find(|ch| !ch.is_whitespace()).is_some_and(|&ch| is_cjk(ch));
        let prev_cjk = (i > 0 && is_cjk(chars[i - 1])) || next_cjk;
        let full = match c {
            ',' => Some('，'),
            '?' => Some('？'),
            '!' => Some('！'),
            ':' => Some('：'),
            ';' => Some('；'),
            '.' => Some('。'),
            _ => None,
        };
        match full {
            Some(f) if prev_cjk => out.push(f),
            _ => out.push(c),
        }
    }
    // 中文標點後面不需要空白
    out.replace("， ", "，").replace("。 ", "。").replace("？ ", "？").replace("！ ", "！")
}

/// 使用者自訂替換字典：~/.config/whisper-dictate/replace.txt，每行「聽錯的=正確的」，# 開頭為註解。
fn replacements() -> &'static [(String, String)] {
    static R: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        let path = format!("{}/.config/whisper-dictate/replace.txt", std::env::var("HOME").unwrap_or_default());
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
            .filter(|(a, _)| !a.is_empty())
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_removes_control_and_bidi_characters() {
        assert_eq!(sanitize("ls -la\rrm\n\u{1b}[A\u{202E}abc\tok"), "ls -la rm  [A abc ok");
        assert_eq!(sanitize("正常的文字，沒有變化。"), "正常的文字，沒有變化。");
    }

    #[test]
    fn polish_converts_script_per_language() {
        assert_eq!(polish_with("这是测试, 对吗?", Lang::ZhHant), "這是測試，對嗎？");
        assert_eq!(polish_with("這是測試, 對嗎?", Lang::ZhHans), "这是测试，对吗？");
        assert_eq!(polish_with("  Is this a test, right? ", Lang::En), "Is this a test, right?");
    }

    #[test]
    fn join_spacing_per_language() {
        assert_eq!(join_with("Hello,", "world.", Lang::En), "Hello, world.");
        assert_eq!(join_with("Hello", ", world", Lang::En), "Hello, world");
        assert_eq!(join_with("你好，", "世界", Lang::ZhHant), "你好，世界");
        assert_eq!(join_with("用 Rust", "寫", Lang::ZhHant), "用 Rust寫");
        assert_eq!(join_with("Rust", "Metal", Lang::ZhHant), "Rust Metal");
    }

    #[test]
    fn english_is_not_flagged_as_too_long() {
        let s = "This is a normal English sentence spoken at a regular pace for testing.";
        assert!(!looks_broken(s, 4.0, Lang::En));
        assert!(looks_broken("again again again again again", 2.0, Lang::En));
    }
}
