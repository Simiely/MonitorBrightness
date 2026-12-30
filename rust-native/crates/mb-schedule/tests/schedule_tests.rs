use std::collections::{BTreeMap, BTreeSet};

use mb_schedule::{
    days_by_min_from_fp, next_run_text, parse_pruned, snapshot_action_arg, snapshot_task_name,
};

#[test]
fn next_run_text_respects_today_and_weekday() {
    let empty = BTreeMap::new();
    assert_eq!(next_run_text(&[], 1, 0, &empty), "");
    assert_eq!(
        next_run_text(&[510, 1260], 1, 480, &empty),
        "今天 08:30"
    );
    assert_eq!(
        next_run_text(&[510, 1260], 1, 510, &empty),
        "今天 21:00"
    );
    assert_eq!(
        next_run_text(&[510, 1260], 1, 1260, &empty),
        "明天 08:30"
    );
    let mut days: BTreeMap<i64, BTreeSet<u8>> = BTreeMap::new();
    days.insert(510, BTreeSet::from([5]));
    assert_eq!(next_run_text(&[510], 1, 480, &days), "周五 08:30");
    assert_eq!(next_run_text(&[510], 5, 540, &days), "周五 08:30");
    assert_eq!(
        next_run_text(&[510], 1, 480, &BTreeMap::new()),
        "今天 08:30"
    );
}

#[test]
fn days_by_min_merges_weekdays() {
    let fp = vec![
        (510, BTreeSet::from([1, 3])),
        (510, BTreeSet::from([3, 5])),
        (1260, BTreeSet::new()),
    ];
    let merged = days_by_min_from_fp(&fp);
    assert_eq!(merged.get(&510), Some(&BTreeSet::from([1, 3, 5])));
    assert!(merged.get(&1260).unwrap().is_empty());
}

#[test]
fn task_names_args_and_pruned_parse() {
    assert_eq!(
        snapshot_task_name("deadbeef"),
        "MonitorBrightness_Snapshot_deadbeef"
    );
    assert_eq!(
        snapshot_action_arg(Some("deadbeef")),
        "--apply-snapshot-schedule deadbeef"
    );
    assert_eq!(snapshot_action_arg(None), "--apply-snapshot-schedule");
    let text = "PRUNED=A\nWARN=x\n  PRUNED= B \nPRUNED=A\nPRUNED=\n";
    assert_eq!(parse_pruned(text), vec!["A".to_string(), "B".to_string()]);
}
