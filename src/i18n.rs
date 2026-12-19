//! 語言設定：一個設定同時決定辨識語言、輸出字體（正體／簡體）和介面文字。
//! 選單列切換後立即生效，不用重新啟動。

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang {
    En,
    ZhHant,
    ZhHans,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::En, Lang::ZhHant, Lang::ZhHans];

    /// config.txt 的 `lang=` 值。舊版的 `zh` 視為正體中文。
    pub fn parse(s: &str) -> Option<Lang> {
        match s.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "en" | "english" => Some(Lang::En),
            "zh" | "zh-tw" | "zh-hk" | "zh-hant" | "hant" => Some(Lang::ZhHant),
            "zh-cn" | "zh-sg" | "zh-hans" | "hans" => Some(Lang::ZhHans),
            _ => None,
        }
    }

    /// 寫回 config.txt 用的代碼
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::ZhHant => "zh-Hant",
            Lang::ZhHans => "zh-Hans",
        }
    }

    /// Whisper 的語言代碼
    pub fn whisper(self) -> &'static str {
        match self {
            Lang::En => "en",
            _ => "zh",
        }
    }

    /// 選單上顯示的名稱（用該語言自己的寫法，任何介面語言下都認得出來）
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::ZhHant => "繁體中文（正體）",
            Lang::ZhHans => "简体中文",
        }
    }

    /// 沒有自訂提示詞時用的預設提示詞（引導 Whisper 輸出對的字體和標點）
    pub fn default_prompt(self) -> &'static str {
        match self {
            Lang::En => "",
            Lang::ZhHant => "以下是台灣繁體中文的句子，包含標點符號。",
            Lang::ZhHans => "以下是简体中文的句子，包含标点符号。",
        }
    }

    fn to_u8(self) -> u8 {
        self as u8
    }

    fn from_u8(v: u8) -> Lang {
        match v {
            0 => Lang::En,
            2 => Lang::ZhHans,
            _ => Lang::ZhHant,
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(1);

pub fn lang() -> Lang {
    Lang::from_u8(LANG.load(Ordering::Relaxed))
}

pub fn set_lang(l: Lang) {
    LANG.store(l.to_u8(), Ordering::Relaxed);
}

/// 依目前語言挑一個字串
pub fn t<'a>(en: &'a str, hant: &'a str, hans: &'a str) -> &'a str {
    match lang() {
        Lang::En => en,
        Lang::ZhHant => hant,
        Lang::ZhHans => hans,
    }
}

/// 沒有設定 `lang=` 時，依 macOS 系統偏好語言決定預設值
pub fn system_default() -> Lang {
    let out = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    from_apple_languages(&out)
}

fn from_apple_languages(s: &str) -> Lang {
    // 取第一個語言，例如 ("zh-Hant-TW", "en-US") → zh-Hant-TW
    let first = s.split('"').nth(1).unwrap_or("").to_ascii_lowercase();
    if first.starts_with("zh-hans") || first == "zh-cn" || first == "zh-sg" {
        Lang::ZhHans
    } else if first.starts_with("zh") {
        Lang::ZhHant
    } else {
        Lang::En
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_old_and_new_codes() {
        assert_eq!(Lang::parse("zh"), Some(Lang::ZhHant));
        assert_eq!(Lang::parse("zh-TW"), Some(Lang::ZhHant));
        assert_eq!(Lang::parse("zh_CN"), Some(Lang::ZhHans));
        assert_eq!(Lang::parse("zh-Hans"), Some(Lang::ZhHans));
        assert_eq!(Lang::parse("EN"), Some(Lang::En));
        assert_eq!(Lang::parse("ja"), None);
        for l in Lang::ALL {
            assert_eq!(Lang::parse(l.code()), Some(l));
        }
    }

    #[test]
    fn system_language_detection() {
        assert_eq!(from_apple_languages("(\n    \"zh-Hant-TW\",\n    \"en-US\"\n)"), Lang::ZhHant);
        assert_eq!(from_apple_languages("(\"zh-Hans-CN\")"), Lang::ZhHans);
        assert_eq!(from_apple_languages("(\"en-GB\", \"zh-Hant-TW\")"), Lang::En);
        assert_eq!(from_apple_languages(""), Lang::En);
    }
}
