//! 拓扑/几何/窗口跟随的纯逻辑测试（不触碰真实拓扑，不调用任何 SetDisplayConfig）。
//!
//! 覆盖面：锚点格式、VDD 判定、行折叠/合并、有界轮询判定、模式匹配、快照编解码、
//! 布局几何、source mode 合成、plan_off/plan_on 护栏、位置记录、状态/文案、
//! 窗口跟随位移。所有输入均为构造数据；硬件相关的入口（topology_off/on、
//! ccd_probe_topology 等）不在单测中调用。

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Instant;

use mb_platform::ccd::*;
use mb_platform::geometry::*;
use mb_platform::topology::*;
use mb_platform::winfollow::*;
use windows::core::BOOL;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_0, DISPLAYCONFIG_MODE_INFO_TYPE,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_PIXELFORMAT, DISPLAYCONFIG_SOURCE_MODE,
};
use windows::Win32::Foundation::{LUID, POINTL};

// ---- 构造辅助 ---------------------------------------------------------------

fn src_idx(p: &DISPLAYCONFIG_PATH_INFO) -> u32 {
    unsafe { p.sourceInfo.Anonymous.modeInfoIdx }
}

fn tgt_idx(p: &DISPLAYCONFIG_PATH_INFO) -> u32 {
    unsafe { p.targetInfo.Anonymous.modeInfoIdx }
}

fn source_of(m: &DISPLAYCONFIG_MODE_INFO) -> DISPLAYCONFIG_SOURCE_MODE {
    unsafe { m.Anonymous.sourceMode }
}

fn make_source_mode(
    id: u32,
    adapter_low: u32,
    w: u32,
    h: u32,
    x: i32,
    y: i32,
) -> DISPLAYCONFIG_MODE_INFO {
    DISPLAYCONFIG_MODE_INFO {
        infoType: DISPLAYCONFIG_MODE_INFO_TYPE(1),
        id,
        adapterId: LUID {
            LowPart: adapter_low,
            HighPart: 0,
        },
        Anonymous: DISPLAYCONFIG_MODE_INFO_0 {
            sourceMode: DISPLAYCONFIG_SOURCE_MODE {
                width: w,
                height: h,
                pixelFormat: DISPLAYCONFIG_PIXELFORMAT(CCD_PIXELFORMAT_NONGDI),
                position: POINTL { x, y },
            },
        },
    }
}

fn make_info_mode(info_type: i32, id: u32, adapter_low: u32) -> DISPLAYCONFIG_MODE_INFO {
    DISPLAYCONFIG_MODE_INFO {
        infoType: DISPLAYCONFIG_MODE_INFO_TYPE(info_type),
        id,
        adapterId: LUID {
            LowPart: adapter_low,
            HighPart: 0,
        },
        Anonymous: DISPLAYCONFIG_MODE_INFO_0 {
            sourceMode: DISPLAYCONFIG_SOURCE_MODE::default(),
        },
    }
}

/// 造一条 path：source/target adapter 默认都是 7，targetAvailable=1。
fn make_path(
    src_id: u32,
    tgt_id: u32,
    src_mode_info_idx: u32,
    active: bool,
) -> DISPLAYCONFIG_PATH_INFO {
    let mut p = DISPLAYCONFIG_PATH_INFO::default();
    p.sourceInfo.id = src_id;
    p.sourceInfo.adapterId = LUID {
        LowPart: 7,
        HighPart: 0,
    };
    p.sourceInfo.Anonymous.modeInfoIdx = src_mode_info_idx;
    p.targetInfo.id = tgt_id;
    p.targetInfo.adapterId = LUID {
        LowPart: 7,
        HighPart: 0,
    };
    p.targetInfo.targetAvailable = BOOL(1);
    p.targetInfo.Anonymous.modeInfoIdx = 0;
    if active {
        p.flags = CCD_PATH_ACTIVE;
    }
    p
}

fn raw_row(anchor: &str, active: bool, connected: bool, vdd: bool, gdi: &str) -> RawPathRow {
    RawPathRow {
        anchor: anchor.to_string(),
        active,
        connected,
        vdd,
        gdi: gdi.to_string(),
        ..Default::default()
    }
}

fn topo_row(anchor: &str, active: bool, connected: bool, vdd: bool, gdi: &str) -> TopologyRow {
    TopologyRow {
        anchor: anchor.to_string(),
        active,
        connected,
        vdd,
        gdi: gdi.to_string(),
        ..Default::default()
    }
}

fn strs(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Python `_TopoFixture.ROWS_RAW` 的等价夹具（A1 主屏物理、A2 副屏物理、V1 虚拟）。
fn fixture_rows() -> Vec<RawPathRow> {
    vec![
        RawPathRow {
            path_index: 0,
            index: Some(0),
            anchor: "A1".into(),
            active: true,
            connected: true,
            gdi: "\\\\.\\DISPLAY1".into(),
            friendly: "P1".into(),
            vdd: false,
            src_id: 0,
            tgt_id: 100,
            ..Default::default()
        },
        RawPathRow {
            path_index: 1,
            index: Some(1),
            anchor: "A2".into(),
            active: true,
            connected: true,
            gdi: "\\\\.\\DISPLAY2".into(),
            friendly: "P2".into(),
            vdd: false,
            src_id: 1,
            tgt_id: 200,
            ..Default::default()
        },
        RawPathRow {
            path_index: 2,
            index: Some(2),
            anchor: "V1".into(),
            active: false,
            connected: true,
            gdi: "\\\\.\\DISPLAY92".into(),
            friendly: "VDD by MTT".into(),
            vdd: true,
            src_id: 2,
            tgt_id: 300,
            ..Default::default()
        },
    ]
}

fn fixture_dev_map() -> BTreeMap<String, u32> {
    let mut m = BTreeMap::new();
    m.insert("DISPLAY1".to_string(), 0);
    m.insert("DISPLAY2".to_string(), 1);
    m
}

fn targets_fixture() -> Vec<DisplayTarget> {
    vec![
        DisplayTarget {
            index: 0,
            dev: "DISPLAY1".into(),
            primary: true,
        },
        DisplayTarget {
            index: 1,
            dev: "DISPLAY2".into(),
            primary: false,
        },
    ]
}

/// Python `TopologyPlanOnTest.ROWS` 的等价夹具。
fn plan_on_rows() -> Vec<RawPathRow> {
    vec![
        RawPathRow {
            path_index: 0,
            anchor: "A1".into(),
            active: true,
            connected: true,
            gdi: "\\\\.\\DISPLAY1".into(),
            vdd: false,
            src_id: 0,
            tgt_id: 100,
            ..Default::default()
        },
        RawPathRow {
            path_index: 1,
            anchor: "A2".into(),
            active: false,
            connected: true,
            vdd: false,
            src_id: 1,
            tgt_id: 200,
            ..Default::default()
        },
        RawPathRow {
            path_index: 2,
            anchor: "A2".into(),
            active: false,
            connected: true,
            vdd: false,
            src_id: 3,
            tgt_id: 200,
            ..Default::default()
        },
        RawPathRow {
            path_index: 3,
            anchor: "V1".into(),
            active: false,
            connected: true,
            vdd: true,
            src_id: 2,
            tgt_id: 300,
            ..Default::default()
        },
    ]
}

/// Python `ENTRIES`（老的三元组，无 adapter 字段）。
fn plan_on_entries() -> Vec<ModeEntry> {
    vec![
        ModeEntry { index: 0, info_type: 1, id: 0, adapter_low: None },
        ModeEntry { index: 1, info_type: 2, id: 100, adapter_low: None },
        ModeEntry { index: 2, info_type: 3, id: 100, adapter_low: None },
        ModeEntry { index: 3, info_type: 1, id: 1, adapter_low: None },
        ModeEntry { index: 4, info_type: 2, id: 200, adapter_low: None },
        ModeEntry { index: 5, info_type: 3, id: 200, adapter_low: None },
    ]
}

// ---- 锚点 / VDD -------------------------------------------------------------

#[test]
fn anchor_format_matches_python_char_by_char() {
    // "%04X/%04X/%d"：大写、4 位补零、连接器实例十进制；不带 adapter LUID 前缀
    assert_eq!(
        ccd_anchor(true, 0xAE30, 0x68C7, 1, "R27qe Gen2"),
        "AE30/68C7/1"
    );
    assert_eq!(ccd_anchor(true, 0x0A1B, 0x00C3, 2, "x"), "0A1B/00C3/2");
    assert_eq!(ccd_anchor(true, 0, 0, 0, "x"), "0000/0000/0");
    assert_eq!(ccd_anchor(true, 0xFFFF, 0xFFFF, 12, "x"), "FFFF/FFFF/12");
    // 无 EDID ID 有效位时退回 name=
    assert_eq!(
        ccd_anchor(false, 0xAE30, 0x68C7, 1, "VDD by MTT"),
        "name=VDD by MTT"
    );
    // 锚点里不应出现 0x 或 LUID 形式
    let a = ccd_anchor(true, 0xAE30, 0x68C7, 1, "x");
    assert!(!a.contains("0x") && a.matches('/').count() == 2);
}

#[test]
fn vdd_detection_is_case_insensitive_on_friendly_name() {
    assert!(ccd_is_vdd("VDD by MTT"));
    assert!(ccd_is_vdd("Virtual Display"));
    assert!(ccd_is_vdd("IddCx Monitor"));
    assert!(ccd_is_vdd("my vdd device"));
    assert!(!ccd_is_vdd("R27qe Gen2"));
    assert!(!ccd_is_vdd(""));
}

// ---- 行折叠 / 合并 ----------------------------------------------------------

#[test]
fn merge_rows_by_anchor_keeps_active_winner_fields_and_all_aliases() {
    let mut r1 = topo_row("AE30/68C7/1", false, true, false, "\\\\.\\DISPLAY1");
    r1.friendly = "first".into();
    r1.pos = "(0,0)".into();
    r1.size = "1920x1080".into();
    let mut r2 = topo_row("AE30/68C7/1", false, true, false, "\\\\.\\DISPLAY2");
    r2.friendly = "second".into();
    r2.pos = "(-1920,0)".into();
    r2.size = "2560x1440".into();
    let mut r3 = topo_row("AE30/68C7/1", true, true, false, "\\\\.\\DISPLAY3");
    r3.friendly = "winner".into();
    r3.pos = "(100,200)".into();
    r3.size = "3840x2160".into();
    r3.in_use = true;
    // 重复 gdi 不重复入 aliases
    let r4 = topo_row("AE30/68C7/1", false, true, false, "\\\\.\\DISPLAY1");
    let r5 = topo_row("other", true, true, false, "\\\\.\\DISPLAY4");

    let merged = ccd_merge_rows_by_anchor(vec![r1, r2, r3, r4, r5]);
    assert_eq!(merged.len(), 2);
    let hit = &merged[0];
    assert_eq!(hit.anchor, "AE30/68C7/1");
    assert!(hit.active);
    assert_eq!(hit.gdi, "\\\\.\\DISPLAY3");
    assert_eq!(hit.friendly, "winner");
    assert_eq!(hit.pos, "(100,200)");
    assert_eq!(hit.size, "3840x2160");
    assert!(hit.in_use);
    assert_eq!(
        hit.aliases,
        vec![
            "\\\\.\\DISPLAY1".to_string(),
            "\\\\.\\DISPLAY2".to_string(),
            "\\\\.\\DISPLAY3".to_string()
        ]
    );
    assert_eq!(merged[1].anchor, "other");
    assert_eq!(merged[1].aliases, vec!["\\\\.\\DISPLAY4".to_string()]);
}

#[test]
fn merge_rows_by_anchor_never_flips_active_back_and_skips_empty_gdi() {
    let active_first = topo_row("A", true, true, false, "\\\\.\\DISPLAY1");
    let inactive_later = topo_row("A", false, true, false, "");
    let empty_gdi = topo_row("B", false, true, false, "");
    let merged = ccd_merge_rows_by_anchor(vec![active_first, inactive_later, empty_gdi]);
    assert_eq!(merged.len(), 2);
    assert!(merged[0].active);
    assert_eq!(merged[0].gdi, "\\\\.\\DISPLAY1");
    assert!(merged[1].aliases.is_empty());
    assert!(!merged[1].active);
}

#[test]
fn fold_raw_rows_keeps_first_row_fields_and_ors_active() {
    let mut p0 = raw_row("A2", false, true, false, "\\\\.\\DISPLAY2");
    p0.path_index = 0;
    p0.src_id = 1;
    let mut p1 = raw_row("A2", false, true, false, "\\\\.\\DISPLAY3");
    p1.path_index = 1;
    p1.src_id = 3;
    let mut p2 = raw_row("A2", true, true, false, "\\\\.\\DISPLAY2");
    p2.path_index = 2;
    p2.src_id = 9;
    let mut p3 = raw_row("A1", true, true, false, "\\\\.\\DISPLAY1");
    p3.path_index = 3;
    p3.src_id = 0;
    let mut p4 = raw_row("A3", false, true, false, "");
    p4.path_index = 4;

    let input = vec![p0, p1, p2, p3, p4];
    let snapshot = input.clone();
    let folded = fold_raw_rows(&input);

    assert_eq!(folded.len(), 3);
    let a2 = &folded[0];
    assert_eq!(a2.anchor, "A2");
    assert!(a2.active, "任一条 path ACTIVE 即整块屏 ACTIVE");
    assert_eq!(a2.path_index, 0, "保留第一条出现的行");
    assert_eq!(a2.src_id, 1);
    assert_eq!(a2.gdi, "\\\\.\\DISPLAY2");
    assert_eq!(
        a2.aliases,
        vec!["\\\\.\\DISPLAY2".to_string(), "\\\\.\\DISPLAY3".to_string()]
    );
    assert!(folded[1].active);
    assert_eq!(folded[1].anchor, "A1");
    assert_eq!(folded[2].anchor, "A3");
    assert!(folded[2].aliases.is_empty());
    // 输入不被改动
    assert_eq!(input, snapshot);
}

// ---- 有界轮询 ---------------------------------------------------------------

#[test]
fn state_satisfied_requires_every_wanted_anchor_present_and_matching() {
    let rows = vec![
        topo_row("A", true, true, false, "DISPLAY1"),
        topo_row("B", false, true, false, "DISPLAY2"),
    ];
    assert!(ccd_state_satisfied(&rows, &strs(&["A"]), true, false));
    // B 没 ACTIVE：多个目标少一个也不能算成功
    assert!(!ccd_state_satisfied(&rows, &strs(&["A", "B"]), true, false));
    // A 是 ACTIVE，不能算「全部断开」
    assert!(!ccd_state_satisfied(&rows, &strs(&["A", "B"]), false, false));
    // 只查 B 断开
    assert!(ccd_state_satisfied(&rows, &strs(&["B"]), false, false));
    let all_off = vec![
        topo_row("A", false, true, false, "DISPLAY1"),
        topo_row("B", false, true, false, "DISPLAY2"),
    ];
    assert!(ccd_state_satisfied(&all_off, &strs(&["A", "B"]), false, false));
    // wanted 里的锚点没出现
    assert!(!ccd_state_satisfied(&all_off, &strs(&["A", "C"]), false, false));
    // wanted 为空永远不满足
    assert!(!ccd_state_satisfied(&all_off, &[], false, false));
}

#[test]
fn state_satisfied_vdd_rules() {
    let rows = vec![
        topo_row("V", false, true, true, "DISPLAY92"),
        topo_row("P", false, true, false, "DISPLAY1"),
    ];
    // 只查物理屏：不受 VDD 影响
    assert!(ccd_state_satisfied(&rows, &strs(&["P"]), false, false));
    // VDD 在 wanted 中但默认被排除 → wanted 未全部出现 → false
    assert!(!ccd_state_satisfied(&rows, &strs(&["V", "P"]), false, false));
    assert!(!ccd_state_satisfied(&rows, &strs(&["V"]), false, false));
    // allow_vdd=True 才把 VDD 算进目标
    assert!(ccd_state_satisfied(&rows, &strs(&["V"]), false, true));
    assert!(ccd_state_satisfied(&rows, &strs(&["V", "P"]), false, true));

    let v_active = vec![
        topo_row("V", true, true, true, "DISPLAY92"),
        topo_row("P", false, true, false, "DISPLAY1"),
    ];
    // 期望全部 inactive，但 VDD 还亮着 → false
    assert!(!ccd_state_satisfied(&v_active, &strs(&["V", "P"]), false, true));
    assert!(ccd_state_satisfied(&v_active, &strs(&["V"]), true, true));
    assert!(ccd_state_satisfied(&v_active, &strs(&["P"]), false, false));
}

#[test]
fn wait_state_with_polls_until_satisfied() {
    let calls = RefCell::new(0usize);
    let ok = ccd_wait_state_with(&strs(&["A"]), true, 1.0, false, || {
        let mut n = calls.borrow_mut();
        *n += 1;
        let active = *n >= 3;
        vec![topo_row("A", active, true, false, "DISPLAY1")]
    });
    assert!(ok);
    assert_eq!(*calls.borrow(), 3);
}

#[test]
fn wait_state_with_immediate_success_probes_once() {
    let calls = RefCell::new(0usize);
    let ok = ccd_wait_state_with(&strs(&["A"]), false, 5.0, false, || {
        *calls.borrow_mut() += 1;
        vec![topo_row("A", false, true, false, "DISPLAY1")]
    });
    assert!(ok);
    assert_eq!(*calls.borrow(), 1);
}

#[test]
fn wait_state_with_timeout_is_bounded_and_not_success() {
    let calls = RefCell::new(0usize);
    let started = Instant::now();
    let ok = ccd_wait_state_with(&strs(&["A"]), true, 0.15, false, || {
        *calls.borrow_mut() += 1;
        vec![topo_row("A", false, true, false, "DISPLAY1")]
    });
    assert!(!ok, "回读未确认不能报成功");
    assert!(*calls.borrow() >= 2, "超时前应至少轮询两次");
    assert!(
        started.elapsed().as_secs_f64() < 2.0,
        "轮询必须有界，不能卡死"
    );
}

#[test]
fn wait_state_zero_timeout_still_probes_once() {
    let calls = RefCell::new(0usize);
    let ok = ccd_wait_state_with(&strs(&["A"]), true, 0.0, false, || {
        *calls.borrow_mut() += 1;
        vec![topo_row("A", true, true, false, "DISPLAY1")]
    });
    assert!(ok);
    assert_eq!(*calls.borrow(), 1);

    let calls2 = RefCell::new(0usize);
    let ok2 = ccd_wait_state_with(&strs(&["A"]), true, -1.0, false, || {
        *calls2.borrow_mut() += 1;
        vec![topo_row("A", false, true, false, "DISPLAY1")]
    });
    assert!(!ok2);
    assert_eq!(*calls2.borrow(), 1);
}

// ---- 模式匹配 ---------------------------------------------------------------

#[test]
fn mode_entries_and_pick_mode_respect_adapter_and_info_type() {
    // index 0: VDD 的 source(id=0, adapter=2)；index 3: 物理屏的 source(id=0, adapter=1)
    let modes = vec![
        make_info_mode(1, 0, 2),
        make_info_mode(2, 100, 1),
        make_info_mode(3, 100, 1),
        make_info_mode(1, 0, 1),
        make_info_mode(2, 200, 1),
    ];
    let entries = ccd_mode_entries(&modes, 5);
    assert_eq!(entries.len(), 5);
    assert_eq!(
        entries[0],
        ModeEntry {
            index: 0,
            info_type: 1,
            id: 0,
            adapter_low: Some(2)
        }
    );
    // 必须带 adapter：物理屏 src=0 不能被挑成 VDD 的 index 0
    assert_eq!(ccd_pick_mode(&entries, 1, 0, Some(1)), Some(3));
    assert_eq!(ccd_pick_mode(&entries, 1, 0, Some(2)), Some(0));
    // luid_low=None 不做 adapter 过滤 → 第一个匹配
    assert_eq!(ccd_pick_mode(&entries, 1, 0, None), Some(0));
    assert_eq!(ccd_pick_mode(&entries, 2, 100, Some(1)), Some(1));
    assert_eq!(ccd_pick_mode(&entries, 2, 100, Some(2)), None);
    assert_eq!(ccd_pick_mode(&entries, 3, 100, Some(1)), Some(2));
    assert_eq!(ccd_pick_mode(&entries, 1, 999, Some(1)), None);
    assert_eq!(ccd_pick_mode(&entries, 2, 0, Some(1)), None);
}

#[test]
fn mode_entries_clamps_to_mc_and_length_and_pick_supports_legacy_entry() {
    let modes = vec![
        make_info_mode(1, 5, 1),
        make_info_mode(2, 6, 1),
        make_info_mode(3, 7, 1),
    ];
    assert_eq!(ccd_mode_entries(&modes, 2).len(), 2);
    assert_eq!(ccd_mode_entries(&modes, 0).len(), 0);
    assert_eq!(ccd_mode_entries(&modes, 99).len(), 3);

    let legacy = vec![ModeEntry {
        index: 9,
        info_type: 1,
        id: 5,
        adapter_low: None,
    }];
    // 老的三元组没有 adapter 字段 → 不做 adapter 过滤
    assert_eq!(ccd_pick_mode(&legacy, 1, 5, Some(42)), Some(9));
    assert_eq!(ccd_pick_mode(&legacy, 1, 5, None), Some(9));
    assert_eq!(ccd_pick_mode(&legacy, 2, 5, Some(42)), None);
}

// ---- 快照编解码 -------------------------------------------------------------

#[test]
fn snapshot_only_captures_used_elements() {
    let paths = vec![DISPLAYCONFIG_PATH_INFO::default(); 10];
    let modes = vec![DISPLAYCONFIG_MODE_INFO::default(); 40];
    // ccd_slice_bytes 只取前 count 个元素
    assert_eq!(
        ccd_slice_bytes(&paths, 3).len(),
        3 * std::mem::size_of::<DISPLAYCONFIG_PATH_INFO>()
    );
    assert_eq!(
        ccd_slice_bytes(&modes, 2).len(),
        2 * std::mem::size_of::<DISPLAYCONFIG_MODE_INFO>()
    );
    assert!(ccd_slice_bytes(&paths, 0).is_empty());
    // count 大于数组长度时按数组长度截断（不越界）
    assert_eq!(
        ccd_slice_bytes(&paths, 99).len(),
        10 * std::mem::size_of::<DISPLAYCONFIG_PATH_INFO>()
    );

    let snap = ccd_make_snapshot(&paths, &modes, 3, 2, &strs(&["A1"]));
    assert_eq!(snap.path_count, 3);
    assert_eq!(snap.mode_count, 2);
    assert_eq!(snap.target_anchors, strs(&["A1"]));
    assert_eq!(
        snap.paths_hex.len(),
        3 * std::mem::size_of::<DISPLAYCONFIG_PATH_INFO>() * 2
    );
    assert_eq!(
        snap.modes_hex.len(),
        2 * std::mem::size_of::<DISPLAYCONFIG_MODE_INFO>() * 2
    );
    // 形状正确的快照可原样重建
    let (rp, rm) = ccd_rebuild_from_snapshot(&snap).expect("形状一致应成功");
    assert_eq!(rp.len(), 3);
    assert_eq!(rm.len(), 2);
    assert_eq!(ccd_slice_bytes(&rp, 3), ccd_slice_bytes(&paths, 3));
    assert_eq!(ccd_slice_bytes(&rm, 2), ccd_slice_bytes(&modes, 2));
}

#[test]
fn snapshot_roundtrip_preserves_bytes_and_fields() {
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); 4];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); 3];
    paths[0].sourceInfo.id = 7;
    paths[1].sourceInfo.Anonymous.modeInfoIdx = 0x0001_FFFF;
    modes[0].id = 11;
    modes[0].Anonymous = DISPLAYCONFIG_MODE_INFO_0 {
        sourceMode: DISPLAYCONFIG_SOURCE_MODE {
            width: 2560,
            height: 1440,
            pixelFormat: DISPLAYCONFIG_PIXELFORMAT(CCD_PIXELFORMAT_NONGDI),
            position: POINTL { x: -1920, y: 0 },
        },
    };
    let snap = ccd_make_snapshot(&paths, &modes, 4, 3, &[]);
    let (rp, rm) = ccd_rebuild_from_snapshot(&snap).expect("形状一致应成功");
    assert_eq!(rp[0].sourceInfo.id, 7);
    assert_eq!(src_idx(&rp[1]), 0x0001_FFFF);
    assert_eq!(rm[0].id, 11);
    let sm = source_of(&rm[0]);
    assert_eq!((sm.width, sm.height), (2560, 1440));
    assert_eq!((sm.position.x, sm.position.y), (-1920, 0));
    assert_eq!(ccd_slice_bytes(&rp, 4), ccd_slice_bytes(&paths, 4));
    assert_eq!(ccd_slice_bytes(&rm, 3), ccd_slice_bytes(&modes, 3));
}

#[test]
fn rebuild_from_snapshot_refuses_mismatched_shape_or_bad_hex() {
    // Python 测试：形状不符（2 条 path 只要 10 字节）→ 必须拒绝，返回 -1
    let bad = CcdSnapshot {
        path_count: 2,
        mode_count: 2,
        paths_hex: "00".repeat(10),
        modes_hex: "00".repeat(10),
        target_anchors: Vec::new(),
    };
    assert_eq!(ccd_rebuild_from_snapshot(&bad).err(), Some(-1));

    // 字节数刚好但计数不符同样拒绝
    let paths = vec![DISPLAYCONFIG_PATH_INFO::default(); 2];
    let modes = vec![DISPLAYCONFIG_MODE_INFO::default(); 1];
    let snap = ccd_make_snapshot(&paths, &modes, 2, 1, &[]);
    let mut wrong_count = snap.clone();
    wrong_count.path_count = 1;
    assert_eq!(ccd_rebuild_from_snapshot(&wrong_count).err(), Some(-1));
    let mut wrong_modes = snap.clone();
    wrong_modes.mode_count = 2;
    assert_eq!(ccd_rebuild_from_snapshot(&wrong_modes).err(), Some(-1));

    // 非法 hex / 奇数长度 → 拒绝
    let mut odd_hex = snap.clone();
    odd_hex.paths_hex.push('a');
    assert_eq!(ccd_rebuild_from_snapshot(&odd_hex).err(), Some(-1));
    let mut bad_char = snap.clone();
    bad_char.modes_hex = "zz".repeat(bad_char.modes_hex.len() / 2);
    assert_eq!(ccd_rebuild_from_snapshot(&bad_char).err(), Some(-1));

    // 0 长度快照形状一致 → 空数组
    let empty = ccd_make_snapshot(&[], &[], 0, 0, &[]);
    let (rp, rm) = ccd_rebuild_from_snapshot(&empty).expect("0 长度应允许");
    assert!(rp.is_empty() && rm.is_empty());
}

// ---- 返回码文案 -------------------------------------------------------------

#[test]
fn rc_hint_matches_python_messages() {
    assert_eq!(
        ccd_rc_hint(5),
        "Windows 拒绝访问：当前是锁屏/安全桌面或非控制台会话；解锁回到桌面后重试"
    );
    assert_eq!(ccd_rc_hint(31), "显示模式不受支持（设备返回失效）");
    assert_eq!(ccd_rc_hint(87), "参数无效（拓扑数据被系统判为非法）");
    assert_eq!(ccd_rc_hint(1168), "找不到对应的显示设备");
    assert_eq!(ccd_rc_hint(0), "");
    assert_eq!(ccd_rc_hint(1), "");
    assert_eq!(ccd_rc_hint(999), "");
}

#[test]
fn topology_error_and_event_messages_match_python() {
    assert_eq!(
        topo_apply_error(87),
        "SetDisplayConfig 失败 rc=87：参数无效（拓扑数据被系统判为非法）（拓扑未改动）"
    );
    assert_eq!(
        topo_apply_error(1),
        "SetDisplayConfig 失败 rc=1（拓扑未改动）"
    );
    let denied = topo_apply_error(5);
    assert!(denied.contains("拒绝访问"));
    assert!(denied.contains("解锁回到桌面后重试"));
    assert!(denied.ends_with("（拓扑未改动）"));

    assert_eq!(topo_off_verify_error(true, 0), "回读未确认断开，已回滚");
    assert_eq!(topo_off_verify_error(false, 0), "主屏接班没生效，已回滚");
    assert_eq!(
        topo_off_verify_error(true, 5),
        "回读未确认断开，已回滚；回滚失败 rc=5（请用 --screen on 重试）"
    );
    assert_eq!(
        topo_off_verify_error(false, 87),
        "主屏接班没生效，已回滚；回滚失败 rc=87（请用 --screen on 重试）"
    );

    assert_eq!(
        TOPO_ON_VERIFY_ERROR,
        "接回后回读未确认 ACTIVE（已重试）；亮度未写，请检测"
    );
    assert_eq!(
        TOPO_ON_DENIED_EVENT,
        "接回显示器：Windows 拒绝访问（锁屏或非控制台会话），请在桌面上重试"
    );
    assert_eq!(
        topo_on_fallback_event(87),
        "接回显示器：第一套参数被 Windows 拒绝（rc=87），已自动换一种方式重试"
    );
}

// ---- 布局几何 ---------------------------------------------------------------

/// 一块活在 (0,0) 的 2560x1440 屏：paths[0] ACTIVE 指向 modes[1]。
fn active_layout_fixture() -> (Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>, Vec<RawPathRow>) {
    let mut paths = vec![make_path(0, 100, (1 << 16) | 0xFFFF, true), make_path(1, 200, 0, false)];
    paths[1].sourceInfo.Anonymous.modeInfoIdx = CCD_MODE_IDX_INVALID;
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); 4];
    modes[1] = make_source_mode(0, 7, 2560, 1440, 0, 0);
    let rows = vec![
        RawPathRow {
            path_index: 0,
            anchor: "A1".into(),
            active: true,
            connected: true,
            gdi: "\\\\.\\DISPLAY1".into(),
            src_id: 0,
            tgt_id: 100,
            luid_low: 7,
            ..Default::default()
        },
        RawPathRow {
            path_index: 1,
            anchor: "A2".into(),
            active: false,
            connected: true,
            src_id: 1,
            tgt_id: 200,
            luid_low: 7,
            ..Default::default()
        },
    ];
    (paths, modes, rows)
}

#[test]
fn free_origin_and_live_size() {
    let (paths, modes, rows) = active_layout_fixture();
    assert_eq!(ccd_free_origin(&rows, &paths, &modes), 2560);
    assert_eq!(ccd_live_size(&rows, &paths, &modes), (2560, 1440));

    // 没有活动屏 → 退回 1920x1080
    let mut rows_off = rows.clone();
    rows_off[0].active = false;
    assert_eq!(ccd_live_size(&rows_off, &paths, &modes), (1920, 1080));

    // source mode 宽高为 0 → 跳过并退回
    let mut modes_zero = modes.clone();
    modes_zero[1] = make_source_mode(0, 7, 0, 0, 0, 0);
    assert_eq!(ccd_live_size(&rows, &paths, &modes_zero), (1920, 1080));

    // modeInfoIdx = INVALID → 跳过
    let mut paths_invalid = paths.clone();
    paths_invalid[0].sourceInfo.Anonymous.modeInfoIdx = CCD_MODE_IDX_INVALID;
    assert_eq!(ccd_live_size(&rows, &paths_invalid, &modes), (1920, 1080));

    // mode 下标越界 → 跳过
    let mut paths_oob = paths.clone();
    paths_oob[0].sourceInfo.Anonymous.modeInfoIdx = (9 << 16) | 0xFFFF;
    assert_eq!(ccd_live_size(&rows, &paths_oob, &modes), (1920, 1080));

    // 未连接 / 非 active 的行也跳过
    let mut rows_disconnected = rows.clone();
    rows_disconnected[0].connected = false;
    assert_eq!(ccd_live_size(&rows_disconnected, &paths, &modes), (1920, 1080));
}

#[test]
fn layout_by_anchor_only_includes_active_connected_with_valid_source_mode() {
    let paths = vec![
        make_path(0, 100, (1 << 16) | 0xFFFF, true), // A1 -> modes[1]
        make_path(1, 200, (3 << 16) | 0xFFFF, true), // A2 -> modes[3]
        make_path(2, 300, CCD_MODE_IDX_INVALID, true), // A4 INVALID
        make_path(3, 400, (9 << 16) | 0xFFFF, true), // A5 越界
        make_path(4, 500, (2 << 16) | 0xFFFF, true), // A6 尺寸为 0
        make_path(5, 600, (1 << 16) | 0xFFFF, false), // A3 inactive
    ];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); 4];
    modes[1] = make_source_mode(0, 7, 2560, 1440, 0, 0);
    modes[2] = make_source_mode(9, 7, 0, 0, 500, 500);
    modes[3] = make_source_mode(1, 7, 1920, 1080, -1920, 0);

    let mut rows: Vec<RawPathRow> = (0..6)
        .map(|i| RawPathRow {
            path_index: i,
           ..Default::default()
        })
        .collect();
    rows[0].anchor = "A1".into();
    rows[0].active = true;
    rows[0].connected = true;
    rows[1].anchor = "A2".into();
    rows[1].active = true;
    rows[1].connected = true;
    rows[2].anchor = "A4".into();
    rows[2].active = true;
    rows[2].connected = true;
    rows[3].anchor = "A5".into();
    rows[3].active = true;
    rows[3].connected = true;
    rows[4].anchor = "A6".into();
    rows[4].active = true;
    rows[4].connected = true;
    rows[5].anchor = "A3".into();
    rows[5].active = false;
    rows[5].connected = true;

    let map = ccd_layout_by_anchor(&rows, &paths, &modes);
    assert_eq!(map.len(), 2);
    assert_eq!(map.get("A1"), Some(&(0, 0, 2560, 1440)));
    assert_eq!(map.get("A2"), Some(&(-1920, 0, 1920, 1080)));
    assert!(!map.contains_key("A3"));
    assert!(!map.contains_key("A4"));
    assert!(!map.contains_key("A5"));
    assert!(!map.contains_key("A6"));
    let rects = ccd_layout_rects(&rows, &paths, &modes);
    assert_eq!(rects.len(), 2);
    assert!(rects.contains(&(0, 0, 2560, 1440)));
    assert!(rects.contains(&(-1920, 0, 1920, 1080)));
}

#[test]
fn place_prefers_saved_position_and_avoids_overlap() {
    let rects = vec![(0, 0, 2560, 1440)];
    // 原位置不重叠 → 摆回原位（副屏在左边）
    assert_eq!(ccd_place(Some((-1920, 0)), 1920, 1080, &rects), (-1920, 0));
    // 原位置与主屏重叠 → 退回桌面最右边（否则 SetDisplayConfig rc=87）
    assert_eq!(ccd_place(Some((0, 0)), 1920, 1080, &rects), (2560, 0));
    // 没记过位置 → 最右边
    assert_eq!(ccd_place(None, 1920, 1080, &rects), (2560, 0));
    // 恰好贴着右边缘不算重叠
    assert_eq!(ccd_place(Some((2560, 0)), 1920, 1080, &rects), (2560, 0));
    // 恰好贴着下边缘不算重叠
    assert_eq!(ccd_place(Some((0, 1440)), 1920, 1080, &rects), (0, 1440));
    // 与主屏底部重叠 → 最右边
    assert_eq!(ccd_place(Some((0, 1300)), 1920, 200, &rects), (2560, 0));
    // 桌面为空 → (0,0)
    assert_eq!(ccd_place(None, 1920, 1080, &[]), (0, 0));
    // 多屏 → 取最右边界
    let two = vec![(0, 0, 2560, 1440), (2560, 0, 1920, 1080)];
    assert_eq!(ccd_place(None, 1920, 1080, &two), (4480, 0));
    assert_eq!(ccd_place(Some((-1920, 0)), 1920, 1080, &two), (-1920, 0));
}

#[test]
fn append_source_mode_uses_nongdi_and_leaves_original_untouched() {
    // Python `_modes()`：6 条 infoType/id 与 ROWS_RAW 对齐
    let modes = vec![
        make_info_mode(1, 0, 7),
        make_info_mode(2, 100, 7),
        make_info_mode(3, 100, 7),
        make_info_mode(1, 1, 7),
        make_info_mode(2, 200, 7),
        make_info_mode(3, 200, 7),
    ];
    let before = ccd_slice_bytes(&modes, 6);
    let (grown, idx) = ccd_append_source_mode(&modes, 6, 0x0001_0CBD, 0, 2, 2560, 1440, 2560, 0);
    assert_eq!(idx, 6);
    assert_eq!(grown.len(), 7);
    let m = &grown[6];
    assert_eq!(m.infoType.0 as u32, CCD_TYPE_SOURCE);
    assert_eq!(m.id, 2);
    assert_eq!(m.adapterId.LowPart, 0x0001_0CBD);
    assert_eq!(m.adapterId.HighPart, 0);
    let sm = source_of(m);
    assert_eq!((sm.width, sm.height), (2560, 1440));
    // Windows 自己给 source mode 填的就是 NONGDI（Python 口径 = 4）；填 32BPP 会被拒
    assert_eq!(sm.pixelFormat.0, CCD_PIXELFORMAT_NONGDI);
    assert_eq!(CCD_PIXELFORMAT_NONGDI, 4);
    assert_eq!((sm.position.x, sm.position.y), (2560, 0));
    // 原数组没被带脏
    assert_eq!(ccd_slice_bytes(&modes, 6), before);
    // 原有 6 条内容也原样复制
    assert_eq!(ccd_slice_bytes(&grown, 6), before);
}

#[test]
fn capture_positions_records_only_wanted_active_physical_screens() {
    // 对应 Python `_raw_with_pos`：A2 的 source mode 在 modes[3]，摆在 (-1920,0)
    let paths = vec![make_path(0, 100, 0xFFFF, true), make_path(1, 200, (3 << 16) | 0xFFFF, true)];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); 4];
    modes[0] = make_source_mode(0, 7, 2560, 1440, 0, 0);
    modes[3] = make_source_mode(1, 7, 1920, 1080, -1920, 0);
    let rows = vec![
        RawPathRow {
            path_index: 0,
            anchor: "A1".into(),
            active: true,
            connected: true,
            gdi: "\\\\.\\DISPLAY1".into(),
            vdd: false,
            ..Default::default()
        },
        RawPathRow {
            path_index: 1,
            anchor: "A2".into(),
            active: true,
            connected: true,
            gdi: "\\\\.\\DISPLAY2".into(),
            vdd: false,
            ..Default::default()
        },
    ];
    let got = ccd_capture_positions(&strs(&["A2"]), &paths, &modes, 4, &rows);
    assert_eq!(got.len(), 1);
    assert_eq!(got.get("A2"), Some(&(-1920, 0, 1920, 1080)));

    // 没被勾选的锚点、inactive、VDD 都不记
    let off = ccd_capture_positions(&strs(&["A1"]), &paths, &modes, 4, &rows);
    assert_eq!(off.get("A1"), Some(&(0, 0, 2560, 1440)));
    assert!(!off.contains_key("A2"));
    let mut rows_vdd = rows.clone();
    rows_vdd[1].vdd = true;
    assert!(ccd_capture_positions(&strs(&["A2"]), &paths, &modes, 4, &rows_vdd).is_empty());
    let mut rows_inactive = rows.clone();
    rows_inactive[1].active = false;
    assert!(ccd_capture_positions(&strs(&["A2"]), &paths, &modes, 4, &rows_inactive).is_empty());

    // mc 限制：mc=3 时 modes[3] 不可达 → 不记录
    assert!(ccd_capture_positions(&strs(&["A2"]), &paths, &modes, 3, &rows).is_empty());
    // 宽高为 0 不记录
    let mut modes_zero = modes.clone();
    modes_zero[3] = make_source_mode(1, 7, 0, 0, -1920, 0);
    assert!(ccd_capture_positions(&strs(&["A2"]), &paths, &modes_zero, 4, &rows).is_empty());
}

#[test]
fn fill_missing_source_modes_prefers_saved_position_and_size() {
    let (paths, mut modes, rows) = active_layout_fixture();
    // 现有桌面：A1 (0,0,2560,1440)；A2 计划项缺 source mode
    modes.truncate(2); // modes[0] 空、modes[1] = A1 的 source mode
    let mut plan = vec![OnPlanItem {
        path_index: 1,
        anchor: "A2".into(),
        src_id: 1,
        tgt_id: 200,
        luid_low: 7,
        tgt_adapter_low: 7,
        source_mode_idx: None,
        make_source_mode: true,
        ..Default::default()
    }];
    let mut want = BTreeMap::new();
    want.insert("A2".to_string(), (-1920, 0, 1920, 1080));
    let mut preferred_calls = 0usize;
    let (grown, new_mc) = ccd_fill_missing_source_modes_with(
        &paths,
        modes,
        2,
        &rows,
        &mut plan,
        &want,
        |_low, _high, _tgt| {
            preferred_calls += 1;
            Some((2560, 1440))
        },
    );
    assert_eq!(preferred_calls, 0, "记过位置就不该再问首选分辨率");
    assert_eq!(new_mc, 3);
    assert_eq!(grown.len(), 3);
    assert_eq!(plan[0].source_mode_idx, Some(2));
    assert!(!plan[0].make_source_mode);
    let sm = source_of(&grown[2]);
    assert_eq!((sm.position.x, sm.position.y), (-1920, 0));
    assert_eq!((sm.width, sm.height), (1920, 1080));
    assert_eq!(sm.pixelFormat.0, CCD_PIXELFORMAT_NONGDI);
    assert_eq!(grown[2].id, 1);
    assert_eq!(grown[2].adapterId.LowPart, 7);
}

#[test]
fn fill_missing_source_modes_uses_preferred_then_right_edge() {
    let (paths, modes, rows) = active_layout_fixture();
    let mut plan = vec![OnPlanItem {
        path_index: 1,
        anchor: "A2".into(),
        src_id: 1,
        tgt_id: 200,
        luid_low: 7,
        tgt_adapter_low: 7,
        source_mode_idx: None,
        make_source_mode: true,
        ..Default::default()
    }];
    let want: BTreeMap<String, Rect> = BTreeMap::new();
    let calls = RefCell::new(Vec::new());
    let (grown, new_mc) = ccd_fill_missing_source_modes_with(
        &paths,
        modes,
        4,
        &rows,
        &mut plan,
        &want,
        |low, high, tgt| {
            calls.borrow_mut().push((low, high, tgt));
            Some((2560, 1440))
        },
    );
    assert_eq!(*calls.borrow(), vec![(7, 0, 200)]);
    assert_eq!(new_mc, 5);
    let sm = source_of(&grown[4]);
    // 现有活动屏在 (0,0) → 新屏落在桌面最右边
    assert_eq!((sm.position.x, sm.position.y), (2560, 0));
    assert_eq!((sm.width, sm.height), (2560, 1440));
    assert_eq!(plan[0].source_mode_idx, Some(4));
}

#[test]
fn fill_missing_source_modes_falls_back_to_live_size_and_avoids_saved_overlap() {
    let (paths, modes, rows) = active_layout_fixture();
    let make_plan = || {
        vec![OnPlanItem {
            path_index: 1,
            anchor: "A2".into(),
            src_id: 1,
            tgt_id: 200,
            luid_low: 7,
            tgt_adapter_low: 7,
            source_mode_idx: None,
            make_source_mode: true,
            ..Default::default()
        }]
    };
    let want: BTreeMap<String, Rect> = BTreeMap::new();

    // 首选分辨率查不到 → 抄活动屏尺寸（2560x1440），位置仍在最右边
    let mut plan = make_plan();
    let (grown, new_mc) =
        ccd_fill_missing_source_modes_with(&paths, modes.clone(), 4, &rows, &mut plan, &want, |_, _, _| None);
    assert_eq!(new_mc, 5);
    let sm = source_of(&grown[4]);
    assert_eq!((sm.width, sm.height), (2560, 1440));
    assert_eq!((sm.position.x, sm.position.y), (2560, 0));

    // 记过的位置与现有屏重叠 → 退回最右边，但尺寸仍按记过的
    let mut want_overlap = BTreeMap::new();
    want_overlap.insert("A2".to_string(), (0, 0, 1920, 1080));
    let mut plan2 = make_plan();
    let (grown2, _mc2) = ccd_fill_missing_source_modes_with(
        &paths,
        modes,
        4,
        &rows,
        &mut plan2,
        &want_overlap,
        |_, _, _| Some((3840, 2160)),
    );
    let sm2 = source_of(&grown2[4]);
    assert_eq!((sm2.width, sm2.height), (1920, 1080), "尺寸照记录");
    assert_eq!((sm2.position.x, sm2.position.y), (2560, 0), "重叠则退回最右边");

    // 没有活动屏且首选也查不到 → 1920x1080，位置 (0,0)
    let mut rows_off = rows.clone();
    rows_off[0].active = false;
    let want_empty: BTreeMap<String, Rect> = BTreeMap::new();
    let mut paths_for_empty = paths.clone();
    paths_for_empty[0] = make_path(0, 100, CCD_MODE_IDX_INVALID, false);
    let mut plan3 = make_plan();
    let (grown3, _mc3) = ccd_fill_missing_source_modes_with(
        &paths_for_empty,
        vec![],
        0,
        &rows_off,
        &mut plan3,
        &want_empty,
        |_, _, _| None,
    );
    let sm3 = source_of(&grown3[0]);
    assert_eq!((sm3.width, sm3.height), (1920, 1080));
    assert_eq!((sm3.position.x, sm3.position.y), (0, 0));
    assert_eq!(plan3[0].source_mode_idx, Some(0));
}

#[test]
fn fill_missing_source_modes_no_need_returns_unchanged_and_multi_items_row_up() {
    let (paths, modes, rows) = active_layout_fixture();
    let want: BTreeMap<String, Rect> = BTreeMap::new();

    // 不需要补 → 原样返回，不调用首选查询
    let mut no_need = vec![OnPlanItem {
        path_index: 1,
        anchor: "A2".into(),
        source_mode_idx: Some(0),
        make_source_mode: false,
        ..Default::default()
    }];
    let calls = RefCell::new(0usize);
    let (same, same_mc) = ccd_fill_missing_source_modes_with(
        &paths,
        modes.clone(),
        4,
        &rows,
        &mut no_need,
        &want,
        |_, _, _| {
            *calls.borrow_mut() += 1;
            Some((1, 1))
        },
    );
    assert_eq!(*calls.borrow(), 0);
    assert_eq!(same.len(), 4);
    assert_eq!(same_mc, 4);
    assert_eq!(ccd_slice_bytes(&same, 4), ccd_slice_bytes(&modes, 4));

    // 两块都缺 source mode → 依次右排，互不重叠
    let mut plan = vec![
        OnPlanItem {
            path_index: 1,
            anchor: "A2".into(),
            src_id: 1,
            tgt_id: 200,
            luid_low: 7,
            tgt_adapter_low: 7,
            source_mode_idx: None,
            make_source_mode: true,
            ..Default::default()
        },
        OnPlanItem {
            path_index: 2,
            anchor: "A3".into(),
            src_id: 2,
            tgt_id: 300,
            luid_low: 7,
            tgt_adapter_low: 7,
            source_mode_idx: None,
            make_source_mode: true,
            ..Default::default()
        },
    ];
    let (grown, new_mc) = ccd_fill_missing_source_modes_with(
        &paths,
        modes.clone(),
        4,
        &rows,
        &mut plan,
        &want,
        |_, _, _| None, // 走 live_size → 2560x1440
    );
    assert_eq!(new_mc, 6);
    assert_eq!(grown.len(), 6);
    assert_eq!(plan[0].source_mode_idx, Some(4));
    assert_eq!(plan[1].source_mode_idx, Some(5));
    let sm_a2 = source_of(&grown[4]);
    let sm_a3 = source_of(&grown[5]);
    assert_eq!((sm_a2.position.x, sm_a2.position.y), (2560, 0));
    assert_eq!((sm_a3.position.x, sm_a3.position.y), (5120, 0));
}

#[test]
fn apply_plan_writes_bitexact_layout() {
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); 2];
    paths[0].sourceInfo.statusFlags = 0xFF;
    paths[0].targetInfo.statusFlags = 0xFF;
    let plan = vec![OnPlanItem {
        path_index: 0,
        anchor: "A2".into(),
        source_mode_idx: Some(3),
        target_mode_idx: Some(4),
        desktop_mode_idx: Some(5),
        ..Default::default()
    }];
    let done = ccd_apply_plan_on(&mut paths, &plan);
    assert_eq!(done, strs(&["A2"]));
    assert!(paths[0].flags & CCD_PATH_ACTIVE != 0);
    assert_eq!(src_idx(&paths[0]), 0x0003_FFFF);
    assert_eq!(tgt_idx(&paths[0]), 0x0004_0005);
    assert_eq!(paths[0].sourceInfo.statusFlags, 0);
    assert_eq!(paths[0].targetInfo.statusFlags, 0);
    // 未在计划里的 path 不被动
    assert_eq!(paths[1].flags, 0);
    assert_eq!(tgt_idx(&paths[1]), 0);
}

#[test]
fn apply_plan_keeps_source_and_lets_target_be_invalid() {
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default()];
    let plan = vec![OnPlanItem {
        path_index: 0,
        anchor: "A2".into(),
        source_mode_idx: Some(3),
        target_mode_idx: None,
        desktop_mode_idx: None,
        ..Default::default()
    }];
    let done = ccd_apply_plan_on(&mut paths, &plan);
    assert_eq!(done, strs(&["A2"]));
    assert_eq!(src_idx(&paths[0]), 0x0003_FFFF);
    // 真机矩阵：target/desktop 可以 INVALID 交给 Windows
    assert_eq!(tgt_idx(&paths[0]), CCD_MODE_IDX_INVALID);
    assert!(paths[0].flags & CCD_PATH_ACTIVE != 0);
}

#[test]
fn apply_plan_never_writes_invalid_source() {
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default()];
    let plan = vec![OnPlanItem {
        path_index: 0,
        anchor: "A2".into(),
        source_mode_idx: None,
        target_mode_idx: Some(4),
        desktop_mode_idx: Some(5),
        make_source_mode: true,
        ..Default::default()
    }];
    let done = ccd_apply_plan_on(&mut paths, &plan);
    assert!(done.is_empty());
    // 整条跳过：flags 未置 ACTIVE、modeInfoIdx 未被动过（硬写 INVALID 必 rc=87）
    assert_eq!(paths[0].flags, 0);
    assert_eq!(src_idx(&paths[0]), 0);
    assert_eq!(tgt_idx(&paths[0]), 0);
}

#[test]
fn apply_plan_masks_mode_indices_to_32_bits_like_python() {
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default()];
    let plan = vec![OnPlanItem {
        path_index: 0,
        anchor: "A".into(),
        source_mode_idx: Some(0x0001_2345),
        target_mode_idx: Some(0x0001_0001),
        desktop_mode_idx: Some(0x0002_0002),
        ..Default::default()
    }];
    ccd_apply_plan_on(&mut paths, &plan);
    // Python: ((s << 16) | 0xFFFF) & 0xFFFFFFFF（u32 本身已是 32 位，无需再掩码）
    let want_src = (0x0001_2345u32 << 16) | 0xFFFF;
    let want_tgt = (0x0001_0001u32 << 16) | 0x0002_0002;
    assert_eq!(src_idx(&paths[0]), want_src);
    assert_eq!(tgt_idx(&paths[0]), want_tgt);
}

// ---- plan_off 护栏 ----------------------------------------------------------

#[test]
fn plan_off_hands_over_primary_to_other_physical_screen() {
    let rows = fixture_rows();
    let primary = strs(&["DISPLAY1"]);
    // 与 Python 一致：dev_to_index=None 时按 row.index 匹配
    let (plan, errs, noop) = topology_plan_off(&[0], &rows, Some(&primary), None, None, false);
    assert!(errs.is_empty());
    assert!(!noop);
    assert_eq!(plan.off, strs(&["A1"]));
    assert_eq!(plan.heir.as_deref(), Some("A2"));
    assert!(plan.heir_active);

    // dev_to_index 给定时按 ACTIVE source 的 gdi 匹配（同一结果）
    let dev_map = fixture_dev_map();
    let (plan2, errs2, noop2) =
        topology_plan_off(&[0], &rows, Some(&primary), Some(&dev_map), None, false);
    assert!(errs2.is_empty());
    assert!(!noop2);
    assert_eq!(plan2, plan);
}

#[test]
fn plan_off_hands_over_primary_to_vdd_when_all_physical_off() {
    let rows = fixture_rows();
    let primary = strs(&["DISPLAY1"]);
    let (plan, errs, _noop) = topology_plan_off(&[0, 1], &rows, Some(&primary), None, None, false);
    assert!(errs.is_empty());
    assert_eq!(plan.off, strs(&["A1", "A2"]));
    assert_eq!(plan.heir.as_deref(), Some("V1"));
    assert!(!plan.heir_active, "VDD 当前断着，需要先接回");
}

#[test]
fn plan_off_refuses_when_nothing_left_to_carry_primary() {
    let rows: Vec<RawPathRow> = fixture_rows().into_iter().filter(|r| !r.vdd).collect();
    let primary = strs(&["DISPLAY1"]);
    let (plan, errs, _noop) = topology_plan_off(&[0, 1], &rows, Some(&primary), None, None, false);
    assert!(plan.off.is_empty());
    assert!(plan.heir.is_none());
    assert!(errs.iter().any(|e| e.contains("一块屏都不剩")));
    assert_eq!(
        errs[0],
        "断开后桌面上就一块屏都不剩（会黑屏），Windows 不允许。\n\
         先留一块屏当主显示器，或把虚拟显示器接上再试。"
    );
}

#[test]
fn plan_off_never_targets_vdd_by_default() {
    let rows = fixture_rows();
    let primary = strs(&["DISPLAY1"]);
    let (plan, errs, noop) = topology_plan_off(&[2], &rows, Some(&primary), None, None, false);
    assert!(plan.off.is_empty());
    assert!(plan.heir.is_none());
    assert!(!noop);
    assert_eq!(
        errs,
        vec!["没有可断开的屏（VDD 不作目标，未连接的屏也断不了）".to_string()]
    );
    assert!(errs[0].contains("VDD"));
}

#[test]
fn plan_off_vdd_can_be_target_when_explicitly_allowed() {
    // Python TopologyVddTargetTest 夹具：P 物理 ACTIVE、V 虚拟 ACTIVE
    let rows = vec![
        RawPathRow {
            path_index: 0,
            index: Some(0),
            anchor: "P".into(),
            active: true,
            connected: true,
            gdi: "\\\\.\\DISPLAY1".into(),
            vdd: false,
            ..Default::default()
        },
        RawPathRow {
            path_index: 1,
            index: Some(2),
            anchor: "V".into(),
            active: true,
            connected: true,
            gdi: "\\\\.\\DISPLAY92".into(),
            vdd: true,
            ..Default::default()
        },
    ];
    let mut dev = BTreeMap::new();
    dev.insert("DISPLAY1".to_string(), 0);
    dev.insert("DISPLAY92".to_string(), 2);

    // 默认路径不许把虚拟屏当断开目标
    let (plan, errs, noop) = topology_plan_off(&[2], &rows, None, Some(&dev), None, false);
    assert!(plan.off.is_empty());
    assert!(errs.iter().any(|e| e.contains("VDD")));
    assert!(!noop);

    // 显式允许 → 可以作为断开目标；没有主屏交接（primary 为空）
    let (plan2, errs2, noop2) = topology_plan_off(&[2], &rows, None, Some(&dev), None, true);
    assert!(errs2.is_empty());
    assert!(!noop2);
    assert_eq!(plan2.off, strs(&["V"]));
    assert!(plan2.heir.is_none());
    assert!(!plan2.heir_active);
}

#[test]
fn plan_off_honours_explicit_heir_and_rejects_missing_one() {
    let rows = fixture_rows();
    let primary = strs(&["DISPLAY1"]);

    let (plan, errs, _) = topology_plan_off(&[0], &rows, Some(&primary), None, Some("V1"), false);
    assert!(errs.is_empty());
    assert_eq!(plan.off, strs(&["A1"]));
    assert_eq!(plan.heir.as_deref(), Some("V1"));
    assert!(!plan.heir_active);

    let (bad, errs2, _) = topology_plan_off(&[0], &rows, Some(&primary), None, Some("A9"), false);
    assert!(bad.off.is_empty());
    assert!(bad.heir.is_none());
    assert_eq!(
        errs2,
        vec!["指定接班的屏不在了（可能刚被拔掉），请重新选择".to_string()]
    );

    // 空串接班名按「未指定」处理（Python falsy）
    let (auto, errs3, _) = topology_plan_off(&[0], &rows, Some(&primary), None, Some(""), false);
    assert!(errs3.is_empty());
    assert_eq!(auto.heir.as_deref(), Some("A2"));
}

#[test]
fn plan_off_auto_heir_prefers_physical_over_vdd_even_if_vdd_first() {
    let rows = vec![
        RawPathRow {
            path_index: 0,
            index: Some(2),
            anchor: "V1".into(),
            active: true,
            connected: true,
            gdi: "\\\\.\\DISPLAY92".into(),
            vdd: true,
            ..Default::default()
        },
        RawPathRow {
            path_index: 1,
            index: Some(0),
            anchor: "A1".into(),
            active: true,
            connected: true,
            gdi: "\\\\.\\DISPLAY1".into(),
            vdd: false,
            ..Default::default()
        },
        RawPathRow {
            path_index: 2,
            index: Some(1),
            anchor: "A2".into(),
            active: true,
            connected: true,
            gdi: "\\\\.\\DISPLAY2".into(),
            vdd: false,
            ..Default::default()
        },
    ];
    let primary = strs(&["DISPLAY1"]);
    let (plan, errs, _) = topology_plan_off(&[0], &rows, Some(&primary), None, None, false);
    assert!(errs.is_empty());
    assert_eq!(plan.off, strs(&["A1"]));
    assert_eq!(plan.heir.as_deref(), Some("A2"), "物理屏优先于虚拟屏");
    assert!(plan.heir_active);
}

#[test]
fn plan_off_noop_when_target_already_inactive() {
    let mut rows = fixture_rows();
    rows[1].active = false;
    let primary = strs(&["DISPLAY1"]);
    let (plan, errs, noop) = topology_plan_off(&[1], &rows, Some(&primary), None, None, false);
    assert!(errs.is_empty());
    assert!(noop);
    assert!(plan.off.is_empty());
    assert!(plan.heir.is_none());
    assert!(!plan.heir_active);

    let dev_map = fixture_dev_map();
    let (plan2, errs2, noop2) =
        topology_plan_off(&[1], &rows, Some(&primary), Some(&dev_map), None, false);
    assert!(errs2.is_empty());
    assert!(noop2);
    assert!(plan2.off.is_empty());
}

#[test]
fn plan_off_matches_active_gdi_only_not_aliases() {
    // A2 折叠后 aliases 里混进了 DISPLAY1，但当前 ACTIVE 的 gdi 是 DISPLAY2
    let mut rows = fixture_rows();
    rows[1].aliases = strs(&["\\\\.\\DISPLAY2", "\\\\.\\DISPLAY1"]);
    let dev_map = fixture_dev_map();
    let primary = strs(&["DISPLAY1"]);
    let (plan, errs, _noop) = topology_plan_off(&[0], &rows, Some(&primary), Some(&dev_map), None, false);
    assert!(errs.is_empty());
    // 只勾了 index 0（主屏）：只摘 A1，A2 不应因 aliases 被卷进来
    assert_eq!(plan.off, strs(&["A1"]));
    assert_eq!(plan.heir.as_deref(), Some("A2"));

    // 只勾 index 1（副屏）：只摘 A2，不摘 A1
    let (plan2, errs2, _) = topology_plan_off(&[1], &rows, Some(&primary), Some(&dev_map), None, false);
    assert!(errs2.is_empty());
    assert_eq!(plan2.off, strs(&["A2"]));
    assert!(plan2.heir.is_none(), "主屏没被摘，无需交接");
}

#[test]
fn plan_off_empty_indices_means_all_physical_screens() {
    let rows = fixture_rows();
    let primary = strs(&["DISPLAY1"]);
    // dev_to_index=None：走 row.index 分支，idx 为空 → 不过滤 → 所有非 VDD 屏
    let (plan, errs, _) = topology_plan_off(&[], &rows, Some(&primary), None, None, false);
    assert!(errs.is_empty());
    assert_eq!(plan.off, strs(&["A1", "A2"]));
    assert_eq!(plan.heir.as_deref(), Some("V1"));
    assert!(!plan.heir_active);

    // dev_to_index 给定且 idx 为空 → wanted_names=None → 同样全选
    let dev_map = fixture_dev_map();
    let (plan2, errs2, _) = topology_plan_off(&[], &rows, Some(&primary), Some(&dev_map), None, false);
    assert!(errs2.is_empty());
    assert_eq!(plan2, plan);
}

#[test]
fn plan_off_connected_false_is_not_a_heir_candidate() {
    let mut rows = fixture_rows();
    rows[1].connected = false; // A2 拔线但残留 ACTIVE
    let primary = strs(&["DISPLAY1"]);
    let (plan, errs, _) = topology_plan_off(&[0, 1], &rows, Some(&primary), None, None, false);
    assert!(errs.is_empty());
    // 选中只看 ACTIVE，不要求 connected（残留 ACTIVE 的 A2 仍会被摘）；
    // 但候选接班要求 connected 且不在 off 里 → 只剩 V1
    assert_eq!(plan.off, strs(&["A1", "A2"]));
    assert_eq!(plan.heir.as_deref(), Some("V1"));
    assert!(!plan.heir_active);
}

// ---- plan_on 护栏 -----------------------------------------------------------

#[test]
fn plan_on_picks_free_source_and_computes_mode_indices() {
    let rows = plan_on_rows();
    let snapshot = rows.clone();
    let (plan, errs, noop) = topology_plan_on(&strs(&["A2"]), &rows, &plan_on_entries(), false);
    assert!(errs.is_empty());
    assert!(!noop);
    assert_eq!(plan.len(), 1);
    let item = &plan[0];
    assert_eq!(item.path_index, 1, "source id 小的 path 胜出");
    assert_eq!(item.anchor, "A2");
    assert_eq!(item.src_id, 1);
    assert_eq!(item.tgt_id, 200);
    assert_eq!(item.source_mode_idx, Some(3));
    assert_eq!(item.target_mode_idx, Some(4));
    assert_eq!(item.desktop_mode_idx, Some(5));
    assert!(!item.make_source_mode);
    // 输入行不被改动
    assert_eq!(rows, snapshot);
}

#[test]
fn plan_on_is_idempotent_for_already_active_anchor() {
    let rows = plan_on_rows();
    let (plan, errs, noop) = topology_plan_on(&strs(&["A1"]), &rows, &plan_on_entries(), false);
    assert!(plan.is_empty());
    assert!(errs.is_empty());
    assert!(noop);
}

#[test]
fn plan_on_refuses_vdd_and_missing_anchor() {
    let rows = plan_on_rows();
    let entries = plan_on_entries();

    let (plan, errs, noop) = topology_plan_on(&strs(&["V1"]), &rows, &entries, false);
    assert!(plan.is_empty());
    assert!(errs[0].contains("虚拟屏"));
    assert_eq!(errs[0], "虚拟屏 V1 不作接回目标");
    assert!(!noop);

    let (plan2, errs2, noop2) = topology_plan_on(&strs(&["NOPE"]), &rows, &entries, false);
    assert!(plan2.is_empty());
    assert!(errs2[0].contains("没有已连接的 path"));
    assert_eq!(errs2[0], "锚点 NOPE 在拓扑里没有已连接的 path（可能已拔线）");
    assert!(!noop2);

    // 混合：A2 可接、V1 被拒 → 有 plan 也有 errs
    let (plan3, errs3, _) = topology_plan_on(&strs(&["A2", "V1"]), &rows, &entries, false);
    assert_eq!(plan3.len(), 1);
    assert_eq!(plan3[0].anchor, "A2");
    assert_eq!(errs3.len(), 1);
    assert!(errs3[0].contains("虚拟屏"));
}

#[test]
fn plan_on_skips_source_used_by_another_active_screen() {
    let mut rows = plan_on_rows();
    rows[1].src_id = 0; // 和主屏抢同一个 source
    rows[2].src_id = 0;
    let (plan, errs, noop) = topology_plan_on(&strs(&["A2"]), &rows, &plan_on_entries(), false);
    assert!(plan.is_empty());
    assert!(errs[0].contains("没有空闲 source"));
    assert_eq!(errs[0], "锚点 A2 没有空闲 source（全被其它屏占用）");
    assert!(!noop);
}

#[test]
fn plan_on_mode_gone_marks_make_source_mode() {
    let rows = plan_on_rows();
    let (plan, errs, noop) = topology_plan_on(&strs(&["A2"]), &rows, &[], false);
    assert!(errs.is_empty());
    assert!(!noop);
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].source_mode_idx, None);
    assert!(plan[0].make_source_mode);
    assert_eq!(plan[0].target_mode_idx, None);
    assert_eq!(plan[0].desktop_mode_idx, None);
}

#[test]
fn plan_on_allows_missing_target_mode() {
    let rows = plan_on_rows();
    let entries = vec![ModeEntry {
        index: 3,
        info_type: CCD_TYPE_SOURCE,
        id: 1,
        adapter_low: None,
    }];
    let (plan, errs, _noop) = topology_plan_on(&strs(&["A2"]), &rows, &entries, false);
    assert!(errs.is_empty());
    assert_eq!(plan[0].source_mode_idx, Some(3));
    assert_eq!(plan[0].target_mode_idx, None);
    assert_eq!(plan[0].desktop_mode_idx, None);
    assert!(!plan[0].make_source_mode);
}

#[test]
fn plan_on_mode_pick_is_adapter_scoped_against_id_collision() {
    // 真机 rc=87 根因：VDD(adapter 2) 与物理屏(adapter 1) 的 src id 都是 0。
    // VDD 已 ACTIVE 占用 (adapter 2, src 0)，不能把物理屏的 (adapter 1, src 0) 误判为被占；
    // 现算 mode 时也必须挑 adapter 1 的 source mode，而不是 VDD 的 index 0。
    let rows = vec![
        RawPathRow {
            path_index: 0,
            anchor: "V1".into(),
            active: true,
            connected: true,
            vdd: true,
            src_id: 0,
            tgt_id: 300,
            luid_low: 2,
            tgt_adapter_low: 2,
            ..Default::default()
        },
        RawPathRow {
            path_index: 1,
            anchor: "A2".into(),
            active: false,
            connected: true,
            vdd: false,
            src_id: 0,
            tgt_id: 200,
            luid_low: 1,
            tgt_adapter_low: 1,
            ..Default::default()
        },
    ];
    let modes = vec![
        make_source_mode(0, 2, 1920, 1080, 0, 0), // index 0：VDD 的 source
        make_source_mode(0, 1, 2560, 1440, 0, 0), // index 1：物理屏的 source
        make_info_mode(2, 200, 1),                // index 2：target(adapter 1)
        make_info_mode(3, 200, 1),                // index 3：desktop(adapter 1)
    ];
    let entries = ccd_mode_entries(&modes, 4);
    let (plan, errs, noop) = topology_plan_on(&strs(&["A2"]), &rows, &entries, false);
    assert!(errs.is_empty());
    assert!(!noop);
    assert_eq!(plan.len(), 1);
    let item = &plan[0];
    assert_eq!(item.path_index, 1);
    assert_eq!(item.luid_low, 1);
    assert_eq!(item.source_mode_idx, Some(1), "必须挑 adapter 1 的 source mode");
    assert_eq!(item.target_mode_idx, Some(2));
    assert_eq!(item.desktop_mode_idx, Some(3));
    assert!(!item.make_source_mode);
}

#[test]
fn plan_on_allow_vdd_enables_vdd_target() {
    let mut rows = plan_on_rows();
    rows.push(RawPathRow {
        path_index: 4,
        anchor: "V2".into(),
        active: false,
        connected: true,
        vdd: true,
        src_id: 5,
        tgt_id: 500,
        ..Default::default()
    });
    let entries = plan_on_entries();
    let (plan, errs, _) = topology_plan_on(&strs(&["V2"]), &rows, &entries, false);
    assert!(plan.is_empty());
    assert_eq!(errs[0], "虚拟屏 V2 不作接回目标");

    let (plan2, errs2, noop2) = topology_plan_on(&strs(&["V2"]), &rows, &entries, true);
    assert!(errs2.is_empty());
    assert!(!noop2);
    assert_eq!(plan2.len(), 1);
    assert_eq!(plan2[0].anchor, "V2");
    assert_eq!(plan2[0].path_index, 4);
    assert_eq!(plan2[0].src_id, 5);
}

#[test]
fn plan_on_picks_deterministically_min_src_then_min_path_index() {
    let make_rows = |src_a: u32, path_a: usize, src_b: u32, path_b: usize| {
        let mut a = raw_row("A2", false, true, false, "");
        a.path_index = path_a;
        a.src_id = src_a;
        a.luid_low = 7;
        a.tgt_adapter_low = 7;
        let mut b = raw_row("A2", false, true, false, "");
        b.path_index = path_b;
        b.src_id = src_b;
        b.luid_low = 7;
        b.tgt_adapter_low = 7;
        vec![a, b]
    };
    // src 小的胜出，与出现顺序无关
    let rows = make_rows(3, 0, 1, 1);
    let (plan, errs, _) = topology_plan_on(&strs(&["A2"]), &rows, &[], false);
    assert!(errs.is_empty());
    assert_eq!(plan[0].path_index, 1);
    assert_eq!(plan[0].src_id, 1);

    let rows_rev = make_rows(1, 1, 3, 0);
    let (plan_rev, _, _) = topology_plan_on(&strs(&["A2"]), &rows_rev, &[], false);
    assert_eq!(plan_rev[0].path_index, 1);
    assert_eq!(plan_rev[0].src_id, 1);

    // src 相同 → pathIndex 小的胜出
    let rows_tie = make_rows(1, 5, 1, 4);
    let (plan_tie, _, _) = topology_plan_on(&strs(&["A2"]), &rows_tie, &[], false);
    assert_eq!(plan_tie[0].path_index, 4);
}

#[test]
fn plan_on_skips_empty_anchor_names() {
    let rows = plan_on_rows();
    let (plan, errs, noop) = topology_plan_on(&strs(&["", "A2"]), &rows, &plan_on_entries(), false);
    assert!(errs.is_empty());
    assert!(!noop);
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].anchor, "A2");
}

// ---- 位置记录合并 -----------------------------------------------------------

#[test]
fn merge_positions_shifts_new_entries_and_never_overwrites_existing() {
    let mut existing = BTreeMap::new();
    existing.insert("A9".to_string(), (10, 20, 30, 40));
    let mut captured = BTreeMap::new();
    captured.insert("A1".to_string(), (0, 0, 2560, 1440));
    captured.insert("A2".to_string(), (-2560, 0, 2560, 1440));
    merge_positions(&mut existing, &captured, (-1280, 0));
    assert_eq!(existing.get("A9"), Some(&(10, 20, 30, 40)));
    assert_eq!(existing.get("A1"), Some(&(-1280, 0, 2560, 1440)));
    assert_eq!(existing.get("A2"), Some(&(-3840, 0, 2560, 1440)));

    // 已有记录不覆盖（v2.01.11）：再次捕获 A1 不改变已有值
    let mut recaptured = BTreeMap::new();
    recaptured.insert("A1".to_string(), (999, 999, 100, 100));
    merge_positions(&mut existing, &recaptured, (0, 0));
    assert_eq!(existing.get("A1"), Some(&(-1280, 0, 2560, 1440)));

    // 交接主屏示例：A1 原在 (0,0)，平移量 (2560,0) → 记录为 (2560, 2560, 1440)
    let mut fresh = BTreeMap::new();
    let mut a1 = BTreeMap::new();
    a1.insert("A1".to_string(), (0, 0, 2560, 1440));
    merge_positions(&mut fresh, &a1, (2560, 0));
    assert_eq!(fresh.get("A1"), Some(&(2560, 0, 2560, 1440)));
}

// ---- 状态 / 结论 / 隐藏行 ----------------------------------------------------

#[test]
fn inactive_rows_lists_all_inactive_connected_screens_including_vdd() {
    let mut a2 = topo_row("A2", false, true, false, "");
    a2.friendly = "P2".into();
    let mut v1 = topo_row("V1", false, true, true, "\\\\.\\DISPLAY92");
    v1.friendly = "VDD by MTT".into();
    let rows = vec![
        topo_row("A1", true, true, false, "\\\\.\\DISPLAY1"),
        a2,
        v1,
        topo_row("A3", false, false, false, ""),
        topo_row("", false, true, false, "\\\\.\\DISPLAY5"),
    ];
    let got = topology_inactive_rows(Some(&rows));
    assert_eq!(got.len(), 2);
    assert_eq!(
        got[0],
        InactiveRow {
            anchor: "A2".into(),
            friendly: "P2".into(),
            gdi: String::new(),
            vdd: false
        }
    );
    assert_eq!(
        got[1],
        InactiveRow {
            anchor: "V1".into(),
            friendly: "VDD by MTT".into(),
            gdi: "\\\\.\\DISPLAY92".into(),
            vdd: true
        }
    );
}

#[test]
fn wanted_anchors_prefers_saved_selection_else_all_disconnected_physical() {
    let mut cfg = TopologyConfig {
        monitor_anchors: strs(&["A1", "A2"]),
        ..Default::default()
    };
    assert_eq!(topology_wanted_anchors(&cfg, Some(&[])), strs(&["A1", "A2"]));

    cfg.monitor_anchors = Vec::new();
    let rows = plan_on_rows();
    assert_eq!(topology_wanted_anchors(&cfg, Some(&rows)), strs(&["A2"]));

    let rows2 = vec![
        RawPathRow {
            anchor: "C".into(),
            active: false,
            connected: true,
            vdd: false,
            ..Default::default()
        },
        RawPathRow {
            anchor: "V".into(),
            active: false,
            connected: true,
            vdd: true,
            ..Default::default()
        },
        RawPathRow {
            anchor: "D".into(),
            active: false,
            connected: false,
            vdd: false,
            ..Default::default()
        },
        RawPathRow {
            anchor: "A".into(),
            active: false,
            connected: true,
            vdd: false,
            ..Default::default()
        },
        RawPathRow {
            anchor: "A".into(),
            active: false,
            connected: true,
            vdd: false,
            ..Default::default()
        },
        RawPathRow {
            anchor: "B".into(),
            active: true,
            connected: true,
            vdd: false,
            ..Default::default()
        },
        RawPathRow {
            anchor: String::new(),
            active: false,
            connected: true,
            vdd: false,
            ..Default::default()
        },
    ];
    // 排序去重，只取 connected + inactive + 非 VDD + 锚点非空
    assert_eq!(topology_wanted_anchors(&cfg, Some(&rows2)), strs(&["A", "C"]));

    // 保存的选择保留原顺序（不排序），并丢掉空锚点
    cfg.monitor_anchors = strs(&["B", "", "A"]);
    assert_eq!(topology_wanted_anchors(&cfg, Some(&rows2)), strs(&["B", "A"]));
}

#[test]
fn topology_state_and_verdict_on_off_unknown() {
    let mut a1 = topo_row("A1", true, true, false, "\\\\.\\DISPLAY1");
    a1.friendly = "P1".into();
    let a2 = topo_row("A2", false, true, false, "\\\\.\\DISPLAY2");
    let v1 = topo_row("V1", true, true, true, "\\\\.\\DISPLAY92");
    let rows = vec![a1.clone(), a2.clone(), v1.clone()];

    // 未配置锚点 → 只看非 VDD 物理屏（VDD 永远排除）
    let state = topology_state_from_rows(&[], &rows);
    assert_eq!(state.state, "on");
    assert_eq!(state.detail, "拓扑 ACTIVE=1/2");
    assert_eq!(state.rows.len(), 2);
    assert_eq!(state.rows[0].anchor, "A1");
    assert_eq!(state.rows[1].anchor, "A2");
    let verdict = screen_verdict_from(&state);
    assert_eq!(verdict.state, "on");
    assert_eq!(verdict.text, "屏幕：显示中（拓扑）");
    assert_eq!(verdict.evidence, "拓扑 ACTIVE=1/2");
    assert_eq!(
        verdict.detail,
        "依据：拓扑 ACTIVE=1/2｜物理电源键、Windows 自动熄屏不在拓扑追踪范围内"
    );

    // 全部物理屏 inactive → off（detail 用 inactive=total/total）
    let mut a1_off = a1.clone();
    a1_off.active = false;
    let off_rows = vec![a1_off, a2.clone(), v1.clone()];
    let state_off = topology_state_from_rows(&[], &off_rows);
    assert_eq!(state_off.state, "off");
    assert_eq!(state_off.detail, "拓扑 inactive=2/2，设备仍连接");
    let verdict_off = screen_verdict_from(&state_off);
    assert_eq!(verdict_off.state, "off");
    assert_eq!(verdict_off.text, "屏幕：已断开（拓扑）");
    assert_eq!(verdict_off.evidence, "拓扑 inactive=2/2，设备仍连接");
    assert_eq!(
        verdict_off.detail,
        "依据：拓扑 inactive=2/2，设备仍连接｜接回时按当前拓扑现算，再写亮度"
    );

    // 配置了锚点 → 只认这些锚点
    let state_a1 = topology_state_from_rows(&strs(&["A1"]), &rows);
    assert_eq!(state_a1.state, "on");
    assert_eq!(state_a1.detail, "拓扑 ACTIVE=1/1");
    let state_a2 = topology_state_from_rows(&strs(&["A2"]), &rows);
    assert_eq!(state_a2.state, "off");
    assert_eq!(state_a2.detail, "拓扑 inactive=1/1，设备仍连接");

    // 锚点对不上任何物理屏（含只指向 VDD）→ unknown
    for anchors in [strs(&["A9"]), strs(&["V1"]), Vec::<String>::new()] {
        if anchors.is_empty() {
            continue;
        }
        let st = topology_state_from_rows(&anchors, &rows);
        assert_eq!(st.state, "unknown");
        assert_eq!(st.detail, "拓扑里没有匹配的物理屏（未配置锚点？）");
        assert!(st.rows.is_empty());
        let v = screen_verdict_from(&st);
        assert_eq!(v.state, "unknown");
        assert_eq!(v.text, "屏幕：状态未知（拓扑）");
        assert_eq!(v.evidence, "拓扑里没有匹配的物理屏（未配置锚点？）");
        assert_eq!(
            v.detail,
            "依据：拓扑里没有匹配的物理屏（未配置锚点？）｜拓扑里没有匹配的物理屏（未配置锚点？）"
        );
    }

    // 只有 VDD 的拓扑 → unknown
    let vdd_only = vec![v1];
    let st_vdd = topology_state_from_rows(&[], &vdd_only);
    assert_eq!(st_vdd.state, "unknown");
    assert!(st_vdd.rows.is_empty());

    // topology_state_for 走 cfg.monitor_anchors
    let cfg = TopologyConfig {
        monitor_anchors: strs(&["A1"]),
        ..Default::default()
    };
    let via_cfg = topology_state_for(&cfg, Some(&rows));
    assert_eq!(via_cfg.state, "on");
    assert_eq!(via_cfg.detail, "拓扑 ACTIVE=1/1");

    // unknown 且 detail 为空 → 不拼分隔符
    let bare = ScreenVerdict::default();
    let v_bare = screen_verdict_from(&TopologyState {
        state: "weird".into(),
        detail: String::new(),
        rows: Vec::new(),
    });
    assert_eq!(v_bare.text, "屏幕：状态未知（拓扑）");
    assert_eq!(v_bare.detail, "依据：");
    let _ = bare;
}

// ---- 序号映射 ---------------------------------------------------------------

#[test]
fn short_dev_normalizes_prefix_case_and_whitespace() {
    assert_eq!(short_dev("\\\\.\\DISPLAY1"), "display1");
    assert_eq!(short_dev("DISPLAY1"), "display1");
    assert_eq!(short_dev("\\\\.\\display3"), "display3");
    assert_eq!(short_dev("  DISPLAY2  "), "display2");
    assert_eq!(short_dev(""), "");
    assert_eq!(short_dev("\\\\.\\"), "");
    assert_eq!(short_dev("a\\b\\DISPLAY9"), "display9");
}

#[test]
fn normalize_indices_sorts_and_dedups() {
    assert_eq!(normalize_indices(&[2, 0, 1, 0, 2]), vec![0, 1, 2]);
    assert_eq!(normalize_indices(&[]), Vec::<u32>::new());
    assert_eq!(normalize_indices(&[5]), vec![5]);
}

#[test]
fn indices_for_anchors_uses_active_gdi_only_not_aliases() {
    // Python `test_anchor_to_index_uses_active_gdi_only`
    let mut a1 = topo_row("A1", true, true, false, "\\\\.\\DISPLAY1");
    a1.aliases = strs(&["\\\\.\\DISPLAY1", "\\\\.\\DISPLAY2"]);
    let mut a2 = topo_row("A2", true, true, false, "\\\\.\\DISPLAY2");
    a2.aliases = strs(&["\\\\.\\DISPLAY2", "\\\\.\\DISPLAY1"]);
    let rows = vec![a1, a2];
    let targets = targets_fixture();

    assert_eq!(
        topology_indices_for_anchors_from(&strs(&["A2"]), false, &rows, &targets),
        vec![1]
    );
    assert_eq!(
        topology_indices_for_anchors_from(&strs(&["A1", "A2"]), false, &rows, &targets),
        vec![0, 1]
    );
    let map = topology_index_map_from(&strs(&["A1", "A2"]), false, &rows, &targets);
    assert_eq!(map.get("A1"), Some(&0));
    assert_eq!(map.get("A2"), Some(&1));
}

#[test]
fn indices_for_anchors_vdd_rules_missing_targets_and_duplicates() {
    let rows = vec![
        topo_row("A2", true, true, false, "\\\\.\\DISPLAY1"),
        topo_row("A2", true, true, false, "\\\\.\\DISPLAY2"),
        topo_row("A1", true, true, false, "\\\\.\\DISPLAY3"), // 没有对应 target
        topo_row("V", true, true, true, "\\\\.\\DISPLAY92"),
        topo_row("A4", true, true, false, "\\\\.\\DISPLAY99"),
    ];
    let targets = vec![
        DisplayTarget {
            index: 0,
            dev: "DISPLAY1".into(),
            primary: true,
        },
        DisplayTarget {
            index: 2,
            dev: "\\\\.\\DISPLAY2".into(),
            primary: false,
        },
        DisplayTarget {
            index: 5,
            dev: "\\\\.\\DISPLAY92".into(),
            primary: false,
        },
    ];
    // A2 的两条行分别命中 index 0 和 2（Python 会全部收集后排序去重）
    assert_eq!(
        topology_indices_for_anchors_from(&strs(&["A2", "A1", "A4"]), false, &rows, &targets),
        vec![0, 2]
    );
    // 逐锚点映射：第一次命中生效，不会把 A2 映射到第二个下标
    let map = topology_index_map_from(&strs(&["A2", "A1", "A4"]), false, &rows, &targets);
    assert_eq!(map.len(), 1);
    assert_eq!(map.get("A2"), Some(&0));

    // VDD 默认排除，allow_vdd 才纳入
    assert!(topology_indices_for_anchors_from(&strs(&["V"]), false, &rows, &targets).is_empty());
    assert!(topology_index_map_from(&strs(&["V"]), false, &rows, &targets).is_empty());
    assert_eq!(
        topology_indices_for_anchors_from(&strs(&["V"]), true, &rows, &targets),
        vec![5]
    );
    assert_eq!(
        topology_index_map_from(&strs(&["V"]), true, &rows, &targets).get("V"),
        Some(&5)
    );

    // 空锚点列表 → 空结果
    assert!(topology_indices_for_anchors_from(&[], false, &rows, &targets).is_empty());
    assert!(topology_index_map_from(&[], false, &rows, &targets).is_empty());

    // dev 名重复时 by_dev 以后出现的为准（Python dict 推导）
    let dup_targets = vec![
        DisplayTarget {
            index: 0,
            dev: "DISPLAY1".into(),
            primary: true,
        },
        DisplayTarget {
            index: 7,
            dev: "\\\\.\\display1".into(),
            primary: false,
        },
    ];
    assert_eq!(
        topology_indices_for_anchors_from(&strs(&["A2"]), false, &rows, &dup_targets),
        vec![7]
    );
}

// ---- 窗口跟随（纯逻辑）-------------------------------------------------------

#[test]
fn win_snapshot_assign_uses_window_center_and_first_matching_screen() {
    let mut layout = BTreeMap::new();
    layout.insert("A1".to_string(), (0, 0, 2560, 1440));
    layout.insert("A2".to_string(), (-1920, 0, 1920, 1080));
    let windows = vec![
        (101, (100, 100, 800, 600)),      // 中心 (500,400) → A1
        (102, (-1000, 100, 800, 600)),    // 中心 (-600,400) → A2
        (103, (3000, 0, 800, 600)),       // 所有屏之外 → 不记录
        (104, (2160, 0, 800, 600)),       // 中心 x=2560 恰在右边界 → 不记录
        (105, (100, 1000, 200, 880)),     // 中心 y=1440 恰在下边界 → 不记录
        (106, (-3, 0, 5, 5)),             // 中心 x=-3+2=-1 → A2（floor 除法）
        (107, (0, 0, 5, 5)),              // 中心 (2,2) → A1
    ];
    let snap = win_snapshot_assign(&windows, &layout);
    let got: Vec<(isize, &str)> = snap
        .iter()
        .map(|it| (it.hwnd, it.anchor.as_str()))
        .collect();
    assert_eq!(got, vec![(101, "A1"), (102, "A2"), (106, "A2"), (107, "A1")]);
    assert_eq!(snap[0].rect, (100, 100, 800, 600));
    assert_eq!(snap[1].rect, (-1000, 100, 800, 600));

    // 空 layout 或空窗口列表 → 空
    assert!(win_snapshot_assign(&windows, &BTreeMap::new()).is_empty());
    assert!(win_snapshot_assign(&[], &layout).is_empty());
}

#[test]
fn win_follow_wants_applies_shift_only_to_position_and_skips_dropped() {
    let snap = vec![
        WinSnapItem {
            hwnd: 11,
            rect: (100, 200, 800, 600),
            anchor: "A1".into(),
        },
        WinSnapItem {
            hwnd: 12,
            rect: (-1000, 100, 800, 600),
            anchor: "A2".into(),
        },
        WinSnapItem {
            hwnd: 13,
            rect: (0, 0, 100, 100),
            anchor: "A3".into(),
        },
    ];
    // 所在屏被断开的窗口不动（交给 Windows）
    let wants = win_follow_wants(&snap, (2560, 0), &strs(&["A3"]));
    assert_eq!(wants, vec![(11, (2660, 200)), (12, (1560, 100))]);

    let wants_neg = win_follow_wants(&snap, (-1920, 50), &[]);
    assert_eq!(
        wants_neg,
        vec![
            (11, (-1820, 250)),
            (12, (-2920, 150)),
            (13, (-1920, 50))
        ]
    );

    // 全部所在屏都被断开 → 无动作
    assert!(win_follow_wants(&snap, (2560, 0), &strs(&["A1", "A2", "A3"])).is_empty());
    // 平移量为 0 或快照为空 → 无动作（与 Python 一致）
    assert!(win_follow_wants(&snap, (0, 0), &[]).is_empty());
    assert!(win_follow_wants(&[], (2560, 0), &[]).is_empty());
}
