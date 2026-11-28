mod autostart;
mod config;
mod macos;
mod telemetry;

use config::{AppConfig, GlassTheme, GlassTone, TriggerMode};
use serde::Deserialize;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::io::AsRawFd;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowExtMacOS};
use tao::window::WindowBuilder;
use telemetry::TelemetryHub;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};
use wry::WebViewBuilder;

// Compact pill sized at 24px tall so it nests dead-center inside macOS's 30px menu bar!
const PILL_WIDTH: f64 = 352.0;
const PILL_HEIGHT: f64 = 24.0;
const HUD_WIDTH: f64 = 444.0;
const HUD_HEIGHT: f64 = 594.0;

const PILL_RADIUS: f64 = 12.0;
const HUD_RADIUS: f64 = 22.0;

const HOVER_OPEN_DELAY: Duration = Duration::from_millis(180);
const HOVER_CLOSE_GRACE: Duration = Duration::from_millis(360);
const DRAG_THRESHOLD_PX: f64 = 3.5;

// Waterfall morph animation durations (120Hz frame-interpolated in Rust!)
const EXPAND_ANIM_MS: f64 = 290.0;
const COLLAPSE_ANIM_MS: f64 = 220.0;

const INDEX_HTML: &str = include_str!("../assets/index.html");

const SHOWCASE_TELEMETRY_JS: &str = r#"
window.__macbarTelemetry && window.__macbarTelemetry({
  timestamp_ms: 1732761600000,
  hostname: "Mac-Studio",
  os_version: "macOS 27.2",
  uptime_secs: 304200,
  cpu: {
    brand: "Apple M4 Pro",
    total_percent: 34.6,
    core_count: 12,
    per_core: [52, 46, 38, 61, 44, 29, 41, 35, 18, 22, 16, 14],
    load_one: 2.48,
    load_five: 2.12,
    load_fifteen: 1.84
  },
  memory: {
    total_bytes: 34359738368,
    used_bytes: 20186346291,
    available_bytes: 14173392077,
    active_bytes: 11274289152,
    wired_bytes: 4724464025,
    compressed_bytes: 4187593114,
    used_percent: 58.8,
    swap_total_bytes: 4294967296,
    swap_used_bytes: 536870912,
    pressure: "Nominal"
  },
  disks: [
    {
      name: "Macintosh HD",
      mount_point: "/",
      fs_type: "apfs",
      total_bytes: 1000000000000,
      available_bytes: 612000000000,
      used_bytes: 388000000000,
      used_percent: 38.8,
      is_removable: false
    },
    {
      name: "Dev SSD",
      mount_point: "/Volumes/DevSSD",
      fs_type: "apfs",
      total_bytes: 2000000000000,
      available_bytes: 1420000000000,
      used_bytes: 580000000000,
      used_percent: 29.0,
      is_removable: true
    }
  ],
  disk_read_mbps: 42.8,
  disk_write_mbps: 18.4,
  network: {
    interface_name: "en0",
    local_ip: "192.168.1.42",
    vpn_active: false,
    rx_bytes_per_sec: 4820000,
    tx_bytes_per_sec: 640000,
    session_rx_bytes: 1480000000,
    session_tx_bytes: 214000000
  },
  battery: null,
  thermal: "Nominal",
  top_cpu_processes: [
    { pid: 4821, name: "rustc", cpu_percent: 21.4, memory_bytes: 1620000000 },
    { pid: 3104, name: "node (next-server)", cpu_percent: 6.8, memory_bytes: 784000000 },
    { pid: 2911, name: "OrbStack", cpu_percent: 4.2, memory_bytes: 1240000000 },
    { pid: 5120, name: "vite", cpu_percent: 2.1, memory_bytes: 312000000 },
    { pid: 1842, name: "postgres", cpu_percent: 1.4, memory_bytes: 420000000 }
  ],
  top_mem_processes: [
    { pid: 4821, name: "rustc", cpu_percent: 21.4, memory_bytes: 1620000000 },
    { pid: 2911, name: "OrbStack", cpu_percent: 4.2, memory_bytes: 1240000000 },
    { pid: 3104, name: "node (next-server)", cpu_percent: 6.8, memory_bytes: 784000000 },
    { pid: 1842, name: "postgres", cpu_percent: 1.4, memory_bytes: 420000000 },
    { pid: 5120, name: "vite", cpu_percent: 2.1, memory_bytes: 312000000 }
  ],
  dev_ports: [
    { port: 3000, pid: 3104, process: "next-server", bind_addr: "localhost", category: "JS/TS" },
    { port: 5173, pid: 5120, process: "vite", bind_addr: "localhost", category: "JS/TS" },
    { port: 5432, pid: 1842, process: "postgres", bind_addr: "localhost", category: "Postgres" },
    { port: 6379, pid: 1905, process: "redis-server", bind_addr: "localhost", category: "Redis" },
    { port: 8080, pid: 4990, process: "cargo-api", bind_addr: "localhost", category: "Rust" }
  ],
  dev_runtime: { docker_running: true, container_count: 3, runtime_name: "OrbStack" },
  history: {
    cpu: [18,22,25,21,28,35,42,38,31,29,34,46,52,48,41,37,33,39,44,40,36,32,35,38,34.6],
    memory: [54,55,55,56,56,57,57,58,58,58,58.5,58.8],
    net_down_kbps: [420,860,1240,2100,1850,3400,4900,4100,2600,3200,4500,5200,4820,3900,4600,4820],
    net_up_kbps: [120,210,180,340,290,520,680,590,410,480,620,710,640,520,610,640],
    disk_io_mbps: [12,24,18,45,62,48,38,54,61]
  }
});
"#;

#[derive(Debug)]
enum UserEvent {
    Ipc(String),
    TrayMenu(String),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum IpcCommand {
    Ready,
    PointerDown { allow_click_toggle: bool },
    ToggleExpand,
    SetTheme { theme: GlassTheme },
    SetTone { tone: GlassTone },
    SetOpacity { opacity: f64, persist: bool },
    SetTrigger { mode: TriggerMode },
    SetAutostart { enabled: bool },
    SetKeepRunningInMenubar { enabled: bool },
    HideToMenubar,
    TogglePin,
    SnapTopCenter,
    OpenUrl { url: String },
    KillPid { pid: u32 },
    CopyReport { text: String },
    Quit,
}

struct DragSession {
    allow_click_toggle: bool,
    active: bool,
    start_cursor: (f64, f64),
    start_win_origin: (f64, f64),
    win_size: (f64, f64),
    started_at: Instant,
}

#[derive(Debug, Clone)]
struct MorphAnim {
    expanding: bool,
    started_at: Instant,
    duration_ms: f64,
    from_progress: f64,
    to_progress: f64,
}

struct WindowState {
    /// Logical target expanded state (true = expanded or expanding, false = collapsed or collapsing).
    expanded: bool,
    /// Current interpolated morph progress in `0.0` (pill) .. `1.0` (full HUD).
    morph_progress: f64,
    anim: Option<MorphAnim>,
    drag: Option<DragSession>,
    pill_x: f64,
    pill_y: f64,
    hover_entered_at: Option<Instant>,
    hover_exited_at: Option<Instant>,
}

fn main() {
    if std::env::args().any(|a| a == "--enable-autostart") {
        match autostart::set_enabled(true) {
            Ok(()) => {
                println!("MacBar Launch at Login enabled.");
                return;
            }
            Err(err) => {
                eprintln!("Failed to enable MacBar Launch at Login: {err}");
                std::process::exit(1);
            }
        }
    }

    let self_test_dir: Option<String> = std::env::args()
        .skip_while(|a| a != "--self-test")
        .nth(1);
    let screenshots_dir: Option<String> = std::env::args()
        .skip_while(|a| a != "--screenshots")
        .nth(1);
    let automated_mode = self_test_dir.is_some() || screenshots_dir.is_some();

    // Ensure only one live MacBar instance runs at a time (prevents duplicate pills across login + manual open)
    let _instance_lock = if !automated_mode {
        match acquire_single_instance_lock() {
            Some(lock) => Some(lock),
            None => {
                eprintln!("MacBar is already running.");
                return;
            }
        }
    } else {
        None
    };

    let mut cfg = AppConfig::load();
    let telemetry = TelemetryHub::start();

    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    // Prevent tao from resetting NSApplication activation policy back to Regular (Dock icon) on launch!
    event_loop.set_activation_policy(ActivationPolicy::Accessory);
    let proxy = event_loop.create_proxy();

    // Hide Dock icon and allow floating seamlessly over Fullscreen spaces
    macos::configure_accessory_app();
    macos::install_display_and_wake_observers();

    // Determine initial pill position (top-center docked or saved custom coordinates)
    let (init_x, init_y) = desired_pill_position(&cfg);

    let window = WindowBuilder::new()
        .with_title("MacBar")
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_resizable(false)
        .with_inner_size(LogicalSize::new(PILL_WIDTH, PILL_HEIGHT))
        .with_position(LogicalPosition::new(init_x, init_y))
        .build(&event_loop)
        .expect("failed to build MacBar window");

    let ipc_proxy = proxy.clone();
    let is_self_test = self_test_dir.is_some();
    let webview = WebViewBuilder::new()
        .with_transparent(true)
        .with_accept_first_mouse(true)
        .with_custom_protocol("macbar".into(), move |_webview_id, _request| {
            wry::http::Response::builder()
                .header(wry::http::header::CONTENT_TYPE, "text/html; charset=utf-8")
                .body(std::borrow::Cow::Borrowed(INDEX_HTML.as_bytes()))
                .unwrap()
        })
        .with_url("macbar://localhost/")
        .with_on_page_load_handler(move |ev, url| {
            if is_self_test {
                let kind = match ev {
                    wry::PageLoadEvent::Started => "Started",
                    wry::PageLoadEvent::Finished => "Finished",
                };
                eprintln!("[self-test] page_load={kind} url={url}");
            }
        })
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.body().to_string()));
        })
        .build(&window)
        .expect("failed to create MacBar WebView");

    let ns_window_ptr = window.ns_window();
    let docked_collapsed = cfg.docked_top_center && !cfg.pinned;
    macos::configure_glass_window(
        ns_window_ptr,
        &cfg.theme,
        &cfg.tone,
        cfg.opacity,
        PILL_RADIUS,
        docked_collapsed,
    );
    macos::set_window_frame_top_left(ns_window_ptr, init_x, init_y, PILL_WIDTH, PILL_HEIGHT, false);

    let tray_proxy = proxy.clone();
    let mut tray_handles: Option<TrayHandles> = None;

    if cfg.pill_hidden && cfg.keep_running_in_menubar && !automated_mode {
        window.set_visible(false);
    }

    let mut state = WindowState {
        expanded: false,
        morph_progress: 0.0,
        anim: None,
        drag: None,
        pill_x: init_x,
        pill_y: init_y,
        hover_entered_at: None,
        hover_exited_at: None,
    };

    if cfg.pinned && !cfg.pill_hidden && !automated_mode {
        start_expand(ns_window_ptr, &webview, &cfg, &mut state);
    }

    let mut last_telemetry_push = Instant::now() - Duration::from_secs(5);
    let mut last_position_check = Instant::now();
    let mut last_wake_gen = macos::display_wake_generation();
    let mut wake_settle_until: Option<Instant> = None;
    let mut webview_ready = false;
    let started_at = Instant::now();
    let mut self_test_stage: u8 = 0;

    event_loop.run(move |event, _, control_flow| {
        // 120Hz (8ms) cadence while animating the waterfall morph OR dragging; 40ms idle
        let high_fps = state.drag.is_some() || state.anim.is_some();
        let tick = if high_fps {
            Duration::from_millis(8)
        } else {
            Duration::from_millis(40)
        };
        *control_flow = ControlFlow::WaitUntil(Instant::now() + tick);

        match event {
            Event::NewEvents(StartCause::Init) => {
                // Belt-and-suspenders: keep Dock icon hidden after NSApplication finishes launching
                macos::configure_accessory_app();
                // Create macOS NSStatusItem strictly AFTER NSApplication initializes in StartCause::Init
                // and keep it owned inside this event loop closure so it NEVER vanishes!
                if !automated_mode && tray_handles.is_none() {
                    tray_handles = Some(setup_tray_icon(
                        tray_proxy.clone(),
                        cfg.keep_running_in_menubar,
                        !cfg.pill_hidden,
                    ));
                    if let Some(ref th) = tray_handles {
                        th.sync_pill_title(cfg.pill_hidden, None);
                    }
                }
            }

            Event::WindowEvent {
                event: WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                // If macOS WindowServer shifts the window (e.g. after sleep, lock screen, or monitor wake)
                // while the user is NOT dragging or morphing, schedule immediate self-healing restore.
                if !cfg.pill_hidden && state.drag.is_none() && state.anim.is_none() {
                    wake_settle_until = Some(Instant::now() + Duration::from_secs(2));
                    last_position_check = Instant::now() - Duration::from_secs(1);
                }
            }

            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if cfg.keep_running_in_menubar {
                    cfg.pill_hidden = true;
                    cfg.pinned = false;
                    cfg.save();
                    state.expanded = false;
                    state.morph_progress = 0.0;
                    state.anim = None;
                    window.set_visible(false);
                    if let Some(ref th) = tray_handles {
                        th.item_pill_vis.set_checked(false);
                        th.sync_pill_title(true, Some(telemetry.snapshot().cpu.total_percent));
                    }
                    push_config(&webview, &cfg, false);
                } else {
                    *control_flow = ControlFlow::Exit;
                }
            }

            Event::UserEvent(UserEvent::Ipc(raw)) => {
                if self_test_dir.is_some() {
                    eprintln!("[self-test] IPC received: {raw}");
                }
                if let Ok(cmd) = serde_json::from_str::<IpcCommand>(&raw) {
                    match cmd {
                        IpcCommand::Ready => {
                            webview_ready = true;
                            push_config(&webview, &cfg, state.expanded);
                            push_telemetry(&webview, &telemetry);
                        }
                        IpcCommand::PointerDown { allow_click_toggle } => {
                            let cursor = macos::global_cursor_position();
                            let (wx, wy, ww, wh) = macos::get_window_frame_top_left(ns_window_ptr);
                            state.hover_entered_at = None;
                            state.hover_exited_at = None;
                            state.anim = None;
                            state.drag = Some(DragSession {
                                allow_click_toggle,
                                active: false,
                                start_cursor: cursor,
                                start_win_origin: (wx, wy),
                                win_size: (ww, wh),
                                started_at: Instant::now(),
                            });
                        }
                        IpcCommand::ToggleExpand => {
                            if state.expanded {
                                cfg.pinned = false;
                                cfg.save();
                                start_collapse(&webview, &mut state);
                            } else {
                                start_expand(ns_window_ptr, &webview, &cfg, &mut state);
                                push_config(&webview, &cfg, state.expanded);
                            }
                        }
                        IpcCommand::SetTheme { theme } => {
                            cfg.theme = theme;
                            cfg.save();
                            refresh_chrome(ns_window_ptr, &cfg, &state);
                            push_config(&webview, &cfg, state.expanded);
                        }
                        IpcCommand::SetTone { tone } => {
                            cfg.tone = tone;
                            cfg.save();
                            refresh_chrome(ns_window_ptr, &cfg, &state);
                            push_config(&webview, &cfg, state.expanded);
                        }
                        IpcCommand::SetOpacity { opacity, persist } => {
                            cfg.opacity = opacity.clamp(0.0, 1.0);
                            if persist {
                                cfg.save();
                            }
                            refresh_chrome(ns_window_ptr, &cfg, &state);
                            if persist {
                                push_config(&webview, &cfg, state.expanded);
                            }
                        }
                        IpcCommand::SetTrigger { mode } => {
                            cfg.trigger_mode = mode;
                            cfg.save();
                            push_config(&webview, &cfg, state.expanded);
                        }
                        IpcCommand::SetAutostart { enabled } => {
                            match autostart::set_enabled(enabled) {
                                Ok(()) => {
                                    if let Some(ref th) = tray_handles {
                                        th.item_autostart.set_checked(enabled);
                                    }
                                    push_config(&webview, &cfg, state.expanded);
                                    let msg = if enabled {
                                        "Launch at Login enabled"
                                    } else {
                                        "Launch at Login disabled"
                                    };
                                    notify_toast(&webview, msg);
                                }
                                Err(err) => {
                                    notify_toast(&webview, &format!("Auto-start error: {err}"));
                                    push_config(&webview, &cfg, state.expanded);
                                }
                            }
                        }
                        IpcCommand::SetKeepRunningInMenubar { enabled } => {
                            cfg.keep_running_in_menubar = enabled;
                            if !enabled && cfg.pill_hidden {
                                cfg.pill_hidden = false;
                                window.set_visible(true);
                                if let Some(ref th) = tray_handles {
                                    th.item_pill_vis.set_checked(true);
                                    th.sync_pill_title(false, None);
                                }
                            }
                            cfg.save();
                            if let Some(ref th) = tray_handles {
                                th.item_menubar.set_checked(enabled);
                            }
                            push_config(&webview, &cfg, state.expanded);
                            notify_toast(
                                &webview,
                                if enabled {
                                    "Menu Bar background mode on (⌘W hides)"
                                } else {
                                    "Menu Bar background mode off (⌘W quits)"
                                },
                            );
                        }
                        IpcCommand::HideToMenubar => {
                            if cfg.keep_running_in_menubar {
                                cfg.pill_hidden = true;
                                cfg.pinned = false;
                                cfg.save();
                                state.expanded = false;
                                state.morph_progress = 0.0;
                                state.anim = None;
                                window.set_visible(false);
                                if let Some(ref th) = tray_handles {
                                    th.item_pill_vis.set_checked(false);
                                    th.sync_pill_title(true, Some(telemetry.snapshot().cpu.total_percent));
                                }
                                push_config(&webview, &cfg, false);
                            } else {
                                *control_flow = ControlFlow::Exit;
                            }
                        }
                        IpcCommand::TogglePin => {
                            cfg.pinned = !cfg.pinned;
                            cfg.save();
                            if cfg.pinned && !state.expanded {
                                start_expand(ns_window_ptr, &webview, &cfg, &mut state);
                            }
                            push_config(&webview, &cfg, state.expanded);
                        }
                        IpcCommand::SnapTopCenter => {
                            snap_to_top_center(ns_window_ptr, &webview, &mut cfg, &mut state);
                        }
                        IpcCommand::OpenUrl { url } => {
                            if url.starts_with("http://localhost:") || url.starts_with("http://127.0.0.1:") {
                                let _ = Command::new("/usr/bin/open").arg(&url).spawn();
                            }
                        }
                        IpcCommand::KillPid { pid } => {
                            if telemetry::dev::kill_process_gracefully(pid) {
                                notify_toast(&webview, &format!("Sent SIGTERM to PID {pid}"));
                            } else {
                                notify_toast(&webview, &format!("Could not signal PID {pid}"));
                            }
                        }
                        IpcCommand::CopyReport { text } => {
                            copy_to_clipboard(&text);
                            notify_toast(&webview, "Developer snapshot copied");
                        }
                        IpcCommand::Quit => {
                            *control_flow = ControlFlow::Exit;
                        }
                    }
                }
            }

            Event::UserEvent(UserEvent::TrayMenu(id)) => match id.as_str() {
                "toggle" => {
                    if cfg.pill_hidden {
                        cfg.pill_hidden = false;
                        cfg.save();
                        window.set_visible(true);
                        if let Some(ref th) = tray_handles {
                            th.item_pill_vis.set_checked(true);
                            th.sync_pill_title(false, None);
                        }
                        start_expand(ns_window_ptr, &webview, &cfg, &mut state);
                        push_config(&webview, &cfg, state.expanded);
                    } else if state.expanded {
                        cfg.pinned = false;
                        cfg.save();
                        start_collapse(&webview, &mut state);
                    } else {
                        start_expand(ns_window_ptr, &webview, &cfg, &mut state);
                        push_config(&webview, &cfg, state.expanded);
                    }
                }
                "toggle_pill_visibility" => {
                    let show = cfg.pill_hidden;
                    cfg.pill_hidden = !show;
                    if !show {
                        cfg.pinned = false;
                        state.expanded = false;
                        state.morph_progress = 0.0;
                        state.anim = None;
                    }
                    cfg.save();
                    window.set_visible(show);
                    if let Some(ref th) = tray_handles {
                        th.item_pill_vis.set_checked(show);
                        th.sync_pill_title(
                            !show,
                            if show { None } else { Some(telemetry.snapshot().cpu.total_percent) },
                        );
                    }
                    if show {
                        reconcile_window_position(ns_window_ptr, &cfg, &mut state);
                        refresh_chrome(ns_window_ptr, &cfg, &state);
                    }
                    push_config(&webview, &cfg, state.expanded);
                }
                "toggle_menubar" => {
                    cfg.keep_running_in_menubar = !cfg.keep_running_in_menubar;
                    if !cfg.keep_running_in_menubar && cfg.pill_hidden {
                        cfg.pill_hidden = false;
                        window.set_visible(true);
                        if let Some(ref th) = tray_handles {
                            th.item_pill_vis.set_checked(true);
                            th.sync_pill_title(false, None);
                        }
                    }
                    cfg.save();
                    if let Some(ref th) = tray_handles {
                        th.item_menubar.set_checked(cfg.keep_running_in_menubar);
                    }
                    push_config(&webview, &cfg, state.expanded);
                    notify_toast(
                        &webview,
                        if cfg.keep_running_in_menubar {
                            "Keep running in Menu Bar: On"
                        } else {
                            "Keep running in Menu Bar: Off"
                        },
                    );
                }
                "snap" => {
                    if cfg.pill_hidden {
                        cfg.pill_hidden = false;
                        window.set_visible(true);
                        if let Some(ref th) = tray_handles {
                            th.item_pill_vis.set_checked(true);
                            th.sync_pill_title(false, None);
                        }
                    }
                    snap_to_top_center(ns_window_ptr, &webview, &mut cfg, &mut state);
                }
                "theme_liquid" => {
                    cfg.theme = GlassTheme::Liquid;
                    cfg.save();
                    refresh_chrome(ns_window_ptr, &cfg, &state);
                    push_config(&webview, &cfg, state.expanded);
                }
                "theme_frosted" => {
                    cfg.theme = GlassTheme::Frosted;
                    cfg.save();
                    refresh_chrome(ns_window_ptr, &cfg, &state);
                    push_config(&webview, &cfg, state.expanded);
                }
                "toggle_tone" => {
                    cfg.tone = match cfg.tone {
                        GlassTone::Dark => GlassTone::Light,
                        GlassTone::Light => GlassTone::Dark,
                    };
                    cfg.save();
                    refresh_chrome(ns_window_ptr, &cfg, &state);
                    push_config(&webview, &cfg, state.expanded);
                }
                "opacity_low" => {
                    cfg.opacity = 0.20;
                    cfg.save();
                    refresh_chrome(ns_window_ptr, &cfg, &state);
                    push_config(&webview, &cfg, state.expanded);
                }
                "opacity_mid" => {
                    cfg.opacity = 0.45;
                    cfg.save();
                    refresh_chrome(ns_window_ptr, &cfg, &state);
                    push_config(&webview, &cfg, state.expanded);
                }
                "opacity_high" => {
                    cfg.opacity = 0.80;
                    cfg.save();
                    refresh_chrome(ns_window_ptr, &cfg, &state);
                    push_config(&webview, &cfg, state.expanded);
                }
                "toggle_trigger" => {
                    cfg.trigger_mode = match cfg.trigger_mode {
                        TriggerMode::Hover => TriggerMode::Click,
                        TriggerMode::Click => TriggerMode::Hover,
                    };
                    cfg.save();
                    push_config(&webview, &cfg, state.expanded);
                }
                "toggle_autostart" => {
                    let target = !autostart::is_enabled();
                    match autostart::set_enabled(target) {
                        Ok(()) => {
                            if let Some(ref th) = tray_handles {
                                th.item_autostart.set_checked(target);
                            }
                            push_config(&webview, &cfg, state.expanded);
                            notify_toast(
                                &webview,
                                if target {
                                    "Launch at Login enabled"
                                } else {
                                    "Launch at Login disabled"
                                },
                            );
                        }
                        Err(err) => {
                            if let Some(ref th) = tray_handles {
                                th.item_autostart.set_checked(autostart::is_enabled());
                            }
                            notify_toast(&webview, &format!("Auto-start error: {err}"));
                        }
                    }
                }
                "toggle_pin" => {
                    cfg.pinned = !cfg.pinned;
                    cfg.save();
                    if cfg.pinned && !state.expanded {
                        start_expand(ns_window_ptr, &webview, &cfg, &mut state);
                    }
                    push_config(&webview, &cfg, state.expanded);
                }
                "quit" => {
                    *control_flow = ControlFlow::Exit;
                }
                _ => {}
            },

            Event::MainEventsCleared => {
                // 0. Step the smooth 120Hz waterfall morph animation
                step_morph_animation(ns_window_ptr, &webview, &cfg, &mut state);

                // 0b. Post-sleep / lock-screen / monitor-reconnect position self-healing guard!
                // macOS WindowServer often pushes NSStatusWindowLevel windows downward out of the menu bar
                // when waking from sleep, returning from Lock Screen, or reconnecting HDMI/DisplayPort displays.
                if !automated_mode && !cfg.pill_hidden && state.drag.is_none() && state.anim.is_none() {
                    let cur_wake_gen = macos::display_wake_generation();
                    let woke = cur_wake_gen != last_wake_gen;
                    if woke {
                        last_wake_gen = cur_wake_gen;
                        // Re-verify repeatedly over the next 3 seconds as displays & WindowServer settle.
                        wake_settle_until = Some(Instant::now() + Duration::from_secs(3));
                    }
                    let settling = wake_settle_until.is_some_and(|until| Instant::now() < until);
                    if !settling {
                        wake_settle_until = None;
                    }
                    let check_interval = if settling {
                        Duration::from_millis(200)
                    } else {
                        Duration::from_millis(900)
                    };
                    if woke || last_position_check.elapsed() >= check_interval {
                        reconcile_window_position(ns_window_ptr, &cfg, &mut state);
                        last_position_check = Instant::now();
                    }
                }

                // Showcase screenshot capture mode (`--screenshots <dir>`) for public README docs
                if let Some(ref out_dir) = screenshots_dir {
                    let elapsed = started_at.elapsed();
                    if elapsed >= Duration::from_secs(10) {
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    if self_test_stage == 0 && webview_ready && elapsed >= Duration::from_millis(600) {
                        cfg.theme = GlassTheme::Liquid;
                        cfg.tone = GlassTone::Dark;
                        cfg.opacity = 0.42;
                        cfg.docked_top_center = true;
                        refresh_chrome(ns_window_ptr, &cfg, &state);
                        push_config(&webview, &cfg, false);
                        let _ = webview.evaluate_script(SHOWCASE_TELEMETRY_JS);
                        self_test_stage = 1;
                    } else if self_test_stage == 1 && elapsed >= Duration::from_millis(1200) {
                        let p = format!("{out_dir}/pill.png");
                        let _ = macos::verify_transparency_and_dump_png(ns_window_ptr, &p);
                        start_expand(ns_window_ptr, &webview, &cfg, &mut state);
                        push_config(&webview, &cfg, true);
                        self_test_stage = 2;
                    } else if self_test_stage == 2 && state.anim.is_none() && elapsed >= Duration::from_millis(2100) {
                        let p = format!("{out_dir}/liquid-glass.png");
                        let _ = macos::verify_transparency_and_dump_png(ns_window_ptr, &p);
                        // Switch to Dev & Ports tab
                        let _ = webview.evaluate_script(
                            "document.querySelector('.seg-btn[data-tab=\"dev\"]').click();",
                        );
                        self_test_stage = 3;
                    } else if self_test_stage == 3 && elapsed >= Duration::from_millis(2700) {
                        let p = format!("{out_dir}/dev-ports.png");
                        let _ = macos::verify_transparency_and_dump_png(ns_window_ptr, &p);
                        // Switch back to System tab + Frosted Glass theme (72% opacity)
                        let _ = webview.evaluate_script(
                            "document.querySelector('.seg-btn[data-tab=\"system\"]').click();",
                        );
                        cfg.theme = GlassTheme::Frosted;
                        cfg.opacity = 0.72;
                        refresh_chrome(ns_window_ptr, &cfg, &state);
                        push_config(&webview, &cfg, true);
                        self_test_stage = 4;
                    } else if self_test_stage == 4 && elapsed >= Duration::from_millis(3400) {
                        let p = format!("{out_dir}/frosted-glass.png");
                        let _ = macos::verify_transparency_and_dump_png(ns_window_ptr, &p);
                        eprintln!("SCREENSHOTS_DONE");
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    return;
                }

                // Automated live verification mode (`--self-test <dir>`)
                if let Some(ref out_dir) = self_test_dir {
                    let elapsed = started_at.elapsed();
                    if elapsed >= Duration::from_secs(7) {
                        eprintln!("[self-test] TIMEOUT stage={self_test_stage}");
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    if self_test_stage == 0 && webview_ready && elapsed >= Duration::from_millis(1200) {
                        push_telemetry(&webview, &telemetry);
                        // Verify hover stability: cursor parked at pill center stays inside at EVERY morph stage!
                        let cx = state.pill_x + PILL_WIDTH / 2.0;
                        let cy = state.pill_y + PILL_HEIGHT / 2.0;
                        let mut hover_stable = true;
                        for step in [0.0, 0.25, 0.5, 0.75, 1.0] {
                            let frame = interpolated_frame(state.pill_x, state.pill_y, step);
                            if !is_cursor_inside_macbar(cx, cy, frame, state.pill_x, state.pill_y, step > 0.05) {
                                hover_stable = false;
                            }
                        }
                        eprintln!("VERIFY_HOVER_STABLE={hover_stable}");

                        // Trigger real waterfall expand animation
                        start_expand(ns_window_ptr, &webview, &cfg, &mut state);
                        push_config(&webview, &cfg, state.expanded);
                        self_test_stage = 1;
                    } else if self_test_stage == 1 && state.anim.is_none() && elapsed >= Duration::from_millis(2200) {
                        let hud_png = format!("{out_dir}/verify_hud_liquid_v2.png");
                        let (transp, native_glass, saved) =
                            macos::verify_transparency_and_dump_png(ns_window_ptr, &hud_png);
                        eprintln!("VERIFY_HUD_LIQUID transparent={transp} native_glass={native_glass} saved={saved} morph={:.2}", state.morph_progress);

                        // Test opacity slider at high opacity (0.85) + Frosted Glass
                        cfg.opacity = 0.85;
                        cfg.theme = GlassTheme::Frosted;
                        refresh_chrome(ns_window_ptr, &cfg, &state);
                        push_config(&webview, &cfg, state.expanded);
                        self_test_stage = 2;
                    } else if self_test_stage == 2 && elapsed >= Duration::from_millis(3100) {
                        let frosted_png = format!("{out_dir}/verify_hud_frosted_v2.png");
                        let (transp, native_glass, saved) =
                            macos::verify_transparency_and_dump_png(ns_window_ptr, &frosted_png);
                        eprintln!("VERIFY_HUD_FROSTED transparent={transp} native_glass={native_glass} saved={saved}");
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    return;
                }

                // 1. Native 120Hz cursor-delta window dragging!
                if let Some(mut drag) = state.drag.take() {
                    let (mx, my) = macos::global_cursor_position();
                    let dx = mx - drag.start_cursor.0;
                    let dy = my - drag.start_cursor.1;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let mouse_down = macos::is_left_mouse_down();

                    if !drag.active && dist >= DRAG_THRESHOLD_PX {
                        drag.active = true;
                        if cfg.docked_top_center && !state.expanded {
                            cfg.docked_top_center = false;
                            refresh_chrome(ns_window_ptr, &cfg, &state);
                        }
                    }

                    if drag.active {
                        let nx = (drag.start_win_origin.0 + dx).round();
                        let ny = (drag.start_win_origin.1 + dy).round();
                        macos::set_window_frame_top_left(
                            ns_window_ptr,
                            nx,
                            ny,
                            drag.win_size.0,
                            drag.win_size.1,
                            false,
                        );
                    }

                    if mouse_down {
                        state.drag = Some(drag);
                    } else if drag.active {
                        let (fx, fy, fw, _fh) = macos::get_window_frame_top_left(ns_window_ptr);
                        let new_pill_x = if state.expanded {
                            fx + (fw - PILL_WIDTH) / 2.0
                        } else {
                            fx
                        };
                        let new_pill_y = fy;

                        let (dock_x, dock_y) = macos::docked_top_center_position(PILL_WIDTH, PILL_HEIGHT);
                        let near_dock =
                            (new_pill_x - dock_x).abs() < 34.0 && (new_pill_y - dock_y).abs() < 24.0;

                        if near_dock {
                            snap_to_top_center(ns_window_ptr, &webview, &mut cfg, &mut state);
                        } else {
                            let (cx, cy) = clamp_pill_to_screen(new_pill_x, new_pill_y);
                            state.pill_x = cx;
                            state.pill_y = cy;
                            cfg.docked_top_center = false;
                            cfg.custom_x = Some(cx);
                            cfg.custom_y = Some(cy);
                            cfg.save();
                            refresh_chrome(ns_window_ptr, &cfg, &state);
                            push_config(&webview, &cfg, state.expanded);
                        }
                    } else if drag.allow_click_toggle && drag.started_at.elapsed() < Duration::from_millis(380) {
                        if state.expanded {
                            cfg.pinned = false;
                            cfg.save();
                            start_collapse(&webview, &mut state);
                        } else {
                            start_expand(ns_window_ptr, &webview, &cfg, &mut state);
                            push_config(&webview, &cfg, state.expanded);
                        }
                    }
                }

                // 2. Rock-solid hover tracking (paused while pill is hidden in Menu Bar)
                if !cfg.pill_hidden && state.drag.is_none() && !cfg.pinned {
                    let (mx, my) = macos::global_cursor_position();
                    let cur_frame = macos::get_window_frame_top_left(ns_window_ptr);
                    let inside = is_cursor_inside_macbar(
                        mx,
                        my,
                        cur_frame,
                        state.pill_x,
                        state.pill_y,
                        state.expanded || state.morph_progress > 0.05,
                    );

                    if cfg.trigger_mode == TriggerMode::Hover {
                        if inside {
                            state.hover_exited_at = None;
                            if !state.expanded && !macos::is_left_mouse_down() {
                                // If cursor returns mid-collapse, immediately reverse back into waterfall open!
                                if state.anim.is_some() {
                                    start_expand(ns_window_ptr, &webview, &cfg, &mut state);
                                    push_config(&webview, &cfg, state.expanded);
                                } else {
                                    let entered = *state.hover_entered_at.get_or_insert_with(Instant::now);
                                    if entered.elapsed() >= HOVER_OPEN_DELAY {
                                        start_expand(ns_window_ptr, &webview, &cfg, &mut state);
                                        push_config(&webview, &cfg, state.expanded);
                                    }
                                }
                            }
                        } else {
                            state.hover_entered_at = None;
                            if state.expanded && !macos::is_left_mouse_down() {
                                let exited = *state.hover_exited_at.get_or_insert_with(Instant::now);
                                if exited.elapsed() >= HOVER_CLOSE_GRACE {
                                    start_collapse(&webview, &mut state);
                                }
                            }
                        }
                    } else if cfg.trigger_mode == TriggerMode::Click && state.expanded {
                        if !inside && macos::is_left_mouse_down() {
                            start_collapse(&webview, &mut state);
                        }
                    }
                }

                // 3. Push fresh telemetry snapshot every ~1s (and update Menu Bar CPU badge when pill is hidden!)
                if last_telemetry_push.elapsed() >= Duration::from_millis(cfg.refresh_ms.max(500)) {
                    let snap = telemetry.snapshot();
                    if webview_ready {
                        if let Ok(json) = serde_json::to_string(&snap) {
                            let script = format!("window.__macbarTelemetry && window.__macbarTelemetry({json});");
                            let _ = webview.evaluate_script(&script);
                        }
                    }
                    if cfg.pill_hidden {
                        if let Some(ref th) = tray_handles {
                            th.sync_pill_title(true, Some(snap.cpu.total_percent));
                        }
                    }
                    last_telemetry_push = Instant::now();
                }
            }

            _ => {}
        }
    });
}

/// Checks if the cursor is inside the current MacBar frame OR its top-bar pill anchor zone.
/// Using the union guarantees zero show-up-and-gone flicker while hovering the pill or morphing.
fn is_cursor_inside_macbar(
    mx: f64,
    my: f64,
    win_frame: (f64, f64, f64, f64),
    pill_x: f64,
    pill_y: f64,
    is_open: bool,
) -> bool {
    let (wx, wy, ww, wh) = win_frame;
    let pad = if is_open { 16.0 } else { 5.0 };
    let in_win = mx >= wx - pad
        && mx <= wx + ww + pad
        && my >= wy - pad
        && my <= wy + wh + pad;

    if in_win {
        return true;
    }

    if is_open {
        // Also include the original pill anchor rectangle so keeping the cursor stationary on the pill never triggers collapse
        let in_pill = mx >= pill_x - 8.0
            && mx <= pill_x + PILL_WIDTH + 8.0
            && my >= pill_y - 4.0
            && my <= pill_y + PILL_HEIGHT + 12.0;
        if in_pill {
            return true;
        }
    }

    false
}

/// Smooth quartic ease-out for liquid waterfall expansion; smooth ease-in-out for retraction.
fn ease_waterfall(t: f64, expanding: bool) -> f64 {
    let u = t.clamp(0.0, 1.0);
    if expanding {
        // Apple-style fluid deceleration curve: pours down smoothly and settles softly
        1.0 - (1.0 - u).powi(4)
    } else {
        // Smooth cubic ease-in-out retraction upward
        if u < 0.5 {
            4.0 * u * u * u
        } else {
            1.0 - (-2.0 * u + 2.0).powi(3) / 2.0
        }
    }
}

/// Computes the exact interpolated window frame `(x, y, width, height)` for morph progress `p ∈ [0.0, 1.0]`.
/// Top edge stays anchored directly at `pill_y` so the glass vessel pours straight down from the pill!
fn interpolated_frame(pill_x: f64, pill_y: f64, p: f64) -> (f64, f64, f64, f64) {
    let (ex, ey) = compute_expanded_origin(pill_x, pill_y);
    // Width unfolds slightly ahead of height for a natural liquid-drop feel
    let pw = (p * 1.35).min(1.0);
    let ph = p;
    let x = pill_x + (ex - pill_x) * pw;
    let y = pill_y + (ey - pill_y) * ph;
    let w = PILL_WIDTH + (HUD_WIDTH - PILL_WIDTH) * pw;
    let h = PILL_HEIGHT + (HUD_HEIGHT - PILL_HEIGHT) * ph;
    (x.round(), y.round(), w.round(), h.round())
}

fn start_expand(
    ns_window_ptr: *mut std::ffi::c_void,
    webview: &wry::WebView,
    cfg: &AppConfig,
    state: &mut WindowState,
) {
    state.expanded = true;
    state.hover_entered_at = None;
    state.hover_exited_at = None;

    let remaining = (1.0 - state.morph_progress).clamp(0.15, 1.0);
    state.anim = Some(MorphAnim {
        expanding: true,
        started_at: Instant::now(),
        duration_ms: EXPAND_ANIM_MS * remaining,
        from_progress: state.morph_progress,
        to_progress: 1.0,
    });

    // Apply expanded shadow + glass style at start of waterfall pour
    macos::update_window_chrome(
        ns_window_ptr,
        &cfg.theme,
        &cfg.tone,
        cfg.opacity,
        PILL_RADIUS + (HUD_RADIUS - PILL_RADIUS) * state.morph_progress,
        false,
    );
    let _ = webview.evaluate_script("window.__macbarSetExpanded && window.__macbarSetExpanded(true);");
}

fn start_collapse(webview: &wry::WebView, state: &mut WindowState) {
    state.expanded = false;
    state.hover_entered_at = None;
    state.hover_exited_at = None;

    let remaining = state.morph_progress.clamp(0.15, 1.0);
    state.anim = Some(MorphAnim {
        expanding: false,
        started_at: Instant::now(),
        duration_ms: COLLAPSE_ANIM_MS * remaining,
        from_progress: state.morph_progress,
        to_progress: 0.0,
    });
    // Trigger smooth content fade-out as the glass retracts upward
    let _ = webview.evaluate_script("window.__macbarSetCollapsing && window.__macbarSetCollapsing();");
}

fn step_morph_animation(
    ns_window_ptr: *mut std::ffi::c_void,
    webview: &wry::WebView,
    cfg: &AppConfig,
    state: &mut WindowState,
) {
    let Some(anim) = state.anim.clone() else {
        return;
    };
    let raw_t = (anim.started_at.elapsed().as_secs_f64() * 1000.0 / anim.duration_ms.max(1.0)).clamp(0.0, 1.0);
    let eased = ease_waterfall(raw_t, anim.expanding);
    let p = anim.from_progress + (anim.to_progress - anim.from_progress) * eased;
    state.morph_progress = p;

    let (fx, fy, fw, fh) = interpolated_frame(state.pill_x, state.pill_y, p);
    let radius = PILL_RADIUS + (HUD_RADIUS - PILL_RADIUS) * p;
    macos::set_corner_radius_fast(radius);
    macos::set_window_frame_top_left(ns_window_ptr, fx, fy, fw, fh, false);

    if raw_t >= 1.0 {
        state.morph_progress = anim.to_progress;
        state.anim = None;
        if !anim.expanding {
            let _ = webview.evaluate_script("window.__macbarSetExpanded && window.__macbarSetExpanded(false);");
            push_config(webview, cfg, false);
        }
        refresh_chrome(ns_window_ptr, cfg, state);
    }
}

fn refresh_chrome(ns_window_ptr: *mut std::ffi::c_void, cfg: &AppConfig, state: &WindowState) {
    let radius = PILL_RADIUS + (HUD_RADIUS - PILL_RADIUS) * state.morph_progress;
    let docked_collapsed = cfg.docked_top_center && !state.expanded && state.morph_progress < 0.05;
    macos::update_window_chrome(
        ns_window_ptr,
        &cfg.theme,
        &cfg.tone,
        cfg.opacity,
        radius,
        docked_collapsed,
    );
}

fn desired_pill_position(cfg: &AppConfig) -> (f64, f64) {
    if cfg.docked_top_center {
        macos::docked_top_center_position(PILL_WIDTH, PILL_HEIGHT)
    } else if let (Some(cx), Some(cy)) = (cfg.custom_x, cfg.custom_y) {
        clamp_pill_to_screen(cx, cy)
    } else {
        macos::docked_top_center_position(PILL_WIDTH, PILL_HEIGHT)
    }
}

fn frame_drifted(actual: (f64, f64, f64, f64), expected: (f64, f64, f64, f64)) -> bool {
    (actual.0 - expected.0).abs() > 1.0
        || (actual.1 - expected.1).abs() > 1.0
        || (actual.2 - expected.2).abs() > 1.0
        || (actual.3 - expected.3).abs() > 1.0
}

/// Restores MacBar to its exact docked or saved custom position if macOS shifted it
/// (e.g. after sleep, lock screen, Space switch, or external display reconnect).
fn reconcile_window_position(
    ns_window_ptr: *mut std::ffi::c_void,
    cfg: &AppConfig,
    state: &mut WindowState,
) {
    let (target_x, target_y) = desired_pill_position(cfg);
    let expected = interpolated_frame(target_x, target_y, state.morph_progress);
    let actual = macos::get_window_frame_top_left(ns_window_ptr);

    let anchor_changed = (state.pill_x - target_x).abs() > 1.0 || (state.pill_y - target_y).abs() > 1.0;
    if anchor_changed || frame_drifted(actual, expected) {
        state.pill_x = target_x;
        state.pill_y = target_y;
        macos::reassert_window_level_and_frame(
            ns_window_ptr,
            expected.0,
            expected.1,
            expected.2,
            expected.3,
        );
    }
}

fn clamp_pill_to_screen(x: f64, y: f64) -> (f64, f64) {
    let geom = macos::screen_geometry_for_point(x + PILL_WIDTH / 2.0, y + PILL_HEIGHT / 2.0);
    let min_x = geom.x + 8.0;
    let max_x = geom.x + geom.width - PILL_WIDTH - 8.0;
    let min_y = geom.y + 2.0;
    let max_y = geom.y + geom.height - PILL_HEIGHT - 12.0;
    (x.clamp(min_x, max_x.max(min_x)), y.clamp(min_y, max_y.max(min_y)))
}

/// Anchors the expanded HUD directly to `pill_y` so it pours downward seamlessly out of the pill
/// with zero jump/gap (and flips upward cleanly only if dragged near the bottom edge of the screen).
fn compute_expanded_origin(pill_x: f64, pill_y: f64) -> (f64, f64) {
    let geom = macos::screen_geometry_for_point(pill_x + PILL_WIDTH / 2.0, pill_y + PILL_HEIGHT / 2.0);
    let centered_x = pill_x - (HUD_WIDTH - PILL_WIDTH) / 2.0;
    let min_x = geom.x + 12.0;
    let max_x = geom.x + geom.width - HUD_WIDTH - 12.0;
    let clamped_x = centered_x.clamp(min_x, max_x.max(min_x));

    let bottom_limit = geom.y + geom.height - 14.0;
    let expanded_y = if pill_y + HUD_HEIGHT <= bottom_limit {
        pill_y
    } else {
        (pill_y + PILL_HEIGHT - HUD_HEIGHT).max(geom.y + 12.0)
    };

    (clamped_x.round(), expanded_y.round())
}

fn snap_to_top_center(
    ns_window_ptr: *mut std::ffi::c_void,
    webview: &wry::WebView,
    cfg: &mut AppConfig,
    state: &mut WindowState,
) {
    let (dx, dy) = macos::docked_top_center_position(PILL_WIDTH, PILL_HEIGHT);
    state.pill_x = dx;
    state.pill_y = dy;
    state.anim = None;
    cfg.docked_top_center = true;
    cfg.custom_x = None;
    cfg.custom_y = None;
    cfg.save();

    let (fx, fy, fw, fh) = interpolated_frame(dx, dy, state.morph_progress);
    refresh_chrome(ns_window_ptr, cfg, state);
    macos::set_window_frame_top_left(ns_window_ptr, fx, fy, fw, fh, false);
    push_config(webview, cfg, state.expanded);
    notify_toast(webview, "Docked to Top Center");
}

fn push_telemetry(webview: &wry::WebView, hub: &TelemetryHub) {
    let snap = hub.snapshot();
    if let Ok(json) = serde_json::to_string(&snap) {
        let script = format!("window.__macbarTelemetry && window.__macbarTelemetry({json});");
        let _ = webview.evaluate_script(&script);
    }
}

fn push_config(webview: &wry::WebView, cfg: &AppConfig, expanded: bool) {
    if let Ok(cfg_json) = serde_json::to_string(cfg) {
        let autostart_on = autostart::is_enabled();
        let script = format!(
            "window.__macbarConfig && window.__macbarConfig({cfg_json}, {}, {});",
            if expanded { "true" } else { "false" },
            if autostart_on { "true" } else { "false" }
        );
        let _ = webview.evaluate_script(&script);
    }
}

fn acquire_single_instance_lock() -> Option<File> {
    let dir = dirs::config_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp"))
        .join("macbar");
    let _ = std::fs::create_dir_all(&dir);
    let lock_path = dir.join("macbar.lock");
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .open(lock_path)
        .ok()?;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        Some(file)
    } else {
        None
    }
}

fn notify_toast(webview: &wry::WebView, msg: &str) {
    if let Ok(encoded) = serde_json::to_string(msg) {
        let script = format!("window.__macbarToast && window.__macbarToast({encoded});");
        let _ = webview.evaluate_script(&script);
    }
}

fn copy_to_clipboard(text: &str) {
    if let Ok(mut child) = Command::new("/usr/bin/pbcopy")
        .stdin(Stdio::piped())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}

struct TrayHandles {
    tray: Option<tray_icon::TrayIcon>,
    item_autostart: CheckMenuItem,
    item_menubar: CheckMenuItem,
    item_pill_vis: CheckMenuItem,
}

impl TrayHandles {
    fn sync_pill_title(&self, pill_hidden: bool, cpu_percent: Option<f32>) {
        if let Some(ref tray) = self.tray {
            if pill_hidden {
                let label = match cpu_percent {
                    Some(pct) => format!(" {}%", pct.round() as u32),
                    None => " MacBar".to_string(),
                };
                tray.set_title(Some(label));
            } else {
                tray.set_title(Some(""));
            }
        }
    }
}

fn setup_tray_icon(
    proxy: EventLoopProxy<UserEvent>,
    keep_in_menubar: bool,
    pill_visible: bool,
) -> TrayHandles {
    let menu = Menu::new();
    let item_toggle = MenuItem::with_id("toggle", "Toggle HUD", true, None);
    let item_pill_vis = CheckMenuItem::with_id(
        "toggle_pill_visibility",
        "Show Floating Pill",
        true,
        pill_visible,
        None,
    );
    let item_snap = MenuItem::with_id("snap", "Snap to Top Center", true, None);
    let item_liquid = MenuItem::with_id("theme_liquid", "Theme: Liquid Glass", true, None);
    let item_frosted = MenuItem::with_id("theme_frosted", "Theme: Frosted Glass", true, None);
    let item_tone = MenuItem::with_id("toggle_tone", "Switch Dark / Light Glass", true, None);
    let item_op_low = MenuItem::with_id("opacity_low", "Opacity: 20% Crystal", true, None);
    let item_op_mid = MenuItem::with_id("opacity_mid", "Opacity: 45% Balanced", true, None);
    let item_op_high = MenuItem::with_id("opacity_high", "Opacity: 80% Rich", true, None);
    let item_trigger = MenuItem::with_id("toggle_trigger", "Switch Hover / Click Mode", true, None);
    let item_pin = MenuItem::with_id("toggle_pin", "Pin / Unpin HUD", true, None);
    let item_menubar = CheckMenuItem::with_id(
        "toggle_menubar",
        "Keep Running in Menu Bar",
        true,
        keep_in_menubar,
        None,
    );
    let item_autostart = CheckMenuItem::with_id(
        "toggle_autostart",
        "Launch at Login",
        true,
        autostart::is_enabled(),
        None,
    );
    let item_quit = MenuItem::with_id("quit", "Quit MacBar", true, None);

    let _ = menu.append_items(&[
        &item_toggle,
        &item_pill_vis,
        &item_snap,
        &PredefinedMenuItem::separator(),
        &item_liquid,
        &item_frosted,
        &item_tone,
        &PredefinedMenuItem::separator(),
        &item_op_low,
        &item_op_mid,
        &item_op_high,
        &PredefinedMenuItem::separator(),
        &item_trigger,
        &item_pin,
        &item_menubar,
        &item_autostart,
        &PredefinedMenuItem::separator(),
        &item_quit,
    ]);

    let icon = build_template_tray_icon();

    MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
        let _ = proxy.send_event(UserEvent::TrayMenu(ev.id.0));
    }));

    let tray = match TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("MacBar — Liquid Glass System Monitor")
        .with_icon(icon)
        .with_icon_as_template(true)
        .build()
    {
        Ok(t) => Some(t),
        Err(err) => {
            eprintln!("MacBar tray icon init failed: {err}");
            None
        }
    };

    TrayHandles {
        tray,
        item_autostart,
        item_menubar,
        item_pill_vis,
    }
}

/// Crisp 36×36 (@2x Retina -> 18pt) monochrome template pill + 3 telemetry bars for the macOS Menu Bar.
fn build_template_tray_icon() -> Icon {
    let size = 36usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32;
            let fy = y as f32;
            // Rounded stadium capsule border centered at (17.5, 17.5), half-height 9.5, straight half-width 6.5
            let dx = (fx - 17.5).abs() - 6.5;
            let dy = fy - 17.5;
            let dist = if dx > 0.0 {
                (dx * dx + dy * dy).sqrt()
            } else {
                dy.abs()
            };
            let is_border = (7.2..=10.2).contains(&dist);
            // 3 bold vertical telemetry bars inside the pill
            let is_bar = ((10..=13).contains(&x) && (16..=22).contains(&y))
                || ((16..=19).contains(&x) && (13..=22).contains(&y))
                || ((22..=25).contains(&x) && (15..=22).contains(&y));

            if is_border || is_bar {
                let idx = (y * size + x) * 4;
                rgba[idx] = 255;
                rgba[idx + 1] = 255;
                rgba[idx + 2] = 255;
                rgba[idx + 3] = 255;
            }
        }
    }
    Icon::from_rgba(rgba, size as u32, size as u32).expect("valid tray icon")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_collects_real_macos_metrics() {
        let mut collector = telemetry::system::SystemCollector::new();
        std::thread::sleep(Duration::from_millis(120));
        let sample = collector.collect_fast();
        assert!(sample.cpu.core_count >= 1, "expected at least 1 CPU core");
        assert!(sample.memory.total_bytes > 0, "expected non-zero RAM");
        assert!(!sample.disks.is_empty(), "expected at least 1 mounted disk");
        assert!(!sample.hostname.is_empty(), "expected non-empty hostname");
    }

    #[test]
    fn hover_stays_inside_throughout_waterfall_morph() {
        let (dx, dy) = macos::docked_top_center_position(PILL_WIDTH, PILL_HEIGHT);
        let cx = dx + PILL_WIDTH / 2.0;
        let cy = dy + PILL_HEIGHT / 2.0;
        for step in [0.0, 0.1, 0.25, 0.5, 0.75, 1.0] {
            let frame = interpolated_frame(dx, dy, step);
            assert!(
                is_cursor_inside_macbar(cx, cy, frame, dx, dy, step > 0.0),
                "cursor at pill center must stay inside at progress {step}"
            );
        }
    }

    #[test]
    fn screen_geometry_and_dock_position_are_valid() {
        let geom = macos::primary_screen_geometry();
        assert!(geom.width >= 800.0 && geom.height >= 600.0);
        let screens = macos::all_screen_geometries();
        assert!(!screens.is_empty());
        let (dx, dy) = macos::docked_top_center_position(PILL_WIDTH, PILL_HEIGHT);
        assert!(dx >= geom.x);
        assert!(dy >= geom.y);
        if geom.notch_inset == 0.0 {
            assert!(dy + PILL_HEIGHT <= geom.y + geom.menu_bar_height + 2.0);
        }
        let _ = macos::get_process_thermal_state();
        let _ = macos::global_cursor_position();
    }

    #[test]
    fn config_round_trips_json_including_opacity() {
        let mut cfg = AppConfig::default();
        assert!(cfg.keep_running_in_menubar);
        assert!(!cfg.pill_hidden);
        cfg.opacity = 0.65;
        cfg.keep_running_in_menubar = false;
        cfg.pill_hidden = true;
        let json = serde_json::to_string(&cfg).expect("serialize config");
        let parsed: AppConfig = serde_json::from_str(&json).expect("deserialize config");
        assert_eq!(parsed.theme, GlassTheme::Liquid);
        assert_eq!(parsed.trigger_mode, TriggerMode::Hover);
        assert!((parsed.opacity - 0.65).abs() < 1e-6);
        assert!(!parsed.keep_running_in_menubar);
        assert!(parsed.pill_hidden);
    }

    #[test]
    fn post_sleep_drift_detection_and_desired_position_restore() {
        let expected = (1104.0, 3.0, PILL_WIDTH, PILL_HEIGHT);
        assert!(!frame_drifted((1104.0, 3.0, PILL_WIDTH, PILL_HEIGHT), expected));
        assert!(!frame_drifted((1104.5, 3.4, PILL_WIDTH, PILL_HEIGHT), expected));
        // Even a 4px or 27px downward shift after macOS sleep/wake triggers immediate restore
        assert!(frame_drifted((1104.0, 7.0, PILL_WIDTH, PILL_HEIGHT), expected));
        assert!(frame_drifted((1104.0, 30.0, PILL_WIDTH, PILL_HEIGHT), expected));
        assert!(frame_drifted((1050.0, 3.0, PILL_WIDTH, PILL_HEIGHT), expected));

        let mut custom_cfg = AppConfig::default();
        custom_cfg.docked_top_center = false;
        custom_cfg.custom_x = Some(240.0);
        custom_cfg.custom_y = Some(120.0);
        let (rx, ry) = desired_pill_position(&custom_cfg);
        assert!((rx - 240.0).abs() < 1.0 && (ry - 120.0).abs() < 1.0);
    }
}
