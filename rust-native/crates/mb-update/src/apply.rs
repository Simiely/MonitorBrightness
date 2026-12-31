//! 更新替换器（原生 helper）：旧进程退出后换 exe → 启动新版 → 等就绪握手 → 失败回滚。
//!
//! 语义与 Python 版 `core/updater.py` 的 `apply.ps1` 逐条等价：
//! 等旧进程退出（30s）→ 独占打开 exe 确认没被占用（15s）→ 旧 exe 改名备份 →
//! 新 exe 就位 → 以 `--update-ready <握手文件>` 启动新版 → 按
//! ready / 进程退出 / 超时（30s，100ms 轮询）三路判定 → 失败按反序回滚并重新拉起旧版。
//!
//! 退出码沿用现有语义：0 成功、2 互斥体被占、3 旧进程未退、4 exe 被占用、
//! 5 换文件失败、6 新版无法启动、7 新版启动后退出、8 握手超时（已回滚）。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use mb_platform::filelock::try_open_exclusive;
use mb_platform::process::is_process_alive;
use mb_platform::single_instance::NamedMutex;

use crate::ready::{monotonic_ms, wait_update_ready, ReadyOutcome, READY_FLAG, READY_POLL_MS, READY_TIMEOUT_MS};

pub const EXE_NAME: &str = "MonitorBrightness.exe";
pub const APPLY_MUTEX_NAME: &str = "Local\\MonitorBrightness.UpdateApply";
pub const APPLY_MUTEX_TIMEOUT_MS: u32 = 30_000;
pub const WAIT_OLD_PID_MS: u64 = 30_000;
pub const WAIT_OLD_POLL_MS: u64 = 200;
pub const WAIT_UNLOCK_MS: u64 = 15_000;
pub const WAIT_UNLOCK_POLL_MS: u64 = 250;

pub const EXIT_OK: i32 = 0;
pub const EXIT_MUTEX_TIMEOUT: i32 = 2;
pub const EXIT_OLD_STILL_RUNNING: i32 = 3;
pub const EXIT_EXE_BUSY: i32 = 4;
pub const EXIT_SWAP_FAILED: i32 = 5;
pub const EXIT_SPAWN_FAILED: i32 = 6;
pub const EXIT_NEW_EXITED: i32 = 7;
pub const EXIT_READY_TIMEOUT: i32 = 8;

/// 替换器运行参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyOptions {
    pub app_dir: PathBuf,
    pub staging: PathBuf,
    pub parent_pid: u32,
    pub version: String,
    pub exe_name: String,
    pub ready_timeout_ms: u64,
    pub ready_poll_ms: u64,
}

impl ApplyOptions {
    pub fn new(app_dir: impl Into<PathBuf>, staging: impl Into<PathBuf>, parent_pid: u32, version: &str) -> Self {
        Self {
            app_dir: app_dir.into(),
            staging: staging.into(),
            parent_pid,
            version: version.to_string(),
            exe_name: EXE_NAME.to_string(),
            ready_timeout_ms: READY_TIMEOUT_MS,
            ready_poll_ms: READY_POLL_MS,
        }
    }
}

/// 解析 `--apply-update` 之后的参数。
pub fn parse_apply_args(args: &[String]) -> Result<ApplyOptions, String> {
    let mut app_dir: Option<PathBuf> = None;
    let mut staging: Option<PathBuf> = None;
    let mut parent_pid: Option<u32> = None;
    let mut version: Option<String> = None;
    let mut exe_name: Option<String> = None;
    let mut ready_timeout_ms = READY_TIMEOUT_MS;
    let mut ready_poll_ms = READY_POLL_MS;

    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        let value = |offset: usize| -> Result<String, String> {
            args.get(i + offset)
                .cloned()
                .ok_or_else(|| format!("参数 {key} 缺少取值"))
        };
        match key {
            "--app-dir" => app_dir = Some(PathBuf::from(value(1)?)),
            "--staging" => staging = Some(PathBuf::from(value(1)?)),
            "--parent-pid" => {
                let raw = value(1)?;
                parent_pid = Some(
                    raw.parse::<u32>()
                        .map_err(|_| format!("parent-pid 必须是整数，收到：{raw}"))?,
                );
            }
            "--version" => version = Some(value(1)?),
            "--exe-name" => {
                let raw = value(1)?;
                if raw.trim().is_empty() {
                    return Err("exe-name 不能为空".to_string());
                }
                exe_name = Some(raw);
            }
            "--ready-timeout-ms" => {
                let raw = value(1)?;
                ready_timeout_ms = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|v| *v > 0)
                    .ok_or_else(|| format!("ready-timeout-ms 必须是正整数，收到：{raw}"))?;
            }
            "--ready-poll-ms" => {
                let raw = value(1)?;
                ready_poll_ms = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|v| *v > 0)
                    .ok_or_else(|| format!("ready-poll-ms 必须是正整数，收到：{raw}"))?;
            }
            other => return Err(format!("未知参数：{other}")),
        }
        i += 2;
    }

    let app_dir = app_dir.ok_or_else(|| "缺少必填参数 --app-dir".to_string())?;
    let staging = staging.ok_or_else(|| "缺少必填参数 --staging".to_string())?;
    let parent_pid = parent_pid.ok_or_else(|| "缺少必填参数 --parent-pid".to_string())?;
    let version = version.ok_or_else(|| "缺少必填参数 --version".to_string())?;
    Ok(ApplyOptions {
        app_dir,
        staging,
        parent_pid,
        version,
        exe_name: exe_name.unwrap_or_else(|| EXE_NAME.to_string()),
        ready_timeout_ms,
        ready_poll_ms,
    })
}

/// 复制当前 exe 为 `update\apply.exe` 并拉起 helper；调用方随后应立即退出本进程。
pub fn launch(
    app_dir: &Path,
    staging: &Path,
    parent_pid: u32,
    version: &str,
    current_exe: &Path,
) -> Result<PathBuf, String> {
    let update_dir = app_dir.join("update");
    fs::create_dir_all(&update_dir).map_err(|e| format!("创建更新目录失败：{e}"))?;
    let helper = update_dir.join("apply.exe");
    if current_exe != helper {
        fs::copy(current_exe, &helper).map_err(|e| format!("复制替换器失败：{e}"))?;
    }
    let mut cmd = Command::new(&helper);
    cmd.current_dir(app_dir)
        .arg("--apply-update")
        .arg("--app-dir")
        .arg(app_dir)
        .arg("--staging")
        .arg(staging)
        .arg("--parent-pid")
        .arg(parent_pid.to_string())
        .arg("--version")
        .arg(version);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(|e| format!("启动替换器失败：{e}"))?;
    Ok(helper)
}

fn append_log(log_file: &Path, msg: &str) {
    let t = mb_platform::local_now();
    let line = format!(
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] {}\r\n",
        t.year, t.month, t.day, t.hour, t.minute, t.second, msg
    );
    if let Some(dir) = log_file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_file) {
        let _ = f.write_all(line.as_bytes());
    }
}

fn clear_temp(staging: &Path, ready_file: &Path, log_dir: &Path) {
    // 失败路径也要清掉暂存，否则一次失败就在安装目录留下残余
    let _ = fs::remove_dir_all(staging);
    let _ = fs::remove_file(ready_file);
    let _ = fs::remove_file(log_dir.join("update.zip"));
}

fn undo_update(exe: &Path, exe_old: &Path, new_placed: bool) {
    // 先清掉放了一半的新文件，再把 .old 改回来
    if new_placed && exe.exists() {
        let _ = fs::remove_file(exe);
    }
    if exe_old.exists() {
        let _ = fs::rename(exe_old, exe);
    }
}

fn relaunch(exe: &Path, app_dir: &Path) {
    let _ = Command::new(exe).current_dir(app_dir).spawn();
}

/// 替换器主流程；返回进程退出码（见模块注释）。
pub fn run_apply(opts: &ApplyOptions) -> i32 {
    let app_dir = opts.app_dir.as_path();
    let exe = app_dir.join(&opts.exe_name);
    let exe_old = app_dir.join(format!("{}.old", opts.exe_name));
    let log_dir = app_dir.join("update");
    let log_file = log_dir.join("apply.log");
    let ready_file = log_dir.join("update-ready.flag");
    let staged_exe = opts.staging.join(&opts.exe_name);
    let _ = fs::create_dir_all(&log_dir);
    let log = |msg: &str| append_log(&log_file, msg);
    let cleanup = || clear_temp(&opts.staging, &ready_file, &log_dir);

    // 同一时间只允许一个替换器
    let _guard = match NamedMutex::acquire_wait(APPLY_MUTEX_NAME, APPLY_MUTEX_TIMEOUT_MS) {
        Ok(Some(g)) => g,
        Ok(None) => {
            log("另一个更新进程还没结束，本次放弃（文件未改动）");
            return EXIT_MUTEX_TIMEOUT;
        }
        Err(e) => {
            log(&format!("获取更新互斥体失败：{e}"));
            return EXIT_MUTEX_TIMEOUT;
        }
    };
    log(&format!("开始更新到 {}：{}", opts.version, app_dir.display()));

    // 1) 等旧进程退出：它还占着 exe，不退出就没法换
    let deadline = monotonic_ms().saturating_add(WAIT_OLD_PID_MS);
    while is_process_alive(opts.parent_pid) && monotonic_ms() < deadline {
        thread::sleep(Duration::from_millis(WAIT_OLD_POLL_MS));
    }
    if is_process_alive(opts.parent_pid) {
        log(&format!(
            "旧进程 {} {} 秒内没退出，放弃（文件未改动）",
            opts.parent_pid,
            WAIT_OLD_PID_MS / 1000
        ));
        cleanup();
        return EXIT_OLD_STILL_RUNNING;
    }

    // 2) exe 能被独占打开 = 没有别的实例还占着它
    let deadline = monotonic_ms().saturating_add(WAIT_UNLOCK_MS);
    loop {
        if try_open_exclusive(&exe) {
            break;
        }
        if monotonic_ms() > deadline {
            log("exe 仍被占用（可能还有另一份实例在跑），放弃（文件未改动）");
            cleanup();
            return EXIT_EXE_BUSY;
        }
        thread::sleep(Duration::from_millis(WAIT_UNLOCK_POLL_MS));
    }

    // 3) 清掉上次中断留下的 .old
    if exe_old.exists() {
        let _ = fs::remove_file(&exe_old);
    }

    // 4) 旧文件改名、新文件就位（同一分区内 rename，不搬数据）
    let mut new_placed = false;
    let mut swap_error: Option<String> = None;
    match fs::rename(&exe, &exe_old) {
        Ok(()) => {
            if !staged_exe.is_file() {
                swap_error = Some(format!("换文件失败：暂存目录里没有 {}", opts.exe_name));
            } else if let Err(e) = fs::rename(&staged_exe, &exe) {
                swap_error = Some(format!("换文件失败：{e}"));
            } else {
                new_placed = true;
            }
        }
        Err(e) => swap_error = Some(format!("换文件失败：{e}")),
    }
    if let Some(err) = swap_error {
        log(&err);
        undo_update(&exe, &exe_old, new_placed);
        relaunch(&exe, app_dir);
        cleanup();
        return EXIT_SWAP_FAILED;
    }

    // 5) 启动新版本并等显式就绪握手（--update-ready 指向握手文件）
    let _ = fs::remove_file(&ready_file);
    let mut child = match Command::new(&exe)
        .current_dir(app_dir)
        .arg(READY_FLAG)
        .arg(&ready_file)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            log(&format!("新版本无法启动：{e}，回滚"));
            undo_update(&exe, &exe_old, new_placed);
            relaunch(&exe, app_dir);
            cleanup();
            return EXIT_SPAWN_FAILED;
        }
    };
    let outcome = wait_update_ready(
        || ready_file.exists(),
        || child.try_wait().map(|s| s.is_none()).unwrap_or(false),
        monotonic_ms,
        |ms| thread::sleep(Duration::from_millis(ms)),
        opts.ready_timeout_ms,
        opts.ready_poll_ms,
    );
    match outcome {
        ReadyOutcome::Ready => {
            let _ = fs::remove_file(&exe_old);
            cleanup();
            log(&format!("更新完成：{}，新进程 PID {}", opts.version, child.id()));
            EXIT_OK
        }
        ReadyOutcome::Exited => {
            let code = child
                .try_wait()
                .ok()
                .flatten()
                .and_then(|s| s.code())
                .map(|c| c.to_string())
                .unwrap_or_else(|| "未知".to_string());
            log(&format!("新版本启动后立即退出（ExitCode={code}），回滚"));
            undo_update(&exe, &exe_old, new_placed);
            relaunch(&exe, app_dir);
            cleanup();
            EXIT_NEW_EXITED
        }
        ReadyOutcome::Timeout => {
            log(&format!(
                "新版本 {} 毫秒内未发出就绪信号，回滚",
                opts.ready_timeout_ms
            ));
            let _ = child.kill();
            let _ = child.wait();
            undo_update(&exe, &exe_old, new_placed);
            relaunch(&exe, app_dir);
            cleanup();
            EXIT_READY_TIMEOUT
        }
    }
}

/// 命令行入口：`args` 为 `--apply-update` 之后的参数。
pub fn cli_entry(args: &[String]) -> i32 {
    match parse_apply_args(args) {
        Ok(opts) => run_apply(&opts),
        Err(msg) => {
            eprintln!("{msg}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parse_full_args_with_defaults() {
        let opts = parse_apply_args(&strings(&[
            "--app-dir",
            "C:\\app",
            "--staging",
            "C:\\app\\update\\staging",
            "--parent-pid",
            "4321",
            "--version",
            "2.16.9",
        ]))
        .unwrap();
        assert_eq!(opts.app_dir, PathBuf::from("C:\\app"));
        assert_eq!(opts.staging, PathBuf::from("C:\\app\\update\\staging"));
        assert_eq!(opts.parent_pid, 4321);
        assert_eq!(opts.version, "2.16.9");
        assert_eq!(opts.exe_name, EXE_NAME);
        assert_eq!(opts.ready_timeout_ms, READY_TIMEOUT_MS);
        assert_eq!(opts.ready_poll_ms, READY_POLL_MS);
    }

    #[test]
    fn parse_optional_timeouts_and_exe_name() {
        let opts = parse_apply_args(&strings(&[
            "--app-dir",
            "d",
            "--staging",
            "s",
            "--parent-pid",
            "1",
            "--version",
            "v",
            "--exe-name",
            "Other.exe",
            "--ready-timeout-ms",
            "800",
            "--ready-poll-ms",
            "25",
        ]))
        .unwrap();
        assert_eq!(opts.exe_name, "Other.exe");
        assert_eq!(opts.ready_timeout_ms, 800);
        assert_eq!(opts.ready_poll_ms, 25);
    }

    #[test]
    fn parse_missing_required_and_bad_values_rejected() {
        assert!(parse_apply_args(&strings(&[])).is_err());
        let missing_staging = strings(&["--app-dir", "a", "--parent-pid", "1", "--version", "v"]);
        assert!(parse_apply_args(&missing_staging).unwrap_err().contains("--staging"));
        let bad_pid = strings(&["--app-dir", "a", "--staging", "s", "--parent-pid", "x", "--version", "v"]);
        assert!(parse_apply_args(&bad_pid).unwrap_err().contains("parent-pid"));
        let bad_timeout = strings(&[
            "--app-dir",
            "a",
            "--staging",
            "s",
            "--parent-pid",
            "1",
            "--version",
            "v",
            "--ready-timeout-ms",
            "0",
        ]);
        assert!(parse_apply_args(&bad_timeout).is_err());
        let unknown = strings(&["--nope"]);
        assert!(parse_apply_args(&unknown).unwrap_err().contains("未知参数"));
    }
}
