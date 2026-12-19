//! 把文字送進目前游標所在的 app：先放到剪貼簿，再模擬 ⌘V，之後還原原本的剪貼簿。
//! 模擬按鍵需要「輔助使用（Accessibility）」權限。

use anyhow::{Result, anyhow};
use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use std::{thread, time::Duration};

const KEY_V: u16 = 9; // kVK_ANSI_V

pub enum Outcome {
    /// 已模擬 ⌘V 貼到游標位置，剪貼簿已還原
    Pasted,
    /// 沒有「輔助使用」權限：文字只放進剪貼簿（不還原），請使用者自己按 ⌘V
    CopiedOnly,
}

pub fn insert_text(text: &str, trusted: bool) -> Result<Outcome> {
    if text.is_empty() {
        return Ok(Outcome::Pasted);
    }
    let mut cb = arboard::Clipboard::new()?;
    if !trusted {
        // 沒權限時模擬按鍵會被系統悄悄丟掉，所以不要還原剪貼簿，否則文字會直接不見
        cb.set_text(text.to_string())?;
        return Ok(Outcome::CopiedOnly);
    }
    let previous = cb.get_text().ok();
    cb.set_text(text.to_string())?;
    thread::sleep(Duration::from_millis(60));

    let src = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| anyhow!("無法建立鍵盤事件來源"))?;
    for down in [true, false] {
        let ev = CGEvent::new_keyboard_event(src.clone(), KEY_V, down)
            .map_err(|_| anyhow!("無法建立 ⌘V 事件"))?;
        // 明確只帶 ⌘，就算使用者還按著 ⌥ 也不會變成 ⌘⌥V
        ev.set_flags(CGEventFlags::CGEventFlagCommand);
        ev.post(CGEventTapLocation::HID);
        thread::sleep(Duration::from_millis(15));
    }

    // 等目標 app 讀完剪貼簿再還原
    thread::sleep(Duration::from_millis(400));
    if let Some(prev) = previous {
        let _ = cb.set_text(prev);
    }
    Ok(Outcome::Pasted)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 沒有「輔助使用」權限時，文字必須留在剪貼簿，不能被還原掉。
    #[test]
    fn copied_only_keeps_text_in_clipboard() {
        let mut cb = arboard::Clipboard::new().unwrap();
        let original = cb.get_text().ok();
        let out = insert_text("測試：沒有權限時文字要留在剪貼簿", false).unwrap();
        assert!(matches!(out, Outcome::CopiedOnly));
        thread::sleep(Duration::from_millis(600)); // 超過原本會還原的 400 ms
        let now = cb.get_text().unwrap();
        if let Some(o) = original {
            let _ = cb.set_text(o);
        }
        assert_eq!(now, "測試：沒有權限時文字要留在剪貼簿");
    }
}

// ───────────── 邊聽邊輸入用：直接送出 Unicode 文字與退格（不經過剪貼簿） ─────────────

const KEY_DELETE: u16 = 51; // kVK_Delete（退格）

fn post_key(src: &CGEventSource, keycode: u16, utf16: Option<&[u16]>) -> Result<()> {
    for down in [true, false] {
        let ev = CGEvent::new_keyboard_event(src.clone(), keycode, down)
            .map_err(|_| anyhow!("無法建立鍵盤事件"))?;
        if let Some(s) = utf16 {
            ev.set_string_from_utf16_unchecked(s);
        }
        // 不帶任何修飾鍵，就算使用者還按著 ⌥ 也不會變成別的字
        ev.set_flags(CGEventFlags::CGEventFlagNull);
        ev.post(CGEventTapLocation::HID);
    }
    Ok(())
}

/// 在目前游標位置打出文字。每個事件最多送 16 個 UTF-16 單位，不會把一個字拆開。
pub fn type_text(text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let src = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| anyhow!("無法建立鍵盤事件來源"))?;
    let mut buf: Vec<u16> = Vec::with_capacity(16);
    let mut unit = [0u16; 2];
    for ch in text.chars() {
        let enc = ch.encode_utf16(&mut unit);
        if buf.len() + enc.len() > 16 {
            post_key(&src, 0, Some(&buf))?;
            buf.clear();
            thread::sleep(Duration::from_millis(4));
        }
        buf.extend_from_slice(enc);
    }
    if !buf.is_empty() {
        post_key(&src, 0, Some(&buf))?;
    }
    Ok(())
}

/// 退格 n 個字
pub fn backspace(n: usize) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let src = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| anyhow!("無法建立鍵盤事件來源"))?;
    for _ in 0..n {
        post_key(&src, KEY_DELETE, None)?;
        thread::sleep(Duration::from_millis(3));
    }
    Ok(())
}
