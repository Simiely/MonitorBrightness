//! 窗口创建与消息循环（主窗口 / 对话框 / 弹出菜单 / 模态循环）。

use super::*;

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

pub fn move_window(hwnd: Hwnd, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let _ = MoveWindow(hwnd_hwnd(hwnd), x, y, w, h, true);
    }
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

/// 按窗口当前 DPI 把客户区固定为逻辑尺寸 `logical_w`×`logical_h`（窗口左上角不动）。
///
/// `WM_DPICHANGED` 的系统建议矩形按外框缩放，而标题栏高度随 DPI 变化，
/// 跨显示器拖动后客户区逻辑尺寸可能差 1–2 像素，固定布局的界面会被裁边；
/// 这里按逻辑尺寸重算一次外框并重设窗口大小。
pub fn fit_client_logical(hwnd: Hwnd, logical_w: i32, logical_h: i32) {
    let h = hwnd_hwnd(hwnd);
    let dpi = dpi_of(hwnd).max(96);
    unsafe {
        let style = WINDOW_STYLE(GetWindowLongW(h, GWL_STYLE) as u32);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: scale(dpi, logical_w),
            bottom: scale(dpi, logical_h),
        };
        let _ = AdjustWindowRectEx(&mut rect, style, false, WINDOW_EX_STYLE(0));
        let mut wr = RECT::default();
        let _ = GetWindowRect(h, &mut wr);
        let _ = SetWindowPos(
            h,
            None,
            wr.left,
            wr.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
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

