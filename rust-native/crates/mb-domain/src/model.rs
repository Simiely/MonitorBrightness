use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const APP_TITLE: &str = "显示器亮度定时调节";
pub const APP_VERSION: &str = "2.17.6";
pub const CONFIG_VERSION: i64 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenAction {
    None,
    Off,
    On,
}

impl ScreenAction {
    pub fn as_str(self) -> &'static str {
        match self {
            ScreenAction::None => "",
            ScreenAction::Off => "off",
            ScreenAction::On => "on",
        }
    }

    pub fn from_text(text: &str) -> Self {
        match text {
            "off" => ScreenAction::Off,
            "on" => ScreenAction::On,
            _ => ScreenAction::None,
        }
    }
}

impl Serialize for ScreenAction {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ScreenAction {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(ScreenAction::from_text(&text))
    }
}

impl fmt::Display for ScreenAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    pub time: String,
    pub level: u8,
    pub screen: ScreenAction,
    pub days: Vec<u8>,
}

pub fn default_slots() -> Vec<Slot> {
    vec![
        Slot {
            time: "08:30".to_string(),
            level: 80,
            screen: ScreenAction::None,
            days: Vec::new(),
        },
        Slot {
            time: "21:00".to_string(),
            level: 0,
            screen: ScreenAction::None,
            days: Vec::new(),
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    #[default]
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Top,
    Bottom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotScreen {
    pub anchor: String,
    pub label: String,
    pub dev: String,
    pub vdd: bool,
    pub hz: u32,
    pub active: bool,
    pub level: u8,
    pub primary: bool,
    pub side: Side,
    pub align: Align,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotTemplate {
    pub id: String,
    pub name: String,
    pub screens: Vec<SnapshotScreen>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotSchedule {
    pub id: String,
    pub template: String,
    pub time: String,
    pub days: Vec<u8>,
}
