#![forbid(unsafe_code)]

pub mod migrate;
pub mod schema;
pub mod store;

pub use migrate::{
    migrate_anchor_luid, migrate_legacy_keys, migrate_raw, migrate_snapshot_tasks,
    prune_snapshot_schedules, stable_anchor,
};
pub use schema::{
    coerce_anchors, coerce_ids, coerce_positions, coerce_presets, coerce_slots,
    coerce_snapshot_schedules, coerce_snapshot_templates, config_to_value, ensure_one_primary,
    is_valid_snapshot_id, snapshot_task_id, value_text, value_truthy, Config, RuntimeCache,
    SETTING_KEYS,
};
pub use store::{atomic_write_text, ConfigStore, LoadResult};
