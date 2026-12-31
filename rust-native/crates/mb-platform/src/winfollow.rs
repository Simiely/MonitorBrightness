//! 窗口跟随（从 hw/winfollow.py 等价迁移）。
//!
//! 交接主屏后把应用窗口搬回它原本所在的屏；只认 Win32，不碰 Tk。
//!
//! 只在**一次操作内**做：动作前记下每个窗口属于哪块屏，动作后按这块屏的平移量
//! 把窗口跟着搬。不落盘、不跨操作 —— 跨操作记录会跟用户后来的手动摆放打架。

use std::collections::BTreeMap;

use crate::geometry::Rect;

/// 窗口快照的一项：窗口句柄以 `isize` 保存（便于纯逻辑测试与跨线程传递）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WinSnapItem {
    pub hwnd: isize,
    /// 窗口矩形 `(x, y, w, h)`
    pub rect: Rect,
    /// 窗口中心点所在的屏锚点
    pub anchor: String,
}

/// 纯逻辑：把窗口矩形清单按**中心点**归到所在屏（layout 中第一个包含它的项）。
///
/// 对应 Python `win_snapshot` 的归类部分：中心点落在 `x <= cx < x+w` 且
/// `y <= cy < y+h` 的屏上；落在所有屏外的不记录。
pub fn win_snapshot_assign(
    windows: &[(isize, Rect)],
    layout: &BTreeMap<String, Rect>,
) -> Vec<WinSnapItem> {
    let mut snap = Vec::new();
    if layout.is_empty() {
        return snap;
    }
    for &(hwnd, rect) in windows {
        // Python 用 `// 2`（向下取整），div_euclid 与之一致
        let cx = rect.0 + rect.2.div_euclid(2);
        let cy = rect.1 + rect.3.div_euclid(2);
        for (anchor, &(x, y, w, h)) in layout {
            if x <= cx && cx < x + w && y <= cy && cy < y + h {
                snap.push(WinSnapItem {
                    hwnd,
                    rect,
                    anchor: anchor.clone(),
                });
                break;
            }
        }
    }
    snap
}

/// 纯逻辑：计算窗口跟随要执行的位移（不含任何 Win32 调用）。
///
/// 规则与 Python `win_follow` 一致：
/// - `snap` 为空或平移量为 `(0, 0)` → 无动作；
/// - 所在屏被断开的窗口不动（交给 Windows）；
/// - 只改位置不改大小：目标坐标 = 原坐标 + 平移量。
pub fn win_follow_wants(
    snap: &[WinSnapItem],
    shift: (i32, i32),
    dropped: &[String],
) -> Vec<(isize, (i32, i32))> {
    if snap.is_empty() || shift == (0, 0) {
        return Vec::new();
    }
    snap.iter()
        .filter(|it| !dropped.iter().any(|d| d == &it.anchor))
        .map(|it| (it.hwnd, (it.rect.0 + shift.0, it.rect.1 + shift.1)))
        .collect()
}

#[cfg(windows)]
mod native {
    use core::ffi::c_void;
    use std::collections::BTreeMap;

    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SetWindowPos, GWL_EXSTYLE,
        SWP_NOACTIVATE, SWP_NOZORDER, SWP_NOSIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    use super::{win_follow_wants, win_snapshot_assign, Rect, WinSnapItem};

    fn hwnd_from(raw: isize) -> HWND {
        HWND(raw as *mut c_void)
    }

    /// 取窗口矩形 `(x, y, w, h)`；失败返回 None。
    fn window_rect(hwnd: isize) -> Option<Rect> {
        let mut r = RECT::default();
        // SAFETY: r 是栈上 RECT；GetWindowRect 成功时才写入。
        unsafe { GetWindowRect(hwnd_from(hwnd), &mut r).ok()? };
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }

    /// 枚举「用户看得见的应用窗口」。
    ///
    /// 排除：不可见、最小化、无标题、工具窗/不激活窗（输入法、悬浮条）、
    /// 本进程自己的窗口。收起的窗口不碰 —— 动它等于把它还原，那是另一回事。
    pub fn iter_app_windows() -> Vec<isize> {
        struct Ctx {
            out: Vec<isize>,
            me: u32,
        }
        unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut Ctx);
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }
            if GetWindowTextLengthW(hwnd) == 0 {
                return BOOL(1);
            }
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            if (ex as u32) & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
                return BOOL(1);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid as *mut u32));
            if pid == ctx.me {
                return BOOL(1);
            }
            ctx.out.push(hwnd.0 as isize);
            BOOL(1)
        }
        let mut ctx = Ctx {
            out: Vec::new(),
            // SAFETY: 无参数、无副作用的查询。
            me: unsafe { GetCurrentProcessId() },
        };
        let lparam = LPARAM((&mut ctx as *mut Ctx) as isize);
        // SAFETY: ctx 在 EnumWindows 同步执行期间一直有效，回调只访问它。
        unsafe {
            let _ = EnumWindows(Some(cb), lparam);
        }
        ctx.out
    }

    /// 记下每个应用窗口现在落在哪块屏上。`layout = {锚点: (x, y, w, h)}`。
    pub fn win_snapshot(layout: &BTreeMap<String, Rect>) -> Vec<WinSnapItem> {
        if layout.is_empty() {
            return Vec::new();
        }
        let windows: Vec<(isize, Rect)> = iter_app_windows()
            .into_iter()
            .filter_map(|hwnd| window_rect(hwnd).map(|rect| (hwnd, rect)))
            .collect();
        win_snapshot_assign(&windows, layout)
    }

    /// 按屏的平移量把窗口搬到新位置；所在屏没了的不动（交给 Windows）。
    ///
    /// 只改位置不改大小，并且**只在窗口确实被挪走时才动**：如果它已经在目标
    /// 位置，说明 Windows 没碰它，我们也不碰。
    pub fn win_follow(snap: &[WinSnapItem], shift: (i32, i32), dropped: &[String]) -> u32 {
        let mut moved = 0u32;
        for (hwnd, want) in win_follow_wants(snap, shift, dropped) {
            let handle = hwnd_from(hwnd);
            // SAFETY: 仅查询窗口是否存在/位置并移动位置；句柄失效由 IsWindow 过滤。
            unsafe {
                if !IsWindow(Some(handle)).as_bool() {
                    continue;
                }
                let Some(cur) = window_rect(hwnd) else {
                    continue;
                };
                if (cur.0, cur.1) == want {
                    continue;
                }
                let _ = SetWindowPos(
                    handle,
                    None,
                    want.0,
                    want.1,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
                moved += 1;
            }
        }
        moved
    }
}

/// 枚举「用户看得见的应用窗口」（不可见/最小化/无标题/工具窗/本进程窗口除外）。
pub fn iter_app_windows() -> Vec<isize> {
    #[cfg(windows)]
    {
        native::iter_app_windows()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// 记下每个应用窗口现在落在哪块屏上。`layout = {锚点: (x, y, w, h)}`。
pub fn win_snapshot(layout: &BTreeMap<String, Rect>) -> Vec<WinSnapItem> {
    #[cfg(windows)]
    {
        native::win_snapshot(layout)
    }
    #[cfg(not(windows))]
    {
        let _ = layout;
        Vec::new()
    }
}

/// 按屏的平移量把窗口搬到新位置，返回实际移动的窗口数。
pub fn win_follow(snap: &[WinSnapItem], shift: (i32, i32), dropped: &[String]) -> u32 {
    #[cfg(windows)]
    {
        native::win_follow(snap, shift, dropped)
    }
    #[cfg(not(windows))]
    {
        let _ = (snap, shift, dropped);
        0
    }
}
