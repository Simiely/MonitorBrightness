//! 单实例互斥与托盘原语。
//!
//! - 命名互斥体：`CreateMutexW` + `GetLastError() == ERROR_ALREADY_EXISTS` 判断是否已有实例；
//!   RAII 句柄在 `Drop` 时释放；与 Python 版一致使用名称 `MonitorBrightness_SingleInstance`。
//! - 托盘图标：`Shell_NotifyIconW` 的最小封装（添加 / 修改 / 删除），不包含消息循环，
//!   供后续 P4 UI 层在窗口过程中处理回调消息（`TRAY_CALLBACK_MESSAGE`）。

use std::fmt;

use windows::Win32::Foundation::{
    CloseHandle, GetLastError, SetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE, HWND,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NOTIFYICONDATAW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY,
};
use windows::Win32::UI::WindowsAndMessaging::{HICON, WM_APP};

/// 单实例互斥体名（全局唯一即可；不带 `Global\` 以免需要额外权限）。
pub const SINGLE_INSTANCE_MUTEX_NAME: &str = "MonitorBrightness_SingleInstance";

/// 托盘回调消息号（窗口过程在 `WM_APP + 1` 上收托盘事件）。
pub const TRAY_CALLBACK_MESSAGE: u32 = WM_APP + 1;

/// 托盘提示文本最大长度（`NOTIFYICONDATAW::szTip` 长度减结尾 NUL）。
pub const TRAY_TIP_MAX_CHARS: usize = 127;

// windows crate 的 CreateMutexW 绑定被 Win32_Security 特性门控，本 crate 未启用该特性，
// 因此直接声明 kernel32 原始符号（与 lib.rs 的 GetLocalTime 同一做法）。
#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(
        lp_mutex_attributes: *const core::ffi::c_void,
        initial_owner: i32,
        lp_name: *const u16,
    ) -> HANDLE;
    fn WaitForSingleObject(handle: HANDLE, milliseconds: u32) -> u32;
    fn ReleaseMutex(handle: HANDLE) -> i32;
}

// ============================================================
// 命名互斥体
// ============================================================

/// 单实例互斥体获取错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SingleInstanceError {
    pub operation: &'static str,
    pub code: u32,
}

impl fmt::Display for SingleInstanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}失败（Win32 错误 {}）", self.operation, self.code)
    }
}

impl std::error::Error for SingleInstanceError {}

/// 命名单实例互斥体句柄（RAII：`Drop` 时 `CloseHandle`）。
#[derive(Debug)]
pub struct SingleInstance {
    handle: HANDLE,
    name: String,
    already_running: bool,
}

impl SingleInstance {
    /// 用默认业务名获取单实例互斥体。
    pub fn acquire_default() -> Result<Self, SingleInstanceError> {
        Self::acquire(SINGLE_INSTANCE_MUTEX_NAME)
    }

    /// 用指定名称获取单实例互斥体。
    ///
    /// 返回后通过 [`SingleInstance::already_running`] 判断是否已有实例；
    /// 无论是否已有实例，句柄都由本对象持有并在 `Drop` 时释放。
    pub fn acquire(name: &str) -> Result<Self, SingleInstanceError> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let handle = unsafe {
            // 先清零 last error，避免残留错误被误判成 ERROR_ALREADY_EXISTS
            SetLastError(ERROR_SUCCESS);
            let handle = CreateMutexW(core::ptr::null(), 0, wide.as_ptr());
            if handle.0.is_null() {
                let code = GetLastError().0;
                return Err(SingleInstanceError {
                    operation: "创建单实例互斥体",
                    code,
                });
            }
            handle
        };
        let already_running = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        Ok(Self {
            handle,
            name: name.to_string(),
            already_running,
        })
    }

    /// 是否已有另一个实例先创建了同名互斥体。
    pub fn already_running(&self) -> bool {
        self.already_running
    }

    /// 是否为唯一实例（首个创建者）。
    pub fn is_primary(&self) -> bool {
        !self.already_running
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// 当前持有的原始句柄（供诊断/测试）。
    pub fn raw_handle(&self) -> HANDLE {
        self.handle
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

// ============================================================
// 可等待的命名互斥体（更新替换器同一时间只许跑一个）
// ============================================================

const WAIT_OBJECT_0: u32 = 0;
const WAIT_ABANDONED: u32 = 0x80;
const WAIT_TIMEOUT: u32 = 0x102;

/// 已持有所有权的命名互斥体（RAII：`Drop` 时 `ReleaseMutex` + `CloseHandle`）。
#[derive(Debug)]
pub struct NamedMutex {
    handle: HANDLE,
}

impl NamedMutex {
    /// 在 `timeout_ms` 内等待获取命名互斥体。
    ///
    /// - `Ok(Some)`：已获取所有权；
    /// - `Ok(None)`：超时，另一持有者还没释放；
    /// - `Err`：Win32 调用失败。
    ///
    /// 前一持有者异常退出留下的 abandoned 状态按已获取处理（与 .NET `WaitOne` 行为一致）。
    pub fn acquire_wait(name: &str, timeout_ms: u32) -> Result<Option<Self>, SingleInstanceError> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: wide 以 NUL 结尾且只在调用期间借用；句柄在下面的每个分支里都会被关闭或交给 Self。
        unsafe {
            let handle = CreateMutexW(core::ptr::null(), 0, wide.as_ptr());
            if handle.0.is_null() {
                return Err(SingleInstanceError {
                    operation: "创建更新互斥体",
                    code: GetLastError().0,
                });
            }
            let wait = WaitForSingleObject(handle, timeout_ms);
            match wait {
                WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Some(Self { handle })),
                WAIT_TIMEOUT => {
                    let _ = CloseHandle(handle);
                    Ok(None)
                }
                _ => {
                    let code = GetLastError().0;
                    let _ = CloseHandle(handle);
                    Err(SingleInstanceError {
                        operation: "等待更新互斥体",
                        code,
                    })
                }
            }
        }
    }
}

impl Drop for NamedMutex {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.handle);
            let _ = CloseHandle(self.handle);
        }
    }
}

// ============================================================
// 托盘图标最小封装
// ============================================================

/// 托盘操作错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayError {
    pub operation: &'static str,
    pub message: String,
}

impl fmt::Display for TrayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}失败：{}", self.operation, self.message)
    }
}

impl std::error::Error for TrayError {}

/// 把提示文本写入 `szTip`（UTF-16，超长截断并保证 NUL 结尾）。
fn fill_tip(sz_tip: &mut [u16], tooltip: &str) {
    sz_tip.fill(0);
    if sz_tip.is_empty() {
        return;
    }
    let max = sz_tip.len() - 1;
    let units: Vec<u16> = tooltip.encode_utf16().take(max).collect();
    sz_tip[..units.len()].copy_from_slice(&units);
}

fn tip_array(tooltip: &str) -> [u16; 128] {
    let mut tip = [0u16; 128];
    fill_tip(&mut tip, tooltip);
    tip
}

fn notify_data_size() -> u32 {
    std::mem::size_of::<NOTIFYICONDATAW>() as u32
}

fn new_notify_data(hwnd: HWND, id: u32, icon: HICON, tooltip: &str, callback_message: u32) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: notify_data_size(),
        hWnd: hwnd,
        uID: id,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: callback_message,
        hIcon: icon,
        szTip: tip_array(tooltip),
        ..Default::default()
    }
}

fn delete_notify_data(hwnd: HWND, id: u32) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: notify_data_size(),
        hWnd: hwnd,
        uID: id,
        ..Default::default()
    }
}

/// 托盘图标句柄（RAII：`Drop` 时若仍显示则自动 `NIM_DELETE`）。
///
/// 只封装 `Shell_NotifyIconW` 的添加/修改/删除；窗口与消息循环由 P4 UI 层负责。
#[derive(Debug, Clone)]
pub struct TrayIcon {
    hwnd: HWND,
    id: u32,
    callback_message: u32,
    icon: HICON,
    tooltip: String,
    active: bool,
}

impl TrayIcon {
    /// 添加托盘图标（`NIM_ADD`）。
    pub fn add(
        hwnd: HWND,
        id: u32,
        icon: HICON,
        tooltip: &str,
        callback_message: u32,
    ) -> Result<Self, TrayError> {
        let data = new_notify_data(hwnd, id, icon, tooltip, callback_message);
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool();
        if !ok {
            return Err(TrayError {
                operation: "添加托盘图标",
                message: "Shell_NotifyIconW(NIM_ADD) 返回失败".to_string(),
            });
        }
        Ok(Self {
            hwnd,
            id,
            callback_message,
            icon,
            tooltip: tooltip.to_string(),
            active: true,
        })
    }

    /// 修改图标与提示文本（`NIM_MODIFY`）；未传的字段保持原值。
    pub fn update(&mut self, icon: Option<HICON>, tooltip: Option<&str>) -> Result<(), TrayError> {
        if let Some(icon) = icon {
            self.icon = icon;
        }
        if let Some(tooltip) = tooltip {
            self.tooltip = tooltip.to_string();
        }
        if !self.active {
            return Err(TrayError {
                operation: "更新托盘图标",
                message: "图标尚未添加或已移除".to_string(),
            });
        }
        let data = new_notify_data(
            self.hwnd,
            self.id,
            self.icon,
            &self.tooltip,
            self.callback_message,
        );
        let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool();
        if ok {
            Ok(())
        } else {
            Err(TrayError {
                operation: "更新托盘图标",
                message: "Shell_NotifyIconW(NIM_MODIFY) 返回失败".to_string(),
            })
        }
    }

    /// 只更新提示文本。
    pub fn update_tooltip(&mut self, tooltip: &str) -> Result<(), TrayError> {
        self.update(None, Some(tooltip))
    }

    /// 只更新图标。
    pub fn update_icon(&mut self, icon: HICON) -> Result<(), TrayError> {
        self.update(Some(icon), None)
    }

    /// 删除托盘图标（`NIM_DELETE`）；幂等。
    pub fn remove(&mut self) -> Result<(), TrayError> {
        if !self.active {
            return Ok(());
        }
        let data = delete_notify_data(self.hwnd, self.id);
        let ok = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) }.as_bool();
        self.active = false;
        if ok {
            Ok(())
        } else {
            Err(TrayError {
                operation: "删除托盘图标",
                message: "Shell_NotifyIconW(NIM_DELETE) 返回失败".to_string(),
            })
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn callback_message(&self) -> u32 {
        self.callback_message
    }

    pub fn tooltip(&self) -> &str {
        &self.tooltip
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

/// 无状态便捷函数：更新托盘提示（需要调用方自己持有 hwnd/id/icon）。
pub fn tray_update_tooltip(
    hwnd: HWND,
    id: u32,
    icon: HICON,
    tooltip: &str,
    callback_message: u32,
) -> Result<(), TrayError> {
    let data = new_notify_data(hwnd, id, icon, tooltip, callback_message);
    let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool();
    if ok {
        Ok(())
    } else {
        Err(TrayError {
            operation: "更新托盘图标",
            message: "Shell_NotifyIconW(NIM_MODIFY) 返回失败".to_string(),
        })
    }
}

/// 无状态便捷函数：删除托盘图标。
pub fn tray_remove(hwnd: HWND, id: u32) -> Result<(), TrayError> {
    let data = delete_notify_data(hwnd, id);
    let ok = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) }.as_bool();
    if ok {
        Ok(())
    } else {
        Err(TrayError {
            operation: "删除托盘图标",
            message: "Shell_NotifyIconW(NIM_DELETE) 返回失败".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_tip_truncates_and_nul_terminates() {
        let mut buf = [1u16; 8];
        fill_tip(&mut buf, "MonitorBrightness");
        // 最多保留 7 个字符 + 结尾 NUL
        assert_eq!(&buf[..7], &"Monitor".encode_utf16().collect::<Vec<u16>>()[..]);
        assert_eq!(buf[7], 0);
    }

    #[test]
    fn fill_tip_handles_empty_tooltip() {
        let mut buf = [1u16; 4];
        fill_tip(&mut buf, "");
        assert_eq!(buf, [0u16; 4]);
    }
}
