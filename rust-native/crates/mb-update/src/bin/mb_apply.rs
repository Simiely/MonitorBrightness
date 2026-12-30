//! 替换器 helper 的独立入口（供沙箱验收测试直接拉起；生产由 MonitorBrightness.exe 自复制为
//! `update\apply.exe` 后以 `--apply-update` 进入同一套逻辑）。

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--apply-update") {
        args.remove(0);
    }
    let code = mb_update::apply::cli_entry(&args);
    std::process::exit(code);
}
