use mb_domain::model::{
    default_slots, Align, ScreenAction, Side, Slot, SnapshotSchedule, SnapshotScreen,
    SnapshotTemplate,
};
use mb_domain::slots::{
    active_slot, active_slot_dict, minutes_of_day, slot_minutes_from_slots,
};
use mb_domain::snapshot::{
    find_due_schedule, find_schedule, find_template, layout_positions, schedule_template,
    task_matches_at,
};
use mb_domain::timeutil::{
    days_label, normalize_days, normalize_time_input, parse_hhmm, shift_time, slots_for_weekday,
    valid_hhmm,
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
    assert!(valid_hhmm("23:59"));
    assert!(!valid_hhmm("24:00"));
    assert_eq!(parse_hhmm("08:30", (0, 0)), 510);
    assert_eq!(parse_hhmm("bad", (9, 0)), 540);
    assert_eq!(shift_time("23:55", 10), "00:05");
    assert_eq!(shift_time("00:05", -10), "23:55");
}

fn slot(time: &str, level: u8, screen: ScreenAction, days: Vec<u8>) -> Slot {
    Slot {
        time: time.to_string(),
        level,
        screen,
        days,
    }
}

#[test]
fn slot_selection_and_weekday_filter() {
    let slots = default_slots();
    let mins = slot_minutes_from_slots(&slots);
    assert_eq!(mins, vec![(510, 80), (1260, 0)]);
    assert_eq!(active_slot(&mins, 0), Some((1260, 0)));
    assert_eq!(active_slot(&mins, 510), Some((510, 80)));
    assert_eq!(active_slot(&mins, 800), Some((510, 80)));
    assert_eq!(active_slot(&mins, 1300), Some((1260, 0)));
    assert_eq!(minutes_of_day(8, 30), 510);

    let custom = vec![
        slot("08:30", 80, ScreenAction::None, vec![1]),
        slot("21:00", 0, ScreenAction::Off, vec![3]),
    ];
    let day1 = slots_for_weekday(&custom, 1);
    assert_eq!(day1.len(), 1);
    assert_eq!(active_slot_dict(&day1, 9 * 60).unwrap().time, "08:30");
    let day3 = slots_for_weekday(&custom, 3);
    assert_eq!(day3.len(), 1);
    assert_eq!(active_slot_dict(&day3, 9 * 60).unwrap().screen, ScreenAction::Off);
    let fallback = slots_for_weekday(&[slot("08:00", 80, ScreenAction::None, vec![1])], 2);
    assert_eq!(fallback.len(), 1);
}

#[test]
fn snapshot_layout_and_matching() {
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

    let sched = SnapshotSchedule {
        id: "01020304".to_string(),
        template: "DEADBEEF".to_string(),
        time: "22:00".to_string(),
        days: vec![1, 3],
    };
    assert!(task_matches_at("22:00", &[1, 3], 1, "22:00"));
    assert!(!task_matches_at("22:00", &[1, 3], 2, "22:00"));
    assert!(!task_matches_at("22:00", &[], 2, "22:01"));
    assert!(find_due_schedule(std::slice::from_ref(&sched), 3, "22:00").is_some());
    assert!(find_schedule(std::slice::from_ref(&sched), "01020304").is_some());
    assert!(find_template(std::slice::from_ref(&tpl), "DEADBEEF").is_some());
    assert!(schedule_template(&[tpl], &sched).is_ok());
    let broken = SnapshotSchedule {
        template: "ffffffff".to_string(),
        ..sched
    };
    assert!(schedule_template(&[], &broken).is_err());
}
