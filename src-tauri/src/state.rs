use crate::types::{AppInfo, IntRect, SystemCommand};
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{
    atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64},
    Mutex, OnceLock,
};
use tauri::{AppHandle, PhysicalPosition, PhysicalSize};

pub static COMMAND_SENDER: OnceLock<Sender<SystemCommand>> = OnceLock::new();
/// AppBar registrations, keyed by window label, with the monitor id each
/// window was registered on. Moving a window to another display removes and
/// re-adds its AppBar there.
pub static MAIN_APPBAR_REGISTRATIONS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
pub static DOCK_APPBAR_REGISTRATIONS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
pub fn main_appbar_registrations() -> &'static Mutex<HashMap<String, String>> {
    MAIN_APPBAR_REGISTRATIONS.get_or_init(|| Mutex::new(HashMap::new()))
}
pub fn dock_appbar_registrations() -> &'static Mutex<HashMap<String, String>> {
    DOCK_APPBAR_REGISTRATIONS.get_or_init(|| Mutex::new(HashMap::new()))
}
/// True after `init_dock` has been called for the enabled dock, so newly
/// created dock windows (display hotplug, monitor selection change) are shown.
pub static DOCK_ACTIVE: AtomicBool = AtomicBool::new(false);
/// True once the frontend has applied the notch mode, so newly created or
/// rebound notch windows are shown instead of appearing before startup/splash
/// finishes.
pub static NOTCH_ACTIVE: AtomicBool = AtomicBool::new(false);
pub static NATIVE_TASKBAR_HIDDEN: AtomicBool = AtomicBool::new(false);
/// A scoped native tray operation temporarily exposes Explorer's UI to UIA.
pub static TRAY_INTERACTION_ACTIVE: AtomicBool = AtomicBool::new(false);
/// Windows has asked to end the session (sign-out, restart, shutdown). The
/// taskbar must not be hidden again meanwhile; cleared if it is cancelled.
pub static SESSION_ENDING: AtomicBool = AtomicBool::new(false);
/// Set first on every quit/restart path. While windows and webviews are torn
/// down, Tauri's window table is mutably borrowed; a window call arriving then
/// (from the mouse hook or a background loop) panics with "RefCell already
/// mutably borrowed", so those callers stand down once this is set.
pub static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);

/// Per-window UI state. Every notch, dock and overlay window owns one entry
/// keyed by its Tauri label. All fields are plain copyable values so the mouse
/// hook and worker threads can take a snapshot without holding the lock.
#[derive(Clone, Copy, Debug)]
pub struct WindowUiState {
    pub dock_rect: Option<IntRect>,
    pub dock_overlap_rect: Option<IntRect>,
    pub notch_rect: Option<IntRect>,
    pub dock_window_rect: Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>,
    pub main_window_rect: Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>,
    pub dock_hovered: bool,
    pub notch_hovered: bool,
    pub notch_visible: bool,
    pub menu_open: bool,
    pub menu_rect: Option<IntRect>,
    /// Expanded volume mixer bounds in this overlay's CSS pixels.
    pub volume_mixer_rect: Option<(f64, f64, f64, f64)>,
    pub hwnd: isize,
    /// -1 = not yet reported, 0 = false, 1 = true.
    pub dock_overlap: i32,
    pub notch_overlap: i32,
    pub dock_maximized: bool,
    pub shell_interaction: bool,
    /// Mouse-hook click-through cache: -1 unknown, 1 ignored, 0 interactive.
    pub last_main_ignore: i32,
    pub last_dock_ignore: i32,
    pub last_ov_ignore: i32,
    /// Last reported edge/notch hover states: -1 unknown, 0 false, 1 true.
    pub last_edge_hover: i32,
    pub last_top_edge_hover: i32,
    pub volume_edge_hover: i32,
    pub brightness_edge_hover: i32,
    /// Hover grace timestamps (ms since UNIX epoch).
    pub volume_expiry_ms: i64,
    pub brightness_expiry_ms: i64,
    pub dock_expiry_ms: i64,
    pub topbar_expiry_ms: i64,
    /// Edge-hover dwell state, per window so each display has its own clock.
    pub top_edge_enter_ms: i64,
    pub top_edge_armed: bool,
    pub dock_edge_enter_ms: i64,
    pub dock_edge_armed: bool,
}

impl Default for WindowUiState {
    fn default() -> Self {
        Self {
            dock_rect: None,
            dock_overlap_rect: None,
            notch_rect: None,
            dock_window_rect: None,
            main_window_rect: None,
            dock_hovered: false,
            notch_hovered: false,
            notch_visible: true,
            menu_open: false,
            menu_rect: None,
            volume_mixer_rect: None,
            hwnd: 0,
            dock_overlap: -1,
            notch_overlap: -1,
            dock_maximized: false,
            shell_interaction: false,
            last_main_ignore: -1,
            last_dock_ignore: -1,
            last_ov_ignore: -1,
            last_edge_hover: -1,
            last_top_edge_hover: -1,
            volume_edge_hover: -1,
            brightness_edge_hover: -1,
            volume_expiry_ms: 0,
            brightness_expiry_ms: 0,
            dock_expiry_ms: 0,
            topbar_expiry_ms: 0,
            top_edge_enter_ms: 0,
            top_edge_armed: false,
            dock_edge_enter_ms: 0,
            dock_edge_armed: false,
        }
    }
}

static WINDOW_STATES: OnceLock<Mutex<HashMap<String, WindowUiState>>> = OnceLock::new();

fn window_states() -> &'static Mutex<HashMap<String, WindowUiState>> {
    WINDOW_STATES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn with_window_state<R>(label: &str, f: impl FnOnce(&mut WindowUiState) -> R) -> R {
    let mut guard = window_states()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = guard.entry(label.to_string()).or_default();
    f(state)
}

pub fn update_window_state(label: &str, f: impl FnOnce(&mut WindowUiState)) {
    with_window_state(label, f);
}

pub fn window_state(label: &str) -> WindowUiState {
    let mut guard = window_states()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard.entry(label.to_string()).or_default()
}

pub fn remove_window_state(label: &str) {
    let mut guard = window_states()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.remove(label);
}

pub fn set_expected_notch_rect(label: &str, x: i32, y: i32, width: i32, height: i32) {
    update_window_state(label, |state| {
        state.main_window_rect = Some((
            PhysicalPosition::new(x, y),
            PhysicalSize::new(width.max(0) as u32, height.max(0) as u32),
        ));
    });
}

pub fn set_expected_dock_rect(label: &str, x: i32, y: i32, width: i32, height: i32) {
    update_window_state(label, |state| {
        state.dock_window_rect = Some((
            PhysicalPosition::new(x, y),
            PhysicalSize::new(width.max(0) as u32, height.max(0) as u32),
        ));
    });
}

pub fn window_state_labels() -> Vec<String> {
    let guard = window_states()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.keys().cloned().collect()
}

/// Drops any HUD hover grace after the HUD layout changes, so a hover that no
/// longer applies ends on the next cursor frame rather than 500 ms later.
pub fn reset_all_hud_expiries() {
    let mut guard = window_states()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for state in guard.values_mut() {
        state.volume_expiry_ms = 0;
        state.brightness_expiry_ms = 0;
    }
}

/// Fullscreen foreground state per monitor id. A fullscreen app on one display
/// must not hide Bloom on another.
static FULLSCREEN_MONITORS: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();

fn fullscreen_monitors() -> &'static Mutex<HashMap<String, bool>> {
    FULLSCREEN_MONITORS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn set_monitor_fullscreen(monitor_id: &str, fullscreen: bool) {
    if let Ok(mut guard) = fullscreen_monitors().lock() {
        guard.insert(monitor_id.to_string(), fullscreen);
    }
}

pub fn is_monitor_fullscreen(monitor_id: &str) -> bool {
    fullscreen_monitors()
        .lock()
        .ok()
        .and_then(|guard| guard.get(monitor_id).copied())
        .unwrap_or(false)
}

pub fn clear_monitor_fullscreen() {
    if let Ok(mut guard) = fullscreen_monitors().lock() {
        guard.clear();
    }
}

pub static DOCK_START_PRESS_MS: AtomicU64 = AtomicU64::new(0);
/// Foreground window before the Add App popup activated a dock, restored when
/// the popup closes without another app taking focus.
pub static DOCK_PREVIOUS_FOREGROUND: AtomicIsize = AtomicIsize::new(0);
/// True while a dock window's Add App popup needs keyboard input.
pub static DOCK_KEYBOARD_FOCUS: AtomicBool = AtomicBool::new(false);
/// HWND of the dock window that currently owns keyboard focus.
pub static DOCK_KEYBOARD_HWND: AtomicIsize = AtomicIsize::new(0);
pub static ICON_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

/// WebView2 device pixel ratios reported by each window. They include Windows
/// text scaling, unlike `Window::scale_factor`, so CSS-pixel rectangles must be
/// converted to physical pixels with these ratios.
static WEBVIEW_SCALES: OnceLock<Mutex<HashMap<String, f64>>> = OnceLock::new();

/// Stores the webview ratio for `label`, returning true when it changed.
pub fn store_webview_scale(label: &str, scale: Option<f64>) -> bool {
    let Some(scale) = scale.filter(|s| s.is_finite() && *s > 0.0) else {
        return false;
    };
    let scale = scale.clamp(0.5, 8.0);
    if let Ok(mut scales) = WEBVIEW_SCALES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
    {
        let changed = scales.get(label).copied() != Some(scale);
        scales.insert(label.to_string(), scale);
        changed
    } else {
        false
    }
}

/// The ratio reported by `label`, or `fallback` before the window reports one.
pub fn webview_scale(label: &str, fallback: f64) -> f64 {
    WEBVIEW_SCALES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .ok()
        .and_then(|scales| scales.get(label).copied())
        .unwrap_or(fallback)
}

/// Removes the cached ratio when a window is destroyed.
pub fn remove_webview_scale(label: &str) {
    if let Ok(mut scales) = WEBVIEW_SCALES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
    {
        scales.remove(label);
    }
}

pub static INSTALLED_APPS_CACHE: OnceLock<Mutex<Vec<AppInfo>>> = OnceLock::new();
pub static IS_SCANNING: AtomicBool = AtomicBool::new(false);

pub static BRIGHTNESS_SENDER: OnceLock<Sender<u32>> = OnceLock::new();
pub static CURRENT_BRIGHTNESS: AtomicU32 = AtomicU32::new(50);
pub static CURRENT_VOLUME: AtomicU32 = AtomicU32::new(50);
pub static LAST_BRIGHTNESS_CHANGE: AtomicU64 = AtomicU64::new(0);
pub static ANY_MEDIA_PLAYING: AtomicBool = AtomicBool::new(false);
/// Source AppUserModelID of the media session Bloom currently displays, set by
/// the media worker. `open_media_source_app` targets exactly this session.
pub static SELECTED_MEDIA_SOURCE: Mutex<Option<String>> = Mutex::new(None);
// Whether the Start menu was open when the left button last went down,
// recorded by the mouse hook before Start can react to the press.
pub static START_OPEN_AT_PRESS: AtomicBool = AtomicBool::new(false);
pub static OVERLAY_IN_SPLASH: AtomicBool = AtomicBool::new(false);
pub static ONBOARDING_ACTIVE: AtomicBool = AtomicBool::new(false);

pub static SINGLE_INSTANCE_MUTEX_HANDLE: OnceLock<isize> = OnceLock::new();
pub static SINGLE_INSTANCE_EVENT_HANDLE: OnceLock<isize> = OnceLock::new();

pub fn close_single_instance_handles() {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Foundation::HANDLE;
    if let Some(&h) = SINGLE_INSTANCE_MUTEX_HANDLE.get() {
        if h != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(h as *mut _));
            }
        }
    }
    if let Some(&h) = SINGLE_INSTANCE_EVENT_HANDLE.get() {
        if h != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(h as *mut _));
            }
        }
    }
}

pub static DISPLAY_MONITOR_HANDLE: OnceLock<AppHandle> = OnceLock::new();
pub static LAST_DISPLAY_CHANGE_MS: Mutex<i64> = Mutex::new(0);

/// Process executable path → friendly display name (version-info
/// `FileDescription`). Cached because the mixer polls sessions every 2s and
/// reading version info hits the filesystem.
pub static PROCESS_NAME_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

pub static THUMBNAIL_CACHE: OnceLock<Mutex<HashMap<isize, (String, i64)>>> = OnceLock::new();
pub static FOCUS_TIMESTAMPS: OnceLock<Mutex<HashMap<isize, i64>>> = OnceLock::new();
pub static SETTINGS_CACHE: OnceLock<Mutex<HashMap<String, serde_json::Value>>> = OnceLock::new();
/// Serialize read/modify/write settings commands from all webviews.
pub static SETTINGS_FILE_LOCK: Mutex<()> = Mutex::new(());
pub static PINNED_FILE_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview_scale_uses_the_reported_value_and_ignores_invalid_ones() {
        store_webview_scale("test-webview", Some(1.425));
        assert_eq!(webview_scale("test-webview", 1.0), 1.425);
        store_webview_scale("test-webview", Some(f64::NAN));
        store_webview_scale("test-webview", Some(0.0));
        assert_eq!(webview_scale("test-webview", 1.0), 1.425);
        assert_eq!(webview_scale("test-missing", 1.25), 1.25);
    }

    #[test]
    fn webview_scale_clamps_absurd_ratios() {
        store_webview_scale("test-clamp-high", Some(99.0));
        assert_eq!(webview_scale("test-clamp-high", 1.0), 8.0);
        store_webview_scale("test-clamp-low", Some(0.01));
        assert_eq!(webview_scale("test-clamp-low", 1.0), 0.5);
    }

    #[test]
    fn store_webview_scale_reports_only_actual_changes() {
        assert!(store_webview_scale("test-changed", Some(1.25)));
        assert!(!store_webview_scale("test-changed", Some(1.25)));
        assert!(store_webview_scale("test-changed", Some(1.5)));
    }

    #[test]
    fn window_state_defaults_are_ready_to_report() {
        let state = WindowUiState::default();
        assert_eq!(state.dock_overlap, -1);
        assert_eq!(state.notch_overlap, -1);
        assert_eq!(state.last_main_ignore, -1);
        assert_eq!(state.volume_edge_hover, -1);
        assert!(state.notch_visible);
    }

    #[test]
    fn window_state_is_keyed_by_label() {
        update_window_state("test-state-a", |s| s.dock_overlap = 1);
        update_window_state("test-state-b", |s| s.dock_overlap = 0);
        assert_eq!(window_state("test-state-a").dock_overlap, 1);
        assert_eq!(window_state("test-state-b").dock_overlap, 0);
        remove_window_state("test-state-a");
        assert_eq!(window_state("test-state-a").dock_overlap, -1);
        remove_window_state("test-state-b");
    }

    #[test]
    fn fullscreen_state_is_per_monitor() {
        set_monitor_fullscreen("test-mon-a", true);
        set_monitor_fullscreen("test-mon-b", false);
        assert!(is_monitor_fullscreen("test-mon-a"));
        assert!(!is_monitor_fullscreen("test-mon-b"));
        assert!(!is_monitor_fullscreen("test-mon-missing"));
        set_monitor_fullscreen("test-mon-a", false);
        clear_monitor_fullscreen();
    }
}
