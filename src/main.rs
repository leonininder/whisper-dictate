//! whisper-dictate：按住快捷鍵說話，浮動字幕即時顯示，放開後自動輸入到游標位置。
//! 本機離線，使用 OpenAI Whisper large-v3-turbo（whisper.cpp + Metal）。

mod audio;
mod cursor;
mod engine;
mod history;
mod i18n;
mod live;
mod paste;
mod privfs;
mod tray;
mod ui;

use anyhow::{Context, Result};
use eframe::egui;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use engine::{Engine, Streamer};
use i18n::{Lang, t};
use ui::{Overlay, Phase, Shared};

struct Config {
    model: String,
    /// 中文模式的自訂提示詞（prompt=）；None＝用語言預設值
    prompt_zh: Option<String>,
    /// 英文模式的自訂提示詞（prompt_en=）
    prompt_en: Option<String>,
    hotkey: String,
    simulate: Option<String>,
    commit_after_s: f32,
    /// 歷史紀錄資料夾；None = 不存
    history: Option<std::path::PathBuf>,
    mode: Mode,
}

unsafe extern "C" {
    fn _exit(code: i32) -> !;
}

/// 結束程式。用 _exit 直接結束，不跑 C++ 的清理程式：
/// whisper.cpp 的 Metal（GPU）資源在結束時清理會 abort，macOS 會因此記錄一次「異常結束」。
/// 歷史紀錄每次都已經即時寫入檔案，直接結束不會遺失資料。
pub fn quit() -> ! {
    unsafe { _exit(0) }
}

/// 「偵測到輸入游標時自動輸入」開關；選單列和工作執行緒共用
pub static AUTO_INSERT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

fn config_path() -> std::path::PathBuf {
    format!("{}/.config/whisper-dictate/config.txt", std::env::var("HOME").unwrap_or_default()).into()
}

/// 修改設定檔裡的某一行（key=value）；沒有就加在最後
pub fn config_set(key: &str, value: &str) {
    let path = config_path();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| {
            if l.trim_start().starts_with(&format!("{key}=")) {
                found = true;
                format!("{key}={value}")
            } else {
                l.to_string()
            }
        })
        .collect();
    if !found {
        lines.push(format!("{key}={value}"));
    }
    if let Some(dir) = path.parent() {
        let _ = privfs::ensure_dir(dir);
    }
    let _ = privfs::write(&path, &(lines.join("\n") + "\n"));
}

/// 診斷日誌：~/Library/Logs/WhisperDictate.log（游標偵測結果等，不含聽寫內容）。
/// 只有本人可讀；超過 1 MB 就改名成 .log.1（只留一份舊檔）。
pub fn diag(msg: &str) {
    use std::io::Write;
    let path = std::path::PathBuf::from(format!("{}/Library/Logs/WhisperDictate.log", std::env::var("HOME").unwrap_or_default()));
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    if let Ok(mut f) = privfs::open_append(&path) {
        let _ = writeln!(f, "{} {msg}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

/// 「邊聽邊輸入」開關：on＝說話時穩定的字直接打進游標；off＝停止後一次輸入
pub static LIVE_INSERT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// 自動輸入的判斷結果
struct Decision {
    /// 可以自動輸入
    insert: bool,
    /// 不能輸入時給使用者看的提示
    why: String,
    /// 游標在密碼欄位：不輸入、不存歷史、不複製
    secure: bool,
    /// 可以輸入時的目標（app 與元件），之後用來確認焦點沒換走
    target: Option<cursor::Target>,
}

impl Decision {
    fn no(why: &str) -> Self {
        Decision { insert: false, why: why.into(), secure: false, target: None }
    }
}

/// 判斷現在能不能自動輸入：開關、權限、游標三關都過才行。
fn decide_insert(when: &str) -> Decision {
    if !AUTO_INSERT.load(std::sync::atomic::Ordering::Relaxed) {
        return Decision::no(t(
            "📋 Copied. Press ⌘V to paste (auto-insert is off)",
            "📋 已複製，請按 ⌘V（自動輸入已關閉）",
            "📋 已复制，请按 ⌘V（自动输入已关闭）",
        ));
    }
    if !cursor::trusted(false) {
        diag(&format!("{when}：沒有「輔助使用」權限→只複製"));
        return Decision::no(t(
            "📋 Copied. Press ⌘V to paste (Accessibility is off; click 🎙 in the menu bar to enable it)",
            "📋 已複製，請按 ⌘V（未開「輔助使用」權限，點選單列 🎙 開啟）",
            "📋 已复制，请按 ⌘V（未开启「辅助功能」权限，点菜单栏 🎙 开启）",
        ));
    }
    let d = cursor::detect();
    diag(&format!(
        "{when}：游標偵測 app={} role={} 判斷={} 原因={}",
        d.app,
        d.role,
        if d.has_cursor { "有游標→輸入" } else { "沒游標→只複製" },
        d.reason
    ));
    if d.secure {
        return Decision {
            secure: true,
            ..Decision::no(t(
                "🔒 Password field: nothing was typed, copied or saved",
                "🔒 密碼欄位：沒有輸入、複製或存檔",
                "🔒 密码栏位：没有输入、复制或保存",
            ))
        };
    }
    Decision {
        insert: d.has_cursor,
        why: t(
            "📋 No text cursor found. Copied; press ⌘V to paste",
            "📋 沒有偵測到輸入游標，已複製，請按 ⌘V",
            "📋 没有检测到输入光标，已复制，请按 ⌘V",
        )
        .into(),
        secure: false,
        target: d.target,
    }
}

/// 密碼欄位時，字幕不顯示說出來的內容
fn hidden_text() -> String {
    t("🔒 (hidden: password field)", "🔒（已隱藏：密碼欄位）", "🔒（已隐藏：密码栏位）").into()
}

/// 快捷鍵模式
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// 智慧：輕按一下 = 開始，再按一下 = 停止；按住超過 0.4 秒 = 放開就停止
    Auto,
    /// 按一下開始、再按一下停止
    Toggle,
    /// 按住說話、放開停止
    Hold,
}

/// 按住超過這個時間才算「按住說話」
const HOLD_THRESHOLD: Duration = Duration::from_millis(400);
/// 切換模式下忘記停止的保護：最長錄音時間
const MAX_RECORDING: Duration = Duration::from_secs(600);

fn parse_args() -> Config {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut c = Config {
        model: format!("{home}/.cache/whisper/ggml-large-v3-turbo-q8_0.bin"),
        prompt_zh: None,
        prompt_en: None,
        hotkey: "alt+Space".into(),
        simulate: None,
        commit_after_s: 10.0,
        history: Some(format!("{home}/Documents/WhisperDictate/history").into()),
        mode: Mode::Auto,
    };
    // 先讀設定檔 ~/.config/whisper-dictate/config.txt（key=value），命令列參數會覆蓋它
    let mut args: Vec<String> = Vec::new();
    if let Ok(text) = std::fs::read_to_string(format!("{home}/.config/whisper-dictate/config.txt")) {
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                if ["model", "lang", "prompt", "prompt_en", "hotkey", "commit-after", "history", "mode", "auto_insert", "live"].contains(&k) {
                    args.push(format!("--{k}"));
                    args.push(v.trim().to_string());
                }
            }
        }
    }
    args.extend(std::env::args().skip(1));
    // 沒有設定語言時，跟著 macOS 系統語言
    i18n::set_lang(i18n::system_default());
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned().unwrap_or_default();
        match args[i].as_str() {
            "--model" => c.model = if let Some(rest) = v.strip_prefix("~/") { format!("{home}/{rest}") } else { v },
            "--lang" => match Lang::parse(&v) {
                Some(l) => i18n::set_lang(l),
                None => eprintln!("Unknown --lang {v} (use en, zh-Hant or zh-Hans); keeping the default"),
            },
            "--prompt" => c.prompt_zh = Some(v).filter(|p| !p.trim().is_empty()),
            "--prompt_en" | "--prompt-en" => c.prompt_en = Some(v).filter(|p| !p.trim().is_empty()),
            "--hotkey" => c.hotkey = v,
            "--simulate" => c.simulate = Some(v),
            "--auto_insert" | "--auto-insert" => {
                AUTO_INSERT.store(!matches!(v.as_str(), "off" | "false" | "0" | "no"), std::sync::atomic::Ordering::Relaxed)
            }
            "--live" => {
                LIVE_INSERT.store(!matches!(v.as_str(), "off" | "false" | "0" | "no"), std::sync::atomic::Ordering::Relaxed)
            }
            "--mode" => {
                c.mode = match v.as_str() {
                    "toggle" => Mode::Toggle,
                    "hold" => Mode::Hold,
                    _ => Mode::Auto,
                }
            }
            "--history" => {
                c.history = match v.as_str() {
                    "off" | "none" | "" => None,
                    p => Some(match p.strip_prefix("~/") {
                        Some(rest) => format!("{home}/{rest}").into(),
                        None => p.into(),
                    }),
                }
            }
            "--commit-after" => c.commit_after_s = v.parse().unwrap_or(10.0),
            "-h" | "--help" => {
                println!(
                    "whisper-dictate [options]   (every option can also be set in ~/.config/whisper-dictate/config.txt as key=value)\n\
                     \x20 --model PATH        ggml model file (default ~/.cache/whisper/ggml-large-v3-turbo-q8_0.bin)\n\
                     \x20 --lang LANG         en | zh-Hant | zh-Hans: dictation language, output script and UI language\n\
                     \x20                     (default: follows the macOS system language)\n\
                     \x20 --prompt TEXT       hint text for Chinese modes, e.g. names Whisper should spell correctly\n\
                     \x20 --prompt_en TEXT    hint text for English mode\n\
                     \x20 --hotkey alt+Space  hotkey (e.g. alt+Space, ctrl+alt+KeyD, F5)\n\
                     \x20 --auto-insert on    on = type at the text cursor when one is found, else copy; off = always copy\n\
                     \x20 --live on           on = type stable words while you speak; off = type once after you stop\n\
                     \x20 --mode auto         auto = tap to toggle / hold to talk; toggle = tap start, tap stop; hold = hold to talk\n\
                     \x20 --history DIR       history folder (default ~/Documents/WhisperDictate/history; off = don't save)\n\
                     \x20 --simulate a.wav    no window: replay a WAV file as a live stream and print each pass (testing)"
                );
                std::process::exit(0);
            }
            other => {
                eprintln!("Unknown option: {other} (see --help)");
                std::process::exit(2);
            }
        }
        i += 2;
    }
    c
}

fn main() -> Result<()> {
    let cfg = parse_args();
    if let Some(wav) = cfg.simulate.clone() {
        return simulate(&cfg, &wav);
    }
    run_gui(cfg)
}

// ───────────────────────── 模擬模式（無視窗，驗證用） ─────────────────────────

fn simulate(cfg: &Config, wav: &str) -> Result<()> {
    let pcm = audio::load_wav_16k(wav)?;
    let total_s = pcm.len() as f32 / audio::WHISPER_RATE as f32;

    let t = Instant::now();
    let mut eng = Engine::load(&cfg.model, cfg.prompt_zh.clone(), cfg.prompt_en.clone())?;
    println!("模型載入 {:.2} 秒；音檔 {:.1} 秒", t.elapsed().as_secs_f32(), total_s);

    // 依真實時間前進：每一輪處理「到目前為止」錄到的音訊
    let mut st = Streamer::new(cfg.commit_after_s);
    let mut typer = live::LiveTyper::default();
    let start = Instant::now();
    let mut passes = 0;
    let mut worst = 0f32;
    loop {
        let now_s = start.elapsed().as_secs_f32().min(total_s);
        let upto = (now_s * audio::WHISPER_RATE as f32) as usize;
        let t0 = Instant::now();
        st.step(&mut eng, &pcm[..upto.min(pcm.len())])?;
        let dt = t0.elapsed().as_secs_f32();
        worst = worst.max(dt);
        passes += 1;
        println!("[{now_s:5.1}s] (本輪 {dt:.2}s) {}", st.display());
        if std::env::var_os("WD_DEBUG_LIVE").is_some() {
            let (prev, typed) = typer.debug();
            let cur = st.display();
            let agreed = live::common_prefix(prev, &cur);
            eprintln!("    [debug] 穩定 {} 字｜已輸入 {} 字｜分歧處：…{}", agreed.chars().count(), typed.chars().count(),
                cur.chars().skip(agreed.chars().count().saturating_sub(4)).take(10).collect::<String>());
        }
        if let Some(ed) = typer.on_hypothesis(&st.display()) {
            let fix = if ed.backspaces > 0 { format!("（先退格 {} 字）", ed.backspaces) } else { String::new() };
            println!("         ⌨ 即時打入{fix}：{}", ed.text);
        }
        if now_s >= total_s {
            break;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    let t1 = Instant::now();
    let fin = st.finish(&mut eng, &pcm)?;
    let before = typer.typed.clone();
    let edit = typer.finish(&fin);
    println!(
        "\n停止時游標處已有：{before}\n⌨ 修正：退格 {} 字，補打「{}」",
        edit.backspaces, edit.text
    );
    // 模擬模式只有明確指定 --history 才存檔，避免測試資料混進使用者的紀錄
    if std::env::args().any(|a| a == "--history") {
        if let Some(dir) = &cfg.history {
            let path = history::append(dir, &fin, total_s)?;
            println!("已存檔：{}", path.display());
        }
    }
    println!(
        "\n最終（放開按鍵後 {:.2}s）：{fin}\n預覽 {passes} 輪，最慢一輪 {worst:.2}s",
        t1.elapsed().as_secs_f32()
    );
    Ok(())
}

// ───────────────────────── 視窗模式 ─────────────────────────

enum Cmd {
    Start,
    Stop,
}

fn run_gui(cfg: Config) -> Result<()> {
    let shared = Arc::new(Mutex::new(Shared::new()));
    let hotkey: HotKey = cfg
        .hotkey
        .parse()
        .map_err(|e| anyhow::anyhow!("Invalid hotkey \"{}\": {e:?}", cfg.hotkey))?;
    let quit_key: HotKey = "ctrl+alt+KeyQ".parse().unwrap();
    // macOS：熱鍵管理器要在主執行緒、事件迴圈開始前建立
    let manager = GlobalHotKeyManager::new().context("Cannot register global hotkeys")?;
    manager
        .register(hotkey)
        .context("The hotkey is already used by another app; choose another one with hotkey= in config.txt")?;
    let _ = manager.register(quit_key);

    // 沒有權限時，跳出 macOS 系統授權視窗引導使用者開啟
    let trusted_at_start = cursor::trusted(true);
    diag(&format!(
        "啟動：輔助使用權限={}，執行檔={}",
        if trusted_at_start { "有" } else { "無" },
        std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
    ));
    if !trusted_at_start {
        eprintln!(
            "⚠ Accessibility permission is off: results go to the clipboard but cannot be typed automatically.\n\
             \x20 Open System Settings → Privacy & Security → Accessibility and enable the app that runs this program (Terminal or WhisperDictate)."
        );
    }
    println!("WhisperDictate started. Hotkey: {}. Quit: Ctrl+⌥+Q or Ctrl+C in the terminal.", cfg.hotkey);

    let (tx, rx) = mpsc::channel::<Cmd>();
    // 示範模式（截圖用）：WD_DEMO_WAV=音檔。不開麥克風、不打字、不存檔、不動剪貼簿；
    // 自動「按一下開始 → 播完音檔 → 按一下停止」，之後打開選單列的選單。
    let demo = match std::env::var("WD_DEMO_WAV") {
        Ok(p) => Some(audio::load_wav_16k(&p)?),
        Err(_) => None,
    };
    if let Some(pcm) = &demo {
        let secs = pcm.len() as f32 / audio::WHISPER_RATE as f32;
        let (tx_demo, sh_demo) = (tx.clone(), shared.clone());
        std::thread::spawn(move || {
            while sh_demo.lock().unwrap().phase == Phase::Loading {
                std::thread::sleep(Duration::from_millis(200));
            }
            std::thread::sleep(Duration::from_secs(6));
            let _ = tx_demo.send(Cmd::Start);
            let _ = tx_demo.send(Cmd::Stop);
            std::thread::sleep(Duration::from_secs_f32(secs + 0.8));
            let _ = tx_demo.send(Cmd::Start);
            let _ = tx_demo.send(Cmd::Stop);
            std::thread::sleep(Duration::from_secs(8));
            sh_demo.lock().unwrap().demo_show_menu = true;
        });
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("WhisperDictate")
            .with_inner_size([ui::WIN_W, ui::WIN_H])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop)
            .with_mouse_passthrough(true)
            .with_active(false)
            .with_taskbar(false),
        event_loop_builder: Some(Box::new(|b| {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            // 不出現在 Dock、不搶走使用者正在打字的視窗焦點
            b.with_activation_policy(ActivationPolicy::Accessory);
            // winit 預設啟動時會「強制啟用自己」（activateIgnoringOtherApps），
            // 會把前景搶走：輸入框偵測不到、打的字也送不到原本的 app，一定要關掉
            b.with_activate_ignoring_other_apps(false);
        })),
        ..Default::default()
    };

    let label = cfg.hotkey.clone();
    let history_dir = cfg.history.clone();
    let hold_mode = cfg.mode == Mode::Hold;
    eframe::run_native(
        "WhisperDictate",
        options,
        Box::new(move |cc| {
            ui::install_cjk_font(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();

            // 快捷鍵事件 → 工作執行緒
            let hk_id = hotkey.id();
            let quit_id = quit_key.id();
            let tx_hk = tx.clone();
            let ctx_hk = ctx.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                if e.id() == quit_id {
                    quit();
                }
                if e.id() == hk_id {
                    let _ = tx_hk.send(match e.state() {
                        HotKeyState::Pressed => Cmd::Start,
                        HotKeyState::Released => Cmd::Stop,
                    });
                    ctx_hk.request_repaint();
                }
            }));

            let sh = shared.clone();
            std::thread::spawn(move || worker(cfg, rx, sh, ctx, demo));
            let home = std::env::var("HOME").unwrap_or_default();
            let tray = match tray::Tray::new(
                &label,
                hold_mode,
                history_dir,
                format!("{home}/.config/whisper-dictate").into(),
            ) {
                Ok(t) => Some(t),
                Err(e) => {
                    eprintln!("[選單列] 建立圖示失敗：{e:#}");
                    None
                }
            };
            Ok(Box::new(Overlay::new(shared, tray::pretty_hotkey(&label), manager, tray)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("視窗啟動失敗：{e}"))
}

fn set(shared: &Arc<Mutex<Shared>>, ctx: &egui::Context, f: impl FnOnce(&mut Shared)) {
    f(&mut shared.lock().unwrap());
    ctx.request_repaint();
}

fn worker(cfg: Config, rx: Receiver<Cmd>, shared: Arc<Mutex<Shared>>, ctx: egui::Context, demo: Option<Vec<f32>>) {
    let mut eng = match Engine::load(&cfg.model, cfg.prompt_zh.clone(), cfg.prompt_en.clone()) {
        Ok(e) => e,
        Err(e) => {
            set(&shared, &ctx, |s| {
                s.phase = Phase::Idle;
                s.error = Some(format!("{e:#}"));
            });
            eprintln!("{e:#}");
            return;
        }
    };
    // 先空跑一次讓 Metal 編譯好 kernel，第一次按鍵才不會卡
    let _ = eng.transcribe(&vec![0.0; audio::WHISPER_RATE as usize], false);
    set(&shared, &ctx, |s| {
        s.phase = Phase::Idle;
        // 啟動提示停留 4 秒，讓使用者知道 app 已經在跑、要按什麼
        s.linger_until = Some(Instant::now() + Duration::from_secs(4));
        s.notice = Some(t("✓ WhisperDictate is running", "✓ WhisperDictate 已啟動", "✓ WhisperDictate 已启动").into());
        let k = tray::pretty_hotkey(&cfg.hotkey);
        s.text = match cfg.mode {
            Mode::Hold => format!(
                "{}{k}{}",
                t("Hold ", "按住 ", "按住 "),
                t(
                    " and speak; release to type. The 🎙 icon in the menu bar shows the status and lets you quit.",
                    " 說話，放開自動輸入。右上角選單列的 🎙 圖示可查看狀態、結束程式。",
                    " 说话，松开自动输入。右上角菜单栏的 🎙 图标可查看状态、退出程序。",
                ),
            ),
            _ => format!(
                "{}",
                t(
                    &format!("Press {k} to start speaking and {k} again to stop. Click 🎙 in the menu bar for status, language and quit."),
                    &format!("按一下 {k} 開始說話，說完再按一下 {k} 停止。右上角選單列的 🎙 圖示可查看狀態、結束程式。"),
                    &format!("按一下 {k} 开始说话，说完再按一下 {k} 停止。右上角菜单栏的 🎙 图标可查看状态、退出程序。"),
                )
            ),
        };
    });
    println!("Model loaded. Ready.");
    // 診斷用：每 2 秒記錄一次游標偵測結果（共 30 次），不用聽寫也能看偵測準不準
    if std::env::var_os("WD_PROBE").is_some() {
        std::thread::spawn(|| {
            let mut prev: Option<cursor::Target> = None;
            for _ in 0..30 {
                std::thread::sleep(Duration::from_secs(2));
                let d = cursor::detect();
                // 同一元件＝跟上一次偵測是同一個輸入框（確認打字時元件不會被換掉，焦點保護才不會誤判）
                let same = match (&prev, &d.target) {
                    (Some(a), Some(b)) => if a.same_as(b) { "是" } else { "否" },
                    _ => "-",
                };
                diag(&format!("探測：app={} role={} 有游標={} 同一元件={same} 原因={}", d.app, d.role, d.has_cursor, d.reason));
                prev = d.target;
            }
        });
    }
    // 舊版建立的歷史紀錄與設定檔可能是所有人可讀，啟動時收緊成只有本人可讀
    if let Some(dir) = &cfg.history {
        history::harden(dir);
    }
    if let Some(dir) = config_path().parent() {
        privfs::harden(dir, "txt");
    }
    // 測試用：模型（GPU）載入後立刻結束，確認結束時不會當掉
    if std::env::var_os("WD_TEST_QUIT").is_some() {
        quit();
    }

    while let Ok(cmd) = rx.recv() {
        if !matches!(cmd, Cmd::Start) {
            continue;
        }
        let pressed_at = Instant::now();
        let rec = match demo.clone().map(audio::Recorder::from_file).map(Ok).unwrap_or_else(audio::Recorder::start) {
            Ok(r) => r,
            Err(e) => {
                diag(&format!("開始聽寫：麥克風開啟失敗：{e:#}"));
                set(&shared, &ctx, |s| {
                    s.error = Some(format!("{e:#}"));
                    s.linger_until = Some(Instant::now() + Duration::from_secs(4));
                });
                continue;
            }
        };
        set(&shared, &ctx, |s| {
            s.phase = Phase::Recording;
            s.text.clear();
            s.error = None;
            s.notice = None;
            s.toggled = cfg.mode == Mode::Toggle;
            s.linger_until = None;
        });

        let mut st = Streamer::new(cfg.commit_after_s);
        // 開始時判斷要不要邊聽邊輸入（有開、有權限、而且游標在可打字的地方）
        let start = (demo.is_none() && LIVE_INSERT.load(std::sync::atomic::Ordering::Relaxed))
            .then(|| decide_insert("開始聽寫"));
        let mut secure = start.as_ref().is_some_and(|d| d.secure);
        // 有目標才邊聽邊輸入；之後每一輪打字前都確認焦點還在同一個 app 的同一個輸入框
        let live_target = start.and_then(|d| if d.insert { d.target } else { None });
        let live_on = live_target.is_some();
        let mut live_lost = false;
        let mut typer = live::LiveTyper::default();
        // 錄音中：每 ~350 ms 跑一輪預覽，直到依模式判斷該停止
        loop {
            match rx.recv_timeout(Duration::from_millis(350)) {
                Err(RecvTimeoutError::Disconnected) => break,
                // 錄音中又按了一次快捷鍵 → 停止（切換模式）。它之後的「放開」事件會在閒置時被忽略。
                Ok(Cmd::Start) => break,
                Ok(Cmd::Stop) => {
                    let held = pressed_at.elapsed() >= HOLD_THRESHOLD;
                    let stop_on_release = match cfg.mode {
                        Mode::Hold => true,
                        Mode::Toggle => false,
                        Mode::Auto => held,
                    };
                    if stop_on_release {
                        break;
                    }
                    // 輕按後放開 → 持續錄音，提示再按一次停止
                    set(&shared, &ctx, |s| s.toggled = true);
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            if pressed_at.elapsed() >= MAX_RECORDING {
                break;
            }
            let pcm = rec.snapshot_16k();
            if let Err(e) = st.step(&mut eng, &pcm) {
                eprintln!("[預覽] {e:#}");
            }
            let shown = st.display();
            if let Some(tg) = live_target.as_ref().filter(|_| !live_lost) {
                match tg.still_focused() {
                    Some(true) => {
                        if let Some(ed) = typer.on_hypothesis(&shown) {
                            if let Err(e) = paste::backspace(ed.backspaces).and_then(|_| paste::type_text(&ed.text)) {
                                eprintln!("[即時輸入] {e:#}");
                            }
                        }
                    }
                    // 焦點換到別的 app 或別的輸入框：停止輸入，絕不對別的視窗打字或退格
                    Some(false) => {
                        live_lost = true;
                        diag("聽寫中焦點改變：停止邊聽邊輸入，最後改為複製");
                    }
                    None => {} // 暫時查不到（app 忙碌），這一輪先不打
                }
            }
            let caption = if secure { hidden_text() } else { shown };
            set(&shared, &ctx, |s| s.text = caption);
        }

        // 放開：多收 150 ms 尾音再關麥克風，然後做最終辨識
        std::thread::sleep(Duration::from_millis(150));
        let pcm = rec.snapshot_16k();
        drop(rec);
        set(&shared, &ctx, |s| s.phase = Phase::Finalizing);
        let t0 = Instant::now();
        let text = st.finish(&mut eng, &pcm).unwrap_or_else(|e| {
            eprintln!("[最終] {e:#}");
            st.display()
        });
        // 只印時間與字數：聽寫內容不輸出到標準輸出（可能被導到系統日誌）
        println!("[{:.2}s] {} chars", t0.elapsed().as_secs_f32(), text.chars().count());
        // 診斷用：只記錄長度、音量與字數，不記錄內容。音量峰值接近 0 代表麥克風沒有收到聲音（例如權限被擋）
        let peak = pcm.iter().fold(0f32, |m, x| m.max(x.abs()));
        diag(&format!(
            "停止聽寫{}：錄音 {:.1} 秒，音量峰值 {:.3}，平均音量 {:.4}，辨識 {} 字，邊聽邊輸入={}",
            if demo.is_some() { "（示範）" } else { "" },
            pcm.len() as f32 / audio::WHISPER_RATE as f32,
            peak,
            audio::rms(&pcm),
            text.chars().count(),
            if live_on { "開" } else { "關" }
        ));

        // 停止後才輸入的情況：先判斷（不輸入），密碼欄位就不存歷史
        let decision = (!live_on && !text.is_empty() && demo.is_none()).then(|| decide_insert("停止聽寫"));
        if decision.as_ref().is_some_and(|d| d.secure) {
            secure = true;
        }
        // 先存檔再輸入：就算輸入失敗，文字也找得回來
        let mut notice = None;
        let mut err = None;
        if !text.is_empty() && demo.is_none() && !secure {
            if let Some(dir) = &cfg.history {
                let secs = pcm.len() as f32 / audio::WHISPER_RATE as f32;
                if let Err(e) = history::append(dir, &text, secs) {
                    eprintln!("[歷史紀錄] {e:#}");
                    notice = Some(t("⚠ Could not save history", "⚠ 歷史紀錄存檔失敗", "⚠ 历史记录保存失败").to_string());
                }
            }
        }
        if let Some(tg) = &live_target {
            // 邊聽邊輸入：只修正已輸入但跟最終結果不同的尾巴，再補上剩下的字
            let edit = typer.finish(&text);
            // 焦點換走了、或要退格的字太多（可能刪到使用者原本的內容）：不動游標處，改為複製全文
            let focused = !live_lost && still_focused_retry(tg);
            if focused && edit.backspaces <= live::MAX_LIVE_FIX {
                diag(&format!("停止聽寫：退格 {} 字，補打 {} 字", edit.backspaces, edit.text.chars().count()));
                if let Err(e) = paste::backspace(edit.backspaces).and_then(|_| paste::type_text(&edit.text)) {
                    err = Some(format!("{}{e:#}", t("Typing failed: ", "輸入失敗：", "输入失败：")));
                }
            } else {
                diag(&format!("停止聽寫：焦點已改變={} 需退格 {} 字→不動游標，改為複製", !focused, edit.backspaces));
                notice = Some(t(
                    "📋 Typing stopped to keep your other text safe. The full text is copied; press ⌘V",
                    "📋 為了不影響其他內容，已停止輸入。全文已複製，請按 ⌘V",
                    "📋 为了不影响其他内容，已停止输入。全文已复制，请按 ⌘V",
                ).into());
                if let Err(e) = paste::copy_only(&text) {
                    err = Some(format!("{}{e:#}", t("Copy failed: ", "複製失敗：", "复制失败：")));
                }
            }
        } else if let Some(d) = decision {
            // 停止後一次輸入（或開始時沒有游標）
            let result = if d.secure {
                notice = Some(d.why);
                Ok(())
            } else if d.insert {
                paste::type_text(&text)
            } else {
                notice = Some(d.why);
                paste::copy_only(&text)
            };
            if let Err(e) = result {
                err = Some(format!("{}{e:#}", t("Typing failed: ", "輸入失敗：", "输入失败：")));
            }
        }
        let linger = if notice.is_some() { 3500 } else { 1600 };
        set(&shared, &ctx, |s| {
            s.phase = Phase::Idle;
            s.text = if text.is_empty() {
                t("(No speech detected)", "（沒有聽到聲音）", "（没有听到声音）").into()
            } else if secure {
                hidden_text()
            } else {
                text
            };
            s.error = err;
            s.notice = notice;
            s.linger_until = Some(Instant::now() + Duration::from_millis(linger));
        });
    }
}

/// 停止時確認焦點：app 忙碌查不到時稍等重試，仍不確定就當作換走（不冒險打到別的地方）
fn still_focused_retry(tg: &cursor::Target) -> bool {
    for _ in 0..3 {
        if let Some(same) = tg.still_focused() {
            return same;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 選單切換開關時，設定檔要「改掉原本那一行」而不是重複新增，其他行保持不變。
    #[test]
    fn config_set_replaces_or_appends() {
        let tmp = std::env::temp_dir().join(format!("wd-test-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join(".config/whisper-dictate")).unwrap();
        unsafe { std::env::set_var("HOME", &tmp) };
        let path = config_path();
        std::fs::write(&path, "# 註解\nhotkey=alt+Space\nauto_insert=on\n").unwrap();

        config_set("auto_insert", "off");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# 註解\nhotkey=alt+Space\nauto_insert=off\n");

        config_set("mode", "toggle");
        assert!(std::fs::read_to_string(&path).unwrap().ends_with("auto_insert=off\nmode=toggle\n"));
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
