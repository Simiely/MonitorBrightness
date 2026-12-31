use crate::model::Slot;
use crate::timeutil::{clamp_level, parse_hhmm};

pub fn minutes_of_day(hour: u32, minute: u32) -> u32 {
    hour * 60 + minute
}

pub fn slot_minutes_from_slots(slots: &[Slot]) -> Vec<(u32, u8)> {
    let mut out: Vec<(u32, u8)> = slots
        .iter()
        .map(|s| (parse_hhmm(&s.time, (0, 0)), clamp_level(s.level as f64)))
        .collect();
    out.sort_unstable();
    out
}

pub fn active_slot(slots: &[(u32, u8)], now_min: u32) -> Option<(u32, u8)> {
    if slots.is_empty() {
        return None;
    }
    let mut sorted = slots.to_vec();
    sorted.sort_unstable();
    let best = sorted.iter().rev().find(|(m, _)| *m <= now_min);
    best.copied().or_else(|| sorted.last().copied())
}

pub fn active_slot_index(slots: &[Slot], now_min: u32) -> Option<usize> {
    if slots.is_empty() {
        return None;
    }
    let mut best: Option<(usize, u32)> = None;
    for (idx, slot) in slots.iter().enumerate() {
        let m = parse_hhmm(&slot.time, (0, 0));
        if m <= now_min && best.is_none_or(|(_, bm)| m >= bm) {
            best = Some((idx, m));
        }
    }
    if best.is_none() {
        let mut max_idx = 0usize;
        let mut max_m = 0u32;
        for (idx, slot) in slots.iter().enumerate() {
            let m = parse_hhmm(&slot.time, (0, 0));
            if idx == 0 || m > max_m {
                max_idx = idx;
                max_m = m;
            }
        }
        return Some(max_idx);
    }
    best.map(|(idx, _)| idx)
}

pub fn active_slot_dict(slots: &[Slot], now_min: u32) -> Option<&Slot> {
    active_slot_index(slots, now_min).map(|idx| &slots[idx])
}
