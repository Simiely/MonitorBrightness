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
    DestroyWindow, DispatchMessageW, FindWindowW, GetClientRect, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsDialogMessageW, IsWindow, IsWindowVisible, LoadCursorW, LoadIconW,
    MessageBoxW, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    SystemParametersInfoW, TrackPopupMenu, TranslateMessage, CREATESTRUCTW, CS_DBLCLKS, CS_HREDRAW,
    CS_VREDRAW, HICON, GWLP_USERDATA, IDC_ARROW, IDI_APPLICATION, MB_ICONERROR, MB_ICONINFORMATION, MB_OK,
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
const S_BORDER: u32 = 0x0080_0000;
const S_VSCROLL: u32 = 0x0020_0000;
const S_EX_CLIENTEDGE: u32 = 0x0000_0200;
const S_CLIPCHILDREN: u32 = 0x0200_0000;

use crate::single_instance::{TrayIcon, TRAY_CALLBACK_MESSAGE};

/// 原生窗口句柄（以 `isize` 传给业务层，业务 crate 不需要依赖 `windows`）。
pub type Hwnd = isize;

// ---- 消息/通知常量（屏蔽 windows crate 常量） ---------------------------------

pub const WM_CLOSE: u32 = 0x0010;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_HSCROLL: u32 = 0x0114;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_DESTROY_MSG: u32 = WM_DESTROY;
pub const WM_DPICHANGED_MSG: u32 = WM_DPICHANGED;
pub const WM_APP_BASE: u32 = WM_APP;
/// 后台操作完成通知（`wparam` 忽略，业务层去取结果槽）。
pub const WM_APP_OP_DONE: u32 = WM_APP + 10;
/// 托盘回调消息（`lparam` 为鼠标事件）。
pub const WM_TRAY_CALLBACK: u32 = TRAY_CALLBACK_MESSAGE;

pub const BN_CLICKED: u16 = 0;
pub const LBN_SELCHANGE: u16 = 1;
pub const LBN_DBLCLK: u16 = 2;
pub const CBN_SELCHANGE: u16 = 1;
pub const EN_CHANGE: u16 = 0x0300;
pub const TB_THUMBPOSITION: u16 = 4;
pub const TB_THUMBTRACK: u16 = 5;
pub const TB_ENDTRACK: u16 = 8;

pub const WM_LBUTTONDBLCLK_EVT: usize = 0x0203;
pub const WM_RBUTTONUP_EVT: usize = 0x0205;
pub const WM_CONTEXTMENU_EVT: usize = 0x007B;

// 自绘窗口需要直接处理的消息（业务层自行匹配这些原始消息号）。
pub const WM_PAINT_MSG: u32 = 0x000F;
pub const WM_ERASEBKGND_MSG: u32 = 0x0014;
pub const WM_SETCURSOR_MSG: u32 = 0x0020;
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

// ---- 窗口创建与消息循环 -----------------------------------------------------

struct WindowState {
    handler: Box<dyn WindowHandler>,
}

const CLASS_MAIN: PCWSTR = w!("MonitorBrightnessNativeMain");
const CLASS_DIALOG: PCWSTR = w!("MonitorBrightnessNativeDialog");
const CLASS_POPUP: PCWSTR = w!("MonitorBrightnessNativePopup");

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = lparam.0 as *const CREATESTRUCTW;
        if !cs.is_null() {
            let state_ptr = (*cs).lpCreateParams as isize;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
    if !ptr.is_null() {
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let boxed = Box::from_raw(ptr);
            drop(boxed);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        // 暗色主题下静态文本用透明底，列表与输入框用同样的暗底浅字，避免白底刺眼
        const WM_CTLCOLOREDIT_VAL: u32 = 0x0133;
        const WM_CTLCOLORLISTBOX_VAL: u32 = 0x0134;
        if (msg == WM_CTLCOLORSTATIC || msg == WM_CTLCOLOREDIT_VAL || msg == WM_CTLCOLORLISTBOX_VAL)
            && DARK.load(Ordering::SeqCst)
        {
            let brush = DARK_BRUSH.load(Ordering::SeqCst);
            if brush != 0 {
                unsafe {
                    let hdc = HDC(wparam.0 as *mut c_void);
                    let _ = SetTextColor(hdc, COLORREF(0x00F0_F0F0));
                    if msg == WM_CTLCOLORSTATIC {
                        let _ = SetBkMode(hdc, TRANSPARENT);
                    } else {
                        let _ = SetBkColor(hdc, COLORREF(0x0020_2020));
                        let _ = SetBkMode(hdc, OPAQUE);
                    }
                }
                return LRESULT(brush);
            }
        }
        if msg == WM_DPICHANGED {
            let rect = *(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        let state = &mut *ptr;
        if let Some(r) = state
            .handler
            .on_message(hwnd.0 as isize, msg, wparam.0, lparam.0)
        {
            return LRESULT(r);
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn register_classes() -> Result<(), String> {
    unsafe {
        let module = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let instance = HINSTANCE(module.0);
        let icon = load_app_icon(instance).map_err(|e| e.to_string())?;
        let cursor = LoadCursorW(None, IDC_ARROW).map_err(|e| e.to_string())?;
        let bg = if DARK.load(Ordering::SeqCst) {
            let brush = DARK_BRUSH.load(Ordering::SeqCst);
            if brush != 0 {
                HBRUSH(brush as *mut c_void)
            } else {
                GetSysColorBrush(COLOR_WINDOW)
            }
        } else {
            GetSysColorBrush(COLOR_WINDOW)
        };
        for class_name in [CLASS_MAIN, CLASS_DIALOG, CLASS_POPUP] {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: icon,
                hCursor: cursor,
                hbrBackground: bg,
                lpszMenuName: PCWSTR::null(),
                lpszClassName: class_name,
                hIconSm: icon,
            };
            // 返回 0 可能是类已注册（同进程重复初始化）；CreateWindowExW 失败时另有错误返回。
            let _ = RegisterClassExW(&wc);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn create_window_internal(
    class_name: PCWSTR,
    title: &str,
    style: u32,
    ex_style: u32,
    owner: Option<Hwnd>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    handler: Box<dyn WindowHandler>,
) -> Result<Hwnd, String> {
    register_classes()?;
    let state = Box::new(WindowState { handler });
    let state_ptr = Box::into_raw(state) as isize;
    let title_w = wide(title);
    let parent = owner.map(hwnd_hwnd);
    unsafe {
        let module = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let instance = HINSTANCE(module.0);
        let hwnd = match CreateWindowExW(
            windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(ex_style),
            class_name,
            PCWSTR(title_w.as_ptr()),
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(style),
            x,
            y,
            w,
            h,
            parent,
            None,
            Some(instance),
            Some(state_ptr as *const c_void),
        ) {
            Ok(h) => h,
            Err(e) => {
                // CreateWindowExW 失败时 WM_NCCREATE/WM_NCDESTROY 可能没走完，手动回收。
                let _ = Box::from_raw(state_ptr as *mut WindowState);
                return Err(format!("创建窗口失败：{e}"));
            }
        };
        let hwnd_id = hwnd.0 as isize;
        apply_font(hwnd_id, dpi_of(hwnd_id).max(96));
        apply_dark_frame(hwnd_id);
        Ok(hwnd_id)
    }
}

/// 创建隐藏的主窗口（客户区逻辑尺寸 `logical_w`×`logical_h`，按系统 DPI 缩放）。
pub fn create_main_window(
    title: &str,
    logical_w: i32,
    logical_h: i32,
    handler: Box<dyn WindowHandler>,
) -> Result<Hwnd, String> {
    init_ui();
    let dpi = unsafe { GetDpiForSystem() }.max(96);
    let cw = scale(dpi, logical_w);
    let ch = scale(dpi, logical_h);
    let style = S_OVERLAPPED | S_CAPTION | S_SYSMENU | S_MINIMIZEBOX | S_CLIPCHILDREN;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: cw,
        bottom: ch,
    };
    unsafe {
        let _ = AdjustWindowRectEx(&mut rect, WINDOW_STYLE(style), false, WINDOW_EX_STYLE(0));
    }
    let (ww, wh) = (rect.right - rect.left, rect.bottom - rect.top);
    // 居中到主屏工作区
    let mut work = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(
            windows::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut _ as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    let x = work.left + ((work.right - work.left - ww) / 2).max(0);
    let y = work.top + ((work.bottom - work.top - wh) / 2).max(0);
    create_window_internal(CLASS_MAIN, title, style, 0, None, x, y, ww, wh, handler)
}

/// 创建隐藏的模态对话框窗口（客户区逻辑尺寸，按属主窗口 DPI 缩放并居中）。
pub fn create_dialog_window(
    owner: Hwnd,
    title: &str,
    logical_w: i32,
    logical_h: i32,
    handler: Box<dyn WindowHandler>,
) -> Result<Hwnd, String> {
    init_ui();
    let dpi = dpi_of(owner).max(96);
    let cw = scale(dpi, logical_w);
    let ch = scale(dpi, logical_h);
    let style = S_POPUP | S_CAPTION | S_SYSMENU | S_CLIPCHILDREN;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: cw,
        bottom: ch,
    };
    unsafe {
        let _ = AdjustWindowRectEx(&mut rect, WINDOW_STYLE(style), false, WINDOW_EX_STYLE(0));
    }
    let (ww, wh) = (rect.right - rect.left, rect.bottom - rect.top);
    let mut orect = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd_hwnd(owner), &mut orect);
    }
    let x = orect.left + ((orect.right - orect.left - ww) / 2).max(0);
    let y = orect.top + ((orect.bottom - orect.top - wh) / 2).max(0);
    create_window_internal(
        CLASS_DIALOG,
        title,
        style,
        0,
        Some(owner),
        x,
        y,
        ww,
        wh,
        handler,
    )
}

/// 运行主消息循环，返回退出码。
pub fn run_message_loop() -> i32 {
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    msg.wParam.0 as i32
}

/// 模态运行一个已创建的对话框窗口（禁用属主，直到对话框销毁）。
pub fn run_modal(owner: Hwnd, dialog: Hwnd) {
    modal_enter();
    unsafe {
        let _ = EnableWindow(hwnd_hwnd(owner), false);
        let _ = ShowWindow(hwnd_hwnd(dialog), SW_SHOW);
        let _ = SetForegroundWindow(hwnd_hwnd(dialog));
        let _ = UpdateWindow(hwnd_hwnd(dialog));
        let mut msg = MSG::default();
        while IsWindow(Some(hwnd_hwnd(dialog))).as_bool() {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 <= 0 {
                break;
            }
            if IsDialogMessageW(hwnd_hwnd(dialog), &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = EnableWindow(hwnd_hwnd(owner), true);
        let _ = SetForegroundWindow(hwnd_hwnd(owner));
    }
    modal_leave();
}

/// 创建无边框弹出窗口（物理像素尺寸与屏幕坐标），用于自绘深色菜单。
pub fn create_popup_window(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    handler: Box<dyn WindowHandler>,
) -> Result<Hwnd, String> {
    init_ui();
    const S_EX_TOOLWINDOW: u32 = 0x0000_0080;
    create_window_internal(CLASS_POPUP, "", S_POPUP, S_EX_TOOLWINDOW, None, x, y, w, h, handler)
}

/// 运行弹出窗口的局部消息循环（捕获鼠标，直到窗口销毁）。
pub fn run_popup_loop(dialog: Hwnd) {
    modal_enter();
    unsafe {
        let _ = ShowWindow(hwnd_hwnd(dialog), SW_SHOW);
        let _ = SetForegroundWindow(hwnd_hwnd(dialog));
        let _ = UpdateWindow(hwnd_hwnd(dialog));
        let _ = SetCapture(hwnd_hwnd(dialog));
        let mut msg = MSG::default();
        while IsWindow(Some(hwnd_hwnd(dialog))).as_bool() {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
        let _ = ReleaseCapture();
    }
    modal_leave();
}

/// 当前光标屏幕坐标（物理像素）。
pub fn cursor_screen_pos() -> (i32, i32) {
    let mut pt = windows::Win32::Foundation::POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

/// 主屏工作区（物理像素）：left, top, right, bottom。
pub fn work_area() -> (i32, i32, i32, i32) {
    let mut r = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut r as *mut _ as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    (r.left, r.top, r.right, r.bottom)
}

/// 把逻辑像素按属主窗口 DPI 换算成物理像素。
pub fn scale_logical(owner: Hwnd, v: i32) -> i32 {
    scale(dpi_of(owner).max(96), v)
}

/// 退出主消息循环。
pub fn quit_post(code: i32) {
    unsafe {
        PostQuitMessage(code);
    }
}

pub fn destroy_window(hwnd: Hwnd) {
    unsafe {
        let _ = DestroyWindow(hwnd_hwnd(hwnd));
    }
}

pub fn show_window(hwnd: Hwnd) {
    unsafe {
        let _ = ShowWindow(hwnd_hwnd(hwnd), SW_SHOW);
        let _ = UpdateWindow(hwnd_hwnd(hwnd));
        let _ = SetForegroundWindow(hwnd_hwnd(hwnd));
    }
}

pub fn hide_window(hwnd: Hwnd) {
    unsafe {
        let _ = ShowWindow(hwnd_hwnd(hwnd), SW_HIDE);
    }
}

/// 显示或隐藏窗口/子控件（SW_SHOW / SW_HIDE）。
pub fn show_control(hwnd: Hwnd, visible: bool) {
    unsafe {
        let _ = ShowWindow(hwnd_hwnd(hwnd), if visible { SW_SHOW } else { SW_HIDE });
    }
}

pub fn is_window_visible(hwnd: Hwnd) -> bool {
    unsafe { IsWindowVisible(hwnd_hwnd(hwnd)).as_bool() }
}

pub fn is_window(hwnd: Hwnd) -> bool {
    unsafe { IsWindow(Some(hwnd_hwnd(hwnd))).as_bool() }
}

pub fn set_foreground(hwnd: Hwnd) {
    unsafe {
        let _ = SetForegroundWindow(hwnd_hwnd(hwnd));
    }
}

pub fn move_window(hwnd: Hwnd, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let _ = MoveWindow(hwnd_hwnd(hwnd), x, y, w, h, true);
    }
}

pub fn client_size(hwnd: Hwnd) -> (i32, i32) {
    let mut rect = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd_hwnd(hwnd), &mut rect);
    }
    (rect.right - rect.left, rect.bottom - rect.top)
}

/// 取窗口 DPI（失败回退 96）。
pub fn dpi_of(hwnd: Hwnd) -> u32 {
    let dpi = unsafe { GetDpiForWindow(hwnd_hwnd(hwnd)) };
    if dpi == 0 {
        96
    } else {
        dpi
    }
}

/// 按 DPI 缩放逻辑像素（96 DPI 基准）。
pub fn scale(dpi: u32, logical: i32) -> i32 {
    ((logical as f64) * (dpi as f64) / 96.0).round() as i32
}

pub fn set_timer(hwnd: Hwnd, id: usize, ms: u32) {
    unsafe {
        let _ = SetTimer(Some(hwnd_hwnd(hwnd)), id, ms, None);
    }
}

pub fn kill_timer(hwnd: Hwnd, id: usize) {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(Some(hwnd_hwnd(hwnd)), id);
    }
}

pub fn post_message(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd_hwnd(hwnd)), msg, WPARAM(wparam), LPARAM(lparam));
    }
}

pub fn invalidate(hwnd: Hwnd) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd_hwnd(hwnd)), None, false);
    }
}

pub fn screen_work_area() -> (i32, i32, i32, i32) {
    let mut work = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(
            windows::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut _ as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    (work.left, work.top, work.right, work.bottom)
}

/// 查找并激活已存在的同标题主窗口（单实例二次启动时）。
pub fn activate_existing(title: &str) -> bool {
    let title_w = wide(title);
    unsafe {
        let Ok(hwnd) = FindWindowW(CLASS_MAIN, PCWSTR(title_w.as_ptr())) else {
            return false;
        };
        if hwnd.0.is_null() {
            return false;
        }
        let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
        true
    }
}

/// 是/否确认框（同步），返回是否选择“是”。
pub fn confirm(owner: Hwnd, title: &str, text: &str) -> bool {
    let title_w = wide(title);
    let text_w = wide(text);
    let rc = unsafe {
        MessageBoxW(
            Some(hwnd_hwnd(owner)),
            PCWSTR(text_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            windows::Win32::UI::WindowsAndMessaging::MB_YESNO
                | windows::Win32::UI::WindowsAndMessaging::MB_ICONQUESTION,
        )
    };
    rc == windows::Win32::UI::WindowsAndMessaging::IDYES
}

/// 给控件重新套用当前 DPI 的系统字体（DPI 变化后重排时用）。
pub fn apply_system_font(hwnd: Hwnd, dpi: u32) {
    apply_font(hwnd, dpi);
}

/// 打开提示消息框（同步）。
pub fn message_box(owner: Hwnd, title: &str, text: &str, error: bool) {
    let title_w = wide(title);
    let text_w = wide(text);
    unsafe {
        let _ = MessageBoxW(
            Some(hwnd_hwnd(owner)),
            PCWSTR(text_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK
                | if error {
                    MB_ICONERROR
                } else {
                    MB_ICONINFORMATION
                },
        );
    }
}

/// 在光标处弹出菜单，返回选中的命令 id（0 表示取消）。
pub fn popup_menu(hwnd: Hwnd, items: &[MenuEntry]) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };
        for item in items {
            match item {
                MenuEntry::Item(id, text) => {
                    let t = wide(text);
                    let _ = AppendMenuW(menu, MF_STRING, *id as usize, PCWSTR(t.as_ptr()));
                }
                MenuEntry::Separator => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
            }
        }
        let mut pt = windows::Win32::Foundation::POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd_hwnd(hwnd));
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN,
            pt.x,
            pt.y,
            Some(0),
            hwnd_hwnd(hwnd),
            None,
        );
        let _ = PostMessageW(Some(hwnd_hwnd(hwnd)), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        cmd.0 as u32
    }
}

// ---- 标准控件创建 -----------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn create_control_raw(
    parent: Hwnd,
    class: &str,
    text: &str,
    style: u32,
    ex_style: u32,
    id: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    let class_w = wide(class);
    let text_w = wide(text);
    let parent_hwnd = hwnd_hwnd(parent);
    let dpi = dpi_of(parent).max(96);
    let sx = scale(dpi, x);
    let sy = scale(dpi, y);
    let sw = scale(dpi, w);
    let sh = scale(dpi, h);
    unsafe {
        let module = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let instance = HINSTANCE(module.0);
        let ctrl = CreateWindowExW(
            windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(ex_style),
            PCWSTR(class_w.as_ptr()),
            PCWSTR(text_w.as_ptr()),
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(style),
            sx,
            sy,
            sw,
            sh,
            Some(parent_hwnd),
            Some(windows::Win32::UI::WindowsAndMessaging::HMENU(
                id as isize as *mut c_void,
            )),
            Some(instance),
            None,
        )
        .map_err(|e| format!("创建控件 {class} 失败：{e}"))?;
        let h = ctrl.0 as isize;
        apply_font(h, dpi);
        theme_control(h);
        Ok(h)
    }
}

/// 标签（static）。
pub fn label(
    parent: Hwnd,
    id: u32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    create_control_raw(parent, "STATIC", text, S_CHILD_VISIBLE, 0, id, x, y, w, h)
}

/// 普通按钮（BS_PUSHBUTTON）。
pub fn button(
    parent: Hwnd,
    id: u32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    create_control_raw(
        parent,
        "BUTTON",
        text,
        S_CHILD_VISIBLE | S_TABSTOP,
        0,
        id,
        x,
        y,
        w,
        h,
    )
}

/// 复选框（BS_AUTOCHECKBOX）。
pub fn checkbox(
    parent: Hwnd,
    id: u32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    create_control_raw(
        parent,
        "BUTTON",
        text,
        S_CHILD_VISIBLE | S_TABSTOP | 0x0000_0003,
        0,
        id,
        x,
        y,
        w,
        h,
    )
}

/// 分组框（BS_GROUPBOX）。
pub fn groupbox(
    parent: Hwnd,
    id: u32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    create_control_raw(
        parent,
        "BUTTON",
        text,
        S_CHILD_VISIBLE | 0x0000_0007,
        0,
        id,
        x,
        y,
        w,
        h,
    )
}

/// 单行编辑框（ES_AUTOHSCROLL）。
pub fn edit(
    parent: Hwnd,
    id: u32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    create_control_raw(
        parent,
        "EDIT",
        text,
        S_CHILD_VISIBLE | S_TABSTOP | 0x0000_0080,
        S_EX_CLIENTEDGE,
        id,
        x,
        y,
        w,
        h,
    )
}

/// 无系统边框的单行编辑框（配合自绘圆角输入框使用）。
pub fn edit_flat(
    parent: Hwnd,
    id: u32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    let ctrl = create_control_raw(
        parent,
        "EDIT",
        text,
        S_CHILD_VISIBLE | S_TABSTOP | 0x0000_0080,
        0,
        id,
        x,
        y,
        w,
        h,
    )?;
    const EM_SETMARGINS: u32 = 0x00D3;
    let dpi = dpi_of(parent).max(96);
    let m = scale(dpi, 4) as isize;
    unsafe {
        SendMessageW(
            hwnd_hwnd(ctrl),
            EM_SETMARGINS,
            Some(WPARAM(0x3)),
            Some(LPARAM((m << 16) | m)),
        );
    }
    Ok(ctrl)
}

/// 列表框；`multi=true` 支持扩展多选。
pub fn listbox(
    parent: Hwnd,
    id: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    multi: bool,
) -> Result<Hwnd, String> {
    let style = S_CHILD_VISIBLE
        | S_TABSTOP
        | S_BORDER
        | S_VSCROLL
        | 0x0000_0001 // LBS_NOTIFY
        | if multi { 0x0000_0800 } else { 0 }; // LBS_EXTENDEDSEL
    create_control_raw(
        parent,
        "LISTBOX",
        "",
        style,
        S_EX_CLIENTEDGE,
        id,
        x,
        y,
        w,
        h,
    )
}

/// 下拉框（CBS_DROPDOWNLIST）。
pub fn combobox(parent: Hwnd, id: u32, x: i32, y: i32, w: i32, h: i32) -> Result<Hwnd, String> {
    create_control_raw(
        parent,
        "COMBOBOX",
        "",
        S_CHILD_VISIBLE | S_TABSTOP | 0x0000_0003 | S_VSCROLL,
        0,
        id,
        x,
        y,
        w,
        h,
    )
}

/// 水平滑块（TBS_HORZ | TBS_NOTICKS）。
#[allow(clippy::too_many_arguments)]
pub fn trackbar(
    parent: Hwnd,
    id: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    min: i32,
    max: i32,
) -> Result<Hwnd, String> {
    let h_ctl = create_control_raw(
        parent,
        "msctls_trackbar32",
        "",
        S_CHILD_VISIBLE | S_TABSTOP | 0x0000_0010,
        0,
        id,
        x,
        y,
        w,
        h,
    )?;
    // TBM_SETRANGEMIN=0x0401, TBM_SETRANGEMAX=0x0402（wparam=0 表示按原值）
    unsafe {
        SendMessageW(
            hwnd_hwnd(h_ctl),
            0x0401,
            Some(WPARAM(0)),
            Some(LPARAM(min as isize)),
        );
        SendMessageW(
            hwnd_hwnd(h_ctl),
            0x0402,
            Some(WPARAM(0)),
            Some(LPARAM(max as isize)),
        );
    }
    Ok(h_ctl)
}

// ---- 控件消息辅助 -----------------------------------------------------------

/// `WM_COMMAND` 的控件 id。
pub fn ctrl_id(wparam: usize) -> u32 {
    (wparam & 0xFFFF) as u32
}

/// `WM_COMMAND` 的通知码。
pub fn ctrl_code(wparam: usize) -> u16 {
    ((wparam >> 16) & 0xFFFF) as u16
}

/// `WM_HSCROLL`/`WM_VSCROLL` 的滚动码。
pub fn scroll_code(wparam: usize) -> u16 {
    (wparam & 0xFFFF) as u16
}

pub fn get_text(hwnd: Hwnd) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd_hwnd(hwnd));
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd_hwnd(hwnd), &mut buf);
        wide_to_string(&buf[..n as usize])
    }
}

pub fn set_text(hwnd: Hwnd, text: &str) {
    let w = wide(text);
    unsafe {
        let _ = SetWindowTextW(hwnd_hwnd(hwnd), PCWSTR(w.as_ptr()));
    }
}

pub fn enable_window(hwnd: Hwnd, enabled: bool) {
    unsafe {
        let _ = EnableWindow(hwnd_hwnd(hwnd), enabled);
    }
}

pub fn set_focus(hwnd: Hwnd) {
    unsafe {
        let _ = SetFocus(Some(hwnd_hwnd(hwnd)));
    }
}

pub fn get_window_process_id(hwnd: Hwnd) -> u32 {
    let mut pid = 0u32;
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd_hwnd(hwnd), Some(&mut pid));
    }
    pid
}

/// 取窗口类名（用于激活已存在窗口时校验；避免调用 CallWindowProcW 触发 unused 警告）。
pub fn class_name_of(hwnd: Hwnd) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd_hwnd(hwnd), &mut buf)
    };
    wide_to_string(&buf[..n as usize])
}

pub fn send_message(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
    unsafe {
        SendMessageW(
            hwnd_hwnd(hwnd),
            msg,
            Some(WPARAM(wparam)),
            Some(LPARAM(lparam)),
        )
        .0
    }
}

// ---- 列表框 ----------------------------------------------------------------

pub fn listbox_clear(hwnd: Hwnd) {
    send_message(hwnd, 0x0184, 0, 0); // LB_RESETCONTENT
}

pub fn listbox_add(hwnd: Hwnd, text: &str) -> usize {
    let t = wide(text);
    unsafe {
        SendMessageW(
            hwnd_hwnd(hwnd),
            0x0180, // LB_ADDSTRING
            Some(WPARAM(0)),
            Some(LPARAM(t.as_ptr() as isize)),
        )
        .0 as usize
    }
}

pub fn listbox_count(hwnd: Hwnd) -> usize {
    send_message(hwnd, 0x018B, 0, 0) as usize // LB_GETCOUNT
}

pub fn listbox_selected(hwnd: Hwnd) -> Option<usize> {
    let r = send_message(hwnd, 0x0188, 0, 0); // LB_GETCURSEL
    if r < 0 {
        None
    } else {
        Some(r as usize)
    }
}

pub fn listbox_set_selected(hwnd: Hwnd, index: usize) {
    send_message(hwnd, 0x0186, index, 0); // LB_SETCURSEL
    send_message(hwnd, 0x0285, 0, 0); // LB_SETANCHORINDEX(default not needed)
}

pub fn listbox_selected_items(hwnd: Hwnd) -> Vec<usize> {
    let count = send_message(hwnd, 0x0190, 0, 0); // LB_GETSELCOUNT
    if count <= 0 {
        return Vec::new();
    }
    let mut buf = vec![0i32; count as usize];
    let got = unsafe {
        SendMessageW(
            hwnd_hwnd(hwnd),
            0x0191, // LB_GETSELITEMS
            Some(WPARAM(count as usize)),
            Some(LPARAM(buf.as_mut_ptr() as isize)),
        )
    };
    let n = got.0.max(0) as usize;
    buf[..n].iter().map(|v| *v as usize).collect()
}

pub fn listbox_set_multi_selection(hwnd: Hwnd, indices: &[usize]) {
    send_message(hwnd, 0x0185, 0, -1); // LB_SETSEL false all
    for &i in indices {
        send_message(hwnd, 0x0185, 1, i as isize);
    }
}

pub fn listbox_text(hwnd: Hwnd, index: usize) -> String {
    let len = send_message(hwnd, 0x018A, index, 0); // LB_GETTEXTLEN
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    unsafe {
        SendMessageW(
            hwnd_hwnd(hwnd),
            0x0189, // LB_GETTEXT
            Some(WPARAM(index)),
            Some(LPARAM(buf.as_mut_ptr() as isize)),
        );
    }
    wide_to_string(&buf[..len as usize])
}

// ---- 下拉框 ----------------------------------------------------------------

pub fn combobox_clear(hwnd: Hwnd) {
    send_message(hwnd, 0x014B, 0, 0); // CB_RESETCONTENT
}

pub fn combobox_add(hwnd: Hwnd, text: &str) -> usize {
    let t = wide(text);
    unsafe {
        SendMessageW(
            hwnd_hwnd(hwnd),
            0x0143, // CB_ADDSTRING
            Some(WPARAM(0)),
            Some(LPARAM(t.as_ptr() as isize)),
        )
        .0 as usize
    }
}

pub fn combobox_selected(hwnd: Hwnd) -> Option<usize> {
    let r = send_message(hwnd, 0x0147, 0, 0); // CB_GETCURSEL
    if r < 0 {
        None
    } else {
        Some(r as usize)
    }
}

pub fn combobox_set_selected(hwnd: Hwnd, index: usize) {
    send_message(hwnd, 0x014E, index, 0); // CB_SETCURSEL
}

pub fn combobox_text(hwnd: Hwnd, index: usize) -> String {
    let len = send_message(hwnd, 0x0149, index, 0); // CB_GETLBTEXTLEN
    if len < 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    unsafe {
        SendMessageW(
            hwnd_hwnd(hwnd),
            0x0148, // CB_GETLBTEXT
            Some(WPARAM(index)),
            Some(LPARAM(buf.as_mut_ptr() as isize)),
        );
    }
    wide_to_string(&buf[..len as usize])
}

// ---- 复选框 / 滑块 ----------------------------------------------------------

pub fn checkbox_checked(hwnd: Hwnd) -> bool {
    send_message(hwnd, 0x00F0, 0, 0) == 1 // BM_GETCHECK
}

pub fn checkbox_set_checked(hwnd: Hwnd, checked: bool) {
    send_message(hwnd, 0x00F1, if checked { 1 } else { 0 }, 0); // BM_SETCHECK
}

pub fn trackbar_pos(hwnd: Hwnd) -> i32 {
    send_message(hwnd, 0x0400, 0, 0) as i32 // TBM_GETPOS
}

pub fn trackbar_set_pos(hwnd: Hwnd, pos: i32) {
    send_message(hwnd, 0x0405, 1, pos as isize); // TBM_SETPOS(redraw=true)
}
