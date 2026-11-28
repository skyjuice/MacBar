#![allow(unexpected_cfgs)]

use crate::config::{GlassTheme, GlassTone};
use crate::telemetry::power::ThermalState;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{class, msg_send, sel, Encode, Encoding};
use std::ffi::{c_char, c_double, c_long, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Once;

static WRY_PARENT_PTR: AtomicUsize = AtomicUsize::new(0);
static WK_WEBVIEW_PTR: AtomicUsize = AtomicUsize::new(0);
static GLASS_VIEW_PTR: AtomicUsize = AtomicUsize::new(0);
static VISUAL_EFFECT_PTR: AtomicUsize = AtomicUsize::new(0);
static USING_NATIVE_GLASS: AtomicBool = AtomicBool::new(false);
static DISPLAY_WAKE_GENERATION: AtomicU64 = AtomicU64::new(0);
static WAKE_OBSERVER_INIT: Once = Once::new();

#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
pub struct CGPoint {
    pub x: c_double,
    pub y: c_double,
}

#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
pub struct CGSize {
    pub width: c_double,
    pub height: c_double,
}

#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
pub struct CGRect {
    pub origin: CGPoint,
    pub size: CGSize,
}

#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
pub struct NSEdgeInsets {
    pub top: c_double,
    pub left: c_double,
    pub bottom: c_double,
    pub right: c_double,
}

unsafe impl Encode for CGPoint {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[c_double::ENCODING, c_double::ENCODING]);
}

unsafe impl Encode for CGSize {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[c_double::ENCODING, c_double::ENCODING]);
}

unsafe impl Encode for CGRect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[CGPoint::ENCODING, CGSize::ENCODING]);
}

unsafe impl Encode for NSEdgeInsets {
    const ENCODING: Encoding = Encoding::Struct(
        "NSEdgeInsets",
        &[
            c_double::ENCODING,
            c_double::ENCODING,
            c_double::ENCODING,
            c_double::ENCODING,
        ],
    );
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreate(source: *const c_void) -> *const c_void;
    fn CGEventGetLocation(event: *const c_void) -> CGPoint;
    fn CFRelease(cf: *const c_void);
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGDisplayRegisterReconfigurationCallback(
        callback: extern "C" fn(u32, u32, *mut c_void),
        user_info: *mut c_void,
    ) -> i32;
}

extern "C" {
    fn objc_allocateClassPair(
        superclass: *const AnyClass,
        name: *const c_char,
        extra_bytes: usize,
    ) -> *mut AnyClass;
    fn objc_registerClassPair(cls: *mut AnyClass);
    fn class_addMethod(
        cls: *mut AnyClass,
        name: objc2::runtime::Sel,
        imp: extern "C" fn(*mut AnyObject, objc2::runtime::Sel, *mut AnyObject),
        types: *const c_char,
    ) -> Bool;
}

extern "C" fn on_display_reconfig(_display: u32, _flags: u32, _user_info: *mut c_void) {
    DISPLAY_WAKE_GENERATION.fetch_add(1, Ordering::SeqCst);
}

extern "C" fn on_system_wake_notification(
    _this: *mut AnyObject,
    _cmd: objc2::runtime::Sel,
    _notification: *mut AnyObject,
) {
    DISPLAY_WAKE_GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// Registers native macOS observers for system wake, display wake, screen unlock,
/// active Space changes, and display reconfiguration so MacBar restores its exact
/// position after sleep or monitor reconnect.
pub fn install_display_and_wake_observers() {
    WAKE_OBSERVER_INIT.call_once(|| unsafe {
        let _ = CGDisplayRegisterReconfigurationCallback(on_display_reconfig, std::ptr::null_mut());

        let obs_cls: *const AnyClass = if let Some(existing) = AnyClass::get("MacBarWakeObserver") {
            existing as *const AnyClass
        } else {
            let new_cls = objc_allocateClassPair(
                class!(NSObject),
                c"MacBarWakeObserver".as_ptr(),
                0,
            );
            if new_cls.is_null() {
                return;
            }
            let _ = class_addMethod(
                new_cls,
                sel!(onSystemWakeNotification:),
                on_system_wake_notification,
                c"v@:@".as_ptr(),
            );
            objc_registerClassPair(new_cls);
            new_cls as *const AnyClass
        };

        let alloc: *mut AnyObject = msg_send![obs_cls, alloc];
        let observer: *mut AnyObject = msg_send![alloc, init];
        if observer.is_null() {
            return;
        }
        // Intentionally retained for process lifetime as notification observer.
        let _: *mut AnyObject = msg_send![observer, retain];

        let nil_obj: *mut AnyObject = std::ptr::null_mut();

        // 1. NSWorkspace notifications: system wake, screen wake, screen unlock, Space switch
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        if !workspace.is_null() {
            let ws_nc: *mut AnyObject = msg_send![workspace, notificationCenter];
            if !ws_nc.is_null() {
                for name in [
                    "NSWorkspaceDidWakeNotification",
                    "NSWorkspaceScreensDidWakeNotification",
                    "NSWorkspaceSessionDidBecomeActiveNotification",
                    "NSWorkspaceActiveSpaceDidChangeNotification",
                ] {
                    let ns_name = nsstring_from_str(name);
                    if !ns_name.is_null() {
                        let _: () = msg_send![
                            ws_nc,
                            addObserver: observer,
                            selector: sel!(onSystemWakeNotification:),
                            name: ns_name,
                            object: nil_obj
                        ];
                    }
                }
            }
        }

        // 2. NSApplication screen parameters change (monitor resolution, menu bar, dock/display topology)
        let default_nc: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
        if !default_nc.is_null() {
            let ns_name = nsstring_from_str("NSApplicationDidChangeScreenParametersNotification");
            if !ns_name.is_null() {
                let _: () = msg_send![
                    default_nc,
                    addObserver: observer,
                    selector: sel!(onSystemWakeNotification:),
                    name: ns_name,
                    object: nil_obj
                ];
            }
        }
    });
}

/// Monotonic generation counter incremented whenever macOS wakes, unlocks, or changes displays.
pub fn display_wake_generation() -> u64 {
    DISPLAY_WAKE_GENERATION.load(Ordering::SeqCst)
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

#[link(name = "QuartzCore", kind = "framework")]
extern "C" {}

#[derive(Debug, Copy, Clone)]
pub struct ScreenGeometry {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub notch_inset: f64,
    pub menu_bar_height: f64,
}

/// Configures the macOS process as an Accessory app (no Dock icon, floats over Fullscreen apps).
pub fn configure_accessory_app() {
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if !app.is_null() {
            // NSApplicationActivationPolicyAccessory = 1
            let _: Bool = msg_send![app, setActivationPolicy: 1 as c_long];
        }
    }
}

/// Returns the global mouse cursor coordinates in top-left origin logical points (matches tao).
pub fn global_cursor_position() -> (f64, f64) {
    unsafe {
        let ev = CGEventCreate(std::ptr::null());
        if ev.is_null() {
            return (-9999.0, -9999.0);
        }
        let pt = CGEventGetLocation(ev);
        CFRelease(ev);
        (pt.x, pt.y)
    }
}

/// Returns geometry of the display containing `(px, py)` (top-left origin logical points),
/// falling back to the primary display. Supports multi-monitor developer setups seamlessly.
pub fn screen_geometry_for_point(px: f64, py: f64) -> ScreenGeometry {
    let screens = all_screen_geometries();
    for s in &screens {
        if px >= s.x && px <= s.x + s.width && py >= s.y && py <= s.y + s.height {
            return *s;
        }
    }
    screens
        .into_iter()
        .next()
        .unwrap_or_else(primary_screen_geometry)
}

/// Returns the primary display height in AppKit logical points (consistent across NSScreen & CG).
unsafe fn primary_screen_height() -> f64 {
    let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
    if !screens.is_null() {
        let primary: *mut AnyObject = msg_send![screens, firstObject];
        if !primary.is_null() {
            let frame: CGRect = msg_send![primary, frame];
            if frame.size.height > 200.0 {
                return frame.size.height;
            }
        }
    }
    CGDisplayBounds(CGMainDisplayID()).size.height.max(600.0)
}

/// Returns geometries of all connected macOS displays in top-left origin logical points.
pub fn all_screen_geometries() -> Vec<ScreenGeometry> {
    let mut result = Vec::new();
    unsafe {
        let primary_h = primary_screen_height();

        let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
        if !screens.is_null() {
            let enumerator: *mut AnyObject = msg_send![screens, objectEnumerator];
            while !enumerator.is_null() {
                let scr: *mut AnyObject = msg_send![enumerator, nextObject];
                if scr.is_null() {
                    break;
                }
                let frame: CGRect = msg_send![scr, frame];
                let visible: CGRect = msg_send![scr, visibleFrame];
                let top_bar = (frame.origin.y + frame.size.height)
                    - (visible.origin.y + visible.size.height);
                let menu_bar_height = if top_bar > 0.0 && top_bar < 80.0 {
                    top_bar
                } else {
                    25.0
                };
                let mut notch_inset = 0.0_f64;
                let responds: Bool = msg_send![scr, respondsToSelector: sel!(safeAreaInsets)];
                if responds.as_bool() {
                    let insets: NSEdgeInsets = msg_send![scr, safeAreaInsets];
                    if insets.top > 0.0 {
                        notch_inset = insets.top;
                    }
                }
                let top_left_y = primary_h - (frame.origin.y + frame.size.height);
                result.push(ScreenGeometry {
                    x: frame.origin.x,
                    y: top_left_y,
                    width: frame.size.width.max(800.0),
                    height: frame.size.height.max(600.0),
                    notch_inset,
                    menu_bar_height,
                });
            }
        }
    }
    if result.is_empty() {
        result.push(primary_screen_geometry());
    }
    result
}

/// Returns geometry of the primary display in top-left origin logical points, including notch safe area.
pub fn primary_screen_geometry() -> ScreenGeometry {
    unsafe {
        let bounds = CGDisplayBounds(CGMainDisplayID());
        let mut x = bounds.origin.x;
        let mut y = bounds.origin.y;
        let mut width = bounds.size.width.max(800.0);
        let mut height = bounds.size.height.max(600.0);
        let mut notch_inset = 0.0_f64;
        let mut menu_bar_height = 25.0_f64;

        let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
        if !screens.is_null() {
            let primary: *mut AnyObject = msg_send![screens, firstObject];
            if !primary.is_null() {
                let frame: CGRect = msg_send![primary, frame];
                let visible: CGRect = msg_send![primary, visibleFrame];
                if frame.size.width >= 320.0 && frame.size.height >= 240.0 {
                    x = frame.origin.x;
                    y = 0.0;
                    width = frame.size.width;
                    height = frame.size.height;
                }
                let top_bar = (frame.origin.y + frame.size.height)
                    - (visible.origin.y + visible.size.height);
                if top_bar > 0.0 && top_bar < 80.0 {
                    menu_bar_height = top_bar;
                }
                let responds: Bool = msg_send![primary, respondsToSelector: sel!(safeAreaInsets)];
                if responds.as_bool() {
                    let insets: NSEdgeInsets = msg_send![primary, safeAreaInsets];
                    if insets.top > 0.0 {
                        notch_inset = insets.top;
                    }
                }
            }
        }

        ScreenGeometry {
            x,
            y,
            width,
            height,
            notch_inset,
            menu_bar_height,
        }
    }
}

/// Computes the ideal top-center docked position for the compact pill.
/// - On displays with a hardware camera notch, places the pill cleanly just below the notch.
/// - On non-notched displays (e.g. Mac mini / external monitors), vertically centers the 24px pill
///   right inside the macOS menu bar so it blends natively!
pub fn docked_top_center_position(pill_width: f64, pill_height: f64) -> (f64, f64) {
    let geom = primary_screen_geometry();
    let x = geom.x + ((geom.width - pill_width) / 2.0).round();
    let y = if geom.notch_inset > 0.0 {
        geom.y + geom.notch_inset + 4.0
    } else {
        geom.y + ((geom.menu_bar_height - pill_height) / 2.0).max(2.0).round()
    };
    (x, y)
}

/// Configures the NSWindow for authentic macOS Liquid Glass (`NSGlassEffectView` on macOS 26/27)
/// and Frosted Glass (`NSVisualEffectView`), while guaranteeing `WKWebView` transparency.
pub fn configure_glass_window(
    ns_window_ptr: *mut c_void,
    theme: &GlassTheme,
    tone: &GlassTone,
    opacity: f64,
    corner_radius: f64,
    docked_collapsed: bool,
) {
    if ns_window_ptr.is_null() {
        return;
    }

    unsafe {
        let win = ns_window_ptr as *mut AnyObject;

        // Float above normal windows and seamlessly inside/above the top menu bar (NSStatusWindowLevel = 25)
        let _: () = msg_send![win, setLevel: 25 as c_long];

        // CanJoinAllSpaces (1<<0) | Stationary (1<<4) | IgnoresCycle (1<<6) | FullScreenAuxiliary (1<<8)
        let behavior: usize = (1 << 0) | (1 << 4) | (1 << 6) | (1 << 8);
        let _: () = msg_send![win, setCollectionBehavior: behavior];

        let clear: *mut AnyObject = msg_send![class!(NSColor), clearColor];
        let _: () = msg_send![win, setOpaque: Bool::NO];
        let _: () = msg_send![win, setBackgroundColor: clear];
        let _: () = msg_send![win, setHasShadow: Bool::new(!docked_collapsed)];
        let _: () = msg_send![win, setMovableByWindowBackground: Bool::NO];
        let _: () = msg_send![win, setAcceptsMouseMovedEvents: Bool::YES];

        // Grab wry's WryWebViewParent (current contentView) and its WKWebView child
        let wry_parent: *mut AnyObject = msg_send![win, contentView];
        if wry_parent.is_null() {
            return;
        }
        // Retain wry_parent so it survives swapping between NSGlassEffectView and NSVisualEffectView
        let _: *mut AnyObject = msg_send![wry_parent, retain];
        let _: () = msg_send![wry_parent, setAutoresizingMask: 18usize];
        WRY_PARENT_PTR.store(wry_parent as usize, Ordering::SeqCst);

        // Belt-and-suspenders: force WKWebView itself to never draw an opaque white background
        let subviews: *mut AnyObject = msg_send![wry_parent, subviews];
        if !subviews.is_null() {
            let webview_obj: *mut AnyObject = msg_send![subviews, firstObject];
            if !webview_obj.is_null() {
                WK_WEBVIEW_PTR.store(webview_obj as usize, Ordering::SeqCst);
                force_webview_transparent(webview_obj);
            }
        }

        let bounds: CGRect = msg_send![wry_parent, bounds];

        // 1. Prepare native NSVisualEffectView (fallback on macOS < 26)
        let vev_alloc: *mut AnyObject = msg_send![class!(NSVisualEffectView), alloc];
        let vev: *mut AnyObject = msg_send![vev_alloc, initWithFrame: bounds];
        if !vev.is_null() {
            let _: () = msg_send![vev, setAutoresizingMask: 18usize];
            let _: () = msg_send![vev, setBlendingMode: 0 as c_long];
            let _: () = msg_send![vev, setState: 1 as c_long];
            let _: () = msg_send![vev, setWantsLayer: Bool::YES];
            let layer: *mut AnyObject = msg_send![vev, layer];
            if !layer.is_null() {
                let _: () = msg_send![layer, setCornerRadius: corner_radius];
                let _: () = msg_send![layer, setMasksToBounds: Bool::YES];
                apply_continuous_corner_curve(layer);
            }
            VISUAL_EFFECT_PTR.store(vev as usize, Ordering::SeqCst);
        }

        // 2. Prepare native macOS 26/27 NSGlassEffectView (real Apple Liquid Glass!)
        if let Some(glass_cls) = AnyClass::get("NSGlassEffectView") {
            let alloc: *mut AnyObject = msg_send![glass_cls, alloc];
            let glass: *mut AnyObject = msg_send![alloc, initWithFrame: bounds];
            if !glass.is_null() {
                let _: () = msg_send![glass, setAutoresizingMask: 18usize];
                let _: () = msg_send![glass, setCornerRadius: corner_radius];
                let _: () = msg_send![glass, setStyle: 1 as c_long];
                let interactive_sel = sel!(setEffectIsInteractive:);
                let has_interactive: Bool = msg_send![glass, respondsToSelector: interactive_sel];
                if has_interactive.as_bool() {
                    let _: () = msg_send![glass, setEffectIsInteractive: Bool::YES];
                }
                GLASS_VIEW_PTR.store(glass as usize, Ordering::SeqCst);
            }
        }

        apply_glass_style(ns_window_ptr, theme, tone, opacity, corner_radius, docked_collapsed);
    }
}

/// Switches between Liquid Glass and Frosted Glass, applies user-controlled glass opacity,
/// Dark/Light appearance, corner radius, and menu-bar shadow blending.
pub fn apply_glass_style(
    ns_window_ptr: *mut c_void,
    theme: &GlassTheme,
    tone: &GlassTone,
    opacity: f64,
    corner_radius: f64,
    docked_collapsed: bool,
) {
    if ns_window_ptr.is_null() {
        return;
    }

    let op = opacity.clamp(0.0, 1.0);

    unsafe {
        let win = ns_window_ptr as *mut AnyObject;
        let appearance_name = match tone {
            GlassTone::Dark => "NSAppearanceNameVibrantDark",
            GlassTone::Light => "NSAppearanceNameVibrantLight",
        };
        let ns_str = nsstring_from_str(appearance_name);
        if !ns_str.is_null() {
            let appearance: *mut AnyObject =
                msg_send![class!(NSAppearance), appearanceNamed: ns_str];
            if !appearance.is_null() {
                let _: () = msg_send![win, setAppearance: appearance];
            }
        }

        let wry_parent = WRY_PARENT_PTR.load(Ordering::SeqCst) as *mut AnyObject;
        let glass_view = GLASS_VIEW_PTR.load(Ordering::SeqCst) as *mut AnyObject;
        let vev = VISUAL_EFFECT_PTR.load(Ordering::SeqCst) as *mut AnyObject;
        if wry_parent.is_null() {
            return;
        }

        let use_native_glass = !glass_view.is_null();

        let cur_content: *mut AnyObject = msg_send![win, contentView];
        if use_native_glass {
            if !USING_NATIVE_GLASS.load(Ordering::SeqCst) || cur_content != glass_view {
                let _: () = msg_send![wry_parent, removeFromSuperview];
                let frame: CGRect = msg_send![win, frame];
                let content_bounds = CGRect {
                    origin: CGPoint { x: 0.0, y: 0.0 },
                    size: frame.size,
                };
                let _: () = msg_send![glass_view, setFrame: content_bounds];
                let _: () = msg_send![wry_parent, setFrame: content_bounds];
                let wk = WK_WEBVIEW_PTR.load(Ordering::SeqCst) as *mut AnyObject;
                if !wk.is_null() {
                    let _: () = msg_send![wk, setFrame: content_bounds];
                }
                let _: () = msg_send![glass_view, setContentView: wry_parent];
                let _: () = msg_send![win, setContentView: glass_view];
                USING_NATIVE_GLASS.store(true, Ordering::SeqCst);
            }

            let _: () = msg_send![glass_view, setCornerRadius: corner_radius];
            // NSGlassEffectViewStyleClear (1) for crystal Liquid Glass (and menu-bar pill blending),
            // NSGlassEffectViewStyleRegular (0) for Frosted Glass satin density!
            let style: c_long = match (theme, docked_collapsed) {
                (_, true) => 1,
                (GlassTheme::Liquid, false) => 1,
                (GlassTheme::Frosted, false) => 0,
            };
            let _: () = msg_send![glass_view, setStyle: style];

            // Scale native glass tint smoothly with user's opacity slider (0.0 = crystal clear, 1.0 = rich)
            let alpha: f64 = match (theme, docked_collapsed) {
                (_, true) => 0.02 + op * 0.36,
                (GlassTheme::Liquid, false) => 0.04 + op * 0.56,
                (GlassTheme::Frosted, false) => 0.14 + op * 0.66,
            };

            let tint: *mut AnyObject = match (theme, tone) {
                (GlassTheme::Liquid, GlassTone::Dark) => msg_send![
                    class!(NSColor),
                    colorWithSRGBRed: 0.06_f64,
                    green: 0.09_f64,
                    blue: 0.15_f64,
                    alpha: alpha
                ],
                (GlassTheme::Liquid, GlassTone::Light) => msg_send![
                    class!(NSColor),
                    colorWithSRGBRed: 0.96_f64,
                    green: 0.98_f64,
                    blue: 1.00_f64,
                    alpha: alpha
                ],
                (GlassTheme::Frosted, GlassTone::Dark) => msg_send![
                    class!(NSColor),
                    colorWithSRGBRed: 0.10_f64,
                    green: 0.11_f64,
                    blue: 0.14_f64,
                    alpha: alpha
                ],
                (GlassTheme::Frosted, GlassTone::Light) => msg_send![
                    class!(NSColor),
                    colorWithSRGBRed: 0.95_f64,
                    green: 0.96_f64,
                    blue: 0.98_f64,
                    alpha: alpha
                ],
            };
            let _: () = msg_send![glass_view, setTintColor: tint];
        } else if !vev.is_null() {
            if USING_NATIVE_GLASS.load(Ordering::SeqCst) || cur_content != vev {
                if !glass_view.is_null() {
                    let nil: *mut AnyObject = std::ptr::null_mut();
                    let _: () = msg_send![glass_view, setContentView: nil];
                }
                let _: () = msg_send![wry_parent, removeFromSuperview];
                let frame: CGRect = msg_send![win, frame];
                let content_bounds = CGRect {
                    origin: CGPoint { x: 0.0, y: 0.0 },
                    size: frame.size,
                };
                let _: () = msg_send![vev, setFrame: content_bounds];
                let _: () = msg_send![wry_parent, setFrame: content_bounds];
                let _: () = msg_send![vev, addSubview: wry_parent];
                let _: () = msg_send![win, setContentView: vev];
                USING_NATIVE_GLASS.store(false, Ordering::SeqCst);
            }

            let material: c_long = match (tone, docked_collapsed) {
                (GlassTone::Dark, true) => 5,
                (GlassTone::Dark, false) => 13,
                (GlassTone::Light, true) => 5,
                (GlassTone::Light, false) => 6,
            };
            let _: () = msg_send![vev, setMaterial: material];
            let layer: *mut AnyObject = msg_send![vev, layer];
            if !layer.is_null() {
                let _: () = msg_send![layer, setCornerRadius: corner_radius];
            }
        }

        let _: () = msg_send![win, setHasShadow: Bool::new(!docked_collapsed)];
        let _: () = msg_send![win, invalidateShadow];

        let wk = WK_WEBVIEW_PTR.load(Ordering::SeqCst) as *mut AnyObject;
        if !wk.is_null() {
            force_webview_transparent(wk);
            let _: Bool = msg_send![win, makeFirstResponder: wk];
        }
    }
}

/// Fast per-frame corner radius update used during 120Hz waterfall morph animations
/// without redundant appearance/shadow churn.
pub fn set_corner_radius_fast(radius: f64) {
    unsafe {
        if USING_NATIVE_GLASS.load(Ordering::SeqCst) {
            let glass_view = GLASS_VIEW_PTR.load(Ordering::SeqCst) as *mut AnyObject;
            if !glass_view.is_null() {
                let _: () = msg_send![glass_view, setCornerRadius: radius];
            }
        } else {
            let vev = VISUAL_EFFECT_PTR.load(Ordering::SeqCst) as *mut AnyObject;
            if !vev.is_null() {
                let layer: *mut AnyObject = msg_send![vev, layer];
                if !layer.is_null() {
                    let _: () = msg_send![layer, setCornerRadius: radius];
                }
            }
        }
    }
}

/// Smoothly updates corner radius, native glass style, opacity, and window shadow.
pub fn update_window_chrome(
    ns_window_ptr: *mut c_void,
    theme: &GlassTheme,
    tone: &GlassTone,
    opacity: f64,
    radius: f64,
    docked_collapsed: bool,
) {
    apply_glass_style(ns_window_ptr, theme, tone, opacity, radius, docked_collapsed);
}

/// Repositions and resizes the NSWindow in top-left screen logical coordinates in one atomic frame update.
/// If macOS AppKit's `constrainFrameRect:toScreen:` clamps a menu-bar-overlapping window downward,
/// immediately overrides the origin with `setFrameOrigin:` (which does not clamp out of the menu bar).
pub fn set_window_frame_top_left(
    ns_window_ptr: *mut c_void,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    animate: bool,
) {
    if ns_window_ptr.is_null() {
        return;
    }
    unsafe {
        let win = ns_window_ptr as *mut AnyObject;
        let primary_h = primary_screen_height();
        let appkit_y = primary_h - (y + height);
        let frame = CGRect {
            origin: CGPoint { x, y: appkit_y },
            size: CGSize { width, height },
        };
        let _: () = msg_send![
            win,
            setFrame: frame,
            display: Bool::YES,
            animate: Bool::new(animate)
        ];
        if !animate {
            let actual: CGRect = msg_send![win, frame];
            if (actual.origin.x - x).abs() > 0.5 || (actual.origin.y - appkit_y).abs() > 0.5 {
                let _: () = msg_send![win, setLevel: 25 as c_long];
                let _: () = msg_send![win, setFrameOrigin: CGPoint { x, y: appkit_y }];
            }
        }
    }
}

/// Re-asserts NSStatusWindowLevel + floating collection behavior and restores the exact top-left frame
/// after macOS sleep, lock-screen unlock, Space switch, or display reconfiguration.
pub fn reassert_window_level_and_frame(
    ns_window_ptr: *mut c_void,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) {
    if ns_window_ptr.is_null() {
        return;
    }
    unsafe {
        let win = ns_window_ptr as *mut AnyObject;
        let _: () = msg_send![win, setLevel: 25 as c_long];
        let behavior: usize = (1 << 0) | (1 << 4) | (1 << 6) | (1 << 8);
        let _: () = msg_send![win, setCollectionBehavior: behavior];
    }
    set_window_frame_top_left(ns_window_ptr, x, y, width, height, false);
}

/// Reads the current window frame in top-left origin logical coordinates.
pub fn get_window_frame_top_left(ns_window_ptr: *mut c_void) -> (f64, f64, f64, f64) {
    if ns_window_ptr.is_null() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    unsafe {
        let win = ns_window_ptr as *mut AnyObject;
        let frame: CGRect = msg_send![win, frame];
        let primary_h = primary_screen_height();
        let top_left_y = primary_h - (frame.origin.y + frame.size.height);
        (frame.origin.x, top_left_y, frame.size.width, frame.size.height)
    }
}

/// Queries macOS NSProcessInfo.thermalState directly.
pub fn get_process_thermal_state() -> ThermalState {
    unsafe {
        let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        if info.is_null() {
            return ThermalState::Nominal;
        }
        let state: c_long = msg_send![info, thermalState];
        match state {
            0 => ThermalState::Nominal,
            1 => ThermalState::Fair,
            2 => ThermalState::Serious,
            _ => ThermalState::Critical,
        }
    }
}

/// Returns whether the primary mouse button is currently pressed.
pub fn is_left_mouse_down() -> bool {
    unsafe {
        let buttons: usize = msg_send![class!(NSEvent), pressedMouseButtons];
        (buttons & 1) != 0
    }
}

/// Diagnostic helper used by `--self-test`: verifies `drawsBackground == NO` and whether native
/// `NSGlassEffectView` is active, and dumps the live view bitmap as PNG to `out_path`.
pub fn verify_transparency_and_dump_png(ns_window_ptr: *mut c_void, out_path: &str) -> (bool, bool, bool) {
    unsafe {
        let wk = WK_WEBVIEW_PTR.load(Ordering::SeqCst) as *mut AnyObject;
        let mut draws_bg_is_false = false;
        if !wk.is_null() {
            let key = nsstring_from_str("drawsBackground");
            let val: *mut AnyObject = msg_send![wk, valueForKey: key];
            if !val.is_null() {
                let b: Bool = msg_send![val, boolValue];
                draws_bg_is_false = !b.as_bool();
            }
        }
        let native_glass = USING_NATIVE_GLASS.load(Ordering::SeqCst);

        let mut saved = false;
        if !ns_window_ptr.is_null() {
            let win = ns_window_ptr as *mut AnyObject;
            let content_view: *mut AnyObject = msg_send![win, contentView];
            if !content_view.is_null() {
                let bounds: CGRect = msg_send![content_view, bounds];
                let rep: *mut AnyObject =
                    msg_send![content_view, bitmapImageRepForCachingDisplayInRect: bounds];
                if !rep.is_null() {
                    let _: () = msg_send![
                        content_view,
                        cacheDisplayInRect: bounds,
                        toBitmapImageRep: rep
                    ];
                    // NSBitmapImageFileTypePNG = 4
                    let empty_dict: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
                    let png_data: *mut AnyObject = msg_send![
                        rep,
                        representationUsingType: 4usize,
                        properties: empty_dict
                    ];
                    if !png_data.is_null() {
                        let path_ns = nsstring_from_str(out_path);
                        let ok: Bool = msg_send![png_data, writeToFile: path_ns, atomically: Bool::YES];
                        saved = ok.as_bool();
                    }
                }
            }
        }

        (draws_bg_is_false, native_glass, saved)
    }
}

unsafe fn force_webview_transparent(webview_obj: *mut AnyObject) {
    let no_num: *mut AnyObject = msg_send![class!(NSNumber), numberWithBool: Bool::NO];
    let key = nsstring_from_str("drawsBackground");
    if !no_num.is_null() && !key.is_null() {
        let _: () = msg_send![webview_obj, setValue: no_num, forKey: key];
    }
    let clear: *mut AnyObject = msg_send![class!(NSColor), clearColor];
    let sel_under = sel!(setUnderPageBackgroundColor:);
    let responds: Bool = msg_send![webview_obj, respondsToSelector: sel_under];
    if responds.as_bool() && !clear.is_null() {
        let _: () = msg_send![webview_obj, setUnderPageBackgroundColor: clear];
    }
}

unsafe fn apply_continuous_corner_curve(layer: *mut AnyObject) {
    let responds: Bool = msg_send![layer, respondsToSelector: sel!(setCornerCurve:)];
    if responds.as_bool() {
        let curve = nsstring_from_str("continuous");
        if !curve.is_null() {
            let _: () = msg_send![layer, setCornerCurve: curve];
        }
    }
}

unsafe fn nsstring_from_str(s: &str) -> *mut AnyObject {
    let cls: *const AnyClass = class!(NSString);
    let bytes = s.as_ptr();
    let len = s.len();
    let alloc: *mut AnyObject = msg_send![cls, alloc];
    // NSUTF8StringEncoding = 4
    let obj: *mut AnyObject = msg_send![alloc, initWithBytes: bytes, length: len, encoding: 4usize];
    if !obj.is_null() {
        let _: *mut AnyObject = msg_send![obj, autorelease];
    }
    obj
}
