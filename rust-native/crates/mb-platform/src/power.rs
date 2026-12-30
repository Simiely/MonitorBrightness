//! 系统电源状态：不息屏开关（阻止系统休眠与显示器自动关闭）。

use windows::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, EXECUTION_STATE,
};

/// 开启/关闭「不息屏」。
///
/// 语义与 Windows `SetThreadExecutionState` 一致：按线程生效，`on = true` 时持续阻止
/// 系统空闲休眠与显示器关闭；`on = false` 恢复系统默认电源策略。状态随主线程退出自动清除。
/// 返回是否被系统接受。
pub fn set_keep_awake(on: bool) -> bool {
    let flags = if on {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    // SAFETY: 仅调用系统 API 设置当前线程的执行状态，无指针与所有权风险。
    unsafe { SetThreadExecutionState(flags) != EXECUTION_STATE(0) }
}
