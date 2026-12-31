//! mb-platform 显示模式纯逻辑单元测试。
//!
//! 不调用 set_mode / set_refresh 的真机写路径；只覆盖参数校验、枚举结果规整、
//! 刷新率过滤、错误码中文文案与标签格式化。

use mb_platform::display_mode::{
    current_mode, dev_name, disp_change_text, list_modes, list_refresh_rates, mode_label,
    normalize_modes, refresh_rates_for, reject_mode_message, reject_refresh_message, set_mode,
    set_refresh, CDS_UPDATEREGISTRY, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH,
    ENUM_CURRENT_SETTINGS,
};

const PY_MODES: [(u32, u32, u32); 6] = [
    (2560, 1440, 59),
    (2560, 1440, 60),
    (2560, 1440, 120),
    (2560, 1440, 144),
    (2560, 1440, 144),
    (1920, 1080, 60),
];

#[test]
fn constants_match_python() {
    assert_eq!(ENUM_CURRENT_SETTINGS, 0xFFFF_FFFF);
    assert_eq!(CDS_UPDATEREGISTRY, 0x0000_0001);
    assert_eq!(DM_PELSWIDTH, 0x0008_0000);
    assert_eq!(DM_PELSHEIGHT, 0x0010_0000);
    assert_eq!(DM_DISPLAYFREQUENCY, 0x0040_0000);
}

#[test]
fn dev_name_prefix_is_idempotent() {
    assert_eq!(dev_name("DISPLAY1"), r"\\.\DISPLAY1");
    assert_eq!(dev_name(r"\\.\DISPLAY1"), r"\\.\DISPLAY1");
    assert_eq!(dev_name(r"\\?\DISPLAY1"), r"\\?\DISPLAY1");
    assert_eq!(dev_name(""), "");
}

#[test]
fn disp_change_text_maps_all_python_codes() {
    let cases = [
        (-6, "双屏（克隆）模式下不支持该设置"),
        (-5, "参数不合法"),
        (-4, "标志位不合法"),
        (-3, "已写入，但注册表未更新"),
        (-2, "不支持该显示模式"),
        (-1, "显示模式切换失败（驱动拒绝或模式不可用）"),
        (0, "成功"),
        (1, "重启后生效"),
        (2, "驱动不支持该模式"),
        (3, "写注册表失败"),
        (4, "模式无效"),
        (5, "需要不同的显示模式"),
        (6, "驱动内部失败"),
    ];
    for (rc, text) in cases {
        assert_eq!(disp_change_text(rc), text, "rc={rc}");
    }
    assert_eq!(disp_change_text(99), "未知原因");
    assert_eq!(disp_change_text(-99), "未知原因");
}

#[test]
fn reject_messages_match_python_format() {
    assert_eq!(
        reject_mode_message(-1),
        "系统拒绝该模式：显示模式切换失败（驱动拒绝或模式不可用）（rc=-1）"
    );
    assert_eq!(
        reject_mode_message(-2),
        "系统拒绝该模式：不支持该显示模式（rc=-2）"
    );
    assert_eq!(
        reject_refresh_message(2),
        "系统拒绝该刷新率：驱动不支持该模式（rc=2）"
    );
    assert_eq!(
        reject_refresh_message(99),
        "系统拒绝该刷新率：未知原因（rc=99）"
    );
}

#[test]
fn mode_label_matches_python() {
    assert_eq!(mode_label(2560, 1440, 60), "2560×1440 @60");
    assert_eq!(mode_label(2560, 1440, 0), "2560×1440");
    assert_eq!(mode_label(1920, 1080, 144), "1920×1080 @144");
}

#[test]
fn normalize_modes_dedupes_filters_and_sorts_by_area_then_hz() {
    let got = normalize_modes(PY_MODES);
    assert_eq!(
        got,
        vec![
            (1920, 1080, 60),
            (2560, 1440, 59),
            (2560, 1440, 60),
            (2560, 1440, 120),
            (2560, 1440, 144),
        ]
    );
    // 宽或高为 0 的项被过滤；hz=0 仍保留（与 Python 只判断宽高一致）。
    let got = normalize_modes([(0, 1080, 60), (1920, 0, 60), (1920, 1080, 0)]);
    assert_eq!(got, vec![(1920, 1080, 0)]);
    assert!(normalize_modes([]).is_empty());
}

#[test]
fn refresh_rates_filter_and_dedupe_like_python() {
    assert_eq!(refresh_rates_for(&PY_MODES, 2560, 1440), vec![59, 60, 120, 144]);
    assert_eq!(refresh_rates_for(&PY_MODES, 1920, 1080), vec![60]);
    assert_eq!(refresh_rates_for(&PY_MODES, 800, 600), Vec::<u32>::new());
    // 0 Hz 不进候选档位。
    let with_zero = [(2560, 1440, 0), (2560, 1440, 60), (2560, 1440, 60)];
    assert_eq!(refresh_rates_for(&with_zero, 2560, 1440), vec![60]);
}

#[test]
fn empty_device_short_circuits_without_touching_win32() {
    assert!(list_modes("").is_empty());
    assert_eq!(current_mode(""), None);
    assert!(list_refresh_rates("", None, None).is_empty());
    assert_eq!(
        set_mode("", 1920, 1080, 0),
        (false, "没有设备名，无法设置分辨率".to_string())
    );
    assert_eq!(
        set_refresh("", 144),
        (false, "没有设备名，无法设置刷新率".to_string(), 0)
    );
}

#[test]
fn invalid_parameters_are_rejected_before_any_display_write() {
    // 这些分支在调用 GDI 之前就返回，不读也不写真实显示模式。
    assert_eq!(
        set_mode("DISPLAY1", 0, 1080, 0),
        (false, "分辨率参数不合法".to_string())
    );
    assert_eq!(
        set_mode("DISPLAY1", 1920, -1, 0),
        (false, "分辨率参数不合法".to_string())
    );
    assert_eq!(
        set_refresh("DISPLAY1", 0),
        (false, "刷新率参数不合法".to_string(), 0)
    );
    assert_eq!(
        set_refresh("DISPLAY1", -5),
        (false, "刷新率参数不合法".to_string(), 0)
    );
}
