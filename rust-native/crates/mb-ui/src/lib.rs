#![forbid(unsafe_code)]

//! 原生 Win32 界面（场景台）：主窗口、模态对话框、托盘与计划任务入口。
//! 视图层全部通过 `mb_platform::paint` 的 GDI 原语自绘。

pub mod app;
pub mod cli;
pub mod dialogs;
pub mod kit;
pub mod ops;
pub mod present;
pub mod theme;

use mb_platform::paint::Canvas;
use mb_platform::ui::Hwnd;

/// 业务层自绘入口（等价于 `mb_platform::paint::begin_paint`）。
pub fn begin_paint(hwnd: Hwnd) -> Option<Canvas> {
    mb_platform::paint::begin_paint(hwnd)
}

/// 进程入口：有已知命令行参数走无界面分支，否则启动 GUI。
pub fn run_gui() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        if let Some(code) = cli::run(&args) {
            return code;
        }
    }
    app::run()
}
