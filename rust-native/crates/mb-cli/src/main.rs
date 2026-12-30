use std::io::Write;
use std::process::ExitCode;

use mb_cli::run_with;
use mb_config::ConfigStore;
use mb_service::UnsupportedHardware;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let store = ConfigStore::default_store();
    let mut hw = UnsupportedHardware;
    let now = mb_platform::local_now();
    let res = run_with(&args, &store, &mut hw, now.minute_of_day(), now.weekday);
    if !res.out.is_empty() {
        let _ = std::io::stdout().write_all(res.out.as_bytes());
    }
    if !res.err.is_empty() {
        let _ = std::io::stderr().write_all(res.err.as_bytes());
    }
    ExitCode::from(res.code.clamp(0, 255) as u8)
}
