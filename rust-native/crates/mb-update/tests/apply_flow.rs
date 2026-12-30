//! 沙箱验收：用假 exe 走真实替换流程，验证 exit 0 / 7 / 8 三路径与失败回滚。
//!
//! 假 exe 由 rustc 在临时目录现场编译：
//! - ready：收到 `--update-ready <握手文件>` 后写握手文件（模拟新版就绪）；
//! - crash：启动即 exit 1（模拟新版启动后立即退出 → 替换器 exit 7）；
//! - hang：长睡不发握手（模拟新版卡死 → 替换器超时回滚 exit 8）；
//! - old：什么都不做的旧版 exe。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

const HELPER_BIN: &str = env!("CARGO_BIN_EXE_mb-apply");

const FAKE_OLD: &str = "fn main() {}\n";

const FAKE_READY: &str = r#"fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--update-ready") {
        if let Some(p) = args.get(i + 1) {
            let tmp = format!("{p}.tmp");
            let _ = std::fs::write(&tmp, "{\"version\":\"fake\"}");
            let _ = std::fs::rename(&tmp, p);
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(400));
}
"#;

const FAKE_CRASH: &str = "fn main() { std::process::exit(1); }\n";
const FAKE_HANG: &str = "fn main() { std::thread::sleep(std::time::Duration::from_secs(60)); }\n";

fn find_rustc() -> PathBuf {
    if let Ok(p) = std::env::var("RUSTC") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    if Command::new("rustc").arg("--version").output().is_ok() {
        return PathBuf::from("rustc");
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(home).join(".cargo").join("bin").join("rustc.exe");
        if p.is_file() {
            return p;
        }
    }
    if let Ok(cargo_home) = std::env::var("CARGO_HOME") {
        let p = PathBuf::from(cargo_home).join("bin").join("rustc.exe");
        if p.is_file() {
            return p;
        }
    }
    panic!("找不到 rustc：无法编译假 exe 夹具");
}

fn unique_sandbox(tag: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("mb-apply-{tag}-{}-{stamp}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn compile_fake(dir: &Path, name: &str, source: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let src = dir.join(format!("{name}.rs"));
    fs::write(&src, source).unwrap();
    let out = dir.join(format!("{name}.exe"));
    let status = Command::new(find_rustc())
        .arg("--edition=2021")
        .arg("-O")
        .arg(&src)
        .arg("-o")
        .arg(&out)
        .status()
        .expect("rustc 启动失败");
    assert!(status.success(), "假 exe 编译失败：{name}");
    out
}

struct Sandbox {
    root: PathBuf,
    tools: PathBuf,
    app_dir: PathBuf,
    staging: PathBuf,
}

impl Sandbox {
    fn new(tag: &str) -> Self {
        let root = unique_sandbox(tag);
        let tools = root.join("tools");
        let app_dir = root.join("app");
        let staging = app_dir.join("update").join("staging");
        fs::create_dir_all(&tools).unwrap();
        fs::create_dir_all(&app_dir).unwrap();
        fs::create_dir_all(&staging).unwrap();
        Self {
            root,
            tools,
            app_dir,
            staging,
        }
    }

    fn app_exe(&self) -> PathBuf {
        self.app_dir.join("MonitorBrightness.exe")
    }

    fn app_exe_old(&self) -> PathBuf {
        self.app_dir.join("MonitorBrightness.exe.old")
    }

    fn ready_file(&self) -> PathBuf {
        self.app_dir.join("update").join("update-ready.flag")
    }

    fn apply_log(&self) -> String {
        fs::read_to_string(self.app_dir.join("update").join("apply.log")).unwrap_or_default()
    }

    /// 旧版 exe 就位（真 exe 的替身：空程序，被重新拉起也立即退出）。
    fn place_old(&self) -> Vec<u8> {
        let old = compile_fake(&self.tools, "old", FAKE_OLD);
        let bytes = fs::read(&old).unwrap();
        fs::write(self.app_exe(), &bytes).unwrap();
        bytes
    }

    /// 暂存目录放新 exe，返回其字节。
    fn place_new(&self, name: &str, source: &str) -> Vec<u8> {
        let new = compile_fake(&self.tools, name, source);
        let bytes = fs::read(&new).unwrap();
        fs::write(self.staging.join("MonitorBrightness.exe"), &bytes).unwrap();
        bytes
    }

    /// 起一个马上退出的真实进程充当「旧进程」，拿到它的 PID 交给替换器。
    fn spawn_dying_parent(&self) -> Child {
        Command::new(self.app_exe()).spawn().expect("旧进程替身启动失败")
    }

    fn run_helper(&self, parent_pid: u32, timeout_ms: u32, poll_ms: u32) -> std::process::Output {
        Command::new(HELPER_BIN)
            .arg("--apply-update")
            .arg("--app-dir")
            .arg(&self.app_dir)
            .arg("--staging")
            .arg(&self.staging)
            .arg("--parent-pid")
            .arg(parent_pid.to_string())
            .arg("--version")
            .arg("2.16.9")
            .arg("--ready-timeout-ms")
            .arg(timeout_ms.to_string())
            .arg("--ready-poll-ms")
            .arg(poll_ms.to_string())
            .output()
            .expect("替换器启动失败")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn ready_path_exits_0_and_keeps_new_exe() {
    let sb = Sandbox::new("ready");
    let old_bytes = sb.place_old();
    let new_bytes = sb.place_new("ready", FAKE_READY);
    assert_ne!(old_bytes, new_bytes);

    let mut parent = sb.spawn_dying_parent();
    let out = sb.run_helper(parent.id(), 5000, 50);
    let _ = parent.wait();

    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read(sb.app_exe()).unwrap(), new_bytes, "新 exe 应就位");
    assert!(!sb.app_exe_old().exists(), "成功后应清掉 .old");
    assert!(!sb.staging.exists(), "成功后应清掉暂存目录");
    assert!(!sb.ready_file().exists(), "成功后应清掉握手文件");
    let log = sb.apply_log();
    assert!(log.contains("开始更新到 2.16.9"), "log={log}");
    assert!(log.contains("更新完成：2.16.9，新进程 PID"), "log={log}");
    // 等假新版自然退出，避免测试结束后残留进程
    sleep(Duration::from_millis(600));
}

#[test]
fn new_exe_exited_before_ready_exits_7_and_rolls_back() {
    let sb = Sandbox::new("exited");
    let old_bytes = sb.place_old();
    let _new_bytes = sb.place_new("crash", FAKE_CRASH);

    let mut parent = sb.spawn_dying_parent();
    let out = sb.run_helper(parent.id(), 5000, 50);
    let _ = parent.wait();

    assert_eq!(out.status.code(), Some(7));
    assert_eq!(fs::read(sb.app_exe()).unwrap(), old_bytes, "失败后旧 exe 必须恢复");
    assert!(!sb.app_exe_old().exists(), "回滚后不应残留 .old");
    assert!(!sb.staging.exists(), "失败路径也要清暂存");
    assert!(!sb.ready_file().exists());
    let log = sb.apply_log();
    assert!(log.contains("新版本启动后立即退出（ExitCode=1），回滚"), "log={log}");
    // 回滚会重新拉起旧 exe（空程序立即退出），等它收尾
    sleep(Duration::from_millis(300));
}

#[test]
fn ready_timeout_exits_8_and_rolls_back() {
    let sb = Sandbox::new("timeout");
    let old_bytes = sb.place_old();
    let _new_bytes = sb.place_new("hang", FAKE_HANG);

    let mut parent = sb.spawn_dying_parent();
    let started = Instant::now();
    let out = sb.run_helper(parent.id(), 700, 50);
    let elapsed = started.elapsed();
    let _ = parent.wait();

    assert_eq!(out.status.code(), Some(8));
    assert!(
        elapsed < Duration::from_secs(10),
        "握手超时应按配置的超时时间结束，而不是等假 exe 睡完：{elapsed:?}"
    );
    assert_eq!(fs::read(sb.app_exe()).unwrap(), old_bytes, "超时后旧 exe 必须恢复");
    assert!(!sb.app_exe_old().exists(), "回滚后不应残留 .old");
    assert!(!sb.staging.exists());
    assert!(!sb.ready_file().exists());
    let log = sb.apply_log();
    assert!(log.contains("新版本 700 毫秒内未发出就绪信号，回滚"), "log={log}");
    sleep(Duration::from_millis(300));
}

#[test]
fn launch_copies_self_to_apply_exe_and_runs_helper() {
    let sb = Sandbox::new("launch");
    sb.place_old();
    let new_bytes = sb.place_new("ready", FAKE_READY);

    let mut parent = sb.spawn_dying_parent();
    let helper = mb_update::apply::launch(
        &sb.app_dir,
        &sb.staging,
        parent.id(),
        "2.16.9",
        Path::new(HELPER_BIN),
    )
    .expect("拉起替换器失败");
    let _ = parent.wait();

    assert_eq!(helper, sb.app_dir.join("update").join("apply.exe"));
    assert!(helper.is_file(), "helper 应已自复制到 update\\apply.exe");

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut swapped = false;
    while Instant::now() < deadline {
        if fs::read(sb.app_exe()).map(|b| b == new_bytes).unwrap_or(false)
            && sb.apply_log().contains("更新完成：2.16.9")
        {
            swapped = true;
            break;
        }
        sleep(Duration::from_millis(100));
    }
    assert!(swapped, "helper 未在限时内完成换版，log={}", sb.apply_log());
    assert!(!sb.app_exe_old().exists());
    sleep(Duration::from_millis(600));
}
