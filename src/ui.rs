//! 浮動字幕視窗：永遠在最上層、透明、滑鼠可穿透、不搶焦點。
//! 平常完全透明；按住快捷鍵時在螢幕下方顯示即時文字。

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, RichText};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::i18n::t;

#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    Idle,
    Loading,
    Recording,
    Finalizing,
}

pub struct Shared {
    pub phase: Phase,
    pub text: String,
    pub error: Option<String>,
    /// 完成後的提示（例如「已複製，請按 ⌘V」），取代預設的「✓ 已輸入」
    pub notice: Option<String>,
    /// 聽寫中且為「切換」狀態（放開按鍵後仍在錄），提示再按一次停止
    pub toggled: bool,
    /// 最終結果顯示到這個時間點後淡出
    pub linger_until: Option<Instant>,
    /// 示範模式：要求打開選單列的選單（截圖用）
    pub demo_show_menu: bool,
}

impl Shared {
    pub fn new() -> Self {
        Self { phase: Phase::Loading, text: String::new(), error: None, notice: None, toggled: false, linger_until: None, demo_show_menu: false }
    }
}

pub const WIN_W: f32 = 760.0;
pub const WIN_H: f32 = 150.0;

pub struct Overlay {
    pub shared: Arc<Mutex<Shared>>,
    pub hotkey_label: String,
    positioned: bool,
    // 熱鍵管理器要活著，快捷鍵才有效
    pub _hotkeys: global_hotkey::GlobalHotKeyManager,
    tray: Option<crate::tray::Tray>,
}

impl Overlay {
    pub fn new(
        shared: Arc<Mutex<Shared>>,
        hotkey_label: String,
        hotkeys: global_hotkey::GlobalHotKeyManager,
        tray: Option<crate::tray::Tray>,
    ) -> Self {
        Self { shared, hotkey_label, positioned: false, _hotkeys: hotkeys, tray }
    }
}

pub fn install_cjk_font(ctx: &egui::Context) {
    let candidates = [
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/Library/Fonts/Arial Unicode.ttf",
    ];
    let mut fonts = FontDefinitions::default();
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert("cjk".into(), Arc::new(FontData::from_owned(bytes)));
            for fam in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().insert(0, "cjk".into());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
}

impl eframe::App for Overlay {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // 第一次畫面時，把視窗移到主螢幕下方中央
        if !self.positioned {
            if let Some(size) = ctx.input(|i| i.viewport().monitor_size) {
                let pos = egui::pos2((size.x - WIN_W) / 2.0, size.y - WIN_H - 110.0);
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                self.positioned = true;
            }
        }

        let (phase, text, error, notice, linger, toggled) = {
            let mut s = self.shared.lock().unwrap();
            if let Some(t) = s.linger_until {
                if Instant::now() > t {
                    s.linger_until = None;
                    s.text.clear();
                    s.error = None;
                    s.notice = None;
                }
            }
            (s.phase, s.text.clone(), s.error.clone(), s.notice.clone(), s.linger_until.is_some(), s.toggled)
        };

        if let Some(t) = &mut self.tray {
            t.update(phase, error.is_some());
        }
        let show_menu = std::mem::take(&mut self.shared.lock().unwrap().demo_show_menu);
        if show_menu {
            if let Some(t) = &self.tray {
                // 會停在這裡直到選單關閉（截圖腳本拍完後結束程式）
                t.show_menu();
            }
        }

        let visible = matches!(phase, Phase::Recording | Phase::Finalizing | Phase::Loading)
            || linger
            || error.is_some();
        if !visible {
            // 閒置時幾乎不重繪；按下快捷鍵時事件處理器會主動喚醒
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));

        let (badge, color) = match phase {
            Phase::Loading => (t("⏳ Loading model…", "⏳ 載入模型中…", "⏳ 加载模型中…").to_string(), Color32::from_rgb(250, 200, 90)),
            Phase::Recording if toggled => (
                format!("{}{}{}", t("● Listening · press ", "● 聽寫中 · 說完再按 ", "● 听写中 · 说完再按 "), self.hotkey_label, t(" to stop", " 停止", " 停止")),
                Color32::from_rgb(52, 199, 89),
            ),
            Phase::Recording => (t("● Listening", "● 聽寫中", "● 听写中").to_string(), Color32::from_rgb(52, 199, 89)),
            Phase::Finalizing => (t("… Finishing", "… 最終辨識中", "… 最终识别中").to_string(), Color32::from_rgb(250, 200, 90)),
            Phase::Idle if error.is_some() => (t("⚠ Error", "⚠ 錯誤", "⚠ 错误").to_string(), Color32::from_rgb(255, 120, 80)),
            Phase::Idle => match &notice {
                Some(n) => (n.clone(), Color32::from_rgb(250, 200, 90)),
                None => (t("✓ Typed", "✓ 已輸入", "✓ 已输入").to_string(), Color32::from_rgb(110, 220, 130)),
            },
        };

        // 只顯示最後約三行，避免長段落把框撐爆。中文一行約 36 字；英文字母較窄，一行約 60 個字元。
        let shown: String = {
            let body = error.clone().unwrap_or(text);
            let max = if crate::i18n::lang() == crate::i18n::Lang::En { 170 } else { 110 };
            let n = body.chars().count();
            if n > max { format!("…{}", body.chars().skip(n - max).collect::<String>()) } else { body }
        };

        egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(22, 22, 26, 225))
            .corner_radius(CornerRadius::same(16))
            .inner_margin(egui::Margin::symmetric(20, 14))
            .show(ui, |ui| {
                ui.set_min_size(egui::vec2(WIN_W - 40.0, WIN_H - 28.0));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(badge).color(color).size(15.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("Whisper Turbo · {}", self.hotkey_label))
                                .color(Color32::from_gray(140))
                                .size(12.0),
                        );
                    });
                });
                ui.add_space(6.0);
                let body = if shown.is_empty() && phase == Phase::Recording {
                    RichText::new(t("Start speaking…", "請開始說話…", "请开始说话…")).color(Color32::from_gray(150))
                } else {
                    RichText::new(shown).color(Color32::WHITE)
                };
                ui.add(egui::Label::new(body.size(22.0)).wrap());
            });
    }
}
