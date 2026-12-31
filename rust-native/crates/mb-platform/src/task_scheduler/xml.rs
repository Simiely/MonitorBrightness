//! 任务 XML 解析、归属判据与触发器指纹（纯逻辑）。

use mb_domain::timeutil::parse_hhmm;

use super::{
    normalize_days, CalendarTrigger, TaskAction, SNAPSHOT_EXEC_LIMIT, SNAPSHOT_RESTART_COUNT,
    SNAPSHOT_RESTART_INTERVAL, WEEKDAY_LABELS, WEEKDAY_NAMES_PS,
};

fn html_unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if let Some(after_amp) = rest.strip_prefix('&') {
            if let Some(semi) = after_amp.find(';') {
                let entity = &after_amp[..semi];
                let decoded = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => {
                        if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
                            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                        } else if let Some(dec) = entity.strip_prefix('#') {
                            dec.parse::<u32>().ok().and_then(char::from_u32)
                        } else {
                            None
                        }
                    }
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    i += 1 + semi + 1;
                    continue;
                }
            }
        }
        let ch = rest.chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

// ============================================================
// 纯逻辑：归属判据 / 路径比较
// ============================================================

fn normalize_abs_path(path: &str) -> String {
    let raw = path.trim().trim_matches('"');
    let candidate = std::path::Path::new(raw);
    let abs = std::path::absolute(candidate).unwrap_or_else(|_| candidate.to_path_buf());
    let mut text = abs.to_string_lossy().replace('/', "\\");
    // 去掉可能出现的扩展长度前缀，统一成普通路径再比较
    if let Some(rest) = text.strip_prefix("\\\\?\\UNC\\") {
        text = format!("\\\\{}", rest);
    } else if let Some(rest) = text.strip_prefix("\\\\?\\") {
        text = rest.to_string();
    }
    text.to_lowercase()
}

/// 路径比较（Windows 口径：绝对化 + 大小写不敏感 + 去引号）。
pub fn same_path(a: &str, b: &str) -> bool {
    normalize_abs_path(a) == normalize_abs_path(b)
}

/// 归属判据（与 PowerShell `Is-Mine` 同口径）。
///
/// 冻结态：比 Execute；源码态：Execute 通常是同一个 pythonw.exe，
/// 必须再比 Arguments 里的脚本路径。
pub fn is_owner_match(owner_exe: &str, owner_script: &str, command: &str, arguments: &str) -> bool {
    if command.is_empty() || !same_path(command, owner_exe) {
        return false;
    }
    if !owner_script.is_empty() && !arguments.to_lowercase().contains(&owner_script.to_lowercase()) {
        return false;
    }
    true
}

/// 接管判据（与 PowerShell `Test-CanTake` 同口径）。
///
/// 允许接管：本安装的任务，或旧 action 路径已不存在（升级后残留）。
/// 路径仍存在的别家任务不碰。
pub fn can_take(
    owner_exe: &str,
    owner_script: &str,
    command: &str,
    arguments: &str,
    path_exists: impl Fn(&str) -> bool,
) -> bool {
    if is_owner_match(owner_exe, owner_script, command, arguments) {
        return true;
    }
    let path = command.trim().trim_matches('"');
    if path.is_empty() {
        return true;
    }
    !path_exists(path)
}

pub(super) fn real_path_exists(path: &str) -> bool {
    std::path::Path::new(path).exists()
}

// ============================================================
// 纯逻辑：任务 XML 解析 / 触发器指纹 / 报告文本
// ============================================================

/// 触发器指纹：`(当日分钟, 星期集合)` 有序列表；星期空集 = 每天。
pub type TriggerFingerprint = Vec<(u32, Vec<u8>)>;

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return Some(0);
    }
    if h.len() < n.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| {
        h[i..i + n.len()]
            .iter()
            .zip(n)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
    })
}

/// 取 `<tag>...</tag>` 内容（大小写不敏感，只取第一段）。
fn tag_block_ci<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = find_ci(text, &open)? + open.len();
    let rel_end = find_ci(&text[start..], &close)?;
    Some(&text[start..start + rel_end])
}

/// 取所有 `<tag>...</tag>` 内容（大小写敏感，非嵌套）。
fn all_tag_blocks<'a>(text: &'a str, tag: &str) -> Vec<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(&open) {
        let content_start = start + open.len();
        let Some(rel_end) = rest[content_start..].find(&close) else {
            break;
        };
        out.push(&rest[content_start..content_start + rel_end]);
        rest = &rest[content_start + rel_end + close.len()..];
    }
    out
}

/// 取带属性的元素 `<tag ...>...</tag>`（如 `<Actions Context="Author">`）。
fn element_with_attrs<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let prefix = format!("<{tag}");
    let mut rest = text;
    while let Some(start) = rest.find(&prefix) {
        let after_name = start + prefix.len();
        let first = rest[after_name..].chars().next()?;
        if first == '>' || first.is_whitespace() {
            let gt = rest[after_name..].find('>')?;
            let content_start = after_name + gt + 1;
            let close = format!("</{tag}>");
            let rel_end = rest[content_start..].find(&close)?;
            return Some(&rest[content_start..content_start + rel_end]);
        }
        rest = &rest[after_name..];
    }
    None
}

/// 从 XML 片段里取布尔标记；取不到返回 None。
pub fn xml_flag(block: &str, tag: &str) -> Option<bool> {
    let value = tag_block_ci(block, tag)?.trim();
    if value.eq_ignore_ascii_case("true") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

/// 只取 `<Settings>…</Settings>`：`<Enabled>` 在触发器里也有，必须限定作用域。
pub fn settings_block(xml_text: &str) -> &str {
    tag_block_ci(xml_text, "Settings").unwrap_or("")
}

/// 从任务 XML 取 `(Command, Arguments)`。
pub fn task_definition(xml_text: &str) -> (String, String) {
    let actions = element_with_attrs(xml_text, "Actions").unwrap_or("");
    let command = tag_block_ci(actions, "Command")
        .map(|v| html_unescape(v.trim()))
        .unwrap_or_default();
    let arguments = tag_block_ci(actions, "Arguments")
        .map(|v| html_unescape(v.trim()))
        .unwrap_or_default();
    (command, arguments)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
            if leap {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// `'2026-11-27T08:30:00'` → 510（当日分钟）；解析失败返回 None。
///
/// 注：Python 版对 `Z` 后缀会按 UTC 转本地时区；平台层当前只解析字段本身
/// （Task Scheduler 写入的 StartBoundary 都是本地时间、不带 Z）。
pub fn boundary_to_minutes(boundary: &str) -> Option<u32> {
    let text = boundary.trim();
    let text = text.strip_suffix('Z').unwrap_or(text);
    let bytes = text.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let digits_ok = |range: std::ops::Range<usize>| {
        bytes[range].iter().all(|b| b.is_ascii_digit())
    };
    if !digits_ok(0..4) || !digits_ok(5..7) || !digits_ok(8..10) || !digits_ok(11..13)
        || !digits_ok(14..16) || !digits_ok(17..19)
    {
        return None;
    }
    let year: i32 = text[0..4].parse().ok()?;
    let month: u32 = text[5..7].parse().ok()?;
    let day: u32 = text[8..10].parse().ok()?;
    let hour: u32 = text[11..13].parse().ok()?;
    let minute: u32 = text[14..16].parse().ok()?;
    let second: u32 = text[17..19].parse().ok()?;
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    if day == 0 || day > days_in_month(year, month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(hour * 60 + minute)
}

/// 配置侧触发器指纹：`[(当日分钟, 星期)]`，全 7 天归成空集。
pub fn slot_trigger_fingerprint(triggers: &[CalendarTrigger]) -> TriggerFingerprint {
    let mut out: TriggerFingerprint = triggers
        .iter()
        .map(|t| {
            (
                parse_hhmm(&t.time, (0, 0)),
                normalize_days(&t.days),
            )
        })
        .collect();
    out.sort();
    out
}

fn contains_self_closing_tag(content: &str, name: &str) -> bool {
    let mut rest = content;
    let open = format!("<{name}");
    while let Some(pos) = rest.find(&open) {
        let after = &rest[pos + open.len()..];
        let trimmed = after.trim_start();
        if trimmed.starts_with("/>") {
            return true;
        }
        rest = after;
    }
    false
}

/// 任务 XML 侧触发器指纹。
///
/// 一个 `<CalendarTrigger>` 里若有 `<DaysOfWeek>` 就是 Weekly，否则是 Daily（空集）。
/// 选满 7 天与“每天”等价，统一归成空集，避免每次启动都误判要重建。
pub fn xml_trigger_fingerprint(xml_text: &str) -> TriggerFingerprint {
    let mut out: TriggerFingerprint = Vec::new();
    for body in all_tag_blocks(xml_text, "CalendarTrigger") {
        let Some(boundary) = tag_block_ci(body, "StartBoundary") else {
            continue;
        };
        let Some(mins) = boundary_to_minutes(boundary.trim()) else {
            continue;
        };
        let mut days: Vec<u8> = Vec::new();
        if let Some(dw) = tag_block_ci(body, "DaysOfWeek") {
            for (idx, name) in WEEKDAY_NAMES_PS.iter().enumerate() {
                if contains_self_closing_tag(dw, name) {
                    days.push(idx as u8 + 1);
                }
            }
        }
        days = normalize_days(&days);
        out.push((mins, days));
    }
    out.sort();
    out
}

/// 指纹 → 人话，只用于不一致时的事件/状态文案。
pub fn fp_text(fp: &TriggerFingerprint) -> String {
    if fp.is_empty() {
        return "无触发器".to_string();
    }
    let mut parts = Vec::new();
    for (mins, days) in fp {
        let days_text = if days.is_empty() {
            "每天".to_string()
        } else {
            let labels: Vec<&str> = days
                .iter()
                .filter(|d| (1..=7).contains(*d))
                .map(|d| WEEKDAY_LABELS[(*d - 1) as usize])
                .collect();
            format!("周{}", labels.join(","))
        };
        parts.push(format!(
            "{:02}:{:02}({})",
            mins / 60,
            mins % 60,
            days_text
        ));
    }
    parts.join(" ")
}

fn tag_text_ci<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    tag_block_ci(text, tag).map(str::trim)
}

/// 快照/对账任务定义与期望差异；一致返回空串。
///
/// 对应 `snapshot_schedule._task_mismatch`：只比对影响执行结果/可靠性的字段。
pub fn snapshot_task_mismatch(
    xml_text: &str,
    expected_action: &TaskAction,
    expected_fp: &TriggerFingerprint,
) -> String {
    let (command, arguments) = task_definition(xml_text);
    if !same_path(&command, &expected_action.exe) {
        return "程序路径不一致".to_string();
    }
    if arguments.trim() != expected_action.arguments.trim() {
        return "启动参数不一致".to_string();
    }
    let block = settings_block(xml_text);
    // Task Scheduler 对默认值 true 的 Enabled 会省略节点，缺省即视为启用
    if xml_flag(block, "Enabled") == Some(false) {
        return "任务未启用".to_string();
    }
    if xml_flag(block, "StartWhenAvailable") != Some(true) {
        return "未开启「错过补跑」".to_string();
    }
    if xml_flag(block, "DisallowStartIfOnBatteries") != Some(false) {
        return "电池启动策略不一致".to_string();
    }
    if xml_flag(block, "StopIfGoingOnBatteries") != Some(false) {
        return "电池停止策略不一致".to_string();
    }
    let multiple = tag_text_ci(block, "MultipleInstancesPolicy").unwrap_or("");
    if !multiple.eq_ignore_ascii_case("ignorenew") {
        return "多实例策略不一致".to_string();
    }
    let limit = tag_text_ci(block, "ExecutionTimeLimit").unwrap_or("");
    if !limit.eq_ignore_ascii_case(SNAPSHOT_EXEC_LIMIT) {
        return "执行时限不一致".to_string();
    }
    let Some(restart) = tag_block_ci(block, "RestartOnFailure") else {
        return "未设置失败重试".to_string();
    };
    let interval = tag_text_ci(restart, "Interval").unwrap_or("");
    let count = tag_text_ci(restart, "Count").and_then(|v| v.parse::<u32>().ok());
    if !interval.eq_ignore_ascii_case(SNAPSHOT_RESTART_INTERVAL)
        || count != Some(SNAPSHOT_RESTART_COUNT)
    {
        return "失败重试设置不一致".to_string();
    }
    let have_fp = xml_trigger_fingerprint(xml_text);
    if &have_fp != expected_fp {
        return format!(
            "触发时间/星期不一致（任务：{}，配置：{}）",
            fp_text(&have_fp),
            fp_text(expected_fp)
        );
    }
    String::new()
}

