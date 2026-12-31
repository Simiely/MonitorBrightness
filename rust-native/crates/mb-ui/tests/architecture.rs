//! 架构与规模守卫。
//!
//! 这些守卫把“只能靠人记”的约定变成机器检查：
//! 1. 业务 crate 禁止 `unsafe`、禁止直接依赖 `windows`、禁止反向依赖；
//! 2. `crates/*/src` 里不允许存在无人引用的 `pub` 项（rustc 不会为 lib 的 pub 项报 dead_code）；
//! 3. 源文件 ≤ 700 行、函数 ≤ 60 行，超标项只能出现在**只减不增**的例外表里；
//! 4. 文档里出现的 `--flag` 必须 ⊆ `mb-ui/src/cli.rs` 的实际支持集，合同 §1.1 的命令表必须与支持集一一对应。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn repo_root() -> PathBuf {
    workspace_root().parent().unwrap().to_path_buf()
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn collect_rs_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(collect_rs_files(&path));
            } else if path.extension().map(|e| e == "rs").unwrap_or(false) {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

fn src_rs_files() -> Vec<PathBuf> {
    collect_rs_files(&workspace_root().join("crates"))
        .into_iter()
        .filter(|p| rel(&workspace_root(), p).contains("/src/"))
        .collect()
}

// ============================================================
// 1. unsafe / 依赖方向
// ============================================================

#[test]
fn business_crates_forbid_unsafe_and_do_not_reverse_dependencies() {
    let root = workspace_root().join("crates");
    let business = ["mb-domain", "mb-config", "mb-service", "mb-update", "mb-ui"];
    for name in business {
        let crate_dir = root.join(name);
        let files = collect_rs_files(&crate_dir.join("src"));
        assert!(!files.is_empty(), "{name} has no source files");
        let lib_rs = fs::read_to_string(crate_dir.join("src").join("lib.rs")).unwrap();
        assert!(
            lib_rs.contains("#![forbid(unsafe_code)]"),
            "{name} must forbid unsafe_code"
        );
        for file in files {
            let text = fs::read_to_string(&file).unwrap();
            for forbidden in ["unsafe {", "unsafe fn", "unsafe impl"] {
                assert!(
                    !text.contains(forbidden),
                    "{} contains forbidden {forbidden}",
                    file.display()
                );
            }
        }
    }
    // mb-platform 是唯一 unsafe 边界，也只能向下依赖纯逻辑 crate（mb-domain）。
    let forbidden_deps: [(&str, &[&str]); 5] = [
        ("mb-domain", &["mb-config", "mb-service", "mb-ui"]),
        ("mb-config", &["mb-service", "mb-ui"]),
        ("mb-service", &["mb-ui"]),
        ("mb-update", &["mb-config", "mb-service", "mb-ui"]),
        ("mb-platform", &["mb-config", "mb-service", "mb-update", "mb-ui"]),
    ];
    for (name, forbidden) in forbidden_deps {
        let manifest = fs::read_to_string(root.join(name).join("Cargo.toml")).unwrap();
        for dep in forbidden {
            assert!(
                !manifest.contains(&format!("{dep} = {{")),
                "{name} must not depend on {dep}"
            );
        }
    }
    // 业务 crate 不得直接依赖 windows：全部经 mb-platform。
    for name in business {
        let manifest = fs::read_to_string(root.join(name).join("Cargo.toml")).unwrap();
        assert!(
            !manifest.contains("windows = {") && !manifest.contains("windows = \""),
            "{name} must go through mb-platform instead of depending on windows directly"
        );
    }
    let service = fs::read_to_string(root.join("mb-service").join("Cargo.toml")).unwrap();
    assert!(
        service.contains("mb-platform = {"),
        "mb-service must depend on mb-platform for hardware adapter"
    );
    let platform = fs::read_to_string(root.join("mb-platform").join("Cargo.toml")).unwrap();
    assert!(
        platform.contains("mb-domain = {"),
        "mb-platform must reuse mb-domain pure logic instead of duplicating it"
    );
}

// ============================================================
// 2. 未使用 pub 项扫描
// ============================================================

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn count_ident(text: &str, ident: &str) -> usize {
    let bytes = text.as_bytes();
    let needle = ident.as_bytes();
    if needle.is_empty() || bytes.len() < needle.len() {
        return 0;
    }
    let mut count = 0;
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle
            && (i == 0 || !is_ident_byte(bytes[i - 1]))
            && (i + needle.len() == bytes.len() || !is_ident_byte(bytes[i + needle.len()]))
        {
            count += 1;
            i += needle.len();
            continue;
        }
        i += 1;
    }
    count
}

/// `pub fn foo` / `pub const FOO` / `pub struct Foo` … → `Some((关键字, 名字))`。
fn parse_pub_item(line: &str) -> Option<(&str, String)> {
    let rest = line.trim_start().strip_prefix("pub ")?;
    let rest = rest.trim_start();
    let kw = rest.split_whitespace().next()?;
    if !matches!(
        kw,
        "fn" | "const" | "static" | "struct" | "enum" | "type" | "trait" | "union"
    ) {
        return None;
    }
    let after = rest[kw.len()..].trim_start();
    let name: String = after
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if name.is_empty() {
        None
    } else {
        Some((kw, name))
    }
}

#[test]
fn no_unused_pub_items_in_crate_sources() {
    let root = workspace_root();
    let files = src_rs_files();
    let mut corpus = String::new();
    for file in &files {
        corpus.push_str(&fs::read_to_string(file).unwrap());
        corpus.push('\n');
    }
    let mut unused = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).unwrap();
        let path = rel(&root, file);
        for (idx, line) in text.lines().enumerate() {
            let Some((kw, name)) = parse_pub_item(line) else {
                continue;
            };
            // 声明行自身算 1 次；如果别处（含同文件其它行）没有任何引用 → 死 pub。
            if count_ident(&corpus, &name) <= 1 {
                unused.push(format!("{path}:{} pub {kw} {name}", idx + 1));
            }
        }
    }
    assert!(
        unused.is_empty(),
        "以下 pub 项在 crates/*/src 里没有任何其它引用：\n  {}\n\
         要么删掉，要么收成私有；确实要保留的公开 API 请同步补上调用方或守卫例外。",
        unused.join("\n  ")
    );
}

// ============================================================
// 3. 规模上限（只减不增）
// ============================================================

const MAX_FILE_LINES: usize = 700;
const MAX_FN_LINES: usize = 60;

/// 超过 700 行的存量文件 → 当前最大允许行数（只能改小或删除，不能新增条目）。
const FILE_LINE_EXCEPTIONS: &[(&str, usize)] = &[
    ("crates/mb-platform/src/ccd.rs", 753),
    ("crates/mb-platform/src/task_scheduler.rs", 1622),
    ("crates/mb-platform/src/topology.rs", 1182),
    ("crates/mb-platform/src/ui.rs", 1078),
    ("crates/mb-ui/src/app.rs", 3038),
    ("crates/mb-ui/src/dialogs.rs", 1503),
];

/// 超过 60 行的存量函数 → 当前最大允许行数（同名函数按行数从大到小一一对应）。
const FN_LINE_EXCEPTIONS: &[(&str, &str, usize)] = &[
    ("crates/mb-config/src/migrate.rs", "migrate_snapshot_tasks", 81),
    ("crates/mb-config/src/schema.rs", "coerce_snapshot_screen", 78),
    ("crates/mb-platform/src/autostart.rs", "get_run_value", 66),
    ("crates/mb-platform/src/ddc.rs", "enumerate_targets", 62),
    ("crates/mb-platform/src/ddc.rs", "sha256", 83),
    ("crates/mb-platform/src/display_mode.rs", "set_refresh", 67),
    ("crates/mb-platform/src/http.rs", "https_get", 106),
    ("crates/mb-platform/src/task_scheduler.rs", "build_com_definition", 130),
    ("crates/mb-platform/src/topology.rs", "topology_plan_off", 127),
    ("crates/mb-platform/src/topology.rs", "topology_plan_on", 88),
    ("crates/mb-platform/src/topology.rs", "topology_off_with_targets", 122),
    ("crates/mb-platform/src/topology.rs", "topology_on", 95),
    ("crates/mb-service/src/snapshot.rs", "active_screen_entry", 86),
    ("crates/mb-service/src/snapshot.rs", "capture_layout", 75),
    ("crates/mb-service/src/snapshot.rs", "apply_modes_details", 62),
    ("crates/mb-service/src/snapshot.rs", "apply_template", 91),
    ("crates/mb-ui/src/app.rs", "handle_outcome", 161),
    ("crates/mb-ui/src/app.rs", "on_update_result", 73),
    ("crates/mb-ui/src/app.rs", "paint_topbar", 78),
    ("crates/mb-ui/src/app.rs", "paint_sidebar", 118),
    ("crates/mb-ui/src/app.rs", "paint_canvas", 167),
    ("crates/mb-ui/src/app.rs", "paint_stage", 177),
    ("crates/mb-ui/src/app.rs", "paint_stage_status", 69),
    ("crates/mb-ui/src/app.rs", "paint_dock_bright", 240),
    ("crates/mb-ui/src/app.rs", "paint_dock_plan", 214),
    ("crates/mb-ui/src/app.rs", "on_action", 82),
    ("crates/mb-ui/src/app.rs", "on_message", 96),
    ("crates/mb-ui/src/dialogs.rs", "paint", 173),
    ("crates/mb-ui/src/dialogs.rs", "on_message", 66),
    ("crates/mb-ui/src/dialogs.rs", "paint", 161),
    ("crates/mb-ui/src/dialogs.rs", "on_message", 63),
    ("crates/mb-ui/src/dialogs.rs", "paint", 94),
    ("crates/mb-ui/src/dialogs.rs", "paint", 96),
    ("crates/mb-ui/src/kit.rs", "button", 116),
    ("crates/mb-ui/src/menu.rs", "popup", 61),
    ("crates/mb-ui/src/ops.rs", "run_op", 164),
    ("crates/mb-update/src/manifest.rs", "parse_manifest_value", 67),
    ("crates/mb-update/src/apply.rs", "parse_apply_args", 70),
    ("crates/mb-update/src/apply.rs", "run_apply", 143),
];

/// 去掉 `pub[(...) ]` / `async` / `unsafe` / `const` 前缀后，若本行声明了函数则返回函数名。
fn fn_name_of(line: &str) -> Option<String> {
    let mut rest = line.trim_start();
    loop {
        if let Some(after) = rest.strip_prefix("pub(") {
            let close = after.find(')')?;
            rest = after[close + 1..].trim_start();
        } else if let Some(after) = rest.strip_prefix("pub ") {
            rest = after.trim_start();
        } else if let Some(after) = rest.strip_prefix("async ") {
            rest = after.trim_start();
        } else if let Some(after) = rest.strip_prefix("unsafe ") {
            rest = after.trim_start();
        } else if let Some(after) = rest.strip_prefix("const fn") {
            rest = after.trim_start();
        } else {
            break;
        }
    }
    let after = rest.strip_prefix("fn ")?;
    let name: String = after
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// 统计一行里的花括号净增量（忽略注释、字符串、字符字面量）。
fn brace_delta(line: &str) -> i32 {
    let bytes = line.as_bytes();
    let mut delta = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            break;
        }
        if b == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if b == b'\'' {
            if i + 2 < bytes.len() && bytes[i + 2] == b'\'' && bytes[i + 1] != b'\\' {
                i += 3;
                continue;
            }
            if i + 3 < bytes.len() && bytes[i + 1] == b'\\' && bytes[i + 3] == b'\'' {
                i += 4;
                continue;
            }
            i += 1;
            continue;
        }
        if b == b'{' {
            delta += 1;
        } else if b == b'}' {
            delta -= 1;
        }
        i += 1;
    }
    delta
}

#[derive(Debug, Clone)]
struct FnSpan {
    file: String,
    name: String,
    len: usize,
}

fn function_spans() -> Vec<FnSpan> {
    let root = workspace_root();
    let mut out = Vec::new();
    for file in src_rs_files() {
        let rel_path = rel(&root, &file);
        let text = fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let Some(name) = fn_name_of(lines[i]) else {
                i += 1;
                continue;
            };
            // 无函数体（trait 声明 / 分号结尾）跳过。
            if lines[i].trim_end().ends_with(';') {
                i += 1;
                continue;
            }
            // 多行签名：找到函数体起始行；若先遇到 ';' 则视为声明。
            let mut j = i;
            let mut is_decl = false;
            while j < lines.len() && brace_delta(lines[j]) == 0 && !lines[j].contains('{') {
                if lines[j].trim_end().ends_with(';') {
                    is_decl = true;
                    break;
                }
                j += 1;
            }
            if is_decl || j >= lines.len() {
                i += 1;
                continue;
            }
            let mut depth = 0i32;
            let mut end = j;
            let mut k = j;
            while k < lines.len() {
                depth += brace_delta(lines[k]);
                end = k;
                if depth <= 0 {
                    break;
                }
                k += 1;
            }
            out.push(FnSpan {
                file: rel_path.clone(),
                name,
                len: end - i + 1,
            });
            i = end + 1;
        }
    }
    out
}

#[test]
fn file_and_function_sizes_are_ratcheted() {
    let root = workspace_root();
    let file_limits: BTreeMap<&str, usize> = FILE_LINE_EXCEPTIONS.iter().copied().collect();
    let mut errors = Vec::new();

    let mut seen_files = BTreeSet::new();
    for file in src_rs_files() {
        let path = rel(&root, &file);
        let count = fs::read_to_string(&file).unwrap().lines().count();
        seen_files.insert(path.clone());
        match file_limits.get(path.as_str()) {
            Some(&allowed) => {
                if count <= MAX_FILE_LINES {
                    errors.push(format!(
                        "{path} 已降到 {count} 行（≤{MAX_FILE_LINES}），请从 FILE_LINE_EXCEPTIONS 移除"
                    ));
                } else if count > allowed {
                    errors.push(format!(
                        "{path} 现有 {count} 行，超过例外上限 {allowed}（只减不增）"
                    ));
                }
            }
            None if count > MAX_FILE_LINES => {
                errors.push(format!(
                    "{path} 有 {count} 行，超过 {MAX_FILE_LINES} 行上限；请拆分而不是加例外"
                ));
            }
            None => {}
        }
    }
    for path in file_limits.keys() {
        if !seen_files.contains(*path) {
            errors.push(format!("FILE_LINE_EXCEPTIONS 里的 {path} 不存在，请移除"));
        }
    }

    // 函数：按 (file, name) 分组，当前超标长度降序与例外上限降序一一比对。
    let mut current: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for span in function_spans() {
        if span.len > MAX_FN_LINES {
            current
                .entry((span.file, span.name))
                .or_default()
                .push(span.len);
        }
    }
    let mut allowed: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (file, name, limit) in FN_LINE_EXCEPTIONS {
        allowed
            .entry((file.to_string(), name.to_string()))
            .or_default()
            .push(*limit);
    }
    let keys: BTreeSet<(String, String)> =
        current.keys().cloned().chain(allowed.keys().cloned()).collect();
    for key in keys {
        let mut cur = current.get(&key).cloned().unwrap_or_default();
        let mut lim = allowed.get(&key).cloned().unwrap_or_default();
        cur.sort_unstable_by(|a, b| b.cmp(a));
        lim.sort_unstable_by(|a, b| b.cmp(a));
        let label = format!("{}::{}", key.0, key.1);
        if lim.is_empty() {
            errors.push(format!(
                "{label} 超长（{cur:?} 行 > {MAX_FN_LINES}），且不在 FN_LINE_EXCEPTIONS 里"
            ));
            continue;
        }
        if cur.len() < lim.len() {
            errors.push(format!(
                "{label} 实际只有 {} 个超长函数（{cur:?}），例外表有 {} 条（{lim:?}），请收紧/移除多余例外",
                cur.len(),
                lim.len()
            ));
        }
        if cur.len() > lim.len() {
            errors.push(format!(
                "{label} 有 {} 个超长函数（{cur:?}），例外表只有 {} 条（{lim:?}）",
                cur.len(),
                lim.len()
            ));
        }
        for (c, l) in cur.iter().zip(lim.iter()) {
            if c > l {
                errors.push(format!(
                    "{label} 现有 {c} 行，超过例外上限 {l}（只减不增）"
                ));
            }
        }
    }

    assert!(
        errors.is_empty(),
        "规模守卫未通过：\n  {}",
        errors.join("\n  ")
    );
}

// ============================================================
// 4. CLI 单一事实源：文档 flag ⊆ cli.rs 支持集
// ============================================================

/// 构建 / 测试 / 校验工具自身的常用参数（cargo、repo-kit 等），不是本程序的 CLI 参数。
/// 白名单只收工具参数；应用参数一律以 `cli.rs` 为准。
const TOOL_FLAGS: &[&str] = &[
    "--release",
    "--profile",
    "--locked",
    "--offline",
    "--workspace",
    "--all-targets",
    "--all-features",
    "--no-default-features",
    "--features",
    "--target",
    "--manifest-path",
    "--jobs",
    "--root",
    "--check",
    "--test",
    "--bin",
    "--package",
    "--exclude",
    "--color",
    "--target-dir",
    "--timings",
    "--tests",
    "--lib",
    "--bins",
    "--examples",
    "--benches",
    "--nocapture",
    "--quiet",
    "--verbose",
];

/// 从文本里提取所有 `--flag-name` 形式的参数名。
fn flags_in(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 2 < bytes.len() {
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if prev_ok
            && bytes[i] == b'-'
            && bytes[i + 1] == b'-'
            && bytes[i + 2].is_ascii_lowercase()
        {
            let mut j = i + 2;
            while j < bytes.len()
                && (bytes[j].is_ascii_lowercase() || bytes[j].is_ascii_digit() || bytes[j] == b'-')
            {
                j += 1;
            }
            // 末尾的 '-' 不属于参数名（例如表格/破折号连接）
            while j > i + 2 && bytes[j - 1] == b'-' {
                j -= 1;
            }
            out.push(String::from_utf8_lossy(&bytes[i..j]).into_owned());
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

fn read_cli_source() -> String {
    fs::read_to_string(workspace_root().join("crates/mb-ui/src/cli.rs")).unwrap()
}

/// 只看 cli.rs 的生产部分（`#[cfg(test)]` 之前的代码），测试里的伪参数不算支持集。
fn cli_supported_flags() -> BTreeSet<String> {
    let src = read_cli_source();
    let prod = src.split("#[cfg(test)]").next().unwrap_or(&src);
    flags_in(prod).into_iter().collect()
}

fn read_required(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("读取 {} 失败：{e}", path.display()))
}

fn section<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let s = text
        .find(start)
        .unwrap_or_else(|| panic!("找不到章节起点：{start}"));
    let rest = &text[s..];
    let e = rest
        .find(end)
        .unwrap_or_else(|| panic!("找不到章节终点：{end}"));
    &rest[..e]
}

#[test]
fn documented_flags_are_subset_of_cli_dispatch() {
    let supported: BTreeSet<String> = cli_supported_flags();
    for required in [
        "--apply-snapshot-schedule",
        "--ensure-snapshot-schedule",
        "--check-update",
        "--minimized",
        "--apply-update",
        "--stage-update",
        "--update-ready",
    ] {
        assert!(
            supported.contains(required),
            "cli.rs 里找不到已承诺支持的参数 {required}（不要在 cli.rs 以外偷偷解析参数）"
        );
    }

    let docs = [
        "README.md",
        "AGENTS.md",
        "DEVELOPMENT.md",
        "docs/架构.md",
        "docs/index.md",
    ];
    let root = repo_root();
    let mut violations = Vec::new();
    for doc in docs {
        let text = read_required(&root.join(doc));
        for flag in flags_in(&text) {
            if supported.contains(&flag) || TOOL_FLAGS.contains(&flag.as_str()) {
                continue;
            }
            violations.push(format!("{doc}: {flag} 不在 cli.rs 的支持集内"));
        }
    }
    assert!(
        violations.is_empty(),
        "文档里出现了不受支持的命令行参数：\n  {}",
        violations.join("\n  ")
    );
}

#[test]
fn contract_cli_table_matches_dispatch_one_to_one() {
    let supported: BTreeSet<String> = cli_supported_flags();
    let contract = read_required(&repo_root().join("docs/Rust原生重构合同.md"));
    let table = section(&contract, "### 1.1 参数清单", "### 1.2 退出码与输出");
    let documented: BTreeSet<String> = flags_in(table).into_iter().collect();

    let missing_in_contract: Vec<&String> = supported.difference(&documented).collect();
    let unsupported_in_contract: Vec<&String> = documented.difference(&supported).collect();
    assert!(
        missing_in_contract.is_empty() && unsupported_in_contract.is_empty(),
        "合同 §1.1 与 cli.rs 不一致：\n  合同漏写：{missing_in_contract:?}\n  合同多写（未实现）：{unsupported_in_contract:?}"
    );
}
