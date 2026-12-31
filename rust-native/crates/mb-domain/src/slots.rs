use crate::model::Slot;
use crate::timeutil::parse_hhmm;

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
