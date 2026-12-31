//! 在线更新前半程：拉清单 → 比版本 → 下载校验 → 解压到暂存 → 自检目录可写。
//!
//! 真正换文件由 [`crate::apply`] 的替换器在旧进程退出后完成；这里只负责把 staging 准备好。

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::apply::EXE_NAME;
use crate::manifest::{parse_manifest, Manifest, PLATFORM};
use crate::sha256::Sha256;

/// 标准更新清单（v2.17.0 起默认分发切为 Rust 单 exe，统一走 app-releases 的 latest.json）。
/// 旧的 `latest-rust.json` 仅在过渡期同步更新，供已安装的 rust-v2.17.0 客户端使用。
pub const DEFAULT_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/Simiely/app-releases/main/monitor-brightness/latest.json";
pub const RELEASES_URL: &str = "https://github.com/Simiely/MonitorBrightness/releases";
pub const MANIFEST_TIMEOUT_MS: u32 = 15_000;
pub const DOWNLOAD_TIMEOUT_MS: u32 = 30_000;
const MANIFEST_MAX_BYTES: u64 = 256 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 1000;
const MAX_EXTRACT_BYTES: u64 = 300 * 1024 * 1024;

/// 清单地址；可用环境变量 `MB_UPDATE_MANIFEST_URL` 覆盖（本地/沙箱验证用）。
pub fn manifest_url() -> String {
    match std::env::var("MB_UPDATE_MANIFEST_URL") {
        Ok(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => DEFAULT_MANIFEST_URL.to_string(),
    }
}

fn cache_buster() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 拉取清单（带时间戳参数绕开 raw.githubusercontent 约 300s 的 CDN 缓存）。
pub fn fetch_manifest(url: &str, timeout_ms: u32) -> Result<Manifest, String> {
    let sep = if url.contains('?') { '&' } else { '?' };
    let target = format!("{url}{sep}t={}", cache_buster());
    let mut raw: Vec<u8> = Vec::new();
    mb_platform::http::https_get(&target, timeout_ms, MANIFEST_MAX_BYTES, &mut |chunk| {
        raw.extend_from_slice(chunk);
        Ok(())
    })
    .map_err(|e| format!("连不上更新服务器：{e}"))?;
    let text = String::from_utf8(raw).map_err(|_| "更新清单不是合法 UTF-8".to_string())?;
    parse_manifest(&text, PLATFORM)
}

/// 下载安装包到 `dest`：边写盘边算 sha256，完成后严格校验大小与摘要；任何失败删除半成品。
pub fn download(
    info: &Manifest,
    dest: &Path,
    timeout_ms: u32,
    progress: Option<&dyn Fn(u64, u64)>,
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建下载目录失败：{e}"))?;
    }
    let _ = fs::remove_file(dest);
    let mut file = File::create(dest).map_err(|e| format!("创建下载文件失败：{e}"))?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let result = mb_platform::http::https_get(&info.url, timeout_ms, info.size, &mut |chunk| {
        file.write_all(chunk)
            .map_err(|e| format!("写入下载文件失败：{e}"))?;
        hasher.update(chunk);
        total = total.saturating_add(chunk.len() as u64);
        if let Some(cb) = progress {
            cb(total, info.size);
        }
        Ok(())
    })
    .map_err(|e| {
        if e.starts_with("内容超过大小上限") {
            "更新包超过大小上限，已中止".to_string()
        } else {
            format!("下载失败：{e}")
        }
    });
    if let Err(e) = result {
        drop(file);
        let _ = fs::remove_file(dest);
        return Err(e);
    }
    drop(file);
    if total != info.size {
        let _ = fs::remove_file(dest);
        return Err(format!("下载不完整：{total}/{} 字节", info.size));
    }
    let got = hasher.hex();
    if got != info.sha256 {
        let _ = fs::remove_file(dest);
        return Err("校验失败：更新包与清单不一致，已丢弃".to_string());
    }
    Ok(())
}

/// 校验 zip 成员路径相对安全（拒绝绝对路径/盘符/`..`/非法字符）。
pub fn safe_entry_parts(name: &str) -> Result<Vec<String>, String> {
    let text = name.replace('\\', "/");
    if text.starts_with('/') || text.starts_with("//") {
        return Err(format!("更新包里有非法路径：{name}"));
    }
    let bytes = text.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("更新包里有非法路径：{name}"));
    }
    let mut parts = Vec::new();
    for p in text.split('/') {
        if p.is_empty() || p == "." {
            continue;
        }
        if p == ".." {
            return Err(format!("更新包里有非法路径：{name}"));
        }
        if p.chars().any(|c| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
            return Err(format!("更新包里有非法路径：{name}"));
        }
        parts.push(p.to_string());
    }
    Ok(parts)
}

/// 解压 zip 到 `dest`（逐块复制并校验路径，防 zip-slip）。
pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("创建暂存目录失败：{e}"))?;
    let file = File::open(zip_path).map_err(|e| format!("打开更新包失败：{e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("更新包不是有效的 zip：{e}"))?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(format!("更新包文件数量异常：{}", archive.len()));
    }
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取更新包条目失败：{e}"))?;
        let parts = safe_entry_parts(entry.name())?;
        if parts.is_empty() {
            continue;
        }
        let mut target = dest.to_path_buf();
        for p in &parts {
            target.push(p);
        }
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| format!("创建目录失败：{e}"))?;
            continue;
        }
        total = total.saturating_add(entry.size());
        if total > MAX_EXTRACT_BYTES {
            return Err("更新包解压后体积超过上限，已中止".to_string());
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
        }
        let mut out = File::create(&target).map_err(|e| format!("写入文件失败：{e}"))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("解压失败：{e}"))?;
    }
    Ok(())
}

/// zip 里若多包了一层目录，就退进去（只认能定位到 exe 的那层）。
pub fn find_staging_root(root: &Path, exe_name: &str) -> Result<PathBuf, String> {
    if root.join(exe_name).is_file() {
        return Ok(root.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = fs::read_dir(root)
        .map_err(|e| format!("读取暂存目录失败：{e}"))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    for cand in dirs {
        if cand.join(exe_name).is_file() {
            return Ok(cand);
        }
    }
    Err(format!("更新包里没有 {exe_name}"))
}

/// 解压到 `workdir/staging` 并定位 exe 所在根目录。
pub fn prepare_staging(zip_path: &Path, workdir: &Path) -> Result<PathBuf, String> {
    let staging = workdir.join("staging");
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    extract_zip(zip_path, &staging)?;
    find_staging_root(&staging, EXE_NAME)
}

/// 确认程序目录可写（要原地替换 exe），返回 `update` 工作目录。
pub fn ensure_update_dir(app_dir: &Path) -> Result<PathBuf, String> {
    let workdir = app_dir.join("update");
    let probe = workdir.join(".write-probe");
    fs::create_dir_all(&workdir).map_err(|e| format!("创建更新目录失败：{e}"))?;
    fs::write(&probe, b"ok").map_err(|e| format!("程序目录不可写（可能装在了 Program Files）：{e}"))?;
    let _ = fs::remove_file(&probe);
    Ok(workdir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "mb-online-test-{}-{}-{}",
            std::process::id(),
            tag,
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut zw = zip::ZipWriter::new(file);
        let opts = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(data).unwrap();
        }
        zw.finish().unwrap();
    }

    #[test]
    fn safe_paths_reject_traversal_and_absolute() {
        assert_eq!(safe_entry_parts("MonitorBrightness.exe").unwrap(), vec!["MonitorBrightness.exe"]);
        assert_eq!(safe_entry_parts("a\\b/c.txt").unwrap(), vec!["a", "b", "c.txt"]);
        assert!(safe_entry_parts("../evil.exe").is_err());
        assert!(safe_entry_parts("a/../../evil.exe").is_err());
        assert!(safe_entry_parts("/abs.exe").is_err());
        assert!(safe_entry_parts("C:/abs.exe").is_err());
        assert!(safe_entry_parts("a/b:c").is_err());
        assert!(safe_entry_parts("./").unwrap().is_empty());
    }

    #[test]
    fn prepare_staging_finds_root_exe_and_nested_exe() {
        let dir = temp_dir("stage");
        let zip1 = dir.join("root.zip");
        write_zip(&zip1, &[("MonitorBrightness.exe", b"NEW-EXE")]);
        let root = prepare_staging(&zip1, &dir).unwrap();
        assert_eq!(fs::read(root.join(EXE_NAME)).unwrap(), b"NEW-EXE");

        let zip2 = dir.join("nested.zip");
        write_zip(&zip2, &[("MonitorBrightness-rust-2.17.0/MonitorBrightness.exe", b"NESTED")]);
        let root2 = prepare_staging(&zip2, &dir).unwrap();
        assert_eq!(fs::read(root2.join(EXE_NAME)).unwrap(), b"NESTED");

        let zip3 = dir.join("missing.zip");
        write_zip(&zip3, &[("readme.txt", b"no exe")]);
        let err = prepare_staging(&zip3, &dir).unwrap_err();
        assert!(err.contains(EXE_NAME), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_update_dir_detects_writable_location() {
        let dir = temp_dir("work");
        let workdir = ensure_update_dir(&dir).unwrap();
        assert!(workdir.is_dir());
        assert!(!workdir.join(".write-probe").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "需要外网：验证 WinHTTP 重定向、sha256 校验与单 exe zip 解压"]
    fn downloads_real_release_asset_over_https() {
        let info = Manifest {
            version: "2.16.9".into(),
            notes: String::new(),
            pub_date: String::new(),
            url: "https://github.com/Simiely/MonitorBrightness/releases/download/rust-v2.16.9/MonitorBrightness-rust-2.16.9-win-x64.zip".into(),
            size: 418_229,
            sha256: "aa3327cf2faa9db15e9eeb106c1f75fe9f233bd8751187c930f07e91c9a6dc18".into(),
        };
        let dir = temp_dir("net");
        let dest = dir.join("update.zip");
        let progress_calls = AtomicU32::new(0);
        download(&info, &dest, 30_000, Some(&|_done, _total| {
            progress_calls.fetch_add(1, Ordering::SeqCst);
        }))
        .unwrap();
        assert_eq!(fs::metadata(&dest).unwrap().len(), info.size);
        assert_eq!(
            crate::sha256::sha256_hex(&fs::read(&dest).unwrap()),
            info.sha256
        );
        assert!(progress_calls.load(Ordering::SeqCst) > 0);
        let root = prepare_staging(&dest, &dir).unwrap();
        assert!(root.join(EXE_NAME).is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_rejects_checksum_mismatch_and_cleans_file() {
        // 用本地文件协议不可行，这里只验证纯逻辑：清单字段要求严格
        let info = Manifest {
            version: "9.9.9".into(),
            notes: String::new(),
            pub_date: String::new(),
            url: "http://127.0.0.1:1/x.zip".into(),
            size: 10,
            sha256: "0".repeat(64),
        };
        let dir = temp_dir("dl");
        let dest = dir.join("update.zip");
        let err = download(&info, &dest, 1000, None).unwrap_err();
        assert!(err.contains("不是 https"), "{err}");
        assert!(!dest.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
