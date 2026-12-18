use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfig {
    pub datapack_dir: String,
    pub target_window_keyword: String,
    pub opacity: f32,
    pub auto_follow: bool,
    pub rotate_map: bool,
    pub hide_collected: bool,
    pub roi_cx_ratio: f32,
    pub roi_cy_ratio: f32,
    pub roi_r_ratio: f32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            datapack_dir: String::new(),
            target_window_keyword: "SilverPalace".to_string(),
            opacity: 0.94,
            auto_follow: true,
            rotate_map: false,
            hide_collected: false,
            roi_cx_ratio: 189.0 / 1920.0,
            roi_cy_ratio: 142.0 / 1080.0,
            roi_r_ratio: 82.0 / 1080.0,
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    base.join("SilverMapTools")
}

pub fn config_file_path() -> PathBuf {
    app_data_dir().join("config.json")
}

pub fn progress_file_path() -> PathBuf {
    app_data_dir().join("progress.json")
}

pub fn is_valid_datapack(dir: &Path) -> bool {
    dir.join("index.html").is_file()
        && dir.join("data.js").is_file()
        && dir.join("assets").join("map.webp").is_file()
}

pub fn load_config() -> AppConfig {
    let path = config_file_path();
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<AppConfig>(&text) {
            return cfg;
        }
    }
    AppConfig::default()
}

pub fn save_config(cfg: &AppConfig) {
    let path = config_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(path, json);
    }
}

pub fn load_progress() -> Vec<String> {
    let path = progress_file_path();
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(ids) = serde_json::from_str::<Vec<String>>(&text) {
            return ids;
        }
    }
    Vec::new()
}

pub fn save_progress(ids: &[String]) {
    let path = progress_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(ids) {
        let _ = fs::write(path, json);
    }
}
