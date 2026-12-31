#![forbid(unsafe_code)]

pub mod model;
pub mod result;
pub mod slots;
pub mod snapshot;
pub mod timeutil;

pub use model::{
    default_slots, Align, ScreenAction, Side, Slot, SnapshotSchedule, SnapshotScreen,
    SnapshotTemplate, APP_TITLE, APP_VERSION, CONFIG_VERSION,
};
pub use result::OpResult;
