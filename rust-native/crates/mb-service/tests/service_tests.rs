use mb_config::Config;
use mb_domain::{SnapshotSchedule, SnapshotTemplate};
use mb_service::snapshot;
use mb_service::{resolve_targets, Hardware, UnsupportedHardware};

#[test]
fn resolve_targets_defaults_to_configured_monitors() {
    let cfg = Config {
        monitors: vec![0, 2],
        ..Default::default()
    };
    assert_eq!(resolve_targets(&cfg), vec![0, 2]);
    let mut hw = UnsupportedHardware;
    assert_eq!(hw.resolve_targets(&cfg), vec![0, 2]);
}

#[test]
fn task_plans_maps_schedules_and_reports_missing_template_as_empty_name() {
    let mut cfg = Config::default();
    cfg.snapshot_templates.push(SnapshotTemplate {
        id: "aaaaaaaa".to_string(),
        name: "工作".to_string(),
        screens: vec![],
    });
    cfg.snapshot_schedules.push(SnapshotSchedule {
        id: "11111111".to_string(),
        template: "AAAAAAAA".to_string(),
        time: "09:00".to_string(),
        days: vec![1, 2, 3, 4, 5],
    });
    cfg.snapshot_schedules.push(SnapshotSchedule {
        id: "22222222".to_string(),
        template: "ffffffff".to_string(),
        time: "21:30".to_string(),
        days: vec![],
    });

    let plans = snapshot::task_plans(&cfg);
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[0].schedule_id, "11111111");
    assert_eq!(plans[0].template_name, "工作");
    assert_eq!(plans[0].trigger.time, "09:00");
    assert_eq!(plans[0].trigger.days, vec![1, 2, 3, 4, 5]);
    assert_eq!(plans[1].schedule_id, "22222222");
    assert_eq!(plans[1].template_name, "");
    assert_eq!(plans[1].trigger.time, "21:30");
    assert_eq!(plans[1].trigger.days, Vec::<u8>::new());
}

#[test]
fn new_ids_are_eight_hex_digits_and_avoid_existing() {
    let existing_schedule = SnapshotSchedule {
        id: "12345678".to_string(),
        template: String::new(),
        time: "08:00".to_string(),
        days: vec![],
    };
    let id = snapshot::new_schedule_id(std::slice::from_ref(&existing_schedule));
    assert_eq!(id.len(), 8);
    assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(id, existing_schedule.id);

    let tpl = SnapshotTemplate {
        id: "abcdef01".to_string(),
        name: "t".to_string(),
        screens: vec![],
    };
    let tid = snapshot::new_template_id(std::slice::from_ref(&tpl));
    assert_eq!(tid.len(), 8);
    assert!(tid.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(tid, tpl.id);
}
