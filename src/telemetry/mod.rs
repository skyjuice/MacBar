pub mod dev;
pub mod power;
pub mod system;

use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use self::dev::{DevPort, DevRuntimeStatus};
use self::power::{BatteryInfo, ThermalState};
use self::system::{CpuMetrics, DiskInfo, MemoryMetrics, NetworkMetrics, ProcessItem, SystemCollector};

const HISTORY_LEN: usize = 36;

#[derive(Debug, Clone, Serialize, Default)]
pub struct TelemetryHistory {
    pub cpu: Vec<f32>,
    pub memory: Vec<f32>,
    pub net_down_kbps: Vec<f64>,
    pub net_up_kbps: Vec<f64>,
    pub disk_io_mbps: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct TelemetrySnapshot {
    pub timestamp_ms: u64,
    pub hostname: String,
    pub os_version: String,
    pub uptime_secs: u64,
    pub cpu: CpuMetrics,
    pub memory: MemoryMetrics,
    pub disks: Vec<DiskInfo>,
    pub disk_read_mbps: f64,
    pub disk_write_mbps: f64,
    pub network: NetworkMetrics,
    pub battery: Option<BatteryInfo>,
    pub thermal: ThermalState,
    pub top_cpu_processes: Vec<ProcessItem>,
    pub top_mem_processes: Vec<ProcessItem>,
    pub dev_ports: Vec<DevPort>,
    pub dev_runtime: DevRuntimeStatus,
    pub history: TelemetryHistory,
}

pub struct TelemetryHub {
    latest: Arc<RwLock<TelemetrySnapshot>>,
}

impl TelemetryHub {
    pub fn start() -> Self {
        let latest = Arc::new(RwLock::new(TelemetrySnapshot::default()));
        let shared = Arc::clone(&latest);

        thread::Builder::new()
            .name("macbar-telemetry".into())
            .spawn(move || {
                let mut collector = SystemCollector::new();
                let mut cpu_hist: VecDeque<f32> = VecDeque::with_capacity(HISTORY_LEN);
                let mut mem_hist: VecDeque<f32> = VecDeque::with_capacity(HISTORY_LEN);
                let mut rx_hist: VecDeque<f64> = VecDeque::with_capacity(HISTORY_LEN);
                let mut tx_hist: VecDeque<f64> = VecDeque::with_capacity(HISTORY_LEN);
                let mut dio_hist: VecDeque<f64> = VecDeque::with_capacity(HISTORY_LEN);

                let mut last_slow_poll = Instant::now() - Duration::from_secs(60);
                let mut cached_ports: Vec<DevPort> = Vec::new();
                let mut cached_battery: Option<BatteryInfo> = None;
                let mut cached_thermal = ThermalState::Nominal;
                let mut cached_dev_runtime = DevRuntimeStatus::default();

                // Initial warm-up wait so first CPU delta is accurate
                thread::sleep(Duration::from_millis(250));

                loop {
                    let tick_start = Instant::now();
                    let sample = collector.collect_fast();

                    // Poll slower dev/power metrics every 3 seconds to keep CPU overhead near 0%
                    if last_slow_poll.elapsed() >= Duration::from_secs(3) {
                        cached_ports = dev::collect_listening_ports();
                        cached_battery = power::collect_battery();
                        cached_thermal = power::collect_thermal_state();
                        cached_dev_runtime = dev::collect_dev_runtime();
                        last_slow_poll = Instant::now();
                    }

                    push_capped(&mut cpu_hist, sample.cpu.total_percent, HISTORY_LEN);
                    push_capped(&mut mem_hist, sample.memory.used_percent, HISTORY_LEN);
                    push_capped(&mut rx_hist, sample.network.rx_bytes_per_sec / 1024.0, HISTORY_LEN);
                    push_capped(&mut tx_hist, sample.network.tx_bytes_per_sec / 1024.0, HISTORY_LEN);
                    push_capped(
                        &mut dio_hist,
                        sample.disk_read_mbps + sample.disk_write_mbps,
                        HISTORY_LEN,
                    );

                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);

                    let snapshot = TelemetrySnapshot {
                        timestamp_ms: now_ms,
                        hostname: sample.hostname,
                        os_version: sample.os_version,
                        uptime_secs: sample.uptime_secs,
                        cpu: sample.cpu,
                        memory: sample.memory,
                        disks: sample.disks,
                        disk_read_mbps: sample.disk_read_mbps,
                        disk_write_mbps: sample.disk_write_mbps,
                        network: sample.network,
                        battery: cached_battery.clone(),
                        thermal: cached_thermal.clone(),
                        top_cpu_processes: sample.top_cpu_processes,
                        top_mem_processes: sample.top_mem_processes,
                        dev_ports: cached_ports.clone(),
                        dev_runtime: cached_dev_runtime.clone(),
                        history: TelemetryHistory {
                            cpu: cpu_hist.iter().copied().collect(),
                            memory: mem_hist.iter().copied().collect(),
                            net_down_kbps: rx_hist.iter().copied().collect(),
                            net_up_kbps: tx_hist.iter().copied().collect(),
                            disk_io_mbps: dio_hist.iter().copied().collect(),
                        },
                    };

                    if let Ok(mut guard) = shared.write() {
                        *guard = snapshot;
                    }

                    let elapsed = tick_start.elapsed();
                    let target = Duration::from_millis(1000);
                    if elapsed < target {
                        thread::sleep(target - elapsed);
                    }
                }
            })
            .expect("failed to spawn telemetry thread");

        Self { latest }
    }

    pub fn snapshot(&self) -> TelemetrySnapshot {
        self.latest
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

fn push_capped<T>(buf: &mut VecDeque<T>, value: T, cap: usize) {
    if buf.len() >= cap {
        buf.pop_front();
    }
    buf.push_back(value);
}
