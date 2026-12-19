//! 偵測「目前有沒有輸入游標」：用 macOS 輔助使用（Accessibility）API 問系統，
//! 目前聚焦的 UI 元件是不是可以打字的文字欄位。需要「輔助使用」權限。

use core_foundation::base::{CFEqual, CFRelease, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::string::{CFString, CFStringRef};
use std::ffi::{CStr, c_char, c_void};
use std::ptr;

type AXUIElementRef = *const c_void;
const AX_OK: i32 = 0;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(el: AXUIElementRef, attr: CFStringRef, value: *mut CFTypeRef) -> i32;
    fn AXUIElementSetAttributeValue(el: AXUIElementRef, attr: CFStringRef, value: CFTypeRef) -> i32;
    fn AXUIElementIsAttributeSettable(el: AXUIElementRef, attr: CFStringRef, settable: *mut u8) -> i32;
    fn AXUIElementSetMessagingTimeout(el: AXUIElementRef, timeout_secs: f32) -> i32;
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    /// 有 app 開啟「安全輸入」（例如密碼視窗）時為真：這時不自動打字
    fn IsSecureEventInputEnabled() -> u8;
}

/// 偵測結果，附上判斷依據（寫進診斷日誌用）
pub struct Detection {
    pub has_cursor: bool,
    /// 游標在密碼欄位：不打字、不存歷史、不複製、字幕遮住
    pub secure: bool,
    pub app: String,
    pub role: String,
    pub reason: String,
    /// 有游標時記住目標（app 與輸入元件），之後每次打字前確認焦點沒有換走
    pub target: Option<Target>,
}

/// 開始輸入時的目標：前景 app 的 pid 與聚焦的元件（持有一個參照，Drop 時釋放）
pub struct Target {
    pid: i32,
    el: AXUIElementRef,
}

impl Drop for Target {
    fn drop(&mut self) {
        unsafe { CFRelease(self.el) };
    }
}

impl Target {
    /// 焦點還在同一個 app 的同一個元件嗎？Some(false)＝換走了；None＝暫時查不到（app 忙碌），下一輪再看
    pub fn still_focused(&self) -> Option<bool> {
        let (pid, _) = frontmost_app()?;
        if pid != self.pid {
            return Some(false);
        }
        unsafe {
            let app_el = AXUIElementCreateApplication(pid);
            if app_el.is_null() {
                return None;
            }
            AXUIElementSetMessagingTimeout(app_el, 0.5);
            let focused = copy_attr(app_el, "AXFocusedUIElement");
            CFRelease(app_el);
            let el = focused?;
            let same = CFEqual(el, self.el) != 0;
            CFRelease(el);
            Some(same)
        }
    }

    /// 兩次偵測是不是同一個元件（探測模式用來確認元件在打字時會不會被換掉）
    pub fn same_as(&self, other: &Target) -> bool {
        self.pid == other.pid && unsafe { CFEqual(self.el, other.el) } != 0
    }
}

/// 一律可以打字的角色
const TEXT_ROLES: [&str; 4] = ["AXTextField", "AXTextArea", "AXComboBox", "AXSearchField"];

/// 前景 app 的 (pid, 名稱)：直接問 NSWorkspace，比系統範圍（system-wide）的輔助使用查詢可靠
fn frontmost_app() -> Option<(i32, String)> {
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let send_obj: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let send_pid: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32 =
            std::mem::transmute(objc_msgSend as *const ());
        let send_str: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *const c_char =
            std::mem::transmute(objc_msgSend as *const ());
        let sel = |n: &CStr| sel_registerName(n.as_ptr());

        let cls = objc_getClass(c"NSWorkspace".as_ptr());
        let ws = if cls.is_null() { ptr::null_mut() } else { send_obj(cls, sel(c"sharedWorkspace")) };
        let app = if ws.is_null() { ptr::null_mut() } else { send_obj(ws, sel(c"frontmostApplication")) };
        let out = (!app.is_null()).then(|| {
            let pid = send_pid(app, sel(c"processIdentifier"));
            let ns = send_obj(app, sel(c"localizedName"));
            let cs = if ns.is_null() { ptr::null() } else { send_str(ns, sel(c"UTF8String")) };
            let name = if cs.is_null() { String::new() } else { CStr::from_ptr(cs).to_string_lossy().into_owned() };
            (pid, name)
        });
        objc_autoreleasePoolPop(pool);
        out
    }
}

pub fn detect() -> Detection {
    let Some((pid, app)) = frontmost_app() else {
        return no("", "", "找不到前景 app".into());
    };
    unsafe {
        let app_el = AXUIElementCreateApplication(pid);
        if app_el.is_null() {
            return no(&app, "", "無法建立 app 元件".into());
        }
        AXUIElementSetMessagingTimeout(app_el, 0.5);
        // Electron 類 app（Claude、Slack、VS Code、Notion…）預設不提供輔助使用資訊，先請它打開
        let key = CFString::from_static_string("AXManualAccessibility");
        let _ = AXUIElementSetAttributeValue(app_el, key.as_concrete_TypeRef(), CFBoolean::true_value().as_CFTypeRef());

        // 剛打開輔助使用資訊的 app 需要一點時間建好元件樹，失敗就稍等重試
        let mut focused = Err(0);
        for attempt in 0..4 {
            focused = copy_attr_err(app_el, "AXFocusedUIElement");
            if focused.is_ok() {
                break;
            }
            if attempt < 3 {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        CFRelease(app_el);
        let el = match focused {
            Ok(el) => el,
            Err(code) => return no(&app, "", format!("沒有聚焦的元件（錯誤碼 {code}）")),
        };
        AXUIElementSetMessagingTimeout(el, 0.5);
        let role = string_attr(el, "AXRole").unwrap_or_default();
        let subrole = string_attr(el, "AXSubrole").unwrap_or_default();

        let result = if subrole == "AXSecureTextField" {
            // 密碼欄位：說出來的密碼不能打進去、也不能留在歷史紀錄或剪貼簿
            Detection { secure: true, ..no(&app, &role, "密碼欄位（不輸入、不存檔）".into()) }
        } else if IsSecureEventInputEnabled() != 0 {
            no(&app, &role, "系統安全輸入已開啟（例如密碼視窗），不自動輸入".into())
        } else if TEXT_ROLES.contains(&role.as_str()) {
            yes(&app, &role, "文字欄位")
        } else if role == "AXWebArea" {
            // 整個網頁本身有焦點，代表沒有點進任何輸入框
            no(&app, &role, "網頁本身（沒有輸入框）".into())
        } else {
            // 其他角色（例如網頁裡的 contenteditable 編輯區）：有選取範圍、而且內容可以改，才算有游標
            let has_range = copy_attr(el, "AXSelectedTextRange").map(|v| CFRelease(v)).is_some();
            if has_range && settable(el, "AXValue") {
                yes(&app, &role, "可編輯區域")
            } else {
                no(&app, &role, format!("不是可輸入的元件（有選取範圍={has_range}）"))
            }
        };
        if result.has_cursor {
            // 把元件交給 Target 保管（Drop 時才釋放）
            Detection { target: Some(Target { pid, el }), ..result }
        } else {
            CFRelease(el);
            result
        }
    }
}

fn yes(app: &str, role: &str, reason: &str) -> Detection {
    Detection { has_cursor: true, secure: false, app: app.into(), role: role.into(), reason: reason.into(), target: None }
}

fn no(app: &str, role: &str, reason: String) -> Detection {
    Detection { has_cursor: false, secure: false, app: app.into(), role: role.into(), reason, target: None }
}

/// 取得屬性（呼叫端負責 CFRelease）
unsafe fn copy_attr(el: AXUIElementRef, name: &'static str) -> Option<CFTypeRef> {
    unsafe { copy_attr_err(el, name) }.ok()
}

/// 同上，失敗時回傳輔助使用錯誤碼（例如 -25212 沒有值、-25204 對方沒回應）
unsafe fn copy_attr_err(el: AXUIElementRef, name: &'static str) -> Result<CFTypeRef, i32> {
    let key = CFString::from_static_string(name);
    let mut out: CFTypeRef = ptr::null();
    let err = unsafe { AXUIElementCopyAttributeValue(el, key.as_concrete_TypeRef(), &mut out) };
    if err == AX_OK && !out.is_null() { Ok(out) } else { Err(err) }
}

unsafe fn string_attr(el: AXUIElementRef, name: &'static str) -> Option<String> {
    let v = unsafe { copy_attr(el, name)? };
    // 確認型別真的是 CFString 再轉
    let is_string = unsafe { core_foundation::base::CFGetTypeID(v) } == CFString::type_id();
    let s = is_string.then(|| unsafe { CFString::wrap_under_get_rule(v as CFStringRef) }.to_string());
    unsafe { CFRelease(v) };
    s
}

unsafe fn settable(el: AXUIElementRef, name: &'static str) -> bool {
    let key = CFString::from_static_string(name);
    let mut out: u8 = 0;
    let err = unsafe { AXUIElementIsAttributeSettable(el, key.as_concrete_TypeRef(), &mut out) };
    err == AX_OK && out != 0
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrustedWithOptions(options: core_foundation::dictionary::CFDictionaryRef) -> bool;
}

/// 是否有「輔助使用」權限；`prompt = true` 且沒有權限時，會跳出 macOS 系統授權視窗。
pub fn trusted(prompt: bool) -> bool {
    use core_foundation::dictionary::CFDictionary;
    let key = CFString::from_static_string("AXTrustedCheckOptionPrompt");
    let val = if prompt { CFBoolean::true_value() } else { CFBoolean::false_value() };
    let opts = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), val.as_CFType())]);
    unsafe { AXIsProcessTrustedWithOptions(opts.as_concrete_TypeRef()) }
}

/// 打開「系統設定 → 隱私權與安全性 → 輔助使用」
pub fn open_accessibility_settings() {
    let _ = std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}
