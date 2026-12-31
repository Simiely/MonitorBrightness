use crate::model::Slot;

pub const WEEKDAY_LABELS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

pub fn normalize_days<I>(values: I) -> Vec<u8>
where
    I: IntoIterator<Item = i64>,
{
    let mut out: Vec<u8> = values.into_iter().filter(|d| (1..=7).contains(d)).map(|d| d as u8).collect();
    out.sort_unstable();
    out.dedup();
    if out.len() >= 7 {
        Vec::new()
    } else {
        out
    }
}

pub fn days_label(days: &[u8]) -> String {
    let days = normalize_days(days.iter().map(|v| *v as i64));
    if days.is_empty() {
        return "每天".to_string();
    }
    if days == [1, 2, 3, 4, 5] {
        return "工作日".to_string();
    }
    if days == [6, 7] {
        return "周末".to_string();
    }
    let labels: Vec<&str> = days
        .iter()
        .map(|d| WEEKDAY_LABELS[(d - 1) as usize])
        .collect();
    format!("周{}", labels.join(","))
}

pub fn normalize_time_input(text: &str) -> Option<String> {
    let s = text
        .trim()
        .replace('：', ":")
        .replace(' ', "");
    let (h, m) = if let Some((hs, ms)) = s.split_once(':') {
        if hs.is_empty() || ms.is_empty() || hs.len() > 2 || ms.len() > 2 {
            return None;
        }
        if !hs.chars().all(|c| c.is_ascii_digit()) || !ms.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        (hs.parse::<u32>().ok()?, ms.parse::<u32>().ok()?)
    } else {
        if !s.chars().all(|c| c.is_ascii_digit()) || !(3..=4).contains(&s.len()) {
            return None;
        }
        if s.len() == 4 {
            (s[..2].parse::<u32>().ok()?, s[2..].parse::<u32>().ok()?)
        } else {
            (s[..1].parse::<u32>().ok()?, s[1..].parse::<u32>().ok()?)
        }
    };
    if h > 23 || m > 59 {
        return None;
    }
    Some(format!("{h:02}:{m:02}"))
}

pub fn valid_hhmm(text: &str) -> bool {
    let Some((hs, ms)) = text.trim().split_once(':') else {
        return false;
    };
    if hs.is_empty() || ms.is_empty() {
        return false;
    }
    let (Ok(h), Ok(m)) = (hs.parse::<i64>(), ms.parse::<i64>()) else {
        return false;
    };
    (0..=23).contains(&h) && (0..=59).contains(&m)
}

pub fn parse_hhmm(text: &str, default: (u32, u32)) -> u32 {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.len() == 2 {
        if let (Ok(h), Ok(m)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>()) {
            if h <= 23 && m <= 59 {
                return h * 60 + m;
            }
        }
    }
    default.0 * 60 + default.1
}

pub fn shift_time(text: &str, delta_min: i64) -> String {
    let base = normalize_time_input(text).unwrap_or_else(|| "12:00".to_string());
    let h: i64 = base[..2].parse().unwrap_or(12);
    let m: i64 = base[3..].parse().unwrap_or(0);
    let total = (h * 60 + m + delta_min).rem_euclid(24 * 60);
    format!("{:02}:{:02}", total / 60, total % 60)
}

pub fn clamp_level(value: f64) -> u8 {
    if !value.is_finite() {
        return 0;
    }
    let v = value.trunc() as i64;
    v.clamp(0, 100) as u8
}

/// 空 `days` 表示每天；否则按 ISO 星期（1=周一 … 7=周日）匹配。
pub fn days_match(days: &[u8], weekday: u8) -> bool {
    let days = normalize_days(days.iter().map(|d| *d as i64));
    days.is_empty() || days.contains(&weekday)
}

pub fn slot_matches_weekday(slot: &Slot, weekday: u8) -> bool {
    days_match(&slot.days, weekday)
}

pub fn slots_for_weekday(slots: &[Slot], weekday: u8) -> Vec<Slot> {
    let keep: Vec<Slot> = slots
        .iter()
        .filter(|s| slot_matches_weekday(s, weekday))
        .cloned()
        .collect();
    if keep.is_empty() {
        slots.to_vec()
    } else {
        keep
    }
}
