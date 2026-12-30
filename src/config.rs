use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskItem {
    pub id: u64,
    pub text: String,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShelfItem {
    pub id: u64,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub always_on_top: bool,
    pub opacity: u8,
    pub scale_percent: u32,
    pub top_offset_px: i32,
    pub eco_mode: bool,
    pub media_enabled: bool,
    pub converter_enabled: bool,
    pub pomodoro_enabled: bool,
    pub pomodoro_focus_min: u32,
    pub pomodoro_short_min: u32,
    pub pomodoro_long_min: u32,
    pub tasks: Vec<TaskItem>,
    pub shelf: Vec<ShelfItem>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            always_on_top: true,
            opacity: 94,
            scale_percent: 100,
            top_offset_px: 8,
            eco_mode: false,
            media_enabled: true,
            converter_enabled: true,
            pomodoro_enabled: true,
            pomodoro_focus_min: 25,
            pomodoro_short_min: 5,
            pomodoro_long_min: 15,
            tasks: Vec::new(),
            shelf: Vec::new(),
        }
    }
}

pub fn config_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Ok(appdata) = std::env::var("APPDATA") {
        let dir = PathBuf::from(appdata).join("SunSky-egui");
        let _ = fs::create_dir_all(&dir);
        return dir.join("config.json");
    }
    #[cfg(not(target_os = "windows"))]
    if let Ok(home) = std::env::var("HOME") {
        let dir = PathBuf::from(home).join(".config").join("sunsky-egui");
        let _ = fs::create_dir_all(&dir);
        return dir.join("config.json");
    }
    PathBuf::from("sunsky_config.json")
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    let Ok(content) = fs::read_to_string(path) else {
        return AppConfig::default();
    };
    serde_json::from_str(&content).unwrap_or_default()
}

pub fn save_config(cfg: &AppConfig) {
    let path = config_path();
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(path, json);
    }
}
