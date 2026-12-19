//! 私密檔案：歷史紀錄、設定檔、日誌都可能含有使用者說過的話或個人設定，
//! 一律只給本人讀寫（資料夾 0700、檔案 0600），而且不跟隨符號連結，避免被導去寫別的檔案。

use std::fs::{self, File, OpenOptions, Permissions};
use std::io;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// macOS 的 O_NOFOLLOW（sys/fcntl.h）：路徑最後一段是符號連結時拒絕開啟
const O_NOFOLLOW: i32 = 0x0100;

/// 建立資料夾（含上層），並把它本身設成只有本人可進入
pub fn ensure_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, Permissions::from_mode(0o700))
}

/// 以附加模式開啟（不存在就建立）只有本人可讀寫的檔案
pub fn open_append(path: &Path) -> io::Result<File> {
    let f = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(O_NOFOLLOW)
        .open(path)?;
    // 舊版建立的檔案可能是 0644，順便收緊
    f.set_permissions(Permissions::from_mode(0o600))?;
    Ok(f)
}

/// 覆寫整個檔案，權限 0600
pub fn write(path: &Path, contents: &str) -> io::Result<()> {
    use std::io::Write;
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(O_NOFOLLOW)
        .open(path)?;
    f.set_permissions(Permissions::from_mode(0o600))?;
    f.write_all(contents.as_bytes())
}

/// 把既有資料夾設成 0700、裡面副檔名相符的檔案設成 0600（不讀內容）
pub fn harden(dir: &Path, ext: &str) {
    if !dir.is_dir() {
        return;
    }
    let _ = fs::set_permissions(dir, Permissions::from_mode(0o700));
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            let is_file = e.file_type().is_ok_and(|t| t.is_file());
            if is_file && p.extension().is_some_and(|x| x == ext) {
                let _ = fs::set_permissions(&p, Permissions::from_mode(0o600));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 新建與既有的檔案都要變成 0600，資料夾 0700，符號連結要被拒絕。
    #[test]
    fn files_are_private_and_symlinks_refused() {
        let dir = std::env::temp_dir().join(format!("wd-privfs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        ensure_dir(&dir).unwrap();
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);

        let old = dir.join("old.md");
        fs::write(&old, "x").unwrap();
        fs::set_permissions(&old, Permissions::from_mode(0o644)).unwrap();
        open_append(&old).unwrap();
        assert_eq!(fs::metadata(&old).unwrap().permissions().mode() & 0o777, 0o600);

        let new = dir.join("new.txt");
        write(&new, "y").unwrap();
        assert_eq!(fs::metadata(&new).unwrap().permissions().mode() & 0o777, 0o600);

        let link = dir.join("link.md");
        std::os::unix::fs::symlink(&new, &link).unwrap();
        assert!(open_append(&link).is_err());

        let loose = dir.join("loose.md");
        fs::write(&loose, "z").unwrap();
        fs::set_permissions(&loose, Permissions::from_mode(0o644)).unwrap();
        harden(&dir, "md");
        assert_eq!(fs::metadata(&loose).unwrap().permissions().mode() & 0o777, 0o600);
        fs::remove_dir_all(&dir).unwrap();
    }
}
