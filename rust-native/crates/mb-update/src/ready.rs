//! 更新就绪握手（新版本 → 替换器 的显式 ready 信号）。
//!
//! 与 Python 版 `core/updater.py` 同构：新版本被 `--update-ready <握手文件>` 拉起，
//! 界面装配完成后原子写入握手文件；替换器轮询它来判定换文件成功。

use std::fs;
use std::path::{Path, PathBuf};

pub const READY_FLAG: &str = "--update-ready";
pub const READY_TIMEOUT_MS: u64 = 30_000;
pub const READY_POLL_MS: u64 = 100;

/// 就绪判定的三条路径（判定顺序：先看 ready 文件，再看进程退出，最后超时）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadyOutcome {
    Ready,
    Exited,
    Timeout,
}

/// 从启动参数里摘掉 `--update-ready <路径>`，返回 `(路径, 其余参数)`。
pub fn extract_ready_arg(args: &[String]) -> (String, Vec<String>) {
    let mut path = String::new();
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == READY_FLAG && i + 1 < args.len() {
            path = args[i + 1].clone();
            i += 2;
            continue;
        }
        rest.push(args[i].clone());
        i += 1;
    }
    (path, rest)
}

fn local_stamp() -> String {
    let t = mb_platform::local_now();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

fn absolute(path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|d| d.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    }
}

/// 新版本装配完成后写握手文件；任何失败只返回 false，绝不拦启动。
pub fn signal_update_ready(path: &str, version: &str) -> bool {
    if path.trim().is_empty() {
        return false;
    }
    let target = absolute(path);
    let Some(folder) = target.parent() else {
        return false;
    };
    if fs::create_dir_all(folder).is_err() {
        return false;
    }
    let mut tmp = target.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let body = serde_json::json!({
        "version": version,
        "pid": std::process::id(),
        "at": local_stamp(),
    });
    if fs::write(&tmp, body.to_string()).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    if fs::rename(&tmp, &target).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}

/// 等就绪握手：按 ready → exited → timeout 顺序判定。
///
/// `clock` 返回毫秒计时值，`sleep` 让出 `poll_ms`；替换器传入真实时钟与休眠，
/// 单测传入假时钟即可覆盖三条路径。
pub fn wait_update_ready<R, A, C, S>(
    ready: R,
    is_alive: A,
    clock: C,
    sleep: S,
    timeout_ms: u64,
    poll_ms: u64,
) -> ReadyOutcome
where
    R: Fn() -> bool,
    A: FnMut() -> bool,
    C: Fn() -> u64,
    S: Fn(u64),
{
    let mut is_alive = is_alive;
    let deadline = clock().saturating_add(timeout_ms);
    loop {
        if ready() {
            return ReadyOutcome::Ready;
        }
        if !is_alive() {
            return ReadyOutcome::Exited;
        }
        if clock() >= deadline {
            return ReadyOutcome::Timeout;
        }
        sleep(poll_ms);
    }
}

/// 单调时钟（毫秒），给替换器的真实等待循环用。
pub fn monotonic_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let start = START.get_or_init(std::time::Instant::now);
    start.elapsed().as_millis() as u64
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn unique_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mb-ready-{}-{}-{}",
            tag,
            std::process::id(),
            monotonic_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn extract_ready_arg_strips_private_flag() {
        let args = vec![
            "--update-ready".to_string(),
            "C:\\tmp\\ready.flag".to_string(),
            "--minimized".to_string(),
        ];
        let (path, rest) = extract_ready_arg(&args);
        assert_eq!(path, "C:\\tmp\\ready.flag");
        assert_eq!(rest, vec!["--minimized".to_string()]);
    }

    #[test]
    fn extract_ready_arg_keeps_other_args_without_flag() {
        let args = vec!["--minimized".to_string(), "--list".to_string()];
        let (path, rest) = extract_ready_arg(&args);
        assert!(path.is_empty());
        assert_eq!(rest, args);
    }

    #[test]
    fn extract_ready_arg_trailing_flag_without_value_is_kept() {
        let args = vec!["--update-ready".to_string()];
        let (path, rest) = extract_ready_arg(&args);
        assert!(path.is_empty());
        assert_eq!(rest, args);
    }

    #[test]
    fn signal_writes_atomic_json_and_creates_parent() {
        let dir = unique_dir("signal");
        let flag = dir.join("update").join("update-ready.flag");
        let ok = signal_update_ready(flag.to_str().unwrap(), "2.16.9");
        assert!(ok);
        let text = fs::read_to_string(&flag).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["version"], "2.16.9");
        assert_eq!(v["pid"].as_u64().unwrap(), std::process::id() as u64);
        assert!(v["at"].as_str().unwrap().len() >= 19);
        assert!(!dir.join("update").join("update-ready.flag.tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn signal_empty_path_returns_false() {
        assert!(!signal_update_ready("", "2.16.9"));
        assert!(!signal_update_ready("   ", "2.16.9"));
    }

    #[test]
    fn ready_signal_wins_over_exit_and_timeout() {
        // ready 文件存在时，即使进程已退出也应判 Ready（判定顺序优先 ready）
        let out = wait_update_ready(|| true, || false, || 0, |_| {}, 30_000, 100);
        assert_eq!(out, ReadyOutcome::Ready);
    }

    #[test]
    fn process_exit_before_ready_is_exited() {
        let out = wait_update_ready(|| false, || false, || 0, |_| {}, 30_000, 100);
        assert_eq!(out, ReadyOutcome::Exited);
    }

    #[test]
    fn timeout_without_signal_is_timeout_and_polls_at_interval() {
        let now = Cell::new(0u64);
        let polls = Cell::new(0u32);
        let out = wait_update_ready(
            || false,
            || true,
            || now.get(),
            |ms| {
                polls.set(polls.get() + 1);
                now.set(now.get() + ms);
            },
            500,
            100,
        );
        assert_eq!(out, ReadyOutcome::Timeout);
        // 0 → 100 → 200 → 300 → 400 → 500(到点判定超时)，共休眠 5 次
        assert_eq!(polls.get(), 5);
        assert_eq!(now.get(), 500);
    }

    #[test]
    fn ready_that_appears_after_two_polls_is_ready() {
        let now = Cell::new(0u64);
        let checks = Cell::new(0u32);
        let out = wait_update_ready(
            || {
                checks.set(checks.get() + 1);
                checks.get() >= 3
            },
            || true,
            || now.get(),
            |ms| now.set(now.get() + ms),
            1000,
            100,
        );
        assert_eq!(out, ReadyOutcome::Ready);
        assert_eq!(now.get(), 200);
    }
}
