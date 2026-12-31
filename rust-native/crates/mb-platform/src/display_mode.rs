//! 显示模式（从 hw/display_mode.py 等价迁移）。
//!
//! 用 GDI 的 EnumDisplaySettingsW / ChangeDisplaySettingsExW 枚举与写回某块屏的分辨率/刷新率。
//! 只负责“模式”，不碰拓扑、不碰位置（拓扑由 CCD 模块独占）。

use std::collections::BTreeSet;
use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplaySettingsW, CDS_TYPE, DEVMODEW, DEVMODE_FIELD_FLAGS,
    ENUM_DISPLAY_SETTINGS_MODE,
};

/// 查询当前显示模式（传给 EnumDisplaySettingsW 的索引）。
pub const ENUM_CURRENT_SETTINGS: u32 = 0xFFFF_FFFF;
/// 写注册表（ChangeDisplaySettingsExW 标志）。
pub const CDS_UPDATEREGISTRY: u32 = 0x0000_0001;

/// 分辨率宽字段。
pub const DM_PELSWIDTH: u32 = 0x0008_0000;
/// 分辨率高字段。
pub const DM_PELSHEIGHT: u32 = 0x0010_0000;
/// 刷新率字段。
pub const DM_DISPLAYFREQUENCY: u32 = 0x0040_0000;

/// Windows `DISP_CHANGE` 返回码 -> 中文说明（与 Python `_DISP_CHANGE_TEXT` 一致）。
pub fn disp_change_text(rc: i32) -> &'static str {
    match rc {
        -6 => "双屏（克隆）模式下不支持该设置",
        -5 => "参数不合法",
        -4 => "标志位不合法",
        -3 => "已写入，但注册表未更新",
        -2 => "不支持该显示模式",
        -1 => "显示模式切换失败（驱动拒绝或模式不可用）",
        0 => "成功",
        1 => "重启后生效",
        2 => "驱动不支持该模式",
        3 => "写注册表失败",
        4 => "模式无效",
        5 => "需要不同的显示模式",
        6 => "驱动内部失败",
        _ => "未知原因",
    }
}

/// `DISPLAY1` -> `\\.\DISPLAY1`（GDI 接口要求完整设备名）。
///
/// DDC 枚举返回裸名、CCD 返回带前缀的名；两者都接受，幂等。
pub fn dev_name(dev: &str) -> String {
    if dev.is_empty() {
        return String::new();
    }
    if dev.starts_with("\\\\.\\") || dev.starts_with("\\\\?\\") {
        dev.to_string()
    } else {
        format!("\\\\.\\{dev}")
    }
}

/// 把原始枚举结果去重、过滤宽高为 0 的项，并按 (面积, 刷新率) 升序排序。
///
/// 等价 Python `sorted(set(...), key=lambda m: (m[0] * m[1], m[2]))`。
pub fn normalize_modes<I>(modes: I) -> Vec<(u32, u32, u32)>
where
    I: IntoIterator<Item = (u32, u32, u32)>,
{
    let unique: BTreeSet<(u32, u32, u32)> = modes
        .into_iter()
        .filter(|(w, h, _)| *w != 0 && *h != 0)
        .collect();
    let mut out: Vec<(u32, u32, u32)> = unique.into_iter().collect();
    out.sort_by_key(|m| (u64::from(m.0) * u64::from(m.1), m.2));
    out
}

/// 从已枚举的模式里筛出指定分辨率支持的刷新率（去重升序，跳过 0 Hz）。
pub fn refresh_rates_for(modes: &[(u32, u32, u32)], width: u32, height: u32) -> Vec<u32> {
    let rates: BTreeSet<u32> = modes
        .iter()
        .filter(|m| m.0 == width && m.1 == height && m.2 > 0)
        .map(|m| m.2)
        .collect();
    rates.into_iter().collect()
}

/// 系统拒绝分辨率时的错误文案（与 Python 一致）。
pub fn reject_mode_message(rc: i32) -> String {
    format!("系统拒绝该模式：{}（rc={rc}）", disp_change_text(rc))
}

/// 系统拒绝刷新率时的错误文案（与 Python 一致）。
pub fn reject_refresh_message(rc: i32) -> String {
    format!("系统拒绝该刷新率：{}（rc={rc}）", disp_change_text(rc))
}

/// UI 展示用：`2560×1440 @60`（hz 为 0 时不显示刷新率）。
pub fn mode_label(w: u32, h: u32, hz: u32) -> String {
    if hz != 0 {
        format!("{w}×{h} @{hz}")
    } else {
        format!("{w}×{h}")
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 枚举一个模式槽位（返回原始 DEVMODE）。
fn enum_mode(dev_wide: &[u16], mode_num: u32) -> Option<DEVMODEW> {
    let mut dm = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: dev_wide 为 NUL 结尾的设备名；dm 为有效可写结构且 dmSize 已填。
    let ok = unsafe {
        EnumDisplaySettingsW(
            PCWSTR(dev_wide.as_ptr()),
            ENUM_DISPLAY_SETTINGS_MODE(mode_num),
            &mut dm,
        )
    };
    if ok.as_bool() {
        Some(dm)
    } else {
        None
    }
}

/// 应用一个 DEVMODE，返回 DISP_CHANGE 原始返回码。
fn apply_mode(dev_wide: &[u16], dm: &DEVMODEW) -> i32 {
    // SAFETY: dev_wide 为 NUL 结尾设备名；dm 为有效 DEVMODEW；hwnd/额外参数传 NULL。
    let rc = unsafe {
        ChangeDisplaySettingsExW(
            PCWSTR(dev_wide.as_ptr()),
            Some(dm as *const DEVMODEW),
            None,
            CDS_TYPE(CDS_UPDATEREGISTRY),
            None,
        )
    };
    rc.0
}

/// 某块屏支持的 [(宽, 高, 刷新率)]，去重并按面积/刷新率排序。
///
/// `dev` 可以是裸名或带 `\\.\` 前缀；枚举失败返回 []。
pub fn list_modes(dev: &str) -> Vec<(u32, u32, u32)> {
    let dev = dev_name(dev);
    if dev.is_empty() {
        return Vec::new();
    }
    let wide = to_wide(&dev);
    let mut raw = Vec::new();
    let mut i = 0u32;
    while let Some(dm) = enum_mode(&wide, i) {
        raw.push((dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency));
        i += 1;
    }
    normalize_modes(raw)
}

/// 当前模式 (宽, 高, 刷新率)；读不到返回 None。未激活的屏也能读到上次的值。
pub fn current_mode(dev: &str) -> Option<(u32, u32, u32)> {
    let dev = dev_name(dev);
    if dev.is_empty() {
        return None;
    }
    let wide = to_wide(&dev);
    let dm = enum_mode(&wide, ENUM_CURRENT_SETTINGS)?;
    Some((dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency))
}

/// 把某块屏切到指定模式；返回 (ok, 说明)。
///
/// 只改宽高（hz>0 时再改刷新率）三项，其余字段沿用当前值（位深、方向都不动）。
/// `hz` 传 0 表示不改刷新率（等价 Python 的默认参数 hz=0）。
pub fn set_mode(dev: &str, width: i32, height: i32, hz: i32) -> (bool, String) {
    let dev = dev_name(dev);
    if dev.is_empty() {
        return (false, "没有设备名，无法设置分辨率".to_string());
    }
    if width <= 0 || height <= 0 {
        return (false, "分辨率参数不合法".to_string());
    }
    let wide = to_wide(&dev);
    let Some(mut dm) = enum_mode(&wide, ENUM_CURRENT_SETTINGS) else {
        return (false, "读不到当前显示模式".to_string());
    };
    dm.dmPelsWidth = width as u32;
    dm.dmPelsHeight = height as u32;
    let mut fields = DM_PELSWIDTH | DM_PELSHEIGHT;
    if hz > 0 {
        dm.dmDisplayFrequency = hz as u32;
        fields |= DM_DISPLAYFREQUENCY;
    }
    dm.dmFields = DEVMODE_FIELD_FLAGS(fields);
    let rc = apply_mode(&wide, &dm);
    if rc == 0 {
        (true, String::new())
    } else {
        (false, reject_mode_message(rc))
    }
}

/// 某块屏在指定分辨率下支持的刷新率（去重升序）。
///
/// 不传宽高（或传 0）就用当前模式的分辨率；读不到当前模式返回 []。
pub fn list_refresh_rates(dev: &str, width: Option<u32>, height: Option<u32>) -> Vec<u32> {
    let dev = dev_name(dev);
    if dev.is_empty() {
        return Vec::new();
    }
    let (width, height) = match (width, height) {
        (Some(w), Some(h)) if w != 0 && h != 0 => (w, h),
        _ => match current_mode(&dev) {
            Some((w, h, _)) => (w, h),
            None => return Vec::new(),
        },
    };
    refresh_rates_for(&list_modes(&dev), width, height)
}

/// 只改刷新率、不动分辨率；返回 (ok, 说明, 实际 Hz)。
///
/// - 必须命中枚举出的档位（先枚举再写）；
/// - 只写 DM_DISPLAYFREQUENCY，其余字段沿用当前 DEVMODE；
/// - 个别驱动要求同时带宽高，失败后用当前宽高重试一次（分辨率不变）；
/// - 写完回读，返回系统实际生效的值；回读与请求不一致时在说明里点明。
pub fn set_refresh(dev: &str, hz: i32) -> (bool, String, u32) {
    let dev = dev_name(dev);
    if dev.is_empty() {
        return (false, "没有设备名，无法设置刷新率".to_string(), 0);
    }
    if hz <= 0 {
        return (false, "刷新率参数不合法".to_string(), 0);
    }
    let hz = hz as u32;
    let Some((width, height, old_hz)) = current_mode(&dev) else {
        return (false, "读不到当前显示模式".to_string(), 0);
    };
    let rates = list_refresh_rates(&dev, Some(width), Some(height));
    if rates.is_empty() {
        return (
            false,
            format!("读不到 {width}×{height} 支持的刷新率"),
            old_hz,
        );
    }
    if !rates.contains(&hz) {
        let options = rates
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join("/");
        return (
            false,
            format!("该分辨率不支持 {hz} Hz（可选：{options}）"),
            old_hz,
        );
    }
    if old_hz == hz {
        return (true, String::new(), old_hz);
    }
    let wide = to_wide(&dev);
    let Some(mut dm) = enum_mode(&wide, ENUM_CURRENT_SETTINGS) else {
        return (false, "读不到当前显示模式".to_string(), 0);
    };
    dm.dmDisplayFrequency = hz;
    dm.dmFields = DEVMODE_FIELD_FLAGS(DM_DISPLAYFREQUENCY);
    let mut rc = apply_mode(&wide, &dm);
    if rc != 0 {
        // 重试：重新取当前 DEVMODE，补上当前宽高（分辨率本身不变）。
        let Some(mut retry) = enum_mode(&wide, ENUM_CURRENT_SETTINGS) else {
            return (false, "读不到当前显示模式".to_string(), 0);
        };
        retry.dmPelsWidth = width;
        retry.dmPelsHeight = height;
        retry.dmDisplayFrequency = hz;
        retry.dmFields =
            DEVMODE_FIELD_FLAGS(DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY);
        rc = apply_mode(&wide, &retry);
    }
    if rc != 0 {
        return (false, reject_refresh_message(rc), old_hz);
    }
    let actual = current_mode(&dev).map(|m| m.2).unwrap_or(0);
    if actual != 0 && actual != hz {
        return (
            true,
            format!("系统实际生效 {actual} Hz（请求 {hz} Hz）"),
            actual,
        );
    }
    (true, String::new(), if actual != 0 { actual } else { hz })
}
