//! 开机自启（等价迁移 `core/autostart.py`）。
//!
//! 读写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 下值名 `MonitorBrightness`：
//!   - 读取返回 `(是否启用, 命令)`；任何错误都当“未启用”，与管理器行为一致；
//!   - 写入把命令原样（含引号）写成 REG_SZ；
//!   - 删除是幂等的（值或键不存在都算成功）。
//!
//! 测试可改用独立值名（`set_run_value` / `get_run_value`），不会破坏用户真实自启动项。

use std::fmt;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, REG_VALUE_TYPE,
};

/// 真正的自启动值名。
pub const AUTOSTART_RUN_NAME: &str = "MonitorBrightness";

/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`。
pub const AUTOSTART_RUN_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// 注册表操作错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutostartError {
    /// 出错的操作（中文文案）。
    pub operation: &'static str,
    /// Win32 错误码。
    pub code: u32,
}

impl fmt::Display for AutostartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}失败（Win32 错误 {}）", self.operation, self.code)
    }
}

impl std::error::Error for AutostartError {}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 打开的注册表键 RAII 守卫。
struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn decode_reg_string(data: &[u8], _value_type: REG_VALUE_TYPE) -> String {
    // Run 下的值都是 REG_SZ（UTF-16LE，可能带结尾 NUL）；其它类型也尽量按 UTF-16 解出可读文本
    let mut units: Vec<u16> = (0..data.len() - data.len() % 2)
        .step_by(2)
        .map(|i| u16::from_le_bytes([data[i], data[i + 1]]))
        .collect();
    if let Some(pos) = units.iter().position(|u| *u == 0) {
        units.truncate(pos);
    }
    String::from_utf16_lossy(&units)
}

fn encode_reg_sz(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() * 2 + 2);
    for unit in text.encode_utf16().chain(std::iter::once(0)) {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

/// 读取指定值名的 Run 项：`(是否存在, 命令)`。
fn open_run_key() -> Result<Option<RegKey>, AutostartError> {
    let subkey = wide(AUTOSTART_RUN_PATH);
    let mut raw_key = HKEY::default();
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_READ,
            &mut raw_key,
        )
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if rc != ERROR_SUCCESS {
        return Err(AutostartError {
            operation: "打开开机自启注册表键",
            code: rc.0,
        });
    }
    Ok(Some(RegKey(raw_key)))
}

fn query_run_value(
    key: &RegKey,
    name_w: &[u16],
) -> Result<Option<(Vec<u8>, REG_VALUE_TYPE)>, AutostartError> {
    let mut value_type = REG_VALUE_TYPE::default();
    let mut size: u32 = 0;
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut size),
        )
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if rc != ERROR_SUCCESS {
        return Err(AutostartError {
            operation: "读取开机自启值长度",
            code: rc.0,
        });
    }
    let mut buffer = vec![0u8; size as usize];
    let mut read_size = size;
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut value_type),
            Some(buffer.as_mut_ptr()),
            Some(&mut read_size),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(AutostartError {
            operation: "读取开机自启值",
            code: rc.0,
        });
    }
    buffer.truncate(read_size as usize);
    Ok(Some((buffer, value_type)))
}

pub fn get_run_value(value_name: &str) -> Result<(bool, String), AutostartError> {
    let Some(key) = open_run_key()? else {
        return Ok((false, String::new()));
    };
    let name_w = wide(value_name);
    let Some((buffer, value_type)) = query_run_value(&key, &name_w)? else {
        return Ok((false, String::new()));
    };
    Ok((true, decode_reg_string(&buffer, value_type)))
}

/// 写入（或删除）指定值名的 Run 项。
///
/// `enable = true` 时写入 `command`（原样保存，含引号）；`false` 时删除该值（幂等）。
pub fn set_run_value(enable: bool, value_name: &str, command: &str) -> Result<(), AutostartError> {
    let subkey = wide(AUTOSTART_RUN_PATH);
    let name_w = wide(value_name);

    if enable {
        let mut raw_key = HKEY::default();
        // RegCreateKeyW：键不存在则创建，已存在则打开（默认安全属性，无需 Win32_Security 特性）
        let rc = unsafe {
            RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), &mut raw_key)
        };
        if rc != ERROR_SUCCESS {
            return Err(AutostartError {
                operation: "创建/打开开机自启注册表键",
                code: rc.0,
            });
        }
        let key = RegKey(raw_key);
        let data = encode_reg_sz(command);
        let rc = unsafe {
            RegSetValueExW(key.0, PCWSTR(name_w.as_ptr()), None, REG_SZ, Some(&data))
        };
        if rc != ERROR_SUCCESS {
            return Err(AutostartError {
                operation: "写入开机自启值",
                code: rc.0,
            });
        }
        return Ok(());
    }

    let mut raw_key = HKEY::default();
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut raw_key,
        )
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if rc != ERROR_SUCCESS {
        return Err(AutostartError {
            operation: "打开开机自启注册表键",
            code: rc.0,
        });
    }
    let key = RegKey(raw_key);
    let rc = unsafe { RegDeleteValueW(key.0, PCWSTR(name_w.as_ptr())) };
    if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(AutostartError {
            operation: "删除开机自启值",
            code: rc.0,
        })
    }
}

/// 读取真实自启动项：`(是否启用, 命令)`；读不到/出错一律返回 `(false, "")`。
pub fn get_autostart() -> (bool, String) {
    get_run_value(AUTOSTART_RUN_NAME).unwrap_or((false, String::new()))
}

/// 写入/删除真实自启动项。`enable = true` 时 `command` 一般是带引号的 exe 路径。
pub fn set_autostart(enable: bool, command: &str) -> Result<(), AutostartError> {
    set_run_value(enable, AUTOSTART_RUN_NAME, command)
}
