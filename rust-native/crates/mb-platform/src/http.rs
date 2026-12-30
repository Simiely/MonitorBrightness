//! 最小 HTTPS GET（WinHTTP）：在线更新的唯一网络出口。
//!
//! 只允许 `https://`；按块回传字节给业务层（下载时边写盘边算 sha256），
//! 任何失败返回中文可读原因，不 panic。

use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 拆 `https://host[:port]/path[?query]`；非 https 或格式不合法直接拒绝。
fn parse_https_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "地址不是 https，已拒绝".to_string())?;
    if rest.is_empty() {
        return Err("地址为空".to_string());
    }
    let split = rest
        .find(['/', '?'])
        .unwrap_or(rest.len());
    let authority = &rest[..split];
    let mut path = rest[split..].to_string();
    if path.is_empty() {
        path.push('/');
    } else if path.starts_with('?') {
        path.insert(0, '/');
    }
    if authority.is_empty() || authority.contains('@') || authority.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!("地址主机部分不合法：{url}"));
    }
    if path.chars().any(|c| c.is_control() || c == '\r' || c == '\n') {
        return Err(format!("地址路径不合法：{url}"));
    }
    let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
        let end = stripped
            .find(']')
            .ok_or_else(|| format!("IPv6 地址不完整：{url}"))?;
        let host = stripped[..end].to_string();
        let tail = &stripped[end + 1..];
        let port = if tail.is_empty() {
            443
        } else if let Some(p) = tail.strip_prefix(':') {
            p.parse::<u16>()
                .map_err(|_| format!("端口不合法：{url}"))?
        } else {
            return Err(format!("地址主机部分不合法：{url}"));
        };
        (host, port)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') => {
                let port = p.parse::<u16>().map_err(|_| format!("端口不合法：{url}"))?;
                (h.to_string(), port)
            }
            _ => (authority.to_string(), 443),
        }
    };
    if host.is_empty() {
        return Err(format!("地址主机为空：{url}"));
    }
    Ok((host, port, path))
}

/// HTTPS GET：最多读取 `max_bytes` 字节，逐块交给 `on_chunk`；状态码非 200 或读取失败都返回可读错误。
pub fn https_get(
    url: &str,
    timeout_ms: u32,
    max_bytes: u64,
    on_chunk: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let (host, port, path) = parse_https_url(url)?;
    let agent = wide("MonitorBrightness-updater");
    let host_w = wide(&host);
    let path_w = wide(&path);
    unsafe {
        // AUTOMATIC_PROXY 在 Win8.1+ 可用；老系统退回 DEFAULT_PROXY
        let mut session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            session = WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
        }
        if session.is_null() {
            return Err("初始化网络会话失败".to_string());
        }
        let session = Handle(session);
        let t = timeout_ms.min(i32::MAX as u32) as i32;
        let _ = WinHttpSetTimeouts(session.0, t, t, t, t);

        let connect = WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), port, 0);
        if connect.is_null() {
            return Err(format!("连接服务器失败：{host}"));
        }
        let connect = Handle(connect);
        let verb_w = wide("GET");

        let request = WinHttpOpenRequest(
            connect.0,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            return Err("创建请求失败".to_string());
        }
        let request = Handle(request);

        WinHttpSendRequest(request.0, None, None, 0, 0, 0)
            .map_err(|e| format!("发送请求失败：{e}"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| format!("读取响应失败：{e}"))?;

        let mut status: u32 = 0;
        let mut len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut len,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("读取状态码失败：{e}"))?;
        if status != 200 {
            return Err(format!("服务器返回 HTTP {status}"));
        }

        let mut buf = vec![0u8; 64 * 1024];
        let mut total: u64 = 0;
        loop {
            let mut available: u32 = 0;
            WinHttpQueryDataAvailable(request.0, &mut available)
                .map_err(|e| format!("读取数据失败：{e}"))?;
            if available == 0 {
                break;
            }
            let want = (available as usize).min(buf.len());
            let mut read: u32 = 0;
            WinHttpReadData(
                request.0,
                buf.as_mut_ptr() as *mut c_void,
                want as u32,
                &mut read,
            )
            .map_err(|e| format!("读取数据中断：{e}"))?;
            if read == 0 {
                break;
            }
            total = total.saturating_add(read as u64);
            if total > max_bytes {
                return Err("内容超过大小上限，已中止".to_string());
            }
            on_chunk(&buf[..read as usize])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_parsing_requires_https_and_splits_port_path() {
        assert!(parse_https_url("http://example.com/a").is_err());
        assert!(parse_https_url("https://").is_err());
        assert_eq!(
            parse_https_url("https://example.com").unwrap(),
            ("example.com".to_string(), 443, "/".to_string())
        );
        assert_eq!(
            parse_https_url("https://example.com:8443/a/b?x=1").unwrap(),
            ("example.com".to_string(), 8443, "/a/b?x=1".to_string())
        );
        assert!(parse_https_url("https://user@example.com/").is_err());
        assert!(parse_https_url("https://example.com:bad/").is_err());
    }
}
