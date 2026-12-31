//! 更新清单解析、版本比较（纯函数，全部可单测；语义对齐 Python 版 `core/updater.py`）。

use serde_json::{Map, Value};

pub const PLATFORM: &str = "windows-x86_64";
pub const MAX_ZIP_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub notes: String,
    pub pub_date: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// `'v2.16.1'` → `[2, 16, 1]`；只认纯数字分段，不认识的写法返回 None。
pub fn version_parts(text: &str) -> Option<Vec<u64>> {
    let s = text.trim();
    let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
    if s.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for seg in s.split('.') {
        if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts.push(seg.parse::<u64>().ok()?);
    }
    Some(parts)
}

/// 远程版本是否比本地新；任何一侧解析失败都返回 false。
pub fn is_newer(remote: &str, local: &str) -> bool {
    let (Some(a), Some(b)) = (version_parts(remote), version_parts(local)) else {
        return false;
    };
    let width = a.len().max(b.len());
    let (mut a, mut b) = (a, b);
    a.resize(width, 0);
    b.resize(width, 0);
    a > b
}

pub fn human_size(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.0} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

fn normalize_sha(text: &str) -> Option<String> {
    let s = text.trim().to_ascii_lowercase();
    let s = s.strip_prefix("sha256:").unwrap_or(&s);
    if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(s.to_string())
    } else {
        None
    }
}

fn pick_asset<'a>(data: &'a Value, platform: &str) -> Option<&'a Value> {
    if let Some(asset) = data
        .get("platforms")
        .and_then(|p| p.get(platform))
        .filter(|v| v.is_object())
    {
        return Some(asset);
    }
    data.get("assets")
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .filter(|v| v.is_object())
}

fn manifest_schema(obj: &Map<String, Value>) -> i64 {
    match obj.get("schema") {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(1),
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(1),
        _ => 1,
    }
}

fn text_field(obj: &Map<String, Value>, key: &str) -> String {
    obj.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn manifest_url(asset: &Value) -> Result<String, String> {
    let url = asset
        .get("url")
        .or_else(|| asset.get("browser_download_url"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !url.starts_with("https://") {
        return Err("下载地址不是 https，已拒绝".to_string());
    }
    Ok(url)
}

fn manifest_size(asset: &Value) -> Result<u64, String> {
    let size = match asset.get("size") {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    };
    if size == 0 || size > MAX_ZIP_BYTES {
        return Err(format!("更新包大小异常：{size} 字节"));
    }
    Ok(size)
}

fn manifest_sha(asset: &Value) -> Result<String, String> {
    let sha_raw = asset
        .get("sha256")
        .or_else(|| asset.get("digest"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    normalize_sha(sha_raw).ok_or_else(|| "更新清单缺少合法的 sha256，无法校验".to_string())
}

/// 解析并校验清单；失败返回可直接展示给用户的中文原因。
pub fn parse_manifest_value(data: &Value, platform: &str) -> Result<Manifest, String> {
    let obj = data
        .as_object()
        .ok_or_else(|| "更新清单格式不对（不是 JSON 对象）".to_string())?;
    let schema = manifest_schema(obj);
    if schema > 2 {
        return Err(format!("更新清单版本过新（schema {schema}），请手动下载"));
    }
    let version = text_field(obj, "version").trim().to_string();
    if version_parts(&version).is_none() {
        return Err("更新清单缺少可识别的版本号".to_string());
    }
    let asset = pick_asset(data, platform)
        .ok_or_else(|| format!("更新清单里没有 {platform} 的下载地址"))?;
    Ok(Manifest {
        version,
        notes: text_field(obj, "notes"),
        pub_date: text_field(obj, "pub_date"),
        url: manifest_url(asset)?,
        size: manifest_size(asset)?,
        sha256: manifest_sha(asset)?,
    })
}

pub fn parse_manifest(text: &str, platform: &str) -> Result<Manifest, String> {
    let data: Value = serde_json::from_str(text).map_err(|e| format!("更新清单不是合法 JSON：{e}"))?;
    parse_manifest_value(&data, platform)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        serde_json::json!({
            "schema": 2,
            "app": "monitor-brightness",
            "version": "2.17.0",
            "notes": "测试说明",
            "pub_date": "2026-12-30T16:00:00+08:00",
            "platforms": {
                "windows-x86_64": {
                    "url": "https://example.com/a.zip",
                    "size": 12345,
                    "sha256": "AA".repeat(32)
                }
            }
        })
    }

    #[test]
    fn version_compare_and_human_size() {
        assert_eq!(version_parts("v2.16.1"), Some(vec![2, 16, 1]));
        assert_eq!(version_parts("2.17"), Some(vec![2, 17]));
        assert!(version_parts("2.16-beta").is_none());
        assert!(version_parts("").is_none());
        assert!(is_newer("2.10.0", "2.9.9"));
        assert!(is_newer("2.17.0", "2.16.9"));
        assert!(!is_newer("2.16.9", "2.16.9"));
        assert!(!is_newer("bad", "2.16.9"));
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(2048), "2 KB");
        assert_eq!(human_size(14521746), "13.8 MB");
    }

    #[test]
    fn parses_valid_manifest_and_normalizes_sha() {
        let m = parse_manifest_value(&sample(), PLATFORM).unwrap();
        assert_eq!(m.version, "2.17.0");
        assert_eq!(m.size, 12345);
        assert_eq!(m.sha256, "aa".repeat(32));
        assert_eq!(m.url, "https://example.com/a.zip");
        assert_eq!(m.notes, "测试说明");
    }

    #[test]
    fn accepts_legacy_assets_and_sha256_prefix() {
        let mut v = sample();
        v.as_object_mut().unwrap().remove("platforms");
        v["assets"] = serde_json::json!([{
            "browser_download_url": "https://example.com/b.zip",
            "size": 100,
            "digest": format!("sha256:{}", "b".repeat(64))
        }]);
        let m = parse_manifest_value(&v, PLATFORM).unwrap();
        assert_eq!(m.url, "https://example.com/b.zip");
        assert_eq!(m.sha256, "b".repeat(64));
    }

    #[test]
    fn rejects_invalid_manifest_fields() {
        let mut v = sample();
        v["schema"] = serde_json::json!(3);
        assert!(parse_manifest_value(&v, PLATFORM).unwrap_err().contains("schema"));

        let mut v = sample();
        v["version"] = serde_json::json!("2.17-rc1");
        assert!(parse_manifest_value(&v, PLATFORM).is_err());

        let mut v = sample();
        v["platforms"]["windows-x86_64"]["url"] = serde_json::json!("http://example.com/a.zip");
        assert!(parse_manifest_value(&v, PLATFORM).unwrap_err().contains("https"));

        let mut v = sample();
        v["platforms"]["windows-x86_64"]["size"] = serde_json::json!(0);
        assert!(parse_manifest_value(&v, PLATFORM).is_err());

        let mut v = sample();
        v["platforms"]["windows-x86_64"]["sha256"] = serde_json::json!("not-a-sha");
        assert!(parse_manifest_value(&v, PLATFORM).unwrap_err().contains("sha256"));

        let v = sample();
        assert!(parse_manifest_value(&v, "linux-x86_64").is_err());
    }
}
