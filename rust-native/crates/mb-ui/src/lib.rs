#![forbid(unsafe_code)]

//! 原生 Win32 界面（场景台）：主窗口、模态对话框、托盘与计划任务入口。
//! 视图层全部通过 `mb_platform::paint` 的 GDI 原语自绘。

pub mod app;
pub mod cli;
pub mod dialogs;
pub mod kit;
pub mod menu;
pub mod msgbox;
pub mod ops;
pub mod present;
pub mod theme;

use mb_platform::paint::Canvas;
use mb_platform::ui::Hwnd;

/// 业务层自绘入口（等价于 `mb_platform::paint::begin_paint`）。
pub fn begin_paint(hwnd: Hwnd) -> Option<Canvas> {
    mb_platform::paint::begin_paint(hwnd)
}

/// 进程入口：先摘掉 `--update-ready <握手文件>` 私有参数；其余参数交给 [`cli::dispatch`]：
/// 已知命令走无界面分支，空参数或 `--minimized` 启动 GUI，未知参数打印用法并以退出码 2 结束。
pub fn run_gui() -> i32 {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let (ready_file, args) = mb_update::ready::extract_ready_arg(&raw);
    match cli::dispatch(&args) {
        cli::Invocation::Exit(code) => code,
        cli::Invocation::Gui => app::run(&ready_file),
        cli::Invocation::Unknown(arg) => {
            eprintln!("未知参数：{arg}");
            eprintln!("{}", cli::USAGE);
            2
        }
    }
}
