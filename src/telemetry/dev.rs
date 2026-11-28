use serde::Serialize;
use std::collections::HashSet;
use std::process::Command;

#[derive(Debug, Clone, Serialize, Default)]
pub struct DevPort {
    pub port: u16,
    pub pid: u32,
    pub process: String,
    pub bind_addr: String,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct DevRuntimeStatus {
    pub docker_running: bool,
    pub container_count: usize,
    pub runtime_name: String,
}

/// Discovers active TCP listening ports relevant to developers (localhost, dev servers, databases).
pub fn collect_listening_ports() -> Vec<DevPort> {
    let output = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-iTCP", "-sTCP:LISTEN", "-F", "pcn"])
        .output();

    let Ok(out) = output else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let mut cur_pid: u32 = 0;
    let mut cur_cmd = String::new();
    let mut seen: HashSet<(u16, u32)> = HashSet::new();
    let mut ports: Vec<DevPort> = Vec::new();

    for line in text.lines() {
        if let Some(pid_str) = line.strip_prefix('p') {
            cur_pid = pid_str.parse::<u32>().unwrap_or(0);
            cur_cmd.clear();
        } else if let Some(cmd) = line.strip_prefix('c') {
            cur_cmd = cmd.replace("\\x20", " ");
        } else if let Some(name) = line.strip_prefix('n') {
            // Examples: "127.0.0.1:3000", "*:5173", "[::1]:8080"
            if let Some((addr, port_str)) = name.rsplit_once(':') {
                if let Ok(port) = port_str.parse::<u16>() {
                    // Filter out noisy macOS system daemons on random ephemeral high ports
                    if is_system_noise(&cur_cmd, port) {
                        continue;
                    }
                    if seen.insert((port, cur_pid)) {
                        let clean_addr = match addr {
                            "*" | "0.0.0.0" | "[::]" => "0.0.0.0".to_string(),
                            "[::1]" | "127.0.0.1" => "localhost".to_string(),
                            other => other.trim_matches(&['[', ']'][..]).to_string(),
                        };
                        let category = classify_dev_port(&cur_cmd, port).to_string();
                        ports.push(DevPort {
                            port,
                            pid: cur_pid,
                            process: cur_cmd.clone(),
                            bind_addr: clean_addr,
                            category,
                        });
                    }
                }
            }
        }
    }

    ports.sort_by_key(|p| p.port);
    ports.truncate(14);
    ports
}

fn is_system_noise(cmd: &str, port: u16) -> bool {
    let lower = cmd.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "controlce" | "controlcenter" | "rapportd" | "airplayxp" | "sharingd" | "mDNSResponder" | "mdnsresponder"
    ) {
        return true;
    }
    // Skip Apple AirPlay default ports 5000/7000 only if owned by ControlCenter
    if (port == 5000 || port == 7000) && lower.contains("control") {
        return true;
    }
    false
}

fn classify_dev_port(cmd: &str, port: u16) -> &'static str {
    let lower = cmd.to_ascii_lowercase();
    if lower.contains("postgres") || port == 5432 {
        "Postgres"
    } else if lower.contains("redis") || port == 6379 {
        "Redis"
    } else if lower.contains("mongo") || port == 27017 {
        "MongoDB"
    } else if lower.contains("mysql") || port == 3306 {
        "MySQL"
    } else if lower.contains("docker") || lower.contains("orbstack") || lower.contains("lima") {
        "Container"
    } else if lower.contains("node") || lower.contains("bun") || lower.contains("deno") || lower.contains("next") || lower.contains("vite") {
        "JS/TS"
    } else if lower.contains("python") || lower.contains("uvicorn") || lower.contains("gunicorn") {
        "Python"
    } else if lower.contains("cargo") || lower.contains("rust") {
        "Rust"
    } else if lower.contains("go") {
        "Go"
    } else if lower.contains("ruby") || lower.contains("puma") {
        "Ruby"
    } else if lower.contains("java") || lower.contains("gradle") {
        "JVM"
    } else if lower.contains("nginx") || lower.contains("caddy") || lower.contains("httpd") {
        "Proxy"
    } else if matches!(port, 3000..=3010 | 4000..=4200 | 5173..=5180 | 8000..=8090 | 8888 | 9000..=9090) {
        "Web"
    } else {
        "Service"
    }
}

pub fn collect_dev_runtime() -> DevRuntimeStatus {
    // Check common container CLI paths without invoking a slow shell
    let docker_bins = ["/usr/local/bin/docker", "/opt/homebrew/bin/docker"];
    let Some(bin) = docker_bins.iter().find(|p| std::path::Path::new(p).exists()) else {
        return DevRuntimeStatus::default();
    };

    // Fast socket check before calling docker ps so we never stall if daemon is off
    let home = dirs::home_dir().unwrap_or_default();
    let orbstack_sock = home.join(".orbstack/run/docker.sock");
    let colima_sock = home.join(".colima/default/docker.sock");
    let docker_sock = std::path::Path::new("/var/run/docker.sock");
    let desktop_sock = home.join(".docker/run/docker.sock");

    let runtime_name = if orbstack_sock.exists() {
        "OrbStack"
    } else if colima_sock.exists() {
        "Colima"
    } else if desktop_sock.exists() || docker_sock.exists() {
        "Docker"
    } else {
        return DevRuntimeStatus::default();
    };

    let output = Command::new(bin).args(["ps", "-q"]).output();
    match output {
        Ok(out) if out.status.success() => {
            let count = String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter(|l| !l.trim().is_empty())
                .count();
            DevRuntimeStatus {
                docker_running: true,
                container_count: count,
                runtime_name: runtime_name.to_string(),
            }
        }
        _ => DevRuntimeStatus {
            docker_running: false,
            container_count: 0,
            runtime_name: runtime_name.to_string(),
        },
    }
}

pub fn kill_process_gracefully(pid: u32) -> bool {
    if pid <= 1 {
        return false;
    }
    Command::new("/bin/kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
