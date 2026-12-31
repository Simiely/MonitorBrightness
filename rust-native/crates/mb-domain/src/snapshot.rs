use std::collections::BTreeMap;

use crate::model::{Align, Side, SnapshotScreen, SnapshotTemplate};

pub fn layout_positions(task: &SnapshotTemplate) -> BTreeMap<String, (i64, i64, i64, i64)> {
    let active: Vec<&SnapshotScreen> = task.screens.iter().filter(|s| s.active).collect();
    let Some(prim_idx) = active.iter().position(|s| s.primary).or(if active.is_empty() { None } else { Some(0) }) else {
        return BTreeMap::new();
    };
    let prim = active[prim_idx];
    let pw = prim.w.max(1) as i64;
    let ph = prim.h.max(1) as i64;
    let mut out = BTreeMap::new();
    out.insert(prim.anchor.clone(), (0, 0, pw, ph));
    let mut left_edge: i64 = 0;
    let mut right_edge: i64 = pw;
    for (idx, s) in active.iter().enumerate() {
        if idx == prim_idx {
            continue;
        }
        let w = s.w.max(1) as i64;
        let h = s.h.max(1) as i64;
        let y = match s.align {
            Align::Top => 0,
            Align::Bottom => (ph - h).max(0),
        };
        let x = match s.side {
            Side::Left => {
                let x = left_edge - w;
                left_edge = x;
                x
            }
            Side::Right => {
                let x = right_edge;
                right_edge += w;
                x
            }
        };
        out.insert(s.anchor.clone(), (x, y, w, h));
    }
    out
}

pub fn find_template<'a>(templates: &'a [SnapshotTemplate], id: &str) -> Option<&'a SnapshotTemplate> {
    let tid = id.trim().to_lowercase();
    if tid.is_empty() {
        return None;
    }
    templates.iter().find(|t| t.id.to_lowercase() == tid)
}

