//! 文件占用探测：以独占方式打开目标文件，判断是否还有别的进程持有它。
//!
//! 等价于 Python 替换脚本里的 `[System.IO.File]::Open(path, 'Open', 'ReadWrite', 'None')`：
//! 共享模式为 0，只要返回成功就说明当前没有其他实例占用该文件。

use std::path::Path;

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::Foundation::{CloseHandle, HANDLE};

    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(
            lp_file_name: *const u16,
            desired_access: u32,
            share_mode: u32,
            security_attributes: *const core::ffi::c_void,
            creation_disposition: u32,
            flags_and_attributes: u32,
            template_file: HANDLE,
        ) -> HANDLE;
    }

    pub fn try_open_exclusive(path: &Path) -> bool {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        // SAFETY: 传入的宽字符串以 NUL 结尾且只在调用期间借用；句柄成功打开后立即关闭。
        unsafe {
            let handle = CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                core::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                HANDLE::default(),
            );
            if handle.0.is_null() || handle.0 as isize == -1 {
                return false;
            }
            let _ = CloseHandle(handle);
            true
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::fs::OpenOptions;
    use std::path::Path;

    pub fn try_open_exclusive(path: &Path) -> bool {
        OpenOptions::new().read(true).write(true).open(path).is_ok()
    }
}

/// 是否能以独占共享模式打开文件（= 没有别的进程仍占着它）。
pub fn try_open_exclusive(path: &Path) -> bool {
    imp::try_open_exclusive(path)
}
