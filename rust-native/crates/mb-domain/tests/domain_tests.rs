use mb_domain::model::{
    Align, Side, SnapshotScreen, SnapshotTemplate,
};
use mb_domain::snapshot::{find_template, layout_positions};
use mb_domain::timeutil::{
    days_label, normalize_days, normalize_time_input, parse_hhmm,
};

#[test]
fn normalize_days_and_labels() {
    assert_eq!(normalize_days([7, 1, 1, 3, 9]), vec![1, 3, 7]);
    assert_eq!(normalize_days([1, 2, 3, 4, 5, 6, 7]), Vec::<u8>::new());
    assert_eq!(days_label(&[]), "每天");
    assert_eq!(days_label(&[1, 2, 3, 4, 5]), "工作日");
    assert_eq!(days_label(&[6, 7]), "周末");
    assert_eq!(days_label(&[1, 3, 5]), "周一,三,五");
}

#[test]
fn normalize_and_parse_time() {
    assert_eq!(normalize_time_input("9:5").as_deref(), Some("09:05"));
    assert_eq!(normalize_time_input("09：05").as_deref(), Some("09:05"));
    assert_eq!(normalize_time_input("0905").as_deref(), Some("09:05"));
    assert_eq!(normalize_time_input("905").as_deref(), Some("09:05"));
    assert_eq!(normalize_time_input("24:00"), None);
    assert_eq!(normalize_time_input("abc"), None);
    assert_eq!(parse_hhmm("08:30", (0, 0)), 510);
    assert_eq!(parse_hhmm("bad", (9, 0)), 540);
}

#[test]
fn snapshot_layout_and_template_lookup() {
    let make = |anchor: &str, w: u32, h: u32, active: bool, primary: bool, side: Side, align: Align| {
        SnapshotScreen {
            anchor: anchor.to_string(),
            label: anchor.to_string(),
            dev: String::new(),
            vdd: false,
            hz: 60,
            active,
            level: 50,
            primary,
            side,
            align,
            w,
            h,
        }
    };
    let tpl = SnapshotTemplate {
        id: "deadbeef".to_string(),
        name: "测试".to_string(),
        screens: vec![
            make("A", 1920, 1080, true, true, Side::Right, Align::Top),
            make("B", 1080, 900, true, false, Side::Left, Align::Bottom),
            make("C", 1920, 1080, true, false, Side::Right, Align::Top),
            make("OFF", 1920, 1080, false, false, Side::Right, Align::Top),
        ],
    };
    let pos = layout_positions(&tpl);
    assert_eq!(pos.get("A"), Some(&(0, 0, 1920, 1080)));
    assert_eq!(pos.get("B"), Some(&(-1080, 180, 1080, 900)));
    assert_eq!(pos.get("C"), Some(&(1920, 0, 1920, 1080)));
    assert!(!pos.contains_key("OFF"));

    let no_primary = SnapshotTemplate {
        id: "cafebabe".to_string(),
        name: "无主屏".to_string(),
        screens: vec![
            make("A", 1920, 1080, true, false, Side::Right, Align::Top),
            make("B", 1920, 1080, true, false, Side::Right, Align::Top),
        ],
    };
    let pos2 = layout_positions(&no_primary);
    assert_eq!(pos2.get("A"), Some(&(0, 0, 1920, 1080)));
    assert_eq!(pos2.get("B"), Some(&(1920, 0, 1920, 1080)));
    assert!(layout_positions(&SnapshotTemplate {
        id: "00000001".to_string(),
        name: "全灭".to_string(),
        screens: vec![make("A", 1920, 1080, false, true, Side::Right, Align::Top)],
    })
    .is_empty());

    assert!(find_template(std::slice::from_ref(&tpl), "DEADBEEF").is_some());
    assert!(find_template(std::slice::from_ref(&tpl), "nope").is_none());
}
