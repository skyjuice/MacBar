use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub const LAUNCH_AGENT_LABEL: &str = "dev.macbar.app";
const INSTALLED_BINARY: &str = "/Applications/MacBar.app/Contents/MacOS/macbar";

/// Returns `~/Library/LaunchAgents/dev.macbar.app.plist`.
pub fn plist_path() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    Some(
        home.join("Library")
            .join("LaunchAgents")
            .join(format!("{LAUNCH_AGENT_LABEL}.plist")),
    )
}

/// Checks whether MacBar is currently configured to launch automatically at macOS login.
pub fn is_enabled() -> bool {
    let Some(path) = plist_path() else {
        return false;
    };
    if !path.exists() {
        return false;
    }
    fs::read_to_string(&path)
        .map(|content| content.contains("<key>RunAtLoad</key>") && content.contains("<true/>"))
        .unwrap_or(false)
}

/// Resolves which executable path the LaunchAgent should launch on reboot/login.
/// Prefers `/Applications/MacBar.app/Contents/MacOS/macbar` when installed.
pub fn preferred_executable_path() -> String {
    if std::path::Path::new(INSTALLED_BINARY).exists() {
        return INSTALLED_BINARY.to_string();
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.canonicalize().ok().or(Some(p)))
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| INSTALLED_BINARY.to_string())
}

/// Enables or disables Launch at Login via a native macOS LaunchAgent (`~/Library/LaunchAgents/`).
/// Uses `RunAtLoad = true` and `KeepAlive = { Crashed = true }` so MacBar always launches after
/// restart/login and recovers from unexpected crashes, while still letting Quit MacBar exit cleanly.
pub fn set_enabled(enable: bool) -> Result<(), String> {
    let path = plist_path().ok_or_else(|| "Could not determine home directory".to_string())?;
    let uid = unsafe { libc::getuid() };
    let domain = format!("gui/{uid}");
    let service = format!("{domain}/{LAUNCH_AGENT_LABEL}");

    if enable {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir LaunchAgents failed: {e}"))?;
        }

        let exec_path = preferred_executable_path();
        let plist = render_launch_agent_plist(&exec_path);
        fs::write(&path, plist).map_err(|e| format!("write LaunchAgent plist failed: {e}"))?;

        // Cleanly reload into launchd without failing if it wasn't loaded previously
        let _ = Command::new("/bin/launchctl")
            .args(["bootout", &service])
            .output();
        let _ = Command::new("/bin/launchctl")
            .args(["bootstrap", &domain, &path.to_string_lossy()])
            .output();
        Ok(())
    } else {
        let _ = Command::new("/bin/launchctl")
            .args(["bootout", &service])
            .output();
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("remove LaunchAgent plist failed: {e}"))?;
        }
        Ok(())
    }
}

pub fn render_launch_agent_plist(exec_path: &str) -> String {
    let escaped = exec_path
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LAUNCH_AGENT_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{escaped}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>Crashed</key>
    <true/>
  </dict>
  <key>ProcessType</key>
  <string>Interactive</string>
  <key>LimitLoadToSessionType</key>
  <string>Aqua</string>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plist_renders_valid_run_at_load_xml() {
        let xml = render_launch_agent_plist("/Applications/MacBar.app/Contents/MacOS/macbar");
        assert!(xml.contains("<string>dev.macbar.app</string>"));
        assert!(xml.contains("<string>/Applications/MacBar.app/Contents/MacOS/macbar</string>"));
        assert!(xml.contains("<key>RunAtLoad</key>"));
        assert!(xml.contains("<true/>"));
    }
}
