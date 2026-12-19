//! 把文字送進目前游標所在的 app：直接送出 Unicode 文字與退格（不經過剪貼簿）。
//! 模擬按鍵需要「輔助使用（Accessibility）」權限。
//! 不能自動輸入時才放進剪貼簿，並標記為「不要進剪貼簿歷史」，讓剪貼簿管理工具不保留。

use anyhow::{Result, anyhow};
use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use std::{thread, time::Duration};

const KEY_DELETE: u16 = 51; // kVK_Delete（退格）

/// 只放進剪貼簿，讓使用者自己按 ⌘V（不會還原）。
/// 標記為暫存（nspasteboard.org 的 Transient/Concealed 慣例），剪貼簿歷史工具不會留下這段文字。
pub fn copy_only(text: &str) -> Result<()> {
    use arboard::SetExtApple;
    if text.is_empty() {
        return Ok(());
    }
    arboard::Clipboard::new()?.set().exclude_from_history().text(text.to_string())?;
    Ok(())
}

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

#[cfg(test)]
mod tests {
    use super::*;

    /// 只複製時，文字必須留在剪貼簿，不能被還原掉。
    #[test]
    fn copy_only_keeps_text_in_clipboard() {
        let mut cb = arboard::Clipboard::new().unwrap();
        let original = cb.get_text().ok();
        copy_only("測試：沒有權限時文字要留在剪貼簿").unwrap();
        thread::sleep(Duration::from_millis(600));
        let now = cb.get_text().unwrap();
        if let Some(o) = original {
            let _ = cb.set_text(o);
        }
        assert_eq!(now, "測試：沒有權限時文字要留在剪貼簿");
    }
}
