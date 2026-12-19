//! 歷史紀錄：每次辨識完就附加到「歷史資料夾/YYYY-MM-DD.md」，一天一個檔。
//! 在輸入之前就先存檔，所以就算輸入失敗，文字也找得回來。
//! 資料夾 0700、檔案 0600：只有本人讀得到（見 privfs）。

use crate::privfs;
use anyhow::{Context, Result};
use std::io::Write;
use std::path::{Path, PathBuf};

/// 把一筆辨識結果附加到當天的紀錄檔，回傳檔案路徑。
pub fn append(dir: &Path, text: &str, secs: f32) -> Result<PathBuf> {
    let now = chrono::Local::now();
    privfs::ensure_dir(dir).with_context(|| format!("無法建立歷史資料夾 {}", dir.display()))?;
    let path = dir.join(format!("{}.md", now.format("%Y-%m-%d")));
    let is_new = !path.exists();
    let mut f = privfs::open_append(&path).with_context(|| format!("無法寫入 {}", path.display()))?;
    if is_new {
        writeln!(f, "# {} 語音輸入紀錄\n", now.format("%Y-%m-%d"))?;
    }
    // 一行一筆；文字裡的換行改成空白，避免破壞清單格式
    let one_line = text.replace(['\r', '\n'], " ");
    writeln!(f, "- **{}**（{:.0} 秒）{}", now.format("%H:%M:%S"), secs, one_line)?;
    Ok(path)
}

/// 啟動時把舊版建立的歷史資料夾與紀錄檔收緊成只有本人可讀（不讀內容）
pub fn harden(dir: &Path) {
    privfs::harden(dir, "md");
}
