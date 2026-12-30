#![forbid(unsafe_code)]

//! 原生更新替换器与就绪握手：等价迁移 Python 版 `core/updater.py` 的 apply 脚本语义。
//!
//! - [`ready`]：新版本启动后写就绪握手文件；替换器按 ready / 进程退出 / 超时三路判定。
//! - [`apply`]：本进程退出后由替身 helper（`update\apply.exe`）换 exe、启动新版、失败回滚。

pub mod apply;
pub mod manifest;
pub mod online;
pub mod ready;
pub mod sha256;
