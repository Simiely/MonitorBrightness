//! mb-platform DDC 纯逻辑单元测试。
//!
//! 全部喂固定数据，不枚举真实显示器、不读写任何 DDC 寄存器、不触碰硬件。

use mb_platform::ddc::{
    caps_inputs, caps_model, caps_power, classify_probe_state, display_key_for_dev,
    format_display_key, human_gap, monitor_label, percent_from_raw, power_label, raw_from_percent,
    select_indices, select_targets, uid_from_device_id, ERR_INDEX_OUT_OF_RANGE, NO_MONITOR_MSG,
    POWER_OFF, POWER_ON, POWER_SOFT_OFF, POWER_STANDBY, POWER_SUSPEND, VCP_BRIGHTNESS,
    VCP_INPUT_SOURCE, VCP_POWER_MODE,
};

#[test]
fn constants_and_no_monitor_message_match_python() {
    assert_eq!(VCP_BRIGHTNESS, 0x10);
    assert_eq!(VCP_INPUT_SOURCE, 0x60);
    assert_eq!(VCP_POWER_MODE, 0xD6);
    assert_eq!(POWER_ON, 1);
    assert_eq!(POWER_STANDBY, 2);
    assert_eq!(POWER_SUSPEND, 3);
    assert_eq!(POWER_SOFT_OFF, 4);
    assert_eq!(POWER_OFF, 5);
    assert_eq!(
        NO_MONITOR_MSG,
        "未检测到支持 DDC/CI 的显示器。\n请确认：\n1. 显示器 OSD 菜单已开启 DDC/CI\n2. 使用 HDMI / DP / DVI 直连（避免 KVM / USB 转接）"
    );
    assert_eq!(ERR_INDEX_OUT_OF_RANGE, "序号超出范围");
}

#[test]
fn power_label_matches_python_dict() {
    assert_eq!(power_label(POWER_ON), Some("开"));
    assert_eq!(power_label(POWER_STANDBY), Some("待机"));
    assert_eq!(power_label(POWER_SUSPEND), Some("挂起"));
    assert_eq!(power_label(POWER_SOFT_OFF), Some("软关"));
    assert_eq!(power_label(POWER_OFF), Some("硬关"));
    assert_eq!(power_label(0), None);
    assert_eq!(power_label(6), None);
}

#[test]
fn caps_parsers_match_python_fixture() {
    let caps = "model( MODEL-X ) 60(11 12 0F ZZ) D6(01 04 05 09)";
    assert_eq!(caps_model(caps), Some("MODEL-X".to_string()));
    assert_eq!(caps_inputs(caps), vec![17, 18, 15]);
    assert_eq!(caps_power(caps), vec![1, 4, 5]);

    assert_eq!(caps_model("无型号"), None);
    assert_eq!(caps_inputs(""), Vec::<u32>::new());
    assert_eq!(caps_power(""), Vec::<u32>::new());
}

#[test]
fn caps_model_is_case_insensitive_and_trims() {
    assert_eq!(
        caps_model("MODEL( Legion R27qe Gen2 )"),
        Some("Legion R27qe Gen2".to_string())
    );
    // 与 Python 一致：空白型号返回 None；第一个可闭合匹配无效也不会被后续覆盖。
    assert_eq!(caps_model("model(   )"), None);
    assert_eq!(caps_model("model(   ) model(OTHER)"), None);
    // 前面没有右括号的 model( 会被正则回溯跳过。
    assert_eq!(
        caps_model("model(broken model(OK)"),
        Some("broken model(OK".to_string())
    );
}

#[test]
fn caps_inputs_uses_hex_and_word_boundary() {
    // 数值是不带 0x 的十六进制；有效区间 1..=19。
    assert_eq!(caps_inputs("60(0A 13 14 00 01)"), vec![10, 19, 1]);
    // \b 词边界：前面紧跟数字的不算 60(。
    assert_eq!(caps_inputs("160(11 12)"), Vec::<u32>::new());
    assert_eq!(caps_inputs("D60(11 12)"), Vec::<u32>::new());
    // re.search 只取第一个匹配。
    assert_eq!(caps_inputs("60(11) 60(12)"), vec![17]);
    // 非十六进制 token 跳过。
    assert_eq!(caps_inputs("60(ZZ 11)"), vec![17]);
}

#[test]
fn caps_power_is_case_insensitive_hex_in_range_1_to_5() {
    assert_eq!(caps_power("d6(01 02 05 06)"), vec![1, 2, 5]);
    assert_eq!(caps_power("AD6(01)"), Vec::<u32>::new());
    assert_eq!(caps_power("60(01 02)"), Vec::<u32>::new());
    assert_eq!(caps_power("D6(00 01 1F)"), vec![1]);
}

#[test]
fn display_key_format_and_uid_hash() {
    assert_eq!(format_display_key("DISPLAY1", "a1b2c3d4"), "DISPLAY1#a1b2c3d4");
    assert_eq!(format_display_key("DISPLAY1", ""), "DISPLAY1");
    assert_eq!(format_display_key("", ""), "");
    // 空设备名不会触碰 Win32 枚举。
    assert_eq!(display_key_for_dev(""), "");
}

#[test]
fn uid_from_device_id_matches_python_sha256_prefix() {
    // sha256("abc") = ba7816bf8f01cfea414140de5dae2223...
    assert_eq!(uid_from_device_id("abc"), "ba7816bf");
    // DeviceID 先裁剪首尾空白再哈希。
    assert_eq!(uid_from_device_id("  abc\t\n"), "ba7816bf");
    assert_eq!(uid_from_device_id(""), "");
    assert_eq!(uid_from_device_id("   "), "");
    // 与 Python hashlib.sha256(...).hexdigest()[:8] 逐字对照（含多块填充）。
    assert_eq!(
        uid_from_device_id(r"MONITOR\LEN68C7\{4d36e96e-e325-11ce-bfc1-08002be10318}\0005"),
        "a199704d"
    );
    let long_id = format!(
        r"MONITOR\DELA0B2\{{4d36e96e-e325-11ce-bfc1-08002be10318}}\{}",
        "0001".repeat(20)
    );
    assert_eq!(uid_from_device_id(&long_id), "feadb54d");
}

#[test]
fn monitor_label_matches_python() {
    assert_eq!(monitor_label(1, None, None), "1: 显示器 1");
    assert_eq!(
        monitor_label(
            0,
            Some(("DISPLAY1", 1920, 1080, true)),
            Some("MODEL-X")
        ),
        "0: MODEL-X · 1920×1080 · 主显示器 · DISPLAY1"
    );
    // Python 里空字符串 model 为假值，不进入标签。
    assert_eq!(
        monitor_label(0, Some(("DISPLAY1", 1920, 1080, true)), Some("")),
        "0: 1920×1080 · 主显示器 · DISPLAY1"
    );
    assert_eq!(
        monitor_label(2, Some(("DISPLAY2", 2560, 1440, false)), None),
        "2: 2560×1440 · 副显示器 · DISPLAY2"
    );
    assert_eq!(monitor_label(0, None, Some("ONLY-MODEL")), "0: ONLY-MODEL");
}

#[test]
fn brightness_conversion_uses_hex_max_and_bankers_rounding() {
    // Python 原测试：上限 200 时 50% -> 100。
    assert_eq!(raw_from_percent(50, 200), 100);
    assert_eq!(raw_from_percent(50, 100), 50);
    // round(127.5) = 128；round(50.5) = 50（银行家舍入）；round(2.0) = 2。
    assert_eq!(raw_from_percent(50, 255), 128);
    assert_eq!(raw_from_percent(50, 101), 50);
    assert_eq!(raw_from_percent(1, 200), 2);
    assert_eq!(raw_from_percent(0, 255), 0);
    assert_eq!(raw_from_percent(100, 255), 255);

    assert_eq!(percent_from_raw(80, 100), 80);
    // round(0.5) = 0；round(1.5) = 2（银行家舍入）。
    assert_eq!(percent_from_raw(1, 200), 0);
    assert_eq!(percent_from_raw(3, 200), 2);
    // round(50.196...) = 50。
    assert_eq!(percent_from_raw(128, 255), 50);
    // 上限为 0 时按 Python 语义原样返回原始值。
    assert_eq!(percent_from_raw(5, 0), 5);
}

#[test]
fn select_indices_matches_python_select() {
    let (picked, bad) = select_indices(&[0, 1, 2], &[]);
    assert_eq!(picked, vec![0, 1, 2]);
    assert!(bad.is_empty());

    // 选中的按 targets 顺序；越界错误按 indices 顺序（重复越界保留重复）。
    let (picked, bad) = select_indices(&[0, 1, 2], &[2, 0, 9, 9]);
    assert_eq!(picked, vec![0, 2]);
    assert_eq!(
        bad,
        vec![
            (9, ERR_INDEX_OUT_OF_RANGE.to_string()),
            (9, ERR_INDEX_OUT_OF_RANGE.to_string()),
        ]
    );

    let (picked, bad) = select_indices(&[0, 1], &[5]);
    assert!(picked.is_empty());
    assert_eq!(bad, vec![(5, ERR_INDEX_OUT_OF_RANGE.to_string())]);
}

#[test]
fn select_targets_works_without_hardware() {
    let (picked, bad) = select_targets(&[], &[]);
    assert!(picked.is_empty());
    assert!(bad.is_empty());

    let (picked, bad) = select_targets(&[], &[3, 0]);
    assert!(picked.is_empty());
    assert_eq!(
        bad,
        vec![
            (3, ERR_INDEX_OUT_OF_RANGE.to_string()),
            (0, ERR_INDEX_OUT_OF_RANGE.to_string()),
        ]
    );
}

#[test]
fn probe_state_classification_matches_python_decision_tree() {
    // 0xD6=1 -> on，优先于亮度。
    assert_eq!(
        classify_probe_state(Some(POWER_ON), Some(80)),
        ("on", "0xD6=1 开".to_string())
    );
    assert_eq!(
        classify_probe_state(Some(POWER_ON), None),
        ("on", "0xD6=1 开".to_string())
    );
    // 2..=5 -> off，即使亮度可读也以电源模式为准。
    assert_eq!(
        classify_probe_state(Some(POWER_STANDBY), Some(80)),
        ("off", "0xD6=2 待机".to_string())
    );
    assert_eq!(
        classify_probe_state(Some(POWER_SUSPEND), None),
        ("off", "0xD6=3 挂起".to_string())
    );
    assert_eq!(
        classify_probe_state(Some(POWER_SOFT_OFF), None),
        ("off", "0xD6=4 软关".to_string())
    );
    assert_eq!(
        classify_probe_state(Some(POWER_OFF), Some(0)),
        ("off", "0xD6=5 硬关".to_string())
    );
    // 未知/无电源回读，但亮度可读 -> on。
    assert_eq!(
        classify_probe_state(Some(9), Some(80)),
        ("on", "亮度可读".to_string())
    );
    assert_eq!(
        classify_probe_state(None, Some(80)),
        ("on", "亮度可读".to_string())
    );
    // 两者都读不到 -> unknown，不猜成“灭”。
    assert_eq!(
        classify_probe_state(None, None),
        ("unknown", "DDC 无回读".to_string())
    );
    assert_eq!(
        classify_probe_state(Some(9), None),
        ("unknown", "DDC 无回读".to_string())
    );
}

#[test]
fn human_gap_matches_python() {
    assert_eq!(human_gap(3.0), "3 秒前");
    assert_eq!(human_gap(59.9), "59 秒前");
    assert_eq!(human_gap(60.0), "1 分钟前");
    assert_eq!(human_gap(125.0), "2 分钟前");
    assert_eq!(human_gap(3599.0), "59 分钟前");
    assert_eq!(human_gap(3600.0), "1 小时前");
    assert_eq!(human_gap(7200.0), "2 小时前");
}
