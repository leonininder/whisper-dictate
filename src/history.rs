//! 歷史紀錄：每次辨識完就附加到「歷史資料夾/YYYY-MM-DD.md」，一天一個檔。
//! 在貼上之前就先存檔，所以就算貼上失敗，文字也找得回來。

use anyhow::{Context, Result};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// 把一筆辨識結果附加到當天的紀錄檔，回傳檔案路徑。
pub fn append(dir: &Path, text: &str, secs: f32) -> Result<PathBuf> {
    let now = chrono::Local::now();
    fs::create_dir_all(dir).with_context(|| format!("無法建立歷史資料夾 {}", dir.display()))?;
    let path = dir.join(format!("{}.md", now.format("%Y-%m-%d")));
    let is_new = !path.exists();
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("無法寫入 {}", path.display()))?;
    if is_new {
        writeln!(f, "# {} 語音輸入紀錄\n", now.format("%Y-%m-%d"))?;
    }
    // 一行一筆；文字裡的換行改成空白，避免破壞清單格式
    let one_line = text.replace(['\r', '\n'], " ");
    writeln!(f, "- **{}**（{:.0} 秒）{}", now.format("%H:%M:%S"), secs, one_line)?;
    Ok(path)
}
