#![windows_subsystem = "windows"]

fn main() {
    let code = mb_ui::run_gui();
    std::process::exit(code);
}
