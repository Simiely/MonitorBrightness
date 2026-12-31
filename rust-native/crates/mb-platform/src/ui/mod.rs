//! 原生 Win32 UI 原语（唯一 unsafe 边界中的窗口/控件层）。
//!
//! 只提供窗口壳、标准控件、菜单、托盘、DPI/字体/主题等最小原语；
//! 业务状态机与事件处理放在 `mb-ui`（业务 crate，`forbid(unsafe_code)`），
//! 通过 [`WindowHandler::on_message`] 回调接收原始消息。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::core::{w, BOOL, PCSTR, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    CreateFontIndirectW, CreateSolidBrush, GetSysColorBrush, InvalidateRect, SetBkColor, SetBkMode,
    SetTextColor, UpdateWindow, CLEARTYPE_QUALITY, COLOR_WINDOW, DEFAULT_CHARSET, HBRUSH, HDC,
    HFONT, LOGFONTW, OPAQUE, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ,
};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, SetWindowTheme, ICC_BAR_CLASSES, ICC_STANDARD_CLASSES,
    INITCOMMONCONTROLSEX,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, ReleaseCapture, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    IsDialogMessageW, IsWindow, LoadCursorW, LoadIconW,
    MessageBoxW, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, TrackPopupMenu, TranslateMessage, CREATESTRUCTW, CS_DBLCLKS, CS_HREDRAW,
    CS_VREDRAW, HICON, GWLP_USERDATA, GWL_STYLE, IDC_ARROW, IDI_APPLICATION, MB_ICONERROR, MB_ICONINFORMATION, MB_OK,
    MF_SEPARATOR, MF_STRING, MSG, SPI_GETWORKAREA, SWP_NOACTIVATE,
    SWP_NOZORDER, SW_HIDE, SW_SHOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, TPM_LEFTALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_DPICHANGED, WM_NCCREATE, WM_NCDESTROY, WM_NULL, WM_SETFONT, WNDCLASSEXW,
};

// 原始样式位（避免与 windows crate 的 newtype 混算）
const S_CHILD_VISIBLE: u32 = 0x5000_0000; // WS_CHILD | WS_VISIBLE
const S_TABSTOP: u32 = 0x0001_0000;
const S_OVERLAPPED: u32 = 0x0000_0000;
const S_POPUP: u32 = 0x8000_0000;
const S_CAPTION: u32 = 0x00C0_0000;
const S_SYSMENU: u32 = 0x0008_0000;
const S_MINIMIZEBOX: u32 = 0x0002_0000;
const S_EX_CLIENTEDGE: u32 = 0x0000_0200;
const S_CLIPCHILDREN: u32 = 0x0200_0000;

use crate::single_instance::{TrayIcon, TRAY_CALLBACK_MESSAGE};

/// 原生窗口句柄（以 `isize` 传给业务层，业务 crate 不需要依赖 `windows`）。
pub type Hwnd = isize;

// ---- 消息/通知常量（屏蔽 windows crate 常量） ---------------------------------

pub const WM_CLOSE: u32 = 0x0010;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_DESTROY_MSG: u32 = WM_DESTROY;
pub const WM_DPICHANGED_MSG: u32 = WM_DPICHANGED;
pub const WM_APP_BASE: u32 = WM_APP;
/// 后台操作完成通知（`wparam` 忽略，业务层去取结果槽）。
pub const WM_APP_OP_DONE: u32 = WM_APP + 10;
/// 托盘回调消息（`lparam` 为鼠标事件）。
pub const WM_TRAY_CALLBACK: u32 = TRAY_CALLBACK_MESSAGE;

pub const WM_LBUTTONDBLCLK_EVT: usize = 0x0203;
pub const WM_RBUTTONUP_EVT: usize = 0x0205;
pub const WM_CONTEXTMENU_EVT: usize = 0x007B;

// 自绘窗口需要直接处理的消息（业务层自行匹配这些原始消息号）。
pub const WM_PAINT_MSG: u32 = 0x000F;
pub const WM_ERASEBKGND_MSG: u32 = 0x0014;
pub const WM_KEYDOWN_MSG: u32 = 0x0100;
pub const WM_MOUSEMOVE_MSG: u32 = 0x0200;
pub const WM_LBUTTONDOWN_MSG: u32 = 0x0201;
pub const WM_LBUTTONUP_MSG: u32 = 0x0202;
pub const WM_MOUSEWHEEL_MSG: u32 = 0x020A;
pub const VK_RETURN: usize = 0x0D;
pub const VK_ESCAPE: usize = 0x1B;
pub const MK_LBUTTON: usize = 0x0001;
pub const MK_SHIFT: usize = 0x0004;
pub const MK_CONTROL: usize = 0x0008;

/// 从鼠标消息的 `lparam` 解出客户区像素坐标。
pub fn mouse_xy(lparam: isize) -> (i32, i32) {
    let x = (lparam & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32;
    (x, y)
}

/// 滚轮增量（正数向上）。
pub fn wheel_delta(wparam: usize) -> i32 {
    (((wparam >> 16) & 0xFFFF) as u16 as i16) as i32
}

/// 客户区像素坐标 → 逻辑坐标（@96DPI）。
pub fn to_logical(dpi: u32, px: i32) -> i32 {
    if dpi == 0 {
        px
    } else {
        ((px as f64) * 96.0 / dpi as f64).round() as i32
    }
}

/// 屏幕坐标 → 客户区像素坐标。
pub fn screen_to_client(hwnd: Hwnd, x: i32, y: i32) -> (i32, i32) {
    let mut pt = windows::Win32::Foundation::POINT { x, y };
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd_hwnd(hwnd), &mut pt);
    }
    (pt.x, pt.y)
}

/// 开始/结束鼠标捕获（拖动滑块时保持事件）。
pub fn set_capture(hwnd: Hwnd, on: bool) {
    unsafe {
        if on {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd_hwnd(hwnd));
        } else {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        }
    }
}

/// 鼠标悬停在可点击区域时显示手型光标。
pub fn set_cursor_hand(hand: bool) {
    unsafe {
        let cur = LoadCursorW(
            None,
            if hand {
                windows::Win32::UI::WindowsAndMessaging::IDC_HAND
            } else {
                IDC_ARROW
            },
        );
        if let Ok(c) = cur {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetCursor(Some(c));
        }
    }
}

/// 限制 EDIT 控件可输入字符数。
pub fn edit_limit(hwnd: Hwnd, max_chars: usize) {
    const EM_SETLIMITTEXT: u32 = 0x00C5;
    unsafe {
        SendMessageW(
            hwnd_hwnd(hwnd),
            EM_SETLIMITTEXT,
            Some(WPARAM(max_chars)),
            Some(LPARAM(0)),
        );
    }
}

// ---- 消息回调 trait ---------------------------------------------------------

/// 窗口消息处理器（业务层实现，全部为安全代码）。
pub trait WindowHandler {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize>;
}

/// 菜单项。
pub enum MenuEntry {
    Item(u32, String),
    Separator,
}

/// 托盘图标封装（以 `Hwnd` 对外，内部复用 `single_instance::TrayIcon`）。
pub struct NativeTray {
    inner: TrayIcon,
}

/// 应用图标：优先加载 exe 内嵌的图标资源（见 `mb-ui/build.rs`，资源 ID=1），失败时退回系统默认图标。
fn load_app_icon(instance: HINSTANCE) -> Result<HICON, windows::core::Error> {
    match unsafe { LoadIconW(Some(instance), PCWSTR(1 as _)) } {
        Ok(icon) => Ok(icon),
        Err(_) => unsafe { LoadIconW(None, IDI_APPLICATION) },
    }
}

impl NativeTray {
    pub fn add(hwnd: Hwnd, tooltip: &str) -> Result<Self, String> {
        let module = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
        let icon = load_app_icon(HINSTANCE(module.0)).map_err(|e| e.to_string())?;
        let inner = TrayIcon::add(hwnd_hwnd(hwnd), 1, icon, tooltip, TRAY_CALLBACK_MESSAGE)
            .map_err(|e| e.to_string())?;
        Ok(Self { inner })
    }

    pub fn update_tooltip(&mut self, tooltip: &str) {
        let _ = self.inner.update_tooltip(tooltip);
    }

    pub fn remove(&mut self) {
        let _ = self.inner.remove();
    }
}

// ---- 全局状态：主题/字体缓存 ------------------------------------------------

static DARK: AtomicBool = AtomicBool::new(false);
static DARK_BRUSH: AtomicIsize = AtomicIsize::new(0);
static INIT_DONE: AtomicBool = AtomicBool::new(false);

thread_local! {
    static FONTS: RefCell<HashMap<u32, HFONT>> = RefCell::new(HashMap::new());
    /// 模态/弹出消息循环嵌套深度：主窗口据此暂停定时器与异步回调，直到对话框关闭。
    static MODAL_DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// 当前线程是否正处在模态或弹出消息循环中。
pub fn is_modal_active() -> bool {
    MODAL_DEPTH.with(|d| d.get() > 0)
}

fn modal_enter() {
    MODAL_DEPTH.with(|d| d.set(d.get() + 1));
}

fn modal_leave() {
    MODAL_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
}

fn hwnd_hwnd(v: Hwnd) -> HWND {
    HWND(v as *mut c_void)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn read_dark_preference() -> bool {
    let subkey = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let mut key = windows::Win32::System::Registry::HKEY::default();
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if rc.0 != 0 {
        return false;
    }
    let mut value: u32 = 1;
    let mut size: u32 = 4;
    let mut vtype = windows::Win32::System::Registry::REG_VALUE_TYPE::default();
    let rc = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut vtype),
            Some(&mut value as *mut u32 as *mut u8),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = windows::Win32::System::Registry::RegCloseKey(key);
    }
    rc.0 == 0 && value == 0
}

/// 初始化 UI 公共设施（DPI、通用控件、主题、字体缓存）。
pub fn init_ui() {
    if INIT_DONE.swap(true, Ordering::SeqCst) {
        return;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
    }
    // 下面只用 CreateWindowExW 的原始类名；InitCommonControlsEx 失败不阻塞（系统会按需加载）
    let dark = read_dark_preference();
    DARK.store(dark, Ordering::SeqCst);
    if dark {
        unsafe {
            let brush = CreateSolidBrush(COLORREF(0x0020_2020));
            DARK_BRUSH.store(brush.0 as isize, Ordering::SeqCst);
            // Win10 1903+/Win11 的暗色控件支持：取不到序号时静默退回系统默认。
            if let Ok(module) = LoadLibraryW(w!("uxtheme.dll")) {
                type SetPreferredAppModeFn = unsafe extern "system" fn(i32) -> i32;
                if let Some(p) = GetProcAddress(module, PCSTR::from_raw(135usize as *const u8)) {
                    let f: SetPreferredAppModeFn = std::mem::transmute(p);
                    let _ = f(2);
                }
            }
        }
    }
}

/// 是否启用暗色主题。
pub fn is_dark() -> bool {
    DARK.load(Ordering::SeqCst)
}

fn font_for_dpi(dpi: u32) -> HFONT {
    if let Some(f) = FONTS.with(|m| m.borrow().get(&dpi).copied()) {
        return f;
    }
    // 与自绘文字一致：微软雅黑 UI、正文 13px、ClearType（原生 EDIT 控件同为深色风格）
    let mut lf = LOGFONTW {
        lfHeight: -scale(dpi.max(96), 13),
        lfWeight: 400,
        lfCharSet: DEFAULT_CHARSET,
        lfQuality: CLEARTYPE_QUALITY,
        ..Default::default()
    };
    let face = wide("Microsoft YaHei UI");
    for (i, ch) in face.iter().take(31).enumerate() {
        lf.lfFaceName[i] = *ch;
    }
    let font = unsafe { CreateFontIndirectW(&lf) };
    FONTS.with(|m| m.borrow_mut().insert(dpi, font));
    font
}

fn apply_font(control: Hwnd, dpi: u32) {
    let font = font_for_dpi(dpi);
    if !font.0.is_null() {
        unsafe {
            SendMessageW(
                hwnd_hwnd(control),
                WM_SETFONT,
                Some(WPARAM(font.0 as isize as usize)),
                Some(LPARAM(1)),
            );
        }
    }
}

fn theme_control(control: Hwnd) {
    if !DARK.load(Ordering::SeqCst) {
        return;
    }
    unsafe {
        let _ = SetWindowTheme(hwnd_hwnd(control), w!("DarkMode_Explorer"), None);
    }
}

fn apply_dark_frame(hwnd: Hwnd) {
    if !DARK.load(Ordering::SeqCst) {
        return;
    }
    let on = BOOL(1);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd_hwnd(hwnd),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &on as *const BOOL as *const c_void,
            size_of::<BOOL>() as u32,
        );
    }
}

mod controls;
mod window;

pub use controls::*;
pub use window::*;
