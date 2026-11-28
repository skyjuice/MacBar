use serde::Serialize;
use std::collections::HashSet;
use std::process::Command;
use std::time::Instant;
use sysinfo::{Disks, Networks, ProcessesToUpdate, System};

#[derive(Debug, Clone, Serialize, Default)]
pub struct CpuMetrics {
    pub brand: String,
    pub total_percent: f32,
    pub core_count: usize,
    pub per_core: Vec<f32>,
    pub load_one: f64,
    pub load_five: f64,
    pub load_fifteen: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct MemoryMetrics {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub active_bytes: u64,
    pub wired_bytes: u64,
    pub compressed_bytes: u64,
    pub used_percent: f32,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub pressure: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct DiskInfo {
    pub name: String,
    pub mount_point: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub used_percent: f32,
    pub is_removable: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct NetworkMetrics {
    pub interface_name: String,
    pub local_ip: String,
    pub vpn_active: bool,
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
    pub session_rx_bytes: u64,
    pub session_tx_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ProcessItem {
    pub pid: u32,
    pub name: String,
    pub cpu_percent: f32,
    pub memory_bytes: u64,
}

pub struct FastSample {
    pub hostname: String,
    pub os_version: String,
    pub uptime_secs: u64,
    pub cpu: CpuMetrics,
    pub memory: MemoryMetrics,
    pub disks: Vec<DiskInfo>,
    pub disk_read_mbps: f64,
    pub disk_write_mbps: f64,
    pub network: NetworkMetrics,
    pub top_cpu_processes: Vec<ProcessItem>,
    pub top_mem_processes: Vec<ProcessItem>,
}

pub struct SystemCollector {
    sys: System,
    disks: Disks,
    networks: Networks,
    last_sample_at: Instant,
    session_rx: u64,
    session_tx: u64,
    cached_hostname: String,
    cached_os_version: String,
    cached_brand: String,
    cached_local_ip: String,
    cached_primary_iface: String,
    tick_counter: u64,
}

impl SystemCollector {
    pub fn new() -> Self {
        let mut sys = System::new_all();
        sys.refresh_all();
        let disks = Disks::new_with_refreshed_list();
        let networks = Networks::new_with_refreshed_list();

        let cached_hostname = System::host_name().unwrap_or_else(|| "Mac".to_string());
        let cached_os_version = System::long_os_version()
            .or_else(System::os_version)
            .unwrap_or_else(|| "macOS".to_string());
        let cached_brand = sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Apple Silicon".to_string());

        let (cached_primary_iface, cached_local_ip) = detect_primary_interface_and_ip();

        Self {
            sys,
            disks,
            networks,
            last_sample_at: Instant::now(),
            session_rx: 0,
            session_tx: 0,
            cached_hostname,
            cached_os_version,
            cached_brand,
            cached_local_ip,
            cached_primary_iface,
            tick_counter: 0,
        }
    }

    pub fn collect_fast(&mut self) -> FastSample {
        let now = Instant::now();
        let dt_secs = now.duration_since(self.last_sample_at).as_secs_f64().max(0.1);
        self.last_sample_at = now;
        self.tick_counter += 1;

        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.sys.refresh_processes(ProcessesToUpdate::All, true);
        self.networks.refresh(true);

        if self.tick_counter % 3 == 1 {
            self.disks.refresh(true);
        }
        if self.tick_counter % 10 == 0 {
            let (iface, ip) = detect_primary_interface_and_ip();
            self.cached_primary_iface = iface;
            self.cached_local_ip = ip;
        }

        // CPU
        let per_core: Vec<f32> = self.sys.cpus().iter().map(|c| c.cpu_usage()).collect();
        let core_count = per_core.len();
        let total_percent = self.sys.global_cpu_usage();
        let load = System::load_average();

        let cpu = CpuMetrics {
            brand: self.cached_brand.clone(),
            total_percent,
            core_count,
            per_core,
            load_one: load.one,
            load_five: load.five,
            load_fifteen: load.fifteen,
        };

        // Memory: align with macOS Activity Monitor ("Memory Used" = Active + Wired + Compressed)
        let total_bytes = self.sys.total_memory();
        let fallback_avail = self.sys.available_memory();
        let fallback_used = total_bytes.saturating_sub(fallback_avail);

        let (active_bytes, wired_bytes, compressed_bytes, used_bytes) =
            if let Some((act, wired, comp)) = parse_macos_vm_stat() {
                let mac_used = act.saturating_add(wired).saturating_add(comp).min(total_bytes);
                (act, wired, comp, mac_used)
            } else {
                (fallback_used, 0, 0, fallback_used)
            };
        let available_bytes = total_bytes.saturating_sub(used_bytes);
        let used_percent = if total_bytes > 0 {
            (used_bytes as f64 / total_bytes as f64 * 100.0) as f32
        } else {
            0.0
        };
        let swap_total_bytes = self.sys.total_swap();
        let swap_used_bytes = self.sys.used_swap();

        let pressure = if used_percent >= 90.0
            || (swap_total_bytes > 0 && swap_used_bytes as f64 / swap_total_bytes as f64 > 0.85)
        {
            "Critical".to_string()
        } else if used_percent >= 76.0 {
            "Elevated".to_string()
        } else {
            "Nominal".to_string()
        };

        let memory = MemoryMetrics {
            total_bytes,
            used_bytes,
            available_bytes,
            active_bytes,
            wired_bytes,
            compressed_bytes,
            used_percent,
            swap_total_bytes,
            swap_used_bytes,
            pressure,
        };

        // Disks (deduplicate APFS snapshot/system volumes sharing the same underlying container)
        let mut disks = Vec::new();
        let mut seen_mounts: HashSet<String> = HashSet::new();
        for d in self.disks.list() {
            let mount = d.mount_point().to_string_lossy().to_string();
            // Skip macOS internal system/VM/preboot mounts that clutter developer view
            if mount.starts_with("/System/Volumes/") && mount != "/System/Volumes/Data" {
                continue;
            }
            if mount == "/System/Volumes/Data" && seen_mounts.contains("/") {
                continue;
            }
            if mount.starts_with("/dev") || mount.starts_with("/private/var/") {
                continue;
            }
            let total = d.total_space();
            if total == 0 {
                continue;
            }
            // Skip tiny read-only mounted .dmg installer images under /Volumes/
            if mount != "/" && (d.is_read_only() || total < 4_000_000_000) {
                continue;
            }
            if !seen_mounts.insert(mount.clone()) {
                continue;
            }
            let available = d.available_space();
            let used = total.saturating_sub(available);
            let used_pct = (used as f64 / total as f64 * 100.0) as f32;
            let raw_name = d.name().to_string_lossy().trim().to_string();
            let display_name = if mount == "/" {
                if raw_name.is_empty() {
                    "Macintosh HD".to_string()
                } else {
                    raw_name
                }
            } else if raw_name.is_empty() {
                mount.rsplit('/').next().unwrap_or(&mount).to_string()
            } else {
                raw_name
            };

            disks.push(DiskInfo {
                name: display_name,
                mount_point: mount,
                fs_type: d.file_system().to_string_lossy().to_string(),
                total_bytes: total,
                available_bytes: available,
                used_bytes: used,
                used_percent: used_pct,
                is_removable: d.is_removable(),
            });
        }
        // Keep root volume first, then external/additional drives
        disks.sort_by(|a, b| {
            let a_root = a.mount_point == "/";
            let b_root = b.mount_point == "/";
            b_root.cmp(&a_root).then_with(|| a.name.cmp(&b.name))
        });

        // Process CPU, Memory & aggregate Disk I/O throughput
        let mut proc_items: Vec<ProcessItem> = Vec::with_capacity(self.sys.processes().len());
        let mut total_read_bytes: u64 = 0;
        let mut total_write_bytes: u64 = 0;
        let norm_cores = (core_count as f32).max(1.0);

        for (pid, proc_) in self.sys.processes() {
            let du = proc_.disk_usage();
            total_read_bytes = total_read_bytes.saturating_add(du.read_bytes);
            total_write_bytes = total_write_bytes.saturating_add(du.written_bytes);

            let cpu_p = proc_.cpu_usage() / norm_cores;
            let mem_b = proc_.memory();
            if cpu_p >= 0.1 || mem_b >= 25 * 1024 * 1024 {
                proc_items.push(ProcessItem {
                    pid: pid.as_u32(),
                    name: proc_.name().to_string_lossy().to_string(),
                    cpu_percent: cpu_p,
                    memory_bytes: mem_b,
                });
            }
        }

        let disk_read_mbps = (total_read_bytes as f64 / dt_secs) / (1024.0 * 1024.0);
        let disk_write_mbps = (total_write_bytes as f64 / dt_secs) / (1024.0 * 1024.0);

        let mut top_cpu = proc_items.clone();
        top_cpu.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent));
        top_cpu.truncate(8);

        let mut top_mem = proc_items;
        top_mem.sort_by(|a, b| b.memory_bytes.cmp(&a.memory_bytes));
        top_mem.truncate(8);

        // Network RX/TX across active non-loopback interfaces
        let mut delta_rx: u64 = 0;
        let mut delta_tx: u64 = 0;
        let mut vpn_active = false;
        for (iface_name, data) in self.networks.list() {
            if iface_name == "lo0" || iface_name.starts_with("awdl") || iface_name.starts_with("llw") {
                continue;
            }
            if iface_name.starts_with("utun") && (data.received() > 0 || data.transmitted() > 0) {
                vpn_active = true;
            }
            // Count physical en* interfaces to avoid double-counting utun + en0 traffic
            if iface_name.starts_with("en") || iface_name.starts_with("bridge") {
                delta_rx = delta_rx.saturating_add(data.received());
                delta_tx = delta_tx.saturating_add(data.transmitted());
            }
        }
        self.session_rx = self.session_rx.saturating_add(delta_rx);
        self.session_tx = self.session_tx.saturating_add(delta_tx);

        let network = NetworkMetrics {
            interface_name: self.cached_primary_iface.clone(),
            local_ip: self.cached_local_ip.clone(),
            vpn_active,
            rx_bytes_per_sec: delta_rx as f64 / dt_secs,
            tx_bytes_per_sec: delta_tx as f64 / dt_secs,
            session_rx_bytes: self.session_rx,
            session_tx_bytes: self.session_tx,
        };

        FastSample {
            hostname: self.cached_hostname.clone(),
            os_version: self.cached_os_version.clone(),
            uptime_secs: System::uptime(),
            cpu,
            memory,
            disks,
            disk_read_mbps,
            disk_write_mbps,
            network,
            top_cpu_processes: top_cpu,
            top_mem_processes: top_mem,
        }
    }
}

fn parse_macos_vm_stat() -> Option<(u64, u64, u64)> {
    let out = Command::new("/usr/bin/vm_stat").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut page_size: u64 = 16384;
    let mut active_pages: u64 = 0;
    let mut wired_pages: u64 = 0;
    let mut compressed_pages: u64 = 0;

    for line in text.lines() {
        if let Some(idx) = line.find("page size of ") {
            let rest = &line[idx + 13..];
            if let Some(num) = rest.split_whitespace().next() {
                if let Ok(ps) = num.parse::<u64>() {
                    page_size = ps;
                }
            }
        } else if line.starts_with("Pages active:") {
            active_pages = extract_trailing_u64(line);
        } else if line.starts_with("Pages wired down:") {
            wired_pages = extract_trailing_u64(line);
        } else if line.starts_with("Pages occupied by compressor:") {
            compressed_pages = extract_trailing_u64(line);
        }
    }

    Some((
        active_pages * page_size,
        wired_pages * page_size,
        compressed_pages * page_size,
    ))
}

fn extract_trailing_u64(line: &str) -> u64 {
    line.split(':')
        .nth(1)
        .unwrap_or("")
        .trim()
        .trim_end_matches('.')
        .parse::<u64>()
        .unwrap_or(0)
}

fn detect_primary_interface_and_ip() -> (String, String) {
    let iface = Command::new("/sbin/route")
        .args(["-n", "get", "default"])
        .output()
        .ok()
        .and_then(|out| {
            let text = String::from_utf8_lossy(&out.stdout);
            text.lines()
                .find(|l| l.trim_start().starts_with("interface:"))
                .and_then(|l| l.split(':').nth(1))
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_else(|| "en0".to_string());

    let ip = Command::new("/usr/sbin/ipconfig")
        .args(["getifaddr", &iface])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Offline".to_string());

    (iface, ip)
}
