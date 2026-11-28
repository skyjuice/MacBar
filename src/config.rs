use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GlassTheme {
    Liquid,
    Frosted,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GlassTone {
    Dark,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TriggerMode {
    Hover,
    Click,
}

fn default_opacity() -> f64 {
    0.40
}

fn default_keep_running_in_menubar() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub theme: GlassTheme,
    pub tone: GlassTone,
    pub trigger_mode: TriggerMode,
    pub pinned: bool,
    pub docked_top_center: bool,
    /// User-controlled glass opacity in `0.0..=1.0` (0.0 = crystal clear, 1.0 = rich smoked/matte).
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    /// When true, closing/hiding (`⌘W` or Hide button) keeps MacBar alive in the Menu Bar.
    #[serde(default = "default_keep_running_in_menubar")]
    pub keep_running_in_menubar: bool,
    /// When true, the floating pill is hidden into the Menu Bar until shown again from the tray menu.
    #[serde(default)]
    pub pill_hidden: bool,
    /// Saved logical screen coordinates when user drags the pill freely.
    pub custom_x: Option<f64>,
    pub custom_y: Option<f64>,
    pub refresh_ms: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: GlassTheme::Liquid,
            tone: detect_macos_tone(),
            trigger_mode: TriggerMode::Hover,
            pinned: false,
            docked_top_center: true,
            opacity: default_opacity(),
            keep_running_in_menubar: default_keep_running_in_menubar(),
            pill_hidden: false,
            custom_x: None,
            custom_y: None,
            refresh_ms: 1000,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let base = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("macbar");
        base.join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<Self>(&raw) {
                cfg.opacity = cfg.opacity.clamp(0.0, 1.0);
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(&path, json);
        }
    }
}

fn detect_macos_tone() -> GlassTone {
    let is_dark = Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("dark"))
        .unwrap_or(true);
    if is_dark {
        GlassTone::Dark
    } else {
        GlassTone::Light
    }
}
