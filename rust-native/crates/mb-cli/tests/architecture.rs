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

#[test]
fn business_crates_forbid_unsafe_and_do_not_reverse_dependencies() {
    let root = workspace_root().join("crates");
    let business = [
        "mb-domain",
        "mb-config",
        "mb-service",
        "mb-schedule",
        "mb-update",
        "mb-cli",
        "mb-ui",
    ];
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
    let forbidden_deps: [(&str, &[&str]); 4] = [
        ("mb-domain", &["mb-config", "mb-service", "mb-schedule", "mb-cli"]),
        ("mb-config", &["mb-service", "mb-schedule", "mb-cli"]),
        ("mb-service", &["mb-cli"]),
        ("mb-update", &["mb-config", "mb-service", "mb-schedule", "mb-cli", "mb-ui"]),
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
    // 唯一 unsafe 边界在 mb-platform：业务 crate 不得直接依赖 windows。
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
    out
}
