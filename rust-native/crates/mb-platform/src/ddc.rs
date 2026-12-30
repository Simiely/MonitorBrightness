//! DDC/CI 原语（从 hw/ddc.py 等价迁移）。
//!
//! 只做枚举 / 能力串 / 亮度读写 / 只读探测；不碰配置策略、不碰拓扑、不碰界面。
//! 合同边界：只写 VCP 0x10（亮度），0x60 / 0xD6 仅只读探测，绝不写面板电源。

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::mem::size_of;
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::core::{BOOL, PCWSTR};
use windows::Win32::Devices::Display::{
    CapabilitiesRequestAndCapabilitiesReply, DestroyPhysicalMonitor, GetCapabilitiesStringLength,
    GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
    GetVCPFeatureAndVCPFeatureReply, SetVCPFeature, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{HANDLE, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, DISPLAY_DEVICEW, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// 未检测到可用的 DDC/CI 显示器时的提示（与 Python 版逐字一致）。
pub const NO_MONITOR_MSG: &str = "未检测到支持 DDC/CI 的显示器。\n请确认：\n1. 显示器 OSD 菜单已开启 DDC/CI\n2. 使用 HDMI / DP / DVI 直连（避免 KVM / USB 转接）";

// VCP 特性码
/// 亮度（唯一允许写的 VCP 特性）。
pub const VCP_BRIGHTNESS: u8 = 0x10;
/// 输入源（仅只读探测）。
pub const VCP_INPUT_SOURCE: u8 = 0x60;
/// 电源模式（仅只读探测，不写）。
pub const VCP_POWER_MODE: u8 = 0xD6;

// 0xD6 电源模式取值（MCCS 标准）
pub const POWER_ON: u32 = 1;
pub const POWER_STANDBY: u32 = 2;
pub const POWER_SUSPEND: u32 = 3;
pub const POWER_SOFT_OFF: u32 = 4;
pub const POWER_OFF: u32 = 5;

/// 序号越界错误文案（与 Python 版一致）。
pub const ERR_INDEX_OUT_OF_RANGE: &str = "序号超出范围";
/// 写亮度失败文案（与 Python 版一致）。
pub const ERR_WRITE_FAILED: &str = "写入失败（显示器未响应 DDC/CI）";
/// 读亮度失败文案（与 Python 版一致）。
pub const ERR_READ_FAILED: &str = "读取失败";

/// 批量操作里的错误列表：`(显示器序号, 中文错误说明)`。
pub type ErrList = Vec<(u32, String)>;
/// 批量设亮度返回值：`(成功序号, 错误列表)`。
pub type BatchSetResult = (Vec<u32>, ErrList);
/// 批量读亮度返回值：`(序号 -> 亮度 或 None, 错误列表)`。
pub type BrightnessValues = BTreeMap<u32, Option<u32>>;
/// `set_brightness_many` / `get_brightness_many` 的返回类型（无显示器时 Err 为 NO_MONITOR_MSG）。
pub type BatchResult<T> = Result<T, String>;

/// 0xD6 电源模式取值 -> 中文标签（等价 Python 的 `POWER_LABEL` 字典）。
pub fn power_label(power: u32) -> Option<&'static str> {
    match power {
        POWER_ON => Some("开"),
        POWER_STANDBY => Some("待机"),
        POWER_SUSPEND => Some("挂起"),
        POWER_SOFT_OFF => Some("软关"),
        POWER_OFF => Some("硬关"),
        _ => None,
    }
}

/// 一个物理显示器目标。`handle` 由本结构独占，`Drop` 时销毁，保证不泄漏 DDC 句柄。
#[derive(Debug)]
pub struct Target {
    /// 枚举序号（界面行号 = 下标 = index）。
    pub index: u32,
    /// 短设备名，如 `DISPLAY1`。
    pub dev: String,
    /// 当前桌面分辨率宽度。
    pub w: i32,
    /// 当前桌面分辨率高度。
    pub h: i32,
    /// 是否主显示器。
    pub primary: bool,
    /// 物理显示器描述（PHYSICAL_MONITOR 自带）。
    pub desc: String,
    /// dxva2 物理显示器句柄，仅本模块内部使用。
    handle: HANDLE,
}

impl Drop for Target {
    fn drop(&mut self) {
        // SAFETY: handle 来自 GetPhysicalMonitorsFromHMONITOR，由 Target 独占且只在此处销毁一次。
        unsafe {
            let _ = DestroyPhysicalMonitor(self.handle);
        }
    }
}

/// 探测结果：每台显示器现在亮着还是灭着，并带上判断依据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeState {
    pub index: u32,
    pub dev: String,
    /// 0xD6 电源模式原始值；读不到为 None。
    pub power: Option<u32>,
    /// 0x10 亮度换算成 0-100；读不到为 None。
    pub brightness: Option<u32>,
    /// `on` / `off` / `unknown`。
    pub state: &'static str,
    /// 判断依据（中文说明）。
    pub why: String,
}

struct MonitorEnumState {
    monitors: Vec<(HMONITOR, MONITORINFOEXW)>,
}

unsafe extern "system" fn monitor_enum_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _lprect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    // SAFETY: lparam 来自 enumerate_targets 栈上 MonitorEnumState 的裸指针，枚举期间始终有效。
    let state = &mut *(lparam.0 as *mut MonitorEnumState);
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // GetMonitorInfoW 接受 MONITORINFOEXW（MONITORINFO 是它的首字段）。
    if GetMonitorInfoW(hmonitor, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
        state.monitors.push((hmonitor, mi));
    }
    BOOL(1)
}

fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 枚举显示器 —— 全程序唯一的枚举源。
///
/// 返回顺序即 EnumDisplayMonitors 顺序（界面行号 = 下标 = index）。
/// 一台物理屏同时插了 DP 与 HDMI 时会出现两条指向同一面板的记录（Windows 为每个输出各建一个
/// HMONITOR），调用方做电源/拓扑操作时必须按输出区分。
pub fn enumerate_targets() -> Vec<Target> {
    let mut state = MonitorEnumState {
        monitors: Vec::new(),
    };
    // SAFETY: 回调只在本次同步调用期间执行，lparam 指向栈上 state。
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(monitor_enum_proc),
            LPARAM((&mut state as *mut MonitorEnumState) as isize),
        );
    }

    let mut targets = Vec::new();
    for (hmon, mi) in &state.monitors {
        let hmon = *hmon;
        let rc = mi.monitorInfo.rcMonitor;
        let device = wide_to_string(&mi.szDevice);
        // 等价 Python：str(szDevice).split("\\")[-1] or str(szDevice)
        let short = device.rsplit('\\').next().unwrap_or("");
        let dev = if short.is_empty() {
            device.clone()
        } else {
            short.to_string()
        };
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        let primary = (mi.monitorInfo.dwFlags & 1) != 0;

        let mut count = 0u32;
        // SAFETY: count 为有效可写指针；失败时直接跳过该 HMONITOR。
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count) }.is_err() {
            continue;
        }
        if count == 0 {
            continue;
        }
        let mut monitors: Vec<PHYSICAL_MONITOR> = (0..count)
            .map(|_| PHYSICAL_MONITOR::default())
            .collect();
        // SAFETY: monitors 长度等于 count，由 dxva2 填充物理显示器句柄数组。
        if unsafe { GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors) }.is_err() {
            continue;
        }
        for p in monitors {
            let index = targets.len() as u32;
            // PHYSICAL_MONITOR 是 packed(1) 结构：按值拷出数组字段，避免创建未对齐引用。
            let desc_raw = p.szPhysicalMonitorDescription;
            targets.push(Target {
                index,
                dev: dev.clone(),
                w,
                h,
                primary,
                desc: wide_to_string(&desc_raw),
                handle: p.hPhysicalMonitor,
            });
        }
    }
    targets
}

/// 释放 enumerate_targets() 拿到的物理句柄。
///
/// Rust 版句柄已由 `Target::drop` 自动释放；此函数保留给需要显式释放的调用方（消耗所有权）。
pub fn release_targets(targets: Vec<Target>) {
    drop(targets);
}

/// 按序号挑选（等价 Python `_select`）。空 indices = 全部。
///
/// 返回（按 targets 顺序挑中的序号, 按 indices 顺序的越界错误）。
pub fn select_indices(all: &[u32], indices: &[u32]) -> (Vec<u32>, Vec<(u32, String)>) {
    if indices.is_empty() {
        return (all.to_vec(), Vec::new());
    }
    let picked: Vec<u32> = all
        .iter()
        .copied()
        .filter(|i| indices.contains(i))
        .collect();
    let bad: Vec<(u32, String)> = indices
        .iter()
        .filter(|i| !all.contains(i))
        .map(|i| (*i, ERR_INDEX_OUT_OF_RANGE.to_string()))
        .collect();
    (picked, bad)
}

/// 按序号挑选目标（等价 Python `_select`）。空 indices = 全部。
pub fn select_targets<'a>(
    targets: &'a [Target],
    indices: &[u32],
) -> (Vec<&'a Target>, Vec<(u32, String)>) {
    let all: Vec<u32> = targets.iter().map(|t| t.index).collect();
    let (picked_ids, bad) = select_indices(&all, indices);
    let picked = picked_ids
        .iter()
        .filter_map(|id| targets.iter().find(|t| t.index == *id))
        .collect();
    (picked, bad)
}

/// 读一个 VCP 特性，返回 (当前值, 最大值)；失败返回 None。
pub fn read_vcp(target: &Target, code: u8) -> Option<(u32, u32)> {
    let mut cur = 0u32;
    let mut max = 0u32;
    // SAFETY: handle 有效；cur/max 为有效可写指针；第三参数传 NULL 不关心 VCP 类型。
    let rc = unsafe {
        GetVCPFeatureAndVCPFeatureReply(target.handle, code, None, &mut cur, Some(&mut max))
    };
    if rc != 0 {
        Some((cur, max))
    } else {
        None
    }
}

/// 写一个 VCP 特性，返回是否成功。
///
/// 合同只允许写 [`VCP_BRIGHTNESS`]（0x10）；`VCP_POWER_MODE`（0xD6）等只读特性不得传入。
pub fn write_vcp(target: &Target, code: u8, value: u32) -> bool {
    // SAFETY: handle 有效；参数按 SetVCPFeature 签名传递。
    unsafe { SetVCPFeature(target.handle, code, value) != 0 }
}

/// 读 MCCS 能力串（实测约 3 秒/台，调用方应放后台线程）。失败返回 ""。
pub fn capabilities(target: &Target) -> String {
    let mut n = 0u32;
    // SAFETY: n 为有效可写指针。
    let ok = unsafe { GetCapabilitiesStringLength(target.handle, &mut n) };
    if ok == 0 || n == 0 {
        return String::new();
    }
    let len = n as usize;
    let mut buf = vec![0u8; len + 1];
    // SAFETY: buf 至少 len 字节；协议在 len 字节内写入 NUL 结尾的 ASCII 能力串。
    let ok = unsafe { CapabilitiesRequestAndCapabilitiesReply(target.handle, &mut buf[..len]) };
    if ok == 0 {
        return String::new();
    }
    // 等价 Python buf.value.decode("ascii", "replace")：截止到首个 NUL，非 ASCII 字节逐字节替换。
    let end = buf[..len].iter().position(|&b| b == 0).unwrap_or(len);
    buf[..end]
        .iter()
        .map(|&b| if b < 0x80 { b as char } else { '\u{FFFD}' })
        .collect()
}

fn uid_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn max_lum_cache() -> &'static Mutex<HashMap<String, u32>> {
    static CACHE: OnceLock<Mutex<HashMap<String, u32>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 由 EnumDisplayDevicesW 的 DeviceID 计算 8 位短哈希（sha256 十六进制前 8 位）。
///
/// 仅做稳定短键，不是安全用途；与 Python `hashlib.sha256(did.encode("utf-8")).hexdigest()[:8]` 等价。
/// DeviceID 先做首尾空白裁剪；为空时返回 ""。
pub fn uid_from_device_id(device_id: &str) -> String {
    let did = device_id.trim();
    if did.is_empty() {
        return String::new();
    }
    let digest = sha256(did.as_bytes());
    let mut out = String::with_capacity(8);
    for b in &digest[..4] {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// 拼接缓存键：`DISPLAY1#a1b2c3d4`；uid 为空时退回 `DISPLAY1`。
pub fn format_display_key(dev: &str, uid: &str) -> String {
    if uid.is_empty() {
        dev.to_string()
    } else {
        format!("{dev}#{uid}")
    }
}

fn query_display_uid(dev: &str) -> String {
    // 枚举显示器的 lpDevice 必须是适配器全名 "\\.\DISPLAY1"；内部存的是短名 "DISPLAY1"。
    let adapter = if dev.starts_with("\\\\.\\") {
        dev.to_string()
    } else {
        format!("\\\\.\\{dev}")
    };
    let wide = to_wide(&adapter);
    let mut dd = DISPLAY_DEVICEW {
        cb: size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    // SAFETY: wide 为 NUL 结尾的宽字符串；dd 为有效可写结构且 cb 已填。
    let ok = unsafe { EnumDisplayDevicesW(PCWSTR(wide.as_ptr()), 0, &mut dd, 0) };
    if !ok.as_bool() {
        return String::new();
    }
    uid_from_device_id(&wide_to_string(&dd.DeviceID))
}

/// 取该输出口对应显示器的稳定标识（8 位短哈希）；取不到返回 ""。
pub fn display_uid(dev: &str) -> String {
    if dev.is_empty() {
        return String::new();
    }
    {
        let cache = lock(uid_cache());
        if let Some(v) = cache.get(dev) {
            return v.clone();
        }
    }
    let uid = query_display_uid(dev);
    lock(uid_cache()).insert(dev.to_string(), uid.clone());
    uid
}

/// 只按设备名生成缓存键（等价 Python display_key 在取不到 uid 时的回退）。
pub fn display_key_for_dev(dev: &str) -> String {
    let uid = display_uid(dev);
    format_display_key(dev, &uid)
}

/// 缓存键：`DISPLAY1#a1b2c3d4`。取不到显示器标识时退回 `DISPLAY1`。
pub fn display_key(target: &Target) -> String {
    display_key_for_dev(&target.dev)
}

/// 从能力串里取型号（纯解析，不发 DDC 请求）。取不到返回 None。
pub fn caps_model(caps: &str) -> Option<String> {
    // 等价正则 `model\(([^)]*)\)`（忽略大小写）：取第一个能闭合的 model(...)。
    let bytes = caps.as_bytes();
    let needle = b"model(";
    let mut from = 0usize;
    while from + needle.len() <= bytes.len() {
        let idx = from
            + bytes[from..]
                .windows(needle.len())
                .position(|w| w.eq_ignore_ascii_case(needle))?;
        let body_start = idx + needle.len();
        if let Some(close_rel) = bytes[body_start..].iter().position(|&b| b == b')') {
            let inner = &caps[body_start..body_start + close_rel];
            let trimmed = inner.trim();
            return if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            };
        }
        from = idx + 1;
    }
    None
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Python `int(tok, 16)` 的等价实现：接受不带/带 0x 前缀的十六进制、可选前导 '+'。
fn parse_hex_token(tok: &str) -> Option<u32> {
    let t = tok
        .strip_prefix("0x")
        .or_else(|| tok.strip_prefix("0X"))
        .unwrap_or(tok);
    let t = t.strip_prefix('+').unwrap_or(t);
    u32::from_str_radix(t, 16).ok()
}

/// 解析能力串里声明的十六进制取值列表（等价 `\bTAG\(([^)]*)\)`，只取第一个匹配）。
fn parse_declared_values(caps: &str, tag: [u8; 2], min: u32, max: u32) -> Vec<u32> {
    let bytes = caps.as_bytes();
    let mut out = Vec::new();
    let mut from = 0usize;
    while from + 3 <= bytes.len() {
        let mut found = None;
        for i in from..=bytes.len() - 3 {
            if bytes[i].eq_ignore_ascii_case(&tag[0])
                && bytes[i + 1].eq_ignore_ascii_case(&tag[1])
                && bytes[i + 2] == b'('
                && (i == 0 || !is_word_byte(bytes[i - 1]))
            {
                found = Some(i);
                break;
            }
        }
        let Some(idx) = found else {
            break;
        };
        let body_start = idx + 3;
        let Some(close_rel) = bytes[body_start..].iter().position(|&b| b == b')') else {
            // 正则回溯：当前匹配没有右括号，继续找下一个候选。
            from = idx + 1;
            continue;
        };
        let inner = &caps[body_start..body_start + close_rel];
        for tok in inner.split_whitespace() {
            if let Some(code) = parse_hex_token(tok) {
                if (min..=max).contains(&code) {
                    out.push(code);
                }
            }
        }
        break;
    }
    out
}

/// 从能力串里取 0x60 声明支持的输入源列表（纯解析，数值是十六进制）。
pub fn caps_inputs(caps: &str) -> Vec<u32> {
    // MCCS 0x60 的有效取值区间 1..=19
    parse_declared_values(caps, *b"60", 1, 19)
}

/// 能力串里 0xD6 声明的电源模式取值（十六进制，仅作提示；未声明的值绝不盲写）。
pub fn caps_power(caps: &str) -> Vec<u32> {
    // MCCS 0xD6 只有 01~05
    parse_declared_values(caps, *b"D6", 1, 5)
}

/// 从能力串里取型号（如 'Legion R27qe Gen2'）。取不到返回 None。
///
/// 注意：能力串缓存由配置层维护，本函数只做一次实读（约 3 秒/台，放后台线程调用）。
pub fn monitor_model(target: &Target) -> Option<String> {
    caps_model(&capabilities(target))
}

/// 显示器列表里那一行的文字。model 需要 DDC 往返，由后台线程补齐。
///
/// `info` 为 `(设备名, 宽, 高, 是否主显示器)`，与 Python `monitor_label(index, info, model)` 对应。
pub fn monitor_label(
    index: u32,
    info: Option<(&str, i32, i32, bool)>,
    model: Option<&str>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(m) = model {
        if !m.is_empty() {
            parts.push(m.to_string());
        }
    }
    if let Some((name, w, h, primary)) = info {
        parts.push(format!("{w}×{h}"));
        parts.push(if primary { "主显示器" } else { "副显示器" }.to_string());
        parts.push(name.to_string());
    }
    if parts.is_empty() {
        parts.push(format!("显示器 {index}"));
    }
    format!("{index}: {}", parts.join(" · "))
}

/// 把 0-100 的亮度换算成该屏 0x10 的原始值（上限不是 100 的屏必须换算）。
///
/// 等价 Python `int(round(level * mx / 100.0))`（mx==100 时原样返回），round 采用银行家舍入。
pub fn raw_from_percent(level: u8, max: u32) -> u32 {
    if max == 100 {
        return level as u32;
    }
    (f64::from(level) * f64::from(max) / 100.0).round_ties_even() as u32
}

/// 把 0x10 的原始值换算成 0-100 的亮度（上限为 0 时原样返回原始值，等价 Python）。
pub fn percent_from_raw(value: u32, max: u32) -> u32 {
    if max == 0 {
        return value;
    }
    (f64::from(value) * 100.0 / f64::from(max)).round_ties_even() as u32
}

/// 取该屏 0x10 的上限（多数是 100，少数 255），按 display key 缓存。
fn luminance_max(target: &Target) -> u32 {
    let key = display_key(target);
    {
        let cache = lock(max_lum_cache());
        if let Some(&v) = cache.get(&key) {
            return v;
        }
    }
    let mx = match read_vcp(target, VCP_BRIGHTNESS) {
        Some((_, m)) if m != 0 => m,
        _ => 100,
    };
    lock(max_lum_cache()).insert(key, mx);
    mx
}

/// 批量设亮度。indices 为空 -> 全部显示器。返回 (成功序号, [(序号, 错误), ...])。
///
/// 没有任何物理显示器时返回 Err(NO_MONITOR_MSG)；`value` 会被钳制到 0-100。
/// 句柄在函数返回时由 RAII 释放（等价 Python 的 try/finally release_targets）。
pub fn set_brightness_many(indices: &[u32], value: u8) -> BatchResult<BatchSetResult> {
    let targets = enumerate_targets();
    if targets.is_empty() {
        return Err(NO_MONITOR_MSG.to_string());
    }
    let level = value.min(100);
    let mut ok = Vec::new();
    let mut errs = Vec::new();
    let (picked, bad) = select_targets(&targets, indices);
    errs.extend(bad);
    for t in picked {
        let raw = raw_from_percent(level, luminance_max(t));
        if write_vcp(t, VCP_BRIGHTNESS, raw) {
            ok.push(t.index);
        } else {
            errs.push((t.index, ERR_WRITE_FAILED.to_string()));
        }
    }
    Ok((ok, errs))
}

/// 批量读亮度。返回 ({序号: 亮度 or None}, [(序号, 错误), ...])。
///
/// 没有任何物理显示器时返回 Err(NO_MONITOR_MSG)。
pub fn get_brightness_many(indices: &[u32]) -> BatchResult<(BrightnessValues, ErrList)> {
    let targets = enumerate_targets();
    if targets.is_empty() {
        return Err(NO_MONITOR_MSG.to_string());
    }
    let mut values: BTreeMap<u32, Option<u32>> = BTreeMap::new();
    let mut errs = Vec::new();
    let (picked, bad) = select_targets(&targets, indices);
    errs.extend(bad);
    for t in picked {
        match read_vcp(t, VCP_BRIGHTNESS) {
            None => {
                values.insert(t.index, None);
                errs.push((t.index, ERR_READ_FAILED.to_string()));
            }
            Some((cur, mx)) => {
                values.insert(t.index, Some(percent_from_raw(cur, mx)));
            }
        }
    }
    Ok((values, errs))
}

/// 判定单台显示器亮灭状态（纯逻辑：全部输入均为只读探测的结果）。
///
/// 等价 Python probe_states 的判据：
/// 1) 0xD6 电源模式：1=开；2/3/4/5=待机/挂起/软关/硬关；读不到=无回读；
/// 2) 0x10 亮度是否可读：能读说明面板还有供电、AUX/I2C 通道还在；
/// 3) 都读不到 -> unknown（不猜成“灭”）。
pub fn classify_probe_state(power: Option<u32>, brightness: Option<u32>) -> (&'static str, String) {
    if power == Some(POWER_ON) {
        return ("on", "0xD6=1 开".to_string());
    }
    if let Some(p) = power {
        if (POWER_STANDBY..=POWER_OFF).contains(&p) {
            let label = power_label(p).unwrap_or("");
            return ("off", format!("0xD6={p} {label}"));
        }
    }
    if brightness.is_some() {
        return ("on", "亮度可读".to_string());
    }
    ("unknown", "DDC 无回读".to_string())
}

/// 探测每台显示器“现在亮着还是灭着”，并把判断依据一起带回去。
///
/// 全部是 DDC/CI 只读命令（0xD6 与 0x10），不写任何寄存器。
/// `indices` 为空表示全部显示器；越界序号在探测里被忽略（与 Python 一致）。
pub fn probe_states(indices: &[u32]) -> Result<Vec<ProbeState>, String> {
    let targets = enumerate_targets();
    if targets.is_empty() {
        return Err(NO_MONITOR_MSG.to_string());
    }
    let mut out = Vec::new();
    let (picked, _bad) = select_targets(&targets, indices);
    for t in picked {
        let power = read_vcp(t, VCP_POWER_MODE).map(|(cur, _)| cur);
        let brightness = read_vcp(t, VCP_BRIGHTNESS).map(|(cur, mx)| percent_from_raw(cur, mx));
        let (state, why) = classify_probe_state(power, brightness);
        out.push(ProbeState {
            index: t.index,
            dev: t.dev.clone(),
            power,
            brightness,
            state,
            why,
        });
    }
    Ok(out)
}

/// 距最后一次键鼠输入的秒数；取不到返回 None（排查用）。
pub fn idle_seconds() -> Option<f64> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: info 为有效可写结构且 cbSize 已填；GetTickCount 无参数无副作用。
    unsafe {
        if !GetLastInputInfo(&mut info).as_bool() {
            return None;
        }
        let now = GetTickCount();
        Some(now.wrapping_sub(info.dwTime) as f64 / 1000.0)
    }
}

/// 秒数 -> “3 秒前 / 12 分钟前 / 2 小时前”。
pub fn human_gap(seconds: f64) -> String {
    if seconds < 60.0 {
        format!("{} 秒前", seconds.trunc() as i64)
    } else if seconds < 3600.0 {
        format!("{} 分钟前", (seconds / 60.0).floor() as i64)
    } else {
        format!("{} 小时前", (seconds / 3600.0).floor() as i64)
    }
}

/// 纯 Rust SHA-256（零依赖；对应 Python hashlib.sha256）。
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    // 消息填充：追加 0x80、补零到 56 (mod 64)、追加 64 位大端比特长度。
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut va = h[0];
        let mut vb = h[1];
        let mut vc = h[2];
        let mut vd = h[3];
        let mut ve = h[4];
        let mut vf = h[5];
        let mut vg = h[6];
        let mut vh = h[7];
        for (&k, &wi) in K.iter().zip(w.iter()) {
            let s1 = ve.rotate_right(6) ^ ve.rotate_right(11) ^ ve.rotate_right(25);
            let ch = (ve & vf) ^ ((!ve) & vg);
            let temp1 = vh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k)
                .wrapping_add(wi);
            let s0 = va.rotate_right(2) ^ va.rotate_right(13) ^ va.rotate_right(22);
            let maj = (va & vb) ^ (va & vc) ^ (vb & vc);
            let temp2 = s0.wrapping_add(maj);
            vh = vg;
            vg = vf;
            vf = ve;
            ve = vd.wrapping_add(temp1);
            vd = vc;
            vc = vb;
            vb = va;
            va = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(va);
        h[1] = h[1].wrapping_add(vb);
        h[2] = h[2].wrapping_add(vc);
        h[3] = h[3].wrapping_add(vd);
        h[4] = h[4].wrapping_add(ve);
        h[5] = h[5].wrapping_add(vf);
        h[6] = h[6].wrapping_add(vg);
        h[7] = h[7].wrapping_add(vh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}
