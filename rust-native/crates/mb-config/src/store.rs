use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use mb_domain::CONFIG_VERSION;
use serde_json::{Map, Value};

use crate::migrate::{migrate_anchor_luid, migrate_raw, prune_snapshot_schedules};
use crate::schema::{
    apply_setting, config_to_value, value_text, value_truthy, Config, RuntimeCache, SETTING_KEYS,
};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
pub struct LoadResult {
    pub config: Config,
    pub cache: RuntimeCache,
    pub warning: String,
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    dir: PathBuf,
}

fn dir_writable(path: &Path) -> bool {
    if fs::create_dir_all(path).is_err() {
        return false;
    }
    let probe = path.join(".mb-write-probe");
    let ok = fs::write(&probe, "ok").is_ok() && fs::remove_file(&probe).is_ok();
    if !ok {
        let _ = fs::remove_file(&probe);
    }
    ok
}

impl ConfigStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn default_store() -> Self {
        if let Ok(dir) = std::env::var("MB_CONFIG_DIR") {
            if !dir.trim().is_empty() {
                return Self::new(dir);
            }
        }
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        if dir_writable(&exe_dir) {
            return Self::new(exe_dir);
        }
        let base = std::env::var("APPDATA")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        Self::new(base.join("MonitorBrightness"))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn config_file(&self) -> PathBuf {
        self.dir.join("config.json")
    }

    pub fn cache_file(&self) -> PathBuf {
        self.dir.join("cache.json")
    }

    fn legacy_config_file(&self) -> PathBuf {
        let base = std::env::var("APPDATA")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("MonitorBrightness").join("config.json")
    }

    pub fn old_config_present(&self) -> String {
        let old = self.legacy_config_file();
        if old.parent().map(|p| p == self.dir.as_path()).unwrap_or(false) {
            return String::new();
        }
        if self.config_file().exists() {
            return String::new();
        }
        if old.exists() {
            old.to_string_lossy().to_string()
        } else {
            String::new()
        }
    }

    fn read_cache_map(&self) -> Option<Map<String, Value>> {
        let text = fs::read_to_string(self.cache_file()).ok()?;
        let value: Value = serde_json::from_str(&text).ok()?;
        value.as_object().cloned()
    }

    fn cache_from_maps(
        cache_map: Option<&Map<String, Value>>,
        raw: &Map<String, Value>,
    ) -> RuntimeCache {
        let models_value = cache_map
            .and_then(|m| m.get("models").cloned())
            .or_else(|| raw.get("models").cloned());
        let caps_value = cache_map
            .and_then(|m| m.get("caps").cloned())
            .or_else(|| raw.get("caps").cloned());
        let mut cache = RuntimeCache::default();
        if let Some(Value::Object(models)) = models_value {
            for (k, v) in models {
                if value_truthy(&v) {
                    cache.models.insert(k, value_text(&v));
                }
            }
        }
        if let Some(Value::Object(caps)) = caps_value {
            for (dev, val) in caps {
                if let Value::String(s) = val {
                    if !s.is_empty() && dev.contains('#') {
                        cache.caps.entry(dev).or_insert(s);
                    }
                }
            }
        }
        cache
    }

    pub fn backup_bad_config(&self, reason: &str) -> String {
        let stamp = mb_platform::local_now().stamp();
        let bak = self
            .config_file()
            .to_string_lossy()
            .to_string()
            + &format!(".bad-{stamp}.json");
        match fs::copy(self.config_file(), &bak) {
            Ok(_) => format!("配置文件读取失败（{reason}）。已备份为 {bak}，本次使用默认值。"),
            Err(_) => format!("配置文件读取失败（{reason}）。备份失败，本次使用默认值。"),
        }
    }

    pub fn load(&self) -> LoadResult {
        let cfg_path = self.config_file();
        if !cfg_path.exists() {
            return LoadResult {
                config: Config::default(),
                cache: RuntimeCache::default(),
                warning: String::new(),
            };
        }
        let parsed = (|| -> Result<Map<String, Value>, String> {
            let text = fs::read_to_string(&cfg_path).map_err(|e| format!("OSError: {e}"))?;
            let value: Value = serde_json::from_str(&text).map_err(|e| format!("JSONDecodeError: {e}"))?;
            match value {
                Value::Object(map) => Ok(map),
                _ => Err("ValueError: 顶层不是 JSON 对象".to_string()),
            }
        })();
        let mut raw = match parsed {
            Ok(raw) => raw,
            Err(reason) => {
                let warning = self.backup_bad_config(&reason);
                return LoadResult {
                    config: Config::default(),
                    cache: RuntimeCache::default(),
                    warning,
                };
            }
        };
        migrate_raw(&mut raw);
        let cache_map = self.read_cache_map();
        let cache = Self::cache_from_maps(cache_map.as_ref(), &raw);
        let mut cfg = Config::default();
        for key in SETTING_KEYS {
            if let Some(value) = raw.get(key) {
                apply_setting(&mut cfg, key, value);
            }
        }
        migrate_anchor_luid(&mut cfg);
        prune_snapshot_schedules(&mut cfg);
        LoadResult {
            config: cfg,
            cache,
            warning: String::new(),
        }
    }

    fn cache_payload(cache: &RuntimeCache) -> Value {
        let mut obj = Map::new();
        let models: Map<String, Value> = cache
            .models
            .iter()
            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
            .collect();
        obj.insert("models".into(), Value::Object(models));
        if !cache.caps.is_empty() {
            let caps: Map<String, Value> = cache
                .caps
                .iter()
                .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                .collect();
            obj.insert("caps".into(), Value::Object(caps));
        }
        Value::Object(obj)
    }

    pub fn save(&self, cfg: &Config, cache: &RuntimeCache) -> Result<(), String> {
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let cache_text = serde_json::to_string_pretty(&Self::cache_payload(cache))
            .map_err(|e| e.to_string())?;
        atomic_write_text(&self.cache_file(), &cache_text)?;
        let mut value = config_to_value(cfg);
        if let Value::Object(obj) = &mut value {
            obj.insert("version".into(), Value::from(CONFIG_VERSION));
        }
        let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
        atomic_write_text(&self.config_file(), &text)?;
        Ok(())
    }
}

pub fn atomic_write_text(path: &Path, text: &str) -> Result<(), String> {
    let folder = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = folder.join(format!(".tmp-{}-{}.json", std::process::id(), n));
    let result = (|| -> Result<(), String> {
        fs::write(&tmp, text).map_err(|e| e.to_string())?;
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
