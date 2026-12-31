//! 进程存活查询：替换脚本需要等旧进程真正退出后才能换文件。

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};

    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_TIMEOUT: u32 = 0x102;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> HANDLE;
        fn WaitForSingleObject(handle: HANDLE, milliseconds: u32) -> u32;
    }

    pub fn is_process_alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        // SAFETY: OpenProcess 返回的句柄在下面对 WaitForSingleObject/CloseHandle 使用，
        // 且无论查询结果如何都会关闭句柄。
        unsafe {
            let handle = OpenProcess(SYNCHRONIZE, 0, pid);
            if handle.0.is_null() {
                return false;
            }
            let alive = WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
            let _ = CloseHandle(handle);
            alive
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn is_process_alive(pid: u32) -> bool {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
}

/// 指定 PID 的进程是否仍活着（已退出或无法打开返回 false）。
pub fn is_process_alive(pid: u32) -> bool {
    imp::is_process_alive(pid)
}
