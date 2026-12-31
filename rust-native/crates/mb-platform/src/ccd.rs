//! CCD 拓扑原语（从 hw/ccd.py 与 hw/ccd_structs.py 等价迁移）。
//!
//! 只做 SetDisplayConfig 的查询、快照、应用、回读；拓扑策略在上层 `topology.rs`。
//! 纯逻辑（锚点生成、行折叠/合并、模式匹配、快照编解码、有界轮询判定）与
//! Win32 调用分离，便于在无硬件环境下单测。
//!
//! 与 Python 的差异（均为工程实现层面，不改判定语义）：
//! - 数组统一用 `Vec`，其长度恒等于「实际有效项数」（等价于 Python 传 `pc/mc` 的语义）；
//! - `ccd_apply` 直接用切片长度作为 path/mode 计数，不再单独传 `pc/mc`；
//! - 不写 diag.log（平台层没有日志依赖），诊断事件由上层负责记录。

use std::collections::HashSet;
use std::time::{Duration, Instant};

use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig, SetDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, QUERY_DISPLAY_CONFIG_FLAGS, SET_DISPLAY_CONFIG_FLAGS,
};
use windows::Win32::Foundation::LUID;

// ---- hw/ccd_structs.py 常量（数值与 Python 逐位一致）-------------------------

/// QDC_ALL_PATHS
pub const QDC_ALL_PATHS: u32 = 0x1;
/// QDC_VIRTUAL_MODE_AWARE
pub const QDC_VIRTUAL_MODE_AWARE: u32 = 0x10;
/// DISPLAYCONFIG_PATH_ACTIVE
pub const CCD_PATH_ACTIVE: u32 = 0x1;
/// DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME
pub const CCD_GET_SOURCE_NAME: i32 = 1;
/// DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME
pub const CCD_GET_TARGET_NAME: i32 = 2;
/// DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE
pub const DC_GET_TARGET_PREFERRED_MODE: i32 = 3;
/// Windows 给 source mode 填的值（Python 口径为 4；`DISPLAYCONFIG_PIXELFORMAT_NONGDI`
/// 在头文件枚举里是 5，但实测写 4 才被接受，保持与 Python 一致）。
pub const CCD_PIXELFORMAT_NONGDI: i32 = 4;
/// DISPLAYCONFIG_TARGET_DEVICE_NAME_FLAGS.edidIdsValid
pub const CCD_EDID_IDS_VALID: u32 = 0x4;
/// DISPLAYCONFIG_TARGET_IN_USE
pub const CCD_TARGET_IN_USE: u32 = 0x1;

/// SDC_USE_SUPPLIED（Python 里叫 SDC_USE_SUPPLIED；SDK 名为 SDC_USE_SUPPLIED_DISPLAY_CONFIG）
pub const SDC_USE_SUPPLIED: u32 = 0x0000_0020;
pub const SDC_APPLY: u32 = 0x0000_0080;
pub const SDC_SAVE_TO_DATABASE: u32 = 0x0000_0200;
pub const SDC_ALLOW_CHANGES: u32 = 0x0000_0400;
pub const SDC_VIRTUAL_MODE_AWARE: u32 = 0x0000_8000;
/// 唯一一种提交方式：全量供给 + 应用 + 落库 + 允许变更 + 虚拟模式感知（不带 SDC_TOPOLOGY_SUPPLIED）。
pub const CCD_APPLY_FLAGS: u32 = SDC_USE_SUPPLIED
    | SDC_APPLY
    | SDC_SAVE_TO_DATABASE
    | SDC_ALLOW_CHANGES
    | SDC_VIRTUAL_MODE_AWARE;

pub const CCD_MODE_IDX_INVALID: u32 = 0xFFFF_FFFF;
/// 接回回读有界轮询上限（秒）
pub const TOPO_VERIFY_TIMEOUT: f64 = 5.0;

/// DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE
pub const CCD_TYPE_SOURCE: u32 = 1;
/// DISPLAYCONFIG_MODE_INFO_TYPE_TARGET
pub const CCD_TYPE_TARGET: u32 = 2;
/// DISPLAYCONFIG_MODE_INFO_TYPE_DESKTOP_IMAGE
pub const CCD_TYPE_DESKTOP: u32 = 3;

/// ERROR_INSUFFICIENT_BUFFER：只有它才重试查询
pub const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
/// 查询重试上限（Python `for _ in range(4)`）
pub const CCD_QUERY_RETRIES: usize = 4;
/// 轮询间隔（秒）
pub const CCD_POLL_INTERVAL: f64 = 0.1;

// ---- 行模型 -----------------------------------------------------------------

/// 折叠后的拓扑行（`ccd_probe_topology` 的一项）。
///
/// 对应 Python 字典键：anchor / active / connected / inUse / friendly / gdi /
/// vdd / pos / size / aliases。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TopologyRow {
    pub anchor: String,
    pub active: bool,
    pub connected: bool,
    pub in_use: bool,
    pub friendly: String,
    pub gdi: String,
    pub vdd: bool,
    /// 形如 `"(0,0)"`；无 source mode 时为空串（与 Python 文案一致）
    pub pos: String,
    /// 形如 `"2560x1440"`；无 source mode 时为空串
    pub size: String,
    pub aliases: Vec<String>,
}

/// 逐 path 的原始行（`ccd_query_raw` 的 rows 一项，不折叠）。
///
/// 对应 Python 字典键：pathIndex / anchor / active / connected / srcId / tgtId /
/// luidLow / luidHigh / tgtAdapterLow / tgtAdapterHigh / srcModeInfoIdx /
/// tgtModeInfoIdx / gdi / friendly / vdd；`index` 为可选字段（Python 测试夹具里
/// 带，生产 raw row 不带）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawPathRow {
    pub path_index: usize,
    /// 可选的显示器序号（仅用于 `topology_plan_off` 在缺少 dev_to_index 时按序号匹配）
    pub index: Option<i32>,
    pub anchor: String,
    pub active: bool,
    pub connected: bool,
    pub src_id: u32,
    pub tgt_id: u32,
    pub luid_low: u32,
    pub luid_high: u32,
    pub tgt_adapter_low: u32,
    pub tgt_adapter_high: u32,
    pub src_mode_info_idx: u32,
    pub tgt_mode_info_idx: u32,
    pub gdi: String,
    pub friendly: String,
    pub vdd: bool,
    /// `fold_raw_rows` 折叠后的同锚点其它 gdi（原始行恒为空）
    pub aliases: Vec<String>,
}

/// QueryDisplayConfig 的原始结果：原始缓冲 + 有效计数 + 逐 path 行。
pub struct CcdRawQuery {
    pub paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    pub modes: Vec<DISPLAYCONFIG_MODE_INFO>,
    pub path_count: u32,
    pub mode_count: u32,
    pub rows: Vec<RawPathRow>,
}

/// 内存内回滚快照（用完即弃，绝不落盘）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CcdSnapshot {
    pub path_count: u32,
    pub mode_count: u32,
    /// paths 前 `path_count` 项的原始字节（十六进制）
    pub paths_hex: String,
    /// modes 前 `mode_count` 项的原始字节（十六进制）
    pub modes_hex: String,
    pub target_anchors: Vec<String>,
}

/// rc=5 时记录会话上下文（仅诊断，不参与任何决策）。
///
/// Python 的 `console_session` 用字符串 `"none"` 表示无控制台；Rust 用 `None`。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CcdSessionInfo {
    pub session: Option<u32>,
    pub console_session: Option<u32>,
    pub window_station: String,
    pub desktop: String,
    pub probe_error: Option<String>,
}

/// `ccd_mode_entries` 的一行：(下标, infoType, id, adapterLow)。
///
/// `adapter_low = None` 表示「老的三元组写法」，按 Python `len(e) <= 3` 的口径
/// 不做 adapter 过滤。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeEntry {
    pub index: u32,
    pub info_type: u32,
    pub id: u32,
    pub adapter_low: Option<u32>,
}

// ---- 纯逻辑：锚点 / VDD / 行折叠与合并 ----------------------------------------

/// 生成稳定锚点（不带 adapter LUID：LUID 是会话级的，登录/驱动重启后会变）。
///
/// 有 EDID 时：`"%04X/%04X/%d"`（厂商/产品码大写 4 位十六进制 + 连接器实例十进制）；
/// 否则：`"name=<friendly>"`。必须与 Python 逐字符一致。
pub fn ccd_anchor(
    edid_ids_valid: bool,
    edid_manufacture_id: u16,
    edid_product_code_id: u16,
    connector_instance: u32,
    friendly: &str,
) -> String {
    if edid_ids_valid {
        format!(
            "{:04X}/{:04X}/{}",
            edid_manufacture_id, edid_product_code_id, connector_instance
        )
    } else {
        format!("name={friendly}")
    }
}

/// friendly name 里含 vdd / virtual / iddcx 即视为虚拟显示器（大小写不敏感）。
pub fn ccd_is_vdd(friendly: &str) -> bool {
    let lower = friendly.to_lowercase();
    ["vdd", "virtual", "iddcx"]
        .iter()
        .any(|key| lower.contains(key))
}

/// 按锚点折叠探测行：active 的那条胜出，其余 gdi 存进 aliases。
///
/// 对应 Python `_ccd_merge_rows_by_anchor`：QDC_ALL_PATHS 会为同一块屏返回多个
/// source，必须折叠成一块屏。胜出时会替换除 aliases 外的全部字段（与 Python 的
/// `hit.update(r)` + 旧 aliases 还原一致）。
pub fn ccd_merge_rows_by_anchor(rows: Vec<TopologyRow>) -> Vec<TopologyRow> {
    let mut merged: Vec<TopologyRow> = Vec::new();
    for mut r in rows {
        if let Some(pos) = merged.iter().position(|x| x.anchor == r.anchor) {
            let hit = &mut merged[pos];
            if !r.gdi.is_empty() && !hit.aliases.contains(&r.gdi) {
                hit.aliases.push(r.gdi.clone());
            }
            if r.active && !hit.active {
                let old_aliases = std::mem::take(&mut hit.aliases);
                r.aliases = Vec::new();
                *hit = r;
                hit.aliases = old_aliases;
            }
        } else {
            r.aliases = if r.gdi.is_empty() {
                Vec::new()
            } else {
                vec![r.gdi.clone()]
            };
            merged.push(r);
        }
    }
    merged
}

/// 逐 path 原始行按锚点折叠（对应 Python `fold_raw_rows`）。
///
/// 与探测用的合并不同：这里只把 `active` 置真，其余字段保留**第一条**出现的行。
pub fn fold_raw_rows(raw_rows: &[RawPathRow]) -> Vec<RawPathRow> {
    let mut rows: Vec<RawPathRow> = Vec::new();
    for r in raw_rows {
        if let Some(hit) = rows.iter_mut().find(|x| x.anchor == r.anchor) {
            if !r.gdi.is_empty() && !hit.aliases.contains(&r.gdi) {
                hit.aliases.push(r.gdi.clone());
            }
            if r.active && !hit.active {
                hit.active = true;
            }
        } else {
            let mut copy = r.clone();
            copy.aliases = if r.gdi.is_empty() {
                Vec::new()
            } else {
                vec![r.gdi.clone()]
            };
            rows.push(copy);
        }
    }
    rows
}

// ---- 纯逻辑：有界轮询 ---------------------------------------------------------

/// 纯判定：`rows` 是否满足「wanted 里的每个锚点都出现，且其 active == expect_active」。
///
/// 规则与 Python `ccd_wait_state` 内层一致：
/// - 只看 anchor 在 wanted 内、且（allow_vdd 或非 vdd）的行；
/// - wanted 为空时永远不满足；
/// - **目标每一个**都要出现且状态一致（多屏接回少一块不能报成功）。
pub fn ccd_state_satisfied(
    rows: &[TopologyRow],
    anchors: &[String],
    expect_active: bool,
    allow_vdd: bool,
) -> bool {
    let wanted: HashSet<&str> = anchors.iter().map(String::as_str).collect();
    if wanted.is_empty() {
        return false;
    }
    let mut got: HashSet<&str> = HashSet::new();
    let mut all_match = true;
    for r in rows {
        if !wanted.contains(r.anchor.as_str()) {
            continue;
        }
        if !allow_vdd && r.vdd {
            continue;
        }
        got.insert(r.anchor.as_str());
        if r.active != expect_active {
            all_match = false;
        }
    }
    wanted.is_subset(&got) && all_match
}

/// 有界轮询内核：可注入 probe（便于无硬件测试），其余与 Python `ccd_wait_state` 一致。
pub fn ccd_wait_state_with<F>(
    anchors: &[String],
    expect_active: bool,
    timeout_secs: f64,
    allow_vdd: bool,
    mut probe: F,
) -> bool
where
    F: FnMut() -> Vec<TopologyRow>,
{
    let timeout = if timeout_secs.is_finite() && timeout_secs > 0.0 {
        timeout_secs
    } else {
        0.0
    };
    let deadline = Instant::now() + Duration::from_secs_f64(timeout);
    loop {
        let rows = probe();
        if ccd_state_satisfied(&rows, anchors, expect_active, allow_vdd) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_secs_f64(CCD_POLL_INTERVAL));
    }
}

/// 有界轮询回读当前拓扑；目标每一个都达到 `expect_active` 才算成功。
pub fn ccd_wait_state(
    anchors: &[String],
    expect_active: bool,
    timeout_secs: f64,
    allow_vdd: bool,
) -> bool {
    ccd_wait_state_with(anchors, expect_active, timeout_secs, allow_vdd, ccd_probe_topology)
}

// ---- 纯逻辑：模式匹配 ---------------------------------------------------------

/// 把 modes 数组前 `mc` 项摘成 `ModeEntry` 列表，供纯函数现算 modeInfoIdx。
pub fn ccd_mode_entries(modes: &[DISPLAYCONFIG_MODE_INFO], mc: u32) -> Vec<ModeEntry> {
    let n = (mc as usize).min(modes.len());
    (0..n)
        .map(|i| {
            let m = &modes[i];
            ModeEntry {
                index: i as u32,
                info_type: m.infoType.0 as u32,
                id: m.id,
                adapter_low: Some(m.adapterId.LowPart),
            }
        })
        .collect()
}

/// 按 (infoType, adapter, id) 找 mode 下标；找不到返回 None。
///
/// **必须带 adapter**：source/target id 只在 adapter 内唯一，不同显卡上撞 id 很常见
/// （VDD 的 src=0 与物理屏的 src=0 就会撞）。`luid_low=None` 或条目没有 adapter 字段
/// （老的三元组）时不做 adapter 过滤，保持向后兼容。
pub fn ccd_pick_mode(
    entries: &[ModeEntry],
    info_type: u32,
    ident: u32,
    luid_low: Option<u32>,
) -> Option<u32> {
    for e in entries {
        if e.info_type != info_type || e.id != ident {
            continue;
        }
        if let (Some(want), Some(have)) = (luid_low, e.adapter_low) {
            if want != have {
                continue;
            }
        }
        return Some(e.index);
    }
    None
}

// ---- 纯逻辑：返回码提示 -------------------------------------------------------

/// SetDisplayConfig 返回码 → 用户能行动的说明（正常/未知码返回空串）。
///
/// rc=5 不是程序误报：锁屏安全桌面、远程会话或非控制台会话下 Windows 不允许改拓扑。
pub fn ccd_rc_hint(rc: i32) -> String {
    let mut hint = match rc {
        5 => "Windows 拒绝访问：当前是锁屏/安全桌面或非控制台会话",
        31 => "显示模式不受支持（设备返回失效）",
        87 => "参数无效（拓扑数据被系统判为非法）",
        1168 => "找不到对应的显示设备",
        _ => "",
    }
    .to_string();
    if rc == 5 {
        hint.push_str("；解锁回到桌面后重试");
    }
    hint
}

// ---- 快照编解码（纯逻辑）------------------------------------------------------

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// 对应 Python `bytes.fromhex`：忽略空白，非法字符或奇数长度返回 None。
fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = text
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if cleaned.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    for i in (0..cleaned.len()).step_by(2) {
        let hi = (cleaned[i] as char).to_digit(16)?;
        let lo = (cleaned[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

/// 只取数组**前 count 个元素**的原始字节。
///
/// 不能把整个缓冲区都存下来：QueryDisplayConfig 只填真正用到的项并把计数改小，
/// 回滚时按计数重建数组再整段写回会越界写坏堆（Python 实测段错误）。
pub fn ccd_slice_bytes<T>(arr: &[T], count: u32) -> Vec<u8> {
    let n = (count as usize).min(arr.len());
    if n == 0 {
        return Vec::new();
    }
    let byte_len = n * std::mem::size_of::<T>();
    // SAFETY: arr 至少有 n 个 T 元素，按字节读取 n * size_of::<T>() 不越界。
    unsafe { std::slice::from_raw_parts(arr.as_ptr() as *const u8, byte_len) }.to_vec()
}

/// 把 CCD 原始字节打包成内存内回滚快照（用完即弃，绝不落盘）。
pub fn ccd_make_snapshot(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
    path_count: u32,
    mode_count: u32,
    target_anchors: &[String],
) -> CcdSnapshot {
    CcdSnapshot {
        path_count,
        mode_count,
        paths_hex: hex_encode(&ccd_slice_bytes(paths, path_count)),
        modes_hex: hex_encode(&ccd_slice_bytes(modes, mode_count)),
        target_anchors: target_anchors.to_vec(),
    }
}

/// 纯校验 + 重建：从快照的十六进制字节还原 paths / modes。
///
/// **长度对不上就返回 Err(-1)**：宁可少一次回滚，也不要越界写坏堆。
pub fn ccd_rebuild_from_snapshot(
    snap: &CcdSnapshot,
) -> Result<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>), i32> {
    let path_n = snap.path_count as usize;
    let mode_n = snap.mode_count as usize;
    let path_bytes = hex_decode(&snap.paths_hex).ok_or(-1)?;
    let mode_bytes = hex_decode(&snap.modes_hex).ok_or(-1)?;
    if path_bytes.len() != std::mem::size_of::<DISPLAYCONFIG_PATH_INFO>() * path_n
        || mode_bytes.len() != std::mem::size_of::<DISPLAYCONFIG_MODE_INFO>() * mode_n
    {
        return Err(-1);
    }
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_n];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_n];
    if !path_bytes.is_empty() {
        // SAFETY: 上面已核对长度恰为 path_n 个元素的字节数，目标缓冲区容量一致。
        unsafe {
            std::ptr::copy_nonoverlapping(
                path_bytes.as_ptr(),
                paths.as_mut_ptr() as *mut u8,
                path_bytes.len(),
            );
        }
    }
    if !mode_bytes.is_empty() {
        // SAFETY: 同上，长度已核对为 mode_n 个元素的字节数。
        unsafe {
            std::ptr::copy_nonoverlapping(
                mode_bytes.as_ptr(),
                modes.as_mut_ptr() as *mut u8,
                mode_bytes.len(),
            );
        }
    }
    Ok((paths, modes))
}

// ---- Win32 查询/应用 ----------------------------------------------------------

#[cfg(windows)]
fn utf16_z(slice: &[u16]) -> String {
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..len])
}

#[cfg(windows)]
fn target_device_name(adapter: LUID, id: u32) -> Option<DISPLAYCONFIG_TARGET_DEVICE_NAME> {
    let mut tname = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
    tname.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
    tname.header.size = std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
    tname.header.adapterId = adapter;
    tname.header.id = id;
    // SAFETY: tname 是栈上已初始化的 DISPLAYCONFIG_TARGET_DEVICE_NAME，header 指向自身。
    let rc = unsafe { DisplayConfigGetDeviceInfo(&mut tname.header) };
    if rc == 0 {
        Some(tname)
    } else {
        None
    }
}

#[cfg(windows)]
fn source_gdi_name(adapter: LUID, id: u32) -> Option<String> {
    let mut sname = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
    sname.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
    sname.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
    sname.header.adapterId = adapter;
    sname.header.id = id;
    // SAFETY: sname 是栈上已初始化的 DISPLAYCONFIG_SOURCE_DEVICE_NAME，header 指向自身。
    let rc = unsafe { DisplayConfigGetDeviceInfo(&mut sname.header) };
    if rc == 0 {
        Some(utf16_z(&sname.viewGdiDeviceName))
    } else {
        None
    }
}

/// QDC_ALL_PATHS 查询：缓冲区不足（122）时最多重试 4 次；只读，失败一律 None。
#[cfg(windows)]
fn query_all_paths(
    flags: u32,
) -> Option<(
    Vec<DISPLAYCONFIG_PATH_INFO>,
    Vec<DISPLAYCONFIG_MODE_INFO>,
    u32,
    u32,
)> {
    for _ in 0..CCD_QUERY_RETRIES {
        let mut pc = 0u32;
        let mut mc = 0u32;
        // SAFETY: 两个计数指针都指向栈上局部变量。
        let err = unsafe {
            GetDisplayConfigBufferSizes(
                QUERY_DISPLAY_CONFIG_FLAGS(flags),
                &mut pc,
                &mut mc,
            )
        };
        if err.0 != 0 {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); pc as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mc as usize];
        // SAFETY: 缓冲区长度分别为 pc / mc，Windows 只写入不超过该长度的元素并回写计数。
        let rc = unsafe {
            QueryDisplayConfig(
                QUERY_DISPLAY_CONFIG_FLAGS(flags),
                &mut pc,
                paths.as_mut_ptr(),
                &mut mc,
                modes.as_mut_ptr(),
                None,
            )
        };
        if rc.0 == 0 {
            paths.truncate(pc as usize);
            modes.truncate(mc as usize);
            return Some((paths, modes, pc, mc));
        }
        if rc.0 != ERROR_INSUFFICIENT_BUFFER {
            return None;
        }
    }
    None
}

/// 把每条 path 翻成一行（折叠探测用，对应 Python `_ccd_rows_from_paths`）。
#[cfg(windows)]
pub fn ccd_rows_from_paths(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
) -> Vec<TopologyRow> {
    let mut rows = Vec::new();
    for p in paths {
        let tgt = p.targetInfo;
        // 线不在 / 设备不存在：不参与状态判定
        if !tgt.targetAvailable.as_bool() {
            continue;
        }
        let Some(tname) = target_device_name(tgt.adapterId, tgt.id) else {
            continue;
        };
        let gdi = source_gdi_name(p.sourceInfo.adapterId, p.sourceInfo.id).unwrap_or_default();
        let friendly = utf16_z(&tname.monitorFriendlyDeviceName);
        // SAFETY: flags 是联合体，value 与 bitfield 同宽；读 value 取原始位。
        let flags = unsafe { tname.flags.Anonymous.value };
        let anchor = ccd_anchor(
            flags & CCD_EDID_IDS_VALID != 0,
            tname.edidManufactureId,
            tname.edidProductCodeId,
            tname.connectorInstance,
            &friendly,
        );
        let mut pos = String::new();
        let mut size = String::new();
        // SAFETY: sourceInfo.Anonymous 的 modeInfoIdx 是 u32 联合体成员。
        let raw_idx = unsafe { p.sourceInfo.Anonymous.modeInfoIdx };
        let smi = raw_idx >> 16;
        if smi != 0xFFFF && (smi as usize) < modes.len() {
            // SAFETY: infoType 为 SOURCE 的 mode 项按 sourceMode 解读（与 Python 一致）。
            let sm = unsafe { modes[smi as usize].Anonymous.sourceMode };
            pos = format!("({},{})", sm.position.x, sm.position.y);
            size = format!("{}x{}", sm.width, sm.height);
        }
        rows.push(TopologyRow {
            anchor,
            active: p.flags & CCD_PATH_ACTIVE != 0,
            connected: true,
            in_use: tgt.statusFlags & CCD_TARGET_IN_USE != 0,
            friendly: friendly.clone(),
            gdi,
            vdd: ccd_is_vdd(&friendly),
            pos,
            size,
            aliases: Vec::new(),
        });
    }
    rows
}

/// 只读返回当前桌面拓扑（含 inactive 但 targetAvailable=1 的屏）。
///
/// 每项：anchor / active / connected / inUse / friendly / gdi / vdd / pos / size。
/// 失败一律返回空列表（只读探测不能拖垮 CLI 或 GUI）。
pub fn ccd_probe_topology() -> Vec<TopologyRow> {
    #[cfg(windows)]
    {
        match query_all_paths(QDC_ALL_PATHS | QDC_VIRTUAL_MODE_AWARE) {
            Some((paths, modes, _pc, _mc)) => {
                ccd_merge_rows_by_anchor(ccd_rows_from_paths(&paths, &modes))
            }
            None => Vec::new(),
        }
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// 把 paths 解析成未折叠的原始行（对应 Python `_ccd_query_rows`）。
#[cfg(windows)]
pub fn ccd_query_rows(paths: &[DISPLAYCONFIG_PATH_INFO]) -> Vec<RawPathRow> {
    let mut rows = Vec::with_capacity(paths.len());
    for (i, p) in paths.iter().enumerate() {
        let tgt = p.targetInfo;
        let mut item = RawPathRow {
            path_index: i,
            index: None,
            anchor: String::new(),
            active: p.flags & CCD_PATH_ACTIVE != 0,
            connected: tgt.targetAvailable.as_bool(),
            src_id: p.sourceInfo.id,
            tgt_id: tgt.id,
            luid_low: p.sourceInfo.adapterId.LowPart,
            luid_high: p.sourceInfo.adapterId.HighPart as u32,
            tgt_adapter_low: tgt.adapterId.LowPart,
            tgt_adapter_high: tgt.adapterId.HighPart as u32,
            // SAFETY: modeInfoIdx 是联合体成员，u32 位宽一致。
            src_mode_info_idx: unsafe { p.sourceInfo.Anonymous.modeInfoIdx },
            // SAFETY: 同上。
            tgt_mode_info_idx: unsafe { tgt.Anonymous.modeInfoIdx },
            gdi: String::new(),
            friendly: String::new(),
            vdd: false,
            aliases: Vec::new(),
        };
        if !tgt.targetAvailable.as_bool() {
            rows.push(item);
            continue;
        }
        let Some(tname) = target_device_name(tgt.adapterId, tgt.id) else {
            rows.push(item);
            continue;
        };
        let friendly = utf16_z(&tname.monitorFriendlyDeviceName);
        // SAFETY: flags 是联合体，value 与 bitfield 同宽；读 value 取原始位。
        let flags = unsafe { tname.flags.Anonymous.value };
        item.anchor = ccd_anchor(
            flags & CCD_EDID_IDS_VALID != 0,
            tname.edidManufactureId,
            tname.edidProductCodeId,
            tname.connectorInstance,
            &friendly,
        );
        item.vdd = ccd_is_vdd(&friendly);
        item.friendly = friendly;
        if let Some(gdi) = source_gdi_name(p.sourceInfo.adapterId, p.sourceInfo.id) {
            item.gdi = gdi;
        }
        rows.push(item);
    }
    rows
}

/// 返回原始缓冲与逐 path 行；失败返回 None。
///
/// `rows` 每条 path 一项（不折叠）：anchor / active / connected / gdi /
/// friendly / vdd / pathIndex。`paths` + `modes` 是原始字节快照的来源。
pub fn ccd_query_raw() -> Option<CcdRawQuery> {
    #[cfg(windows)]
    {
        let (paths, modes, path_count, mode_count) =
            query_all_paths(QDC_ALL_PATHS | QDC_VIRTUAL_MODE_AWARE)?;
        let rows = ccd_query_rows(&paths);
        Some(CcdRawQuery {
            paths,
            modes,
            path_count,
            mode_count,
            rows,
        })
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 提交拓扑变更（带 SAVE_TO_DATABASE），原样返回 Windows 错误码。
///
/// 切片长度即路径/模式计数；调用方保证传入的是有效前缀。
pub fn ccd_apply(paths: &[DISPLAYCONFIG_PATH_INFO], modes: &[DISPLAYCONFIG_MODE_INFO]) -> i32 {
    #[cfg(windows)]
    {
        // SAFETY: 两段切片由调用方提供且长度有效，SetDisplayConfig 只读取它们。
        unsafe {
            SetDisplayConfig(
                Some(paths),
                Some(modes),
                SET_DISPLAY_CONFIG_FLAGS(CCD_APPLY_FLAGS),
            )
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (paths, modes);
        -1
    }
}

/// 回读失败后的唯一一次回滚：原样写回动作前的完整字节快照。
///
/// 从 hex 重新构造数组，绝不复用调用方已被改过的 paths/modes。
/// **长度对不上就一个字都不写**（返回 -1）：宁可少一次回滚，也不要越界写坏堆。
pub fn ccd_restore_from_bytes(snap: &CcdSnapshot) -> i32 {
    match ccd_rebuild_from_snapshot(snap) {
        Ok((paths, modes)) => ccd_apply(&paths, &modes),
        Err(rc) => rc,
    }
}

// ---- rc=5 会话诊断 -----------------------------------------------------------

#[cfg(windows)]
mod session_native {
    use core::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn WTSGetActiveConsoleSessionId() -> u32;
        fn ProcessIdToSessionId(dw_process_id: u32, p_session_id: *mut u32) -> i32;
        fn GetCurrentProcessId() -> u32;
        fn GetCurrentThreadId() -> u32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetProcessWindowStation() -> *mut c_void;
        fn GetThreadDesktop(dw_thread_id: u32) -> *mut c_void;
        fn GetUserObjectInformationW(
            h_obj: *mut c_void,
            n_index: i32,
            pv_info: *mut c_void,
            n_length: u32,
            lpn_length_needed: *mut u32,
        ) -> i32;
    }

    /// 取窗口站/桌面对象名；取不到返回空串（对应 Python `_ccd_obj_name`）。
    fn obj_name(handle: *mut c_void) -> String {
        if handle.is_null() {
            return String::new();
        }
        let mut need = 0u32;
        // SAFETY: 第一次调用只查询所需字节数（UOI_NAME = 2）。
        unsafe {
            GetUserObjectInformationW(handle, 2, core::ptr::null_mut(), 0, &mut need);
        }
        let chars = ((need as usize) / 2 + 1).max(2);
        let mut buf = vec![0u16; chars];
        // SAFETY: buf 是 chars 个 WCHAR 的可写缓冲区，长度按字节传入。
        let ok = unsafe {
            GetUserObjectInformationW(
                handle,
                2,
                buf.as_mut_ptr() as *mut c_void,
                (chars * 2) as u32,
                &mut need,
            )
        };
        if ok == 0 {
            return String::new();
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    pub fn session_info() -> super::CcdSessionInfo {
        let mut info = super::CcdSessionInfo::default();
        // SAFETY: 全部是无副作用/只读的 Win32 查询，指针都指向栈上局部变量。
        unsafe {
            let mut sid = 0u32;
            if ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) != 0 {
                info.session = Some(sid);
            }
            let console = WTSGetActiveConsoleSessionId();
            info.console_session = if console == 0xFFFF_FFFF {
                None
            } else {
                Some(console)
            };
            info.window_station = obj_name(GetProcessWindowStation());
            info.desktop = obj_name(GetThreadDesktop(GetCurrentThreadId()));
        }
        info
    }
}

/// rc=5 时记录会话上下文：进程 session / 窗口站 / 桌面 / 活动控制台 session。
///
/// 只用于诊断——说明是锁屏安全桌面还是远程会话，不参与任何决策。
pub fn ccd_session_info() -> CcdSessionInfo {
    #[cfg(windows)]
    {
        session_native::session_info()
    }
    #[cfg(not(windows))]
    {
        CcdSessionInfo::default()
    }
}
