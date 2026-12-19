//! 選單列（右上角）圖示：一眼看出 app 有沒有在執行、目前狀態，並可從選單結束。

use anyhow::Result;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::i18n::{self, Lang, t};
use crate::ui::Phase;

pub struct Tray {
    icon: TrayIcon,
    status: MenuItem,
    hint: MenuItem,
    auto_insert: CheckMenuItem,
    live: CheckMenuItem,
    perm: MenuItem,
    lang_menu: Submenu,
    lang_items: Vec<(Lang, CheckMenuItem)>,
    open_history: MenuItem,
    edit_config: MenuItem,
    edit_replace: MenuItem,
    quit: MenuItem,
    last_trusted: Option<bool>,
    last_lang: Option<Lang>,
    hotkey: String,
    hold_mode: bool,
    last: Option<(Phase, bool)>,
}

impl Tray {
    /// 必須在主執行緒、事件迴圈啟動後建立（eframe 的 app creator 裡就符合）。
    /// `hold_mode`：快捷鍵模式為 hold（只能按住說話）時為 true，影響提示文字。
    /// 選單文字在 `update()` 依目前語言填入，這裡先放空白。
    pub fn new(
        hotkey: &str,
        hold_mode: bool,
        history_dir: Option<PathBuf>,
        config_dir: PathBuf,
    ) -> Result<Self> {
        let hotkey = pretty_hotkey(hotkey);
        let status = MenuItem::new("…", false, None);
        let hint = MenuItem::new("…", false, None);
        let open_history = MenuItem::new("…", history_dir.is_some(), None);
        let auto_insert = CheckMenuItem::new("…", true, crate::AUTO_INSERT.load(Ordering::Relaxed), None);
        let live = CheckMenuItem::new("…", true, crate::LIVE_INSERT.load(Ordering::Relaxed), None);
        let perm = MenuItem::new("…", false, None);
        let lang_items: Vec<(Lang, CheckMenuItem)> = Lang::ALL
            .iter()
            .map(|&l| (l, CheckMenuItem::new(l.native_name(), true, l == i18n::lang(), None)))
            .collect();
        let lang_menu = Submenu::new("…", true);
        for (_, item) in &lang_items {
            lang_menu.append(item)?;
        }
        let edit_config = MenuItem::new("…", true, None);
        let edit_replace = MenuItem::new("…", true, None);
        let quit = MenuItem::new("…", true, None);

        let menu = Menu::new();
        menu.append(&status)?;
        menu.append(&hint)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&lang_menu)?;
        menu.append(&auto_insert)?;
        menu.append(&live)?;
        menu.append(&perm)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&open_history)?;
        menu.append(&edit_config)?;
        menu.append(&edit_replace)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&quit)?;

        let id_auto = auto_insert.id().clone();
        let id_live = live.id().clone();
        let id_perm = perm.id().clone();
        let id_langs: Vec<(Lang, tray_icon::menu::MenuId)> =
            lang_items.iter().map(|(l, item)| (*l, item.id().clone())).collect();
        let (id_hist, id_cfg, id_rep, id_quit) = (
            open_history.id().clone(),
            edit_config.id().clone(),
            edit_replace.id().clone(),
            quit.id().clone(),
        );
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if e.id == id_quit {
                crate::quit();
            } else if let Some((l, _)) = id_langs.iter().find(|(_, id)| *id == e.id) {
                // 立即生效（下一次聽寫就用新語言），並寫回設定檔
                i18n::set_lang(*l);
                crate::config_set("lang", l.code());
                crate::diag(&format!("語言切換：{}", l.code()));
            } else if e.id == id_auto {
                // 切換並寫回設定檔，下次啟動仍記得
                let on = !crate::AUTO_INSERT.fetch_xor(true, Ordering::Relaxed);
                crate::config_set("auto_insert", if on { "on" } else { "off" });
            } else if e.id == id_live {
                let on = !crate::LIVE_INSERT.fetch_xor(true, Ordering::Relaxed);
                crate::config_set("live", if on { "on" } else { "off" });
            } else if e.id == id_perm {
                crate::cursor::open_accessibility_settings();
            } else if e.id == id_hist {
                if let Some(dir) = &history_dir {
                    let _ = crate::privfs::ensure_dir(dir);
                    let _ = Command::new("/usr/bin/open").arg(dir).spawn();
                }
            } else if e.id == id_cfg {
                open_text(&config_dir.join("config.txt"));
            } else if e.id == id_rep {
                open_text(&config_dir.join("replace.txt"));
            }
        })));

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_icon_templated(mic_icon(None))
            .build()?;
        let mut tray = Self {
            icon,
            status,
            hint,
            auto_insert,
            live,
            perm,
            lang_menu,
            lang_items,
            open_history,
            edit_config,
            edit_replace,
            quit,
            last_trusted: None,
            last_lang: None,
            hotkey,
            hold_mode,
            last: None,
        };
        tray.update(Phase::Loading, false);
        Ok(tray)
    }

    /// 示範模式用：打開選單（會一直開著，直到使用者點掉或程式結束）
    pub fn show_menu(&self) {
        self.icon.show_menu();
    }

    /// 語言改變時，重新填入不會隨狀態變動的選單文字
    fn relabel(&mut self) {
        let k = &self.hotkey;
        self.lang_menu.set_text("Language / 語言 / 语言");
        for (l, item) in &self.lang_items {
            item.set_checked(*l == i18n::lang());
        }
        self.auto_insert.set_text(t(
            "Type automatically when a text cursor is found",
            "偵測到輸入游標時自動輸入",
            "检测到输入光标时自动输入",
        ));
        self.live.set_text(t(
            "Type while I speak (off = type after I stop)",
            "邊聽邊輸入（關閉＝停止後一次輸入）",
            "边听边输入（关闭＝停止后一次输入）",
        ));
        self.open_history.set_text(t("Open history folder", "打開歷史紀錄資料夾", "打开历史记录文件夹"));
        self.edit_config.set_text(t("Edit settings…", "編輯設定檔…", "编辑设置文件…"));
        self.edit_replace.set_text(t("Edit replacement list…", "編輯替換字典…", "编辑替换词典…"));
        self.quit.set_text(t("Quit WhisperDictate", "結束 WhisperDictate", "退出 WhisperDictate"));
        let tip = if self.hold_mode {
            format!("WhisperDictate: {}{k}", t("hold to talk: ", "按住說話：", "按住说话："))
        } else {
            format!("WhisperDictate: {}{k}", t("press to start/stop: ", "按一下開始／停止：", "按一下开始／停止："))
        };
        let _ = self.icon.set_tooltip(Some(tip));
    }

    /// 每次畫面更新時呼叫；狀態有變才更新圖示，避免閃爍。
    pub fn update(&mut self, phase: Phase, has_error: bool) {
        // 語言切換：重填全部文字
        if self.last_lang != Some(i18n::lang()) {
            self.last_lang = Some(i18n::lang());
            self.relabel();
            self.last_trusted = None;
            self.last = None;
        }
        // 勾選狀態以實際設定為準（選單點擊和設定檔都可能改到它）
        let on = crate::AUTO_INSERT.load(Ordering::Relaxed);
        if self.auto_insert.is_checked() != on {
            self.auto_insert.set_checked(on);
        }
        let live_on = crate::LIVE_INSERT.load(Ordering::Relaxed);
        if self.live.is_checked() != live_on {
            self.live.set_checked(live_on);
        }
        // 權限狀態一直顯示；沒有權限時可以點，直接打開系統設定那一頁
        let trusted = crate::cursor::trusted(false);
        if self.last_trusted != Some(trusted) {
            if self.last_trusted.is_some() {
                crate::diag(&format!("輔助使用權限變更：{}", if trusted { "有" } else { "無" }));
            }
            self.last_trusted = Some(trusted);
            if trusted {
                self.perm.set_text(t(
                    "✓ Accessibility permission is on",
                    "✓ 已開啟「輔助使用」權限",
                    "✓ 已开启「辅助功能」权限",
                ));
                self.perm.set_enabled(false);
            } else {
                self.perm.set_text(t(
                    "⚠ Accessibility permission is off (cannot type) → click to open Settings",
                    "⚠ 尚未開啟「輔助使用」權限（無法自動輸入）→ 點此開啟設定",
                    "⚠ 尚未开启「辅助功能」权限（无法自动输入）→ 点此打开设置",
                ));
                self.perm.set_enabled(true);
            }
            self.last = None; // 讓下面的狀態文字一起更新
        }
        if self.last == Some((phase, has_error)) {
            return;
        }
        self.last = Some((phase, has_error));
        let k = &self.hotkey;
        let start_hint = if self.hold_mode {
            t(&format!("Hold {k} to speak, release to stop"), &format!("按住 {k} 開始說話，放開停止"), &format!("按住 {k} 开始说话，松开停止")).to_string()
        } else {
            t(&format!("Press {k} to start speaking"), &format!("按一下 {k} 開始說話"), &format!("按一下 {k} 开始说话")).to_string()
        };
        let stop_hint = if self.hold_mode {
            t("Release the hotkey to stop and type", "放開快捷鍵就停止並貼上", "松开快捷键就停止并粘贴").to_string()
        } else {
            t(&format!("Press {k} again to stop and type"), &format!("說完再按一下 {k} 停止並貼上"), &format!("说完再按一下 {k} 停止并粘贴")).to_string()
        };
        let loading = t("⏳ Loading model…", "⏳ 載入模型中…", "⏳ 加载模型中…");
        let wait = t("Please wait; ready once the model is loaded", "請稍候，模型載入後即可使用", "请稍候，模型加载后即可使用");
        let idle = t("⚪ Idle (not listening)", "⚪ 待命中（沒有在聽寫）", "⚪ 待命中（没有在听写）");
        let listening = t("Listening", "聽寫中", "听写中");
        let finalizing = t("Finishing", "辨識中", "识别中");
        // 狀態文字刻意區分「待命（沒在錄音）」和「聽寫中」，避免誤以為正在聽寫
        let (text, hint, title, color): (String, String, Option<&str>, Option<[u8; 3]>) = match phase {
            Phase::Loading => (loading.into(), wait.into(), None, None),
            Phase::Recording => (format!("🟢 {listening}"), stop_hint, Some(listening), Some([52, 199, 89])),
            Phase::Finalizing => (
                t("🟠 Finishing, typing shortly…", "🟠 辨識中，馬上貼上…", "🟠 识别中，马上粘贴…").into(),
                t("Please wait", "請稍候", "请稍候").into(),
                Some(finalizing),
                Some([255, 159, 10]),
            ),
            Phase::Idle if has_error => (
                t("⚠ Error (see the caption at the bottom of the screen)", "⚠ 發生錯誤（看螢幕下方字幕）", "⚠ 发生错误（看屏幕下方字幕）").into(),
                start_hint,
                None,
                Some([255, 159, 10]),
            ),
            Phase::Idle if !trusted => (
                idle.into(),
                format!("{start_hint}{}", t(" (copy only until permission is on)", "（目前只能複製，請開啟權限）", "（目前只能复制，请开启权限）")),
                None,
                None,
            ),
            Phase::Idle => (idle.into(), start_hint, None, None),
        };
        self.hint.set_text(hint);
        self.status.set_text(text);
        // 有顏色時用彩色圖示，平常用模板圖示（自動配合深色／淺色選單列）
        let _ = match color {
            Some(_) => self.icon.set_icon(Some(mic_icon(color))),
            None => self.icon.set_icon_templated(Some(mic_icon(None))),
        };
        self.icon.set_title(title);
    }
}

fn open_text(path: &Path) {
    if !path.exists() {
        if let Some(dir) = path.parent() {
            let _ = crate::privfs::ensure_dir(dir);
        }
        let _ = crate::privfs::write(path, "# One setting per line (key=value). Restart WhisperDictate after editing.\n");
    }
    let _ = Command::new("/usr/bin/open").arg("-t").arg(path).spawn();
}

/// alt+Space → ⌥ Space
pub fn pretty_hotkey(s: &str) -> String {
    s.split('+')
        .map(|p| match p.trim().to_ascii_lowercase().as_str() {
            "alt" | "option" => "⌥".to_string(),
            "ctrl" | "control" => "⌃".to_string(),
            "shift" => "⇧".to_string(),
            "super" | "cmd" | "command" | "meta" => "⌘".to_string(),
            _ => p.trim().trim_start_matches("Key").trim_start_matches("Digit").to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// 用距離場畫一支 36×36 的麥克風（選單列 18 pt @2x），邊緣有反鋸齒。
fn mic_icon(color: Option<[u8; 3]>) -> Icon {
    const N: usize = 36;
    let [r, g, b] = color.unwrap_or([0, 0, 0]);
    let seg = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| {
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
        ((px - ax - t * dx).powi(2) + (py - ay - t * dy).powi(2)).sqrt()
    };
    let mut rgba = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            // 麥克風頭（膠囊）
            let head = seg(px, py, 18.0, 9.0, 18.0, 16.0) - 5.5;
            // U 形支架（下半圓環）
            let ring = if py >= 16.0 {
                (((px - 18.0).powi(2) + (py - 16.0).powi(2)).sqrt() - 9.5).abs() - 1.4
            } else {
                seg(px, py, 8.5, 13.0, 8.5, 16.0).min(seg(px, py, 27.5, 13.0, 27.5, 16.0)) - 1.4
            };
            // 立桿與底座
            let stem = seg(px, py, 18.0, 25.5, 18.0, 30.5) - 1.4;
            let base = seg(px, py, 12.5, 31.0, 23.5, 31.0) - 1.4;
            let d = head.min(ring).min(stem).min(base);
            let a = (0.5 - d).clamp(0.0, 1.0);
            let i = (y * N + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[r, g, b, (a * 255.0) as u8]);
        }
    }
    Icon::from_rgba(rgba, N as u32, N as u32).expect("圖示尺寸錯誤")
}
