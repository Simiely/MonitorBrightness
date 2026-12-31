//! 标准控件创建与控件消息辅助。

use super::*;

// ---- 标准控件创建 -----------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn create_control_raw(
    parent: Hwnd,
    class: &str,
    text: &str,
    style: u32,
    ex_style: u32,
    id: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    let class_w = wide(class);
    let text_w = wide(text);
    let parent_hwnd = hwnd_hwnd(parent);
    let dpi = dpi_of(parent).max(96);
    let sx = scale(dpi, x);
    let sy = scale(dpi, y);
    let sw = scale(dpi, w);
    let sh = scale(dpi, h);
    unsafe {
        let module = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let instance = HINSTANCE(module.0);
        let ctrl = CreateWindowExW(
            windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(ex_style),
            PCWSTR(class_w.as_ptr()),
            PCWSTR(text_w.as_ptr()),
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(style),
            sx,
            sy,
            sw,
            sh,
            Some(parent_hwnd),
            Some(windows::Win32::UI::WindowsAndMessaging::HMENU(
                id as isize as *mut c_void,
            )),
            Some(instance),
            None,
        )
        .map_err(|e| format!("创建控件 {class} 失败：{e}"))?;
        let h = ctrl.0 as isize;
        apply_font(h, dpi);
        theme_control(h);
        Ok(h)
    }
}

/// 标签（static）。
pub fn label(
    parent: Hwnd,
    id: u32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    create_control_raw(parent, "STATIC", text, S_CHILD_VISIBLE, 0, id, x, y, w, h)
}

/// 普通按钮（BS_PUSHBUTTON）。
pub fn button(
    parent: Hwnd,
    id: u32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    create_control_raw(
        parent,
        "BUTTON",
        text,
        S_CHILD_VISIBLE | S_TABSTOP,
        0,
        id,
        x,
        y,
        w,
        h,
    )
}

/// 复选框（BS_AUTOCHECKBOX）。
pub fn checkbox(
    parent: Hwnd,
    id: u32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    create_control_raw(
        parent,
        "BUTTON",
        text,
        S_CHILD_VISIBLE | S_TABSTOP | 0x0000_0003,
        0,
        id,
        x,
        y,
        w,
        h,
    )
}

/// 单行编辑框（ES_AUTOHSCROLL）。
pub fn edit(
    parent: Hwnd,
    id: u32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    create_control_raw(
        parent,
        "EDIT",
        text,
        S_CHILD_VISIBLE | S_TABSTOP | 0x0000_0080,
        S_EX_CLIENTEDGE,
        id,
        x,
        y,
        w,
        h,
    )
}

/// 无系统边框的单行编辑框（配合自绘圆角输入框使用）。
pub fn edit_flat(
    parent: Hwnd,
    id: u32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Hwnd, String> {
    let ctrl = create_control_raw(
        parent,
        "EDIT",
        text,
        S_CHILD_VISIBLE | S_TABSTOP | 0x0000_0080,
        0,
        id,
        x,
        y,
        w,
        h,
    )?;
    const EM_SETMARGINS: u32 = 0x00D3;
    let dpi = dpi_of(parent).max(96);
    let m = scale(dpi, 4) as isize;
    unsafe {
        SendMessageW(
            hwnd_hwnd(ctrl),
            EM_SETMARGINS,
            Some(WPARAM(0x3)),
            Some(LPARAM((m << 16) | m)),
        );
    }
    Ok(ctrl)
}

// ---- 控件消息辅助 -----------------------------------------------------------

pub fn get_text(hwnd: Hwnd) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd_hwnd(hwnd));
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd_hwnd(hwnd), &mut buf);
        wide_to_string(&buf[..n as usize])
    }
}

pub fn set_focus(hwnd: Hwnd) {
    unsafe {
        let _ = SetFocus(Some(hwnd_hwnd(hwnd)));
    }
}

// ---- 列表框 ----------------------------------------------------------------

// ---- 下拉框 ----------------------------------------------------------------

// ---- 复选框 / 滑块 ----------------------------------------------------------

