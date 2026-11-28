use serde::Serialize;
use std::process::Command;

#[derive(Debug, Clone, Serialize, Default)]
pub struct BatteryInfo {
    pub percent: u8,
    pub state: String,
    pub time_remaining: String,
    pub power_source: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub enum ThermalState {
    #[default]
    Nominal,
    Fair,
    Serious,
    Critical,
}

pub fn collect_battery() -> Option<BatteryInfo> {
    let out = Command::new("/usr/bin/pmset")
        .args(["-g", "batt"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut power_source = "Battery".to_string();
    for line in text.lines() {
        if line.contains("AC Power") {
            power_source = "AC Power".to_string();
        }
        if line.contains("InternalBattery") {
            // Example: -InternalBattery-0 (id=...)	87%; discharging; 4:21 remaining present: true
            let after_tab = line.split('\t').nth(1).unwrap_or(line);
            let parts: Vec<&str> = after_tab.split(';').map(|s| s.trim()).collect();
            let percent = parts
                .first()
                .and_then(|p| p.trim_end_matches('%').parse::<u8>().ok())?;
            let state = parts
                .get(1)
                .map(|s| capitalize(s))
                .unwrap_or_else(|| "Unknown".to_string());
            let time_remaining = parts
                .get(2)
                .map(|s| {
                    s.split("present:")
                        .next()
                        .unwrap_or(s)
                        .replace("remaining", "")
                        .trim()
                        .to_string()
                })
                .filter(|s| !s.is_empty() && s != "(no estimate)")
                .unwrap_or_else(|| "—".to_string());

            return Some(BatteryInfo {
                percent,
                state,
                time_remaining,
                power_source,
            });
        }
    }
    None
}

pub fn collect_thermal_state() -> ThermalState {
    // Query macOS thermal pressure via sysctl machdep.xcpm.cpu_thermal_level or NSProcessInfo
    if let Ok(out) = Command::new("/usr/sbin/sysctl")
        .args(["-n", "machdep.xcpm.cpu_thermal_level"])
        .output()
    {
        if out.status.success() {
            let val = String::from_utf8_lossy(&out.stdout)
                .trim()
                .parse::<u32>()
                .unwrap_or(0);
            return match val {
                0 => ThermalState::Nominal,
                1..=30 => ThermalState::Fair,
                31..=70 => ThermalState::Serious,
                _ => ThermalState::Critical,
            };
        }
    }

    // Fallback: query NSProcessInfo thermalState directly via macos module
    crate::macos::get_process_thermal_state()
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
    }
}
