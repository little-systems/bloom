//! Multi-monitor window orchestration.
//!
//! Bloom keeps one notch window per selected display, one dock window per
//! selected display, and one full-screen overlay window per display. Windows
//! are bound to a stable display id (the Windows device name, e.g.
//! `\\.\DISPLAY1`). The base windows from `tauri.conf.json` keep the labels
//! `main`, `dock` and `overlay`; additional displays get `main-2`, `dock-2`,
//! `overlay-2`, and so on.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent,
};

use crate::state::{
    main_appbar_registrations, remove_webview_scale, remove_window_state, reset_all_hud_expiries,
    webview_scale, with_window_state, WindowUiState, DOCK_ACTIVE, NOTCH_ACTIVE, SHUTTING_DOWN,
};
use crate::utils::{
    dock_enabled, get_bloom_scale, get_setting_str, re_assert_topmost, watch_layered_surface,
};

pub const NOTCH_MONITORS_KEY: &str = "bloom-notch-monitors";
pub const NOTCH_MONITOR_IDS_KEY: &str = "bloom-notch-monitor-ids";
pub const DOCK_MONITORS_KEY: &str = "bloom-dock-monitors";
pub const DOCK_MONITOR_IDS_KEY: &str = "bloom-dock-monitor-ids";
pub const DOCK_PER_MONITOR_APPS_KEY: &str = "bloom-dock-per-monitor-apps";
pub const NOTCH_MONITOR_MODES_KEY: &str = "bloom-notch-monitor-modes";
pub const DOCK_MONITOR_MODES_KEY: &str = "bloom-dock-monitor-modes";
#[allow(dead_code)]
pub const NOTCH_MEDIA_ALL_DISPLAYS_KEY: &str = "bloom-notch-media-all-displays";

const DEFAULT_MONITOR_MODE: &str = "all";
const NOTCH_WINDOW_HEIGHT_CSS: f64 = 420.0;
const DOCK_WINDOW_HEIGHT_CSS: f64 = 600.0;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MonitorInfo {
    /// Windows device name, e.g. `\\.\DISPLAY1`.
    pub id: String,
    /// Display number parsed from the device name (1-based), for labels.
    pub display_number: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_width: u32,
    pub work_height: u32,
    pub scale_factor: f64,
    pub is_primary: bool,
}

impl MonitorInfo {
    pub fn rect(&self) -> (i32, i32, i32, i32) {
        (self.x, self.y, self.width as i32, self.height as i32)
    }

    #[allow(dead_code)]
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x
            && x < self.x + self.width as i32
            && y >= self.y
            && y < self.y + self.height as i32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowRole {
    Notch,
    Dock,
    Overlay,
}

impl WindowRole {
    pub fn as_str(self) -> &'static str {
        match self {
            WindowRole::Notch => "notch",
            WindowRole::Dock => "dock",
            WindowRole::Overlay => "overlay",
        }
    }

    pub fn base_label(self) -> &'static str {
        match self {
            WindowRole::Notch => "main",
            WindowRole::Dock => "dock",
            WindowRole::Overlay => "overlay",
        }
    }
}

#[derive(Clone, Serialize)]
pub struct WindowMonitorContext {
    pub label: String,
    pub role: String,
    pub monitor: MonitorInfo,
    pub is_primary: bool,
    pub multi_monitor: bool,
    pub per_monitor_apps: bool,
}

#[tauri::command]
pub fn get_monitors(app: AppHandle) -> Vec<MonitorInfo> {
    refresh_monitor_cache(&app)
}

#[tauri::command]
pub fn get_window_monitor(app: AppHandle, window: Window) -> Option<WindowMonitorContext> {
    window_context_for_window(&app, &window)
}

#[derive(Clone, Debug)]
struct Binding {
    role: WindowRole,
    monitor_id: String,
}

static BINDINGS: OnceLock<Mutex<HashMap<String, Binding>>> = OnceLock::new();

fn bindings() -> &'static Mutex<HashMap<String, Binding>> {
    BINDINGS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn with_bindings<R>(f: impl FnOnce(&mut HashMap<String, Binding>) -> R) -> R {
    let mut guard = bindings()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&mut guard)
}

pub fn role_of_label(label: &str) -> Option<WindowRole> {
    let matches = |base: &str| {
        if label == base {
            return true;
        }
        label
            .strip_prefix(base)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|suffix| !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
    };
    if matches("main") {
        Some(WindowRole::Notch)
    } else if matches("dock") {
        Some(WindowRole::Dock)
    } else if matches("overlay") {
        Some(WindowRole::Overlay)
    } else {
        None
    }
}

pub fn is_dock_label(label: &str) -> bool {
    role_of_label(label) == Some(WindowRole::Dock)
}

pub fn is_overlay_label(label: &str) -> bool {
    role_of_label(label) == Some(WindowRole::Overlay)
}

pub fn binding_for_label(label: &str) -> Option<(WindowRole, String)> {
    with_bindings(|map| {
        map.get(label)
            .map(|binding| (binding.role, binding.monitor_id.clone()))
    })
}

fn set_binding(label: &str, role: WindowRole, monitor_id: &str) {
    with_bindings(|map| {
        map.insert(
            label.to_string(),
            Binding {
                role,
                monitor_id: monitor_id.to_string(),
            },
        );
    });
}

fn remove_binding(label: &str) {
    with_bindings(|map| {
        map.remove(label);
    });
}

/// Labels bound to `role`, base label first then numeric suffixes.
pub fn labels_for_role(role: WindowRole) -> Vec<String> {
    let mut labels: Vec<String> = with_bindings(|map| {
        map.iter()
            .filter(|(_, binding)| binding.role == role)
            .map(|(label, _)| label.clone())
            .collect()
    });
    labels.sort_by_key(|label| label_sort_key(role, label));
    labels
}

fn label_sort_key(role: WindowRole, label: &str) -> (u8, u32) {
    let base = role.base_label();
    if label == base {
        (0, 0)
    } else {
        let suffix = label
            .strip_prefix(base)
            .and_then(|rest| rest.strip_prefix('-'))
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(u32::MAX);
        (1, suffix)
    }
}

pub fn labels_for_role_with_windows(app: &AppHandle, role: WindowRole) -> Vec<String> {
    labels_for_role(role)
        .into_iter()
        .filter(|label| app.get_webview_window(label).is_some())
        .collect()
}

static MONITOR_CACHE: OnceLock<Mutex<Vec<MonitorInfo>>> = OnceLock::new();

fn monitor_cache() -> &'static Mutex<Vec<MonitorInfo>> {
    MONITOR_CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn cached_monitors() -> Vec<MonitorInfo> {
    monitor_cache()
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

fn set_monitor_cache(monitors: Vec<MonitorInfo>) {
    if let Ok(mut guard) = monitor_cache().lock() {
        *guard = monitors;
    }
}

fn monitor_id_matches(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

pub fn monitor_by_id(monitors: &[MonitorInfo], id: &str) -> Option<MonitorInfo> {
    monitors
        .iter()
        .find(|monitor| monitor_id_matches(&monitor.id, id))
        .cloned()
}

pub fn primary_monitor_info(monitors: &[MonitorInfo]) -> Option<MonitorInfo> {
    monitors
        .iter()
        .find(|monitor| monitor.is_primary)
        .or_else(|| monitors.first())
        .cloned()
}

fn display_number_from_id(id: &str, fallback: u32) -> u32 {
    let digits: String = id
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        fallback
    } else {
        digits
            .chars()
            .rev()
            .collect::<String>()
            .parse::<u32>()
            .unwrap_or(fallback)
    }
}

fn monitor_info_from(
    monitor: &tauri::Monitor,
    primary: Option<&tauri::Monitor>,
    fallback_number: u32,
) -> MonitorInfo {
    let pos = monitor.position();
    let size = monitor.size();
    let work = monitor.work_area();
    let id = monitor
        .name()
        .cloned()
        .unwrap_or_else(|| format!("display-{}-{}", pos.x, pos.y));
    let is_primary = match primary {
        Some(primary) => match (primary.name(), monitor.name()) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => {
                primary.position() == monitor.position()
                    && primary.size() == monitor.size()
                    && primary.scale_factor() == monitor.scale_factor()
            }
        },
        None => false,
    };
    MonitorInfo {
        display_number: display_number_from_id(&id, fallback_number),
        id,
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
        work_x: work.position.x,
        work_y: work.position.y,
        work_width: work.size.width,
        work_height: work.size.height,
        scale_factor: monitor.scale_factor(),
        is_primary,
    }
}

/// Current monitors, sorted by display number/position (deterministic order).
pub fn list_monitors(app: &AppHandle) -> Vec<MonitorInfo> {
    let primary = app.primary_monitor().ok().flatten();
    let available = app.available_monitors().unwrap_or_default();
    let mut monitors: Vec<MonitorInfo> = available
        .iter()
        .enumerate()
        .map(|(index, monitor)| monitor_info_from(monitor, primary.as_ref(), index as u32 + 1))
        .collect();
    monitors.sort_by_key(|monitor| {
        (
            monitor.display_number,
            monitor.x,
            monitor.y,
            monitor.id.to_lowercase(),
        )
    });
    monitors
}

/// Reads monitors from the OS and refreshes the cache used by hot paths.
pub fn refresh_monitor_cache(app: &AppHandle) -> Vec<MonitorInfo> {
    let monitors = list_monitors(app);
    if !monitors.is_empty() {
        set_monitor_cache(monitors.clone());
    }
    monitors
}

pub fn parse_monitor_ids(value: Option<&str>) -> Vec<String> {
    let Some(value) = value else {
        return Vec::new();
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut ids: Vec<String> = if let Ok(parsed) = serde_json::from_str::<Vec<String>>(trimmed) {
        parsed
    } else {
        trimmed.split(',').map(|s| s.to_string()).collect()
    }
    .into_iter()
    .map(|id| id.trim().to_string())
    .filter(|id| !id.is_empty())
    .collect();
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(id.to_ascii_lowercase()));
    ids
}

/// Pure selection rule, so it can be unit tested without Windows monitors.
pub fn select_monitor_ids(
    monitors: &[MonitorInfo],
    mode: &str,
    selected_ids: &[String],
) -> Vec<String> {
    if monitors.is_empty() {
        return Vec::new();
    }
    match mode {
        "primary" => primary_monitor_info(monitors)
            .map(|monitor| vec![monitor.id])
            .unwrap_or_default(),
        "selected" => {
            let chosen: Vec<String> = monitors
                .iter()
                .filter(|monitor| {
                    selected_ids
                        .iter()
                        .any(|id| monitor_id_matches(&monitor.id, id))
                })
                .map(|monitor| monitor.id.clone())
                .collect();
            if chosen.is_empty() {
                primary_monitor_info(monitors)
                    .map(|monitor| vec![monitor.id])
                    .unwrap_or_default()
            } else {
                chosen
            }
        }
        _ => monitors.iter().map(|monitor| monitor.id.clone()).collect(),
    }
}

fn monitor_mode_key(role: WindowRole) -> &'static str {
    match role {
        WindowRole::Notch => NOTCH_MONITORS_KEY,
        WindowRole::Dock => DOCK_MONITORS_KEY,
        WindowRole::Overlay => NOTCH_MONITORS_KEY,
    }
}

fn monitor_ids_key(role: WindowRole) -> &'static str {
    match role {
        WindowRole::Notch => NOTCH_MONITOR_IDS_KEY,
        WindowRole::Dock => DOCK_MONITOR_IDS_KEY,
        WindowRole::Overlay => NOTCH_MONITOR_IDS_KEY,
    }
}

pub fn monitor_selection(
    app: &AppHandle,
    role: WindowRole,
    monitors: &[MonitorInfo],
) -> Vec<MonitorInfo> {
    if role == WindowRole::Overlay {
        return monitors.to_vec();
    }
    let mode = get_setting_str(app, monitor_mode_key(role))
        .unwrap_or_else(|| DEFAULT_MONITOR_MODE.to_string());
    let ids = parse_monitor_ids(get_setting_str(app, monitor_ids_key(role)).as_deref());
    let selected = select_monitor_ids(monitors, &mode, &ids);
    selected
        .into_iter()
        .filter_map(|id| monitor_by_id(monitors, &id))
        .collect()
}

pub fn dock_apps_per_monitor(app: &AppHandle) -> bool {
    get_setting_str(app, DOCK_PER_MONITOR_APPS_KEY).as_deref() != Some("false")
}

fn parse_behavior_mode(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "fixed" => Some("fixed"),
        "smart" | "auto-hide" => Some("smart"),
        "peek" => Some("peek"),
        _ => None,
    }
}

/// A valid window behavior mode, falling back to `default` when missing or unknown.
pub fn normalize_behavior_mode(value: Option<&str>, default: &str) -> String {
    let mode = value
        .and_then(parse_behavior_mode)
        .or_else(|| parse_behavior_mode(default))
        .unwrap_or("fixed");
    mode.to_string()
}

/// Per-display mode overrides stored as a JSON object keyed by display id.
pub fn parse_monitor_modes(value: Option<&str>) -> HashMap<String, String> {
    let mut modes = HashMap::new();
    let Some(trimmed) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return modes;
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(trimmed)
    else {
        return modes;
    };
    for (id, raw) in map {
        let id = id.trim();
        let Some(mode) = raw.as_str().and_then(parse_behavior_mode) else {
            continue;
        };
        if !id.is_empty() {
            modes.insert(id.to_ascii_lowercase(), mode.to_string());
        }
    }
    modes
}

pub fn resolve_behavior_mode(
    default_mode: &str,
    overrides: &HashMap<String, String>,
    monitor_id: &str,
) -> String {
    let default = normalize_behavior_mode(Some(default_mode), default_mode);
    overrides
        .get(&monitor_id.trim().to_ascii_lowercase())
        .cloned()
        .unwrap_or(default)
}

pub fn notch_default_mode(app: &AppHandle) -> String {
    let raw = get_setting_str(app, "bloom-notch-mode");
    normalize_behavior_mode(raw.as_deref(), "fixed")
}

pub fn dock_default_mode(app: &AppHandle, default_override: Option<&str>) -> String {
    let raw = get_setting_str(app, "bloom-dock-mode");
    normalize_behavior_mode(raw.as_deref().or(default_override), "smart")
}

pub fn notch_mode_for_monitor(app: &AppHandle, monitor_id: &str) -> String {
    let default = notch_default_mode(app);
    let raw = get_setting_str(app, NOTCH_MONITOR_MODES_KEY);
    let overrides = parse_monitor_modes(raw.as_deref());
    resolve_behavior_mode(&default, &overrides, monitor_id)
}

pub fn dock_mode_for_monitor(
    app: &AppHandle,
    monitor_id: &str,
    default_override: Option<&str>,
) -> String {
    let default = dock_default_mode(app, default_override);
    let raw = get_setting_str(app, DOCK_MONITOR_MODES_KEY);
    let overrides = parse_monitor_modes(raw.as_deref());
    resolve_behavior_mode(&default, &overrides, monitor_id)
}

pub fn notch_mode_for_label(app: &AppHandle, label: &str) -> String {
    match binding_for_label(label) {
        Some((_, monitor_id)) => notch_mode_for_monitor(app, &monitor_id),
        None => notch_default_mode(app),
    }
}

pub fn dock_mode_for_label(app: &AppHandle, label: &str, default_override: Option<&str>) -> String {
    match binding_for_label(label) {
        Some((_, monitor_id)) => dock_mode_for_monitor(app, &monitor_id, default_override),
        None => dock_default_mode(app, default_override),
    }
}

/// Physical window height for a notch at the given bloom scale and effective
/// (WebView DPR or monitor DPI) scale.
pub fn notch_window_height(bloom_scale: f64, effective_scale: f64) -> u32 {
    ((NOTCH_WINDOW_HEIGHT_CSS * bloom_scale * effective_scale).round()).max(1.0) as u32
}

/// Physical window height for a dock at its effective scale. The dock content is
/// anchored to the bottom of this window. The dock scales its content with
/// WebView2 page zoom (`setZoom(bloom-scale)`), so its reported DPR already
/// includes `bloom-scale`; before the first report, the fallback below applies it.
pub fn dock_window_height(effective_scale: f64) -> u32 {
    ((DOCK_WINDOW_HEIGHT_CSS * effective_scale).round()).max(1.0) as u32
}

fn effective_scale(label: &str, monitor: &MonitorInfo) -> f64 {
    webview_scale(label, monitor.scale_factor)
}

/// The dock's CSS-pixel-to-physical ratio. The dock applies `bloom-scale` via
/// WebView page zoom, which is included in the reported `devicePixelRatio`
/// (along with display and text scaling), so only the unreported fallback
/// multiplies it in here.
pub fn dock_effective_scale(label: &str, monitor: &MonitorInfo, bloom_scale: f64) -> f64 {
    webview_scale(label, monitor.scale_factor * bloom_scale)
}

pub fn monitor_for_label(app: &AppHandle, label: &str) -> Option<MonitorInfo> {
    let (_, monitor_id) = binding_for_label(label)?;
    let cached = cached_monitors();
    if let Some(monitor) = monitor_by_id(&cached, &monitor_id) {
        return Some(monitor);
    }
    refresh_monitor_cache(app)
        .into_iter()
        .find(|monitor| monitor_id_matches(&monitor.id, &monitor_id))
}

pub fn label_for_role_monitor(
    app: &AppHandle,
    role: WindowRole,
    monitor_id: &str,
) -> Option<String> {
    labels_for_role(role).into_iter().find(|label| {
        binding_for_label(label).is_some_and(|(_, id)| monitor_id_matches(&id, monitor_id))
            && app.get_webview_window(label).is_some()
    })
}

pub fn primary_role_label(app: &AppHandle, role: WindowRole) -> Option<String> {
    let monitors = cached_monitors();
    let labels = labels_for_role_with_windows(app, role);
    if let Some(primary) = primary_monitor_info(&monitors) {
        if let Some(label) = labels.iter().find(|label| {
            binding_for_label(label).is_some_and(|(_, id)| monitor_id_matches(&id, &primary.id))
        }) {
            return Some(label.clone());
        }
    }
    if let Some(base) = labels
        .iter()
        .find(|label| label.as_str() == role.base_label())
    {
        return Some(base.clone());
    }
    labels.into_iter().next()
}

unsafe fn monitor_device_from_handle(
    hmonitor: windows::Win32::Graphics::Gdi::HMONITOR,
) -> Option<String> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO, MONITORINFOEXW};
    if hmonitor.is_invalid() {
        return None;
    }
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    let ok = GetMonitorInfoW(hmonitor, &mut info.monitorInfo as *mut MONITORINFO).as_bool();
    if !ok {
        return None;
    }
    let len = info
        .szDevice
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(info.szDevice.len());
    let id = String::from_utf16_lossy(&info.szDevice[..len]);
    (!id.is_empty()).then_some(id)
}

/// Display id for a window's monitor (Windows' nearest-monitor rule).
pub fn monitor_id_for_hwnd(hwnd: isize) -> Option<String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let monitor = MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTONEAREST);
        monitor_device_from_handle(monitor)
    }
}

/// Display id for an application window. Minimized windows sit at a parking
/// coordinate, so their restore placement is used to find the display they
/// belong to instead of the nearest display to that parked point.
pub fn monitor_id_for_app_hwnd(hwnd: isize) -> Option<String> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, IsIconic, WINDOWPLACEMENT};
    unsafe {
        let handle = HWND(hwnd as *mut _);
        if IsIconic(handle).as_bool() {
            let mut placement = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(handle, &mut placement).is_ok() {
                let normal = placement.rcNormalPosition;
                let source = MonitorFromRect(&normal, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(source, &mut info).as_bool() {
                    let dx = info.rcWork.left - info.rcMonitor.left;
                    let dy = info.rcWork.top - info.rcMonitor.top;
                    let on_screen = RECT {
                        left: normal.left + dx,
                        top: normal.top + dy,
                        right: normal.right + dx,
                        bottom: normal.bottom + dy,
                    };
                    let target = MonitorFromRect(&on_screen, MONITOR_DEFAULTTONEAREST);
                    if let Some(id) = monitor_device_from_handle(target) {
                        return Some(id);
                    }
                }
            }
        }
        monitor_id_for_hwnd(hwnd)
    }
}

pub fn monitor_id_for_hwnd_handle(hwnd: windows::Win32::Foundation::HWND) -> Option<String> {
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        monitor_device_from_handle(monitor)
    }
}

pub fn monitor_id_for_rect(rect: windows::Win32::Foundation::RECT) -> Option<String> {
    use windows::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
        monitor_device_from_handle(monitor)
    }
}

pub fn monitor_id_for_point(x: i32, y: i32) -> Option<String> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        monitor_device_from_handle(monitor)
    }
}

/// True when an active Bloom dock is bound to the given display. Used to hide
/// Explorer's taskbar only on displays where Bloom's dock replaces it, leaving
/// native taskbars on displays without a dock usable.
pub fn has_dock_on_monitor(monitor_id: &str) -> bool {
    if !DOCK_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) || !dock_enabled() {
        return false;
    }
    labels_for_role(WindowRole::Dock).into_iter().any(|label| {
        binding_for_label(&label).is_some_and(|(_, id)| monitor_id_matches(&id, monitor_id))
    })
}

pub fn active_monitor_id_for_cursor() -> Option<String> {
    let mut point = windows::Win32::Foundation::POINT::default();
    if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point) }.is_err() {
        return None;
    }
    monitor_id_for_point(point.x, point.y)
}

/// The overlay window on the display under the pointer, falling back to the
/// primary display's overlay and then any overlay window.
pub fn active_overlay_label(app: &AppHandle) -> Option<String> {
    let active_monitor = active_monitor_id_for_cursor();
    if let Some(monitor_id) = active_monitor {
        if let Some(label) = label_for_role_monitor(app, WindowRole::Overlay, &monitor_id) {
            return Some(label);
        }
    }
    primary_role_label(app, WindowRole::Overlay)
}

pub fn active_dock_label(app: &AppHandle) -> Option<String> {
    let active_monitor = active_monitor_id_for_cursor();
    if let Some(monitor_id) = active_monitor {
        if let Some(label) = label_for_role_monitor(app, WindowRole::Dock, &monitor_id) {
            return Some(label);
        }
    }
    primary_role_label(app, WindowRole::Dock)
}

pub fn window_context_for_label(
    app: &AppHandle,
    label: &str,
    role: Option<WindowRole>,
) -> Option<WindowMonitorContext> {
    let role = role.or_else(|| role_of_label(label))?;
    let mut monitors = cached_monitors();
    if monitors.is_empty() {
        monitors = refresh_monitor_cache(app);
    }
    let primary_window_monitor = app.primary_monitor().ok().flatten();
    let monitor = monitor_for_label(app, label).or_else(|| {
        app.get_webview_window(label)
            .and_then(|window| window.current_monitor().ok().flatten())
            .map(|monitor| monitor_info_from(&monitor, primary_window_monitor.as_ref(), 1))
    })?;
    Some(WindowMonitorContext {
        label: label.to_string(),
        role: role.as_str().to_string(),
        is_primary: monitor.is_primary,
        multi_monitor: monitors.len() > 1,
        per_monitor_apps: dock_apps_per_monitor(app),
        monitor,
    })
}

pub fn window_context_for_window(app: &AppHandle, window: &Window) -> Option<WindowMonitorContext> {
    window_context_for_label(app, window.label(), None)
}

pub fn emit_to_label<S: Serialize + Clone>(app: &AppHandle, label: &str, event: &str, payload: S) {
    let _ = app.emit_to(label, event, payload);
}

pub fn emit_to_monitor_role<S: Serialize + Clone>(
    app: &AppHandle,
    role: WindowRole,
    monitor_id: &str,
    event: &str,
    payload: S,
) {
    for label in labels_for_role_with_windows(app, role) {
        if binding_for_label(&label).is_some_and(|(_, id)| monitor_id_matches(&id, monitor_id)) {
            let _ = app.emit_to(label, event, payload.clone());
        }
    }
}

fn update_window_rect_cache(window: &WebviewWindow, role: WindowRole) {
    let label = window.label();
    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    with_window_state(label, |state| match role {
        WindowRole::Notch => state.main_window_rect = Some((position, size)),
        WindowRole::Dock => state.dock_window_rect = Some((position, size)),
        WindowRole::Overlay => {}
    });
}

fn set_expected_window_rect(
    label: &str,
    role: WindowRole,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) {
    let position = PhysicalPosition::new(x, y);
    let size = PhysicalSize::new(width, height);
    with_window_state(label, |state| match role {
        WindowRole::Notch => state.main_window_rect = Some((position, size)),
        WindowRole::Dock => state.dock_window_rect = Some((position, size)),
        WindowRole::Overlay => {}
    });
}

/// Applies the configured geometry for one window on its bound display.
pub fn place_window(
    app: &AppHandle,
    window: &WebviewWindow,
    role: WindowRole,
    monitor: &MonitorInfo,
) {
    let label = window.label();
    let bloom_scale = get_bloom_scale(app);
    let (x, y, width, height) = match role {
        WindowRole::Notch => {
            let scale = effective_scale(label, monitor);
            (
                monitor.x,
                monitor.y,
                monitor.width,
                notch_window_height(bloom_scale, scale).min(monitor.height),
            )
        }
        WindowRole::Dock => {
            let scale = dock_effective_scale(label, monitor, bloom_scale);
            let height = dock_window_height(scale).min(monitor.height);
            (
                monitor.x,
                monitor.y + monitor.height as i32 - height as i32,
                monitor.width,
                height,
            )
        }
        WindowRole::Overlay => (monitor.x, monitor.y, monitor.width, monitor.height),
    };
    let _ = window.set_position(PhysicalPosition::new(x, y));
    let _ = window.set_size(PhysicalSize::new(width, height));
    if role != WindowRole::Overlay {
        set_expected_window_rect(label, role, x, y, width, height);
    }
}

pub fn place_window_by_label(app: &AppHandle, label: &str) -> bool {
    let Some((role, monitor_id)) = binding_for_label(label) else {
        return false;
    };
    let Some(window) = app.get_webview_window(label) else {
        return false;
    };
    let Some(monitor) =
        monitor_by_id(&cached_monitors(), &monitor_id).or_else(|| monitor_for_label(app, label))
    else {
        return false;
    };
    place_window(app, &window, role, &monitor);
    crate::services::wake_cursor_worker();
    true
}

/// Applies the effective behavior for one dock window: fixed docks register an
/// AppBar on their display; smart/peek docks release any AppBar there.
pub fn apply_dock_window_behavior(app: &AppHandle, label: &str) {
    let Some(window) = app.get_webview_window(label) else {
        return;
    };
    if dock_mode_for_label(app, label, None) == "fixed" {
        crate::services::register_dock_appbar(window);
        return;
    }
    if let Ok(mut registrations) = crate::state::dock_appbar_registrations().lock() {
        registrations.remove(label);
    }
    if let Ok(hwnd) = window.hwnd() {
        crate::services::unregister_appbar_native(hwnd);
    }
    if place_window_by_label(app, label) {
        let _ = window.show();
        if let Ok(hwnd) = window.hwnd() {
            re_assert_topmost(hwnd);
        }
    }
}

/// Re-applies window geometry after a window reports a new WebView DPR
/// (Windows display scaling + text scaling), then refreshes its AppBar.
pub fn resync_window_after_scale(app: &AppHandle, label: &str) {
    if SHUTTING_DOWN.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Some((role, monitor_id)) = binding_for_label(label) else {
        return;
    };
    if !place_window_by_label(app, label) {
        return;
    }
    match role {
        WindowRole::Notch => {
            if NOTCH_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
                crate::services::reconcile_main_appbar(app);
            }
        }
        WindowRole::Dock => {
            if dock_enabled() && DOCK_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
                if dock_mode_for_monitor(app, &monitor_id, None) == "fixed" {
                    // The window was just resized; let Windows apply the new
                    // outer size before the AppBar reads it.
                    let app = app.clone();
                    let label = label.to_string();
                    let monitor_id = monitor_id.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        if SHUTTING_DOWN.load(std::sync::atomic::Ordering::Relaxed)
                            || !dock_enabled()
                            || dock_mode_for_monitor(&app, &monitor_id, None) != "fixed"
                        {
                            return;
                        }
                        if let Some(window) = app.get_webview_window(&label) {
                            crate::services::register_dock_appbar(window);
                        }
                    });
                } else if let Some(window) = app.get_webview_window(label) {
                    if let Ok(hwnd) = window.hwnd() {
                        re_assert_topmost(hwnd);
                    }
                }
            }
        }
        WindowRole::Overlay => {}
    }
    crate::services::wake_cursor_worker();
}

/// Debounces a geometry/AppBar refresh after a webview reports its DPR.
pub fn notify_webview_scale_changed(app: &AppHandle, label: &str) {
    let app = app.clone();
    let label = label.to_string();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(80)).await;
        if !SHUTTING_DOWN.load(std::sync::atomic::Ordering::Relaxed) {
            resync_window_after_scale(&app, &label);
        }
    });
}

fn attach_window(app: &AppHandle, window: &WebviewWindow, role: WindowRole) {
    let label = window.label().to_string();
    let win_for_events = window.clone();
    let handle = app.clone();
    let label_for_events = label.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) if role != WindowRole::Overlay => {
            update_window_rect_cache(&win_for_events, role);
            crate::services::wake_cursor_worker();
        }
        WindowEvent::ScaleFactorChanged { .. } => {
            let handle = handle.clone();
            let label = label_for_events.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(400)).await;
                if SHUTTING_DOWN.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                resync_window_after_scale(&handle, &label);
                crate::services::sync_overlays(&handle);
            });
        }
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            crate::commands::restore_taskbar_and_exit(&handle);
        }
        _ => {}
    });
}

pub fn attach_existing_window(app: &AppHandle, window: &WebviewWindow, role: WindowRole) {
    let _ = window.set_ignore_cursor_events(true);
    watch_layered_surface(window);
    crate::services::watch_webview_process(app, window);
    if let Ok(hwnd) = window.hwnd() {
        with_window_state(window.label(), |state| {
            state.hwnd = hwnd.0 as isize;
        });
    }
    update_window_rect_cache(window, role);
    attach_window(app, window, role);
}

fn ensure_initial_bindings(app: &AppHandle, monitors: &[MonitorInfo]) {
    let Some(primary) = primary_monitor_info(monitors) else {
        return;
    };
    for role in [WindowRole::Notch, WindowRole::Dock, WindowRole::Overlay] {
        let base = role.base_label();
        if app.get_webview_window(base).is_none() {
            continue;
        }
        if binding_for_label(base).is_none() {
            set_binding(base, role, &primary.id);
        }
    }
    // Drop bindings whose windows are gone (for example after a failed build).
    let stale: Vec<String> = with_bindings(|map| {
        map.iter()
            .filter(|(label, _)| app.get_webview_window(label).is_none())
            .map(|(label, _)| label.clone())
            .collect()
    });
    for label in stale {
        remove_binding(&label);
        remove_window_state(&label);
        remove_webview_scale(&label);
    }
}

fn allocate_label(app: &AppHandle, role: WindowRole) -> String {
    let base = role.base_label();
    let used: HashSet<String> = with_bindings(|map| map.keys().cloned().collect());
    let available = |label: &str| !used.contains(label) && app.get_webview_window(label).is_none();
    if available(base) {
        return base.to_string();
    }
    let mut suffix = 2u32;
    loop {
        let candidate = format!("{base}-{suffix}");
        if available(&candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

fn unregister_appbar_registrations(label: &str, hwnd: windows::Win32::Foundation::HWND) {
    let mut had_registration = false;
    if let Ok(mut map) = main_appbar_registrations().lock() {
        had_registration |= map.remove(label).is_some();
    }
    if let Ok(mut map) = crate::state::dock_appbar_registrations().lock() {
        had_registration |= map.remove(label).is_some();
    }
    let _ = had_registration;
    crate::services::unregister_appbar_native(hwnd);
}

fn destroy_window(app: &AppHandle, label: &str) {
    if let Some(window) = app.get_webview_window(label) {
        if let Ok(hwnd) = window.hwnd() {
            unregister_appbar_registrations(label, hwnd);
        }
        let _ = window.hide();
        let _ = window.destroy();
    }
    remove_binding(label);
    remove_window_state(label);
    remove_webview_scale(label);
}

fn build_window(app: &AppHandle, role: WindowRole, label: &str) -> Option<WebviewWindow> {
    let base = role.base_label();
    let template = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == base)?
        .clone();
    let mut config = template;
    config.label = label.to_string();
    config.visible = false;
    config.focus = false;
    let window = WebviewWindowBuilder::from_config(app, &config)
        .ok()?
        .build()
        .ok()?;
    let _ = window.set_ignore_cursor_events(true);
    watch_layered_surface(&window);
    crate::services::watch_webview_process(app, &window);
    Some(window)
}

fn reset_rebound_window_state(label: &str, hwnd: isize, _role: WindowRole) {
    let previous = crate::state::window_state(label);
    with_window_state(label, |state| {
        *state = WindowUiState::default();
        state.hwnd = hwnd;
        // CSS-relative geometry stays valid until the frontend re-reports it
        // on monitor-changed; keeping it avoids a hit-testing gap on rebind.
        state.dock_rect = previous.dock_rect;
        state.dock_overlap_rect = previous.dock_overlap_rect;
        state.notch_rect = previous.notch_rect;
        state.volume_mixer_rect = previous.volume_mixer_rect;
        state.notch_visible = previous.notch_visible;
    });
}

fn emit_window_context(app: &AppHandle, label: &str, role: WindowRole) {
    if let Some(context) = window_context_for_label(app, label, Some(role)) {
        emit_to_label(app, label, "monitor-changed", context);
    }
}

fn role_windows_for_reconcile(
    app: &AppHandle,
    role: WindowRole,
    monitors: &[MonitorInfo],
) -> Vec<String> {
    let mut existing: Vec<String> = labels_for_role(role)
        .into_iter()
        .filter(|label| app.get_webview_window(label).is_some())
        .collect();
    let base = role.base_label();
    if app.get_webview_window(base).is_some() && !existing.iter().any(|label| label == base) {
        if let Some(primary) = primary_monitor_info(monitors) {
            set_binding(base, role, &primary.id);
        }
        existing.push(base.to_string());
    }
    existing.sort_by_key(|label| label_sort_key(role, label));
    existing
}

fn reconcile_role(
    app: &AppHandle,
    role: WindowRole,
    desired: &[MonitorInfo],
    monitors: &[MonitorInfo],
    new_windows: &mut Vec<String>,
    rebound_windows: &mut Vec<String>,
) {
    let existing = role_windows_for_reconcile(app, role, monitors);

    // Dock disabled: keep the base window hidden for reuse, destroy extras.
    if role == WindowRole::Dock && !dock_enabled() {
        for label in existing {
            if let Some(window) = app.get_webview_window(&label) {
                if let Ok(hwnd) = window.hwnd() {
                    unregister_appbar_registrations(&label, hwnd);
                }
                let _ = window.hide();
            }
            if label == role.base_label() {
                if let Some(primary) = primary_monitor_info(monitors) {
                    let current = binding_for_label(&label).map(|(_, id)| id);
                    if current.is_none() {
                        set_binding(&label, role, &primary.id);
                    }
                }
            } else {
                destroy_window(app, &label);
            }
        }
        return;
    }

    let desired_by_id: HashMap<String, &MonitorInfo> = desired
        .iter()
        .map(|monitor| (monitor.id.to_ascii_lowercase(), monitor))
        .collect();
    let base = role.base_label();
    let base_exists = existing.iter().any(|label| label == base);

    // label -> monitor id for windows we keep/assign.
    let mut assigned: HashMap<String, String> = HashMap::new();
    let mut covered: HashSet<String> = HashSet::new();

    if base_exists && !desired.is_empty() {
        let current = binding_for_label(base).map(|(_, id)| id);
        let monitor_id = current
            .filter(|id| desired_by_id.contains_key(&id.to_ascii_lowercase()))
            .unwrap_or_else(|| desired[0].id.clone());
        covered.insert(monitor_id.to_ascii_lowercase());
        assigned.insert(base.to_string(), monitor_id);
    }

    let mut others: Vec<String> = existing
        .iter()
        .filter(|label| *label != base)
        .cloned()
        .collect();
    // Keep windows already on a desired display.
    for label in others.clone() {
        let Some((_, current_id)) = binding_for_label(&label) else {
            continue;
        };
        let key = current_id.to_ascii_lowercase();
        if desired_by_id.contains_key(&key) && !covered.contains(&key) {
            covered.insert(key);
            assigned.insert(label, current_id);
        }
    }
    let mut reusable: Vec<String> = others
        .drain(..)
        .filter(|label| !assigned.contains_key(label))
        .collect();
    // Present remaining existing windows on missing desired displays.
    for monitor in desired {
        let key = monitor.id.to_ascii_lowercase();
        if covered.contains(&key) {
            continue;
        }
        if let Some(label) = reusable.pop() {
            covered.insert(key);
            assigned.insert(label, monitor.id.clone());
        }
    }
    // Destroy extra windows beyond the desired count (base is always assigned
    // when a desired display exists).
    for label in reusable {
        destroy_window(app, &label);
    }

    // Apply bindings and geometry to assigned existing windows.
    for (label, monitor_id) in assigned.clone() {
        let Some(monitor) = desired_by_id
            .get(&monitor_id.to_ascii_lowercase())
            .copied()
            .cloned()
            .or_else(|| monitor_by_id(monitors, &monitor_id))
        else {
            continue;
        };
        let Some(window) = app.get_webview_window(&label) else {
            continue;
        };
        let previous_binding = binding_for_label(&label).map(|(_, id)| id);
        let changed = previous_binding
            .as_deref()
            .is_none_or(|old| !monitor_id_matches(old, &monitor.id));
        let hwnd = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
        if changed {
            set_binding(&label, role, &monitor.id);
            reset_rebound_window_state(&label, hwnd, role);
            rebound_windows.push(label.clone());
        } else {
            with_window_state(&label, |state| state.hwnd = hwnd);
            set_binding(&label, role, &monitor.id);
        }
        place_window(app, &window, role, &monitor);
        match role {
            WindowRole::Notch => {
                if NOTCH_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = window.show();
                    if let Ok(hwnd) = window.hwnd() {
                        re_assert_topmost(hwnd);
                    }
                }
            }
            WindowRole::Dock => {
                if DOCK_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) && dock_enabled() {
                    let _ = window.show();
                    if let Ok(hwnd) = window.hwnd() {
                        re_assert_topmost(hwnd);
                    }
                }
            }
            WindowRole::Overlay => {}
        }
        if changed {
            emit_window_context(app, &label, role);
        }
    }

    // Create windows for desired displays that still have none.
    let mut assigned_mids: HashSet<String> = assigned
        .iter()
        .filter(|(label, _)| app.get_webview_window(label).is_some())
        .map(|(_, id)| id.to_ascii_lowercase())
        .collect();
    for monitor in desired {
        let key = monitor.id.to_ascii_lowercase();
        if assigned_mids.contains(&key) {
            continue;
        }
        let label = allocate_label(app, role);
        let Some(window) = build_window(app, role, &label) else {
            crate::diagnostics::record(
                "monitor_window_create_failed",
                &format!(
                    "role={} label={} monitor={}",
                    role.as_str(),
                    label,
                    monitor.id
                ),
            );
            continue;
        };
        let hwnd = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
        set_binding(&label, role, &monitor.id);
        reset_rebound_window_state(&label, hwnd, role);
        attach_window(app, &window, role);
        // Window position/size only takes effect after the first show on
        // Windows; show once hidden, then place, then show if it should be up.
        let _ = window.show();
        let _ = window.hide();
        place_window(app, &window, role, monitor);
        match role {
            WindowRole::Notch => {
                if NOTCH_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = window.show();
                    if let Ok(hwnd) = window.hwnd() {
                        re_assert_topmost(hwnd);
                    }
                }
            }
            WindowRole::Dock => {
                if DOCK_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) && dock_enabled() {
                    let _ = window.show();
                    if let Ok(hwnd) = window.hwnd() {
                        re_assert_topmost(hwnd);
                    }
                }
            }
            WindowRole::Overlay => {}
        }
        assigned_mids.insert(key);
        new_windows.push(label.clone());
        emit_window_context(app, &label, role);
    }
}

static RECONCILE_LOCK: Mutex<()> = Mutex::new(());
static LAST_MONITOR_SIGNATURE: OnceLock<Mutex<String>> = OnceLock::new();

/// Creates, removes, rebinds and repositions every monitor-bound window to
/// match the current display topology and monitor selection settings.
pub fn reconcile_monitor_windows(app: &AppHandle) {
    if SHUTTING_DOWN.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let _guard = RECONCILE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let monitors = refresh_monitor_cache(app);
    if monitors.is_empty() {
        return;
    }
    ensure_initial_bindings(app, &monitors);

    let notch_monitors = monitor_selection(app, WindowRole::Notch, &monitors);
    let dock_monitors = monitor_selection(app, WindowRole::Dock, &monitors);

    let mut new_windows = Vec::new();
    let mut rebound_windows = Vec::new();
    reconcile_role(
        app,
        WindowRole::Notch,
        &notch_monitors,
        &monitors,
        &mut new_windows,
        &mut rebound_windows,
    );
    reconcile_role(
        app,
        WindowRole::Dock,
        &dock_monitors,
        &monitors,
        &mut new_windows,
        &mut rebound_windows,
    );
    reconcile_role(
        app,
        WindowRole::Overlay,
        &monitors,
        &monitors,
        &mut new_windows,
        &mut rebound_windows,
    );

    // Hide Explorer's taskbar on displays where Bloom's dock is active before
    // registering dock AppBars, so ABM_QUERYPOS/SETPOS reserve space against the
    // freed work area on each of those displays. Displays without a dock keep
    // their native taskbar.
    if dock_enabled()
        && DOCK_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
        && crate::utils::set_taskbar_visibility(false, false)
    {
        crate::state::NATIVE_TASKBAR_HIDDEN.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // Refresh AppBars and per-display overlay geometry. Before the display
    // monitor service is running (initial setup), the frontend applies the
    // stored modes through change_notch_mode/init_dock and registers AppBars.
    if crate::state::DISPLAY_MONITOR_HANDLE.get().is_some() {
        crate::services::reconcile_main_appbar(app);
        if dock_enabled() && DOCK_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
            for label in labels_for_role_with_windows(app, WindowRole::Dock) {
                apply_dock_window_behavior(app, &label);
            }
        }
    }
    crate::services::sync_overlays(app);
    crate::services::wake_cursor_worker();

    // Notify settings/UI when the topology itself changed.
    let signature = monitors
        .iter()
        .map(|monitor| {
            format!(
                "{}:{}:{}:{}:{}:{}:{}",
                monitor.id,
                monitor.x,
                monitor.y,
                monitor.width,
                monitor.height,
                monitor.scale_factor,
                monitor.is_primary
            )
        })
        .collect::<Vec<_>>()
        .join("|");
    let changed = {
        let last = LAST_MONITOR_SIGNATURE.get_or_init(|| Mutex::new(String::new()));
        let mut guard = last.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let changed = *guard != signature;
        *guard = signature;
        changed
    };
    if changed {
        let _ = app.emit("monitors-changed", &monitors);
        for role in [WindowRole::Notch, WindowRole::Dock, WindowRole::Overlay] {
            for label in labels_for_role_with_windows(app, role) {
                emit_window_context(app, &label, role);
            }
        }
    }
}

/// Schedules a reconcile off the caller (commands, settings watcher, display
/// events) so rapid setting writes coalesce onto the latest state.
pub fn request_reconcile(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        if SHUTTING_DOWN.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let handle = app.clone();
        let _ =
            tauri::async_runtime::spawn_blocking(move || reconcile_monitor_windows(&handle)).await;
    });
}

/// Called on setup after the base windows exist: binds them and builds any
/// windows the saved monitor selection needs on other displays.
pub fn initialize_monitor_windows(app: &AppHandle) {
    crate::state::clear_monitor_fullscreen();
    reconcile_monitor_windows(app);
    // Drop any HUD hover state from a previous topology.
    reset_all_hud_expiries();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(id: &str, number: u32, x: i32, primary: bool, scale: f64) -> MonitorInfo {
        MonitorInfo {
            id: id.to_string(),
            display_number: number,
            x,
            y: 0,
            width: 1920,
            height: 1080,
            work_x: x,
            work_y: 0,
            work_width: 1920,
            work_height: 1080,
            scale_factor: scale,
            is_primary: primary,
        }
    }

    #[test]
    fn recognizes_window_role_labels() {
        assert_eq!(role_of_label("main"), Some(WindowRole::Notch));
        assert_eq!(role_of_label("main-2"), Some(WindowRole::Notch));
        assert_eq!(role_of_label("dock-12"), Some(WindowRole::Dock));
        assert_eq!(role_of_label("overlay-3"), Some(WindowRole::Overlay));
        assert_eq!(role_of_label("settings"), None);
        assert_eq!(role_of_label("main-"), None);
        assert_eq!(role_of_label("main-x"), None);
    }

    #[test]
    fn parses_json_and_comma_monitor_ids() {
        assert_eq!(
            parse_monitor_ids(Some(r#"["\\\\.\\DISPLAY1","\\\\.\\DISPLAY2"]"#)),
            vec![r"\\.\DISPLAY1".to_string(), r"\\.\DISPLAY2".to_string()]
        );
        assert_eq!(
            parse_monitor_ids(Some(r"\\.\DISPLAY1, \\.\DISPLAY2")),
            vec![r"\\.\DISPLAY1".to_string(), r"\\.\DISPLAY2".to_string()]
        );
        assert_eq!(parse_monitor_ids(Some("")), Vec::<String>::new());
        assert_eq!(parse_monitor_ids(None), Vec::<String>::new());
    }

    #[test]
    fn selection_modes_pick_all_primary_or_selected_with_fallback() {
        let monitors = vec![
            monitor(r"\\.\DISPLAY1", 1, 0, true, 1.5),
            monitor(r"\\.\DISPLAY2", 2, 1920, false, 1.0),
        ];
        assert_eq!(
            select_monitor_ids(&monitors, "all", &[]),
            vec![r"\\.\DISPLAY1".to_string(), r"\\.\DISPLAY2".to_string()]
        );
        assert_eq!(
            select_monitor_ids(&monitors, "primary", &[]),
            vec![r"\\.\DISPLAY1".to_string()]
        );
        assert_eq!(
            select_monitor_ids(&monitors, "selected", &[r"\\.\DISPLAY2".to_string()]),
            vec![r"\\.\DISPLAY2".to_string()]
        );
        // Unknown / disconnected selections fall back to the primary display.
        assert_eq!(
            select_monitor_ids(&monitors, "selected", &[r"\\.\DISPLAY9".to_string()]),
            vec![r"\\.\DISPLAY1".to_string()]
        );
        // Case-insensitive matching.
        assert_eq!(
            select_monitor_ids(&monitors, "selected", &[r"\\.\display2".to_string()]),
            vec![r"\\.\DISPLAY2".to_string()]
        );
        // Invalid modes mean all.
        assert_eq!(select_monitor_ids(&monitors, "weird", &[]).len(), 2);
        assert!(select_monitor_ids(&[], "all", &[]).is_empty());
    }

    #[test]
    fn per_display_behavior_overrides_parse_and_resolve() {
        let overrides = parse_monitor_modes(Some(
            r#"{"\\\\.\\DISPLAY1":"fixed","\\\\.\\DISPLAY2":"auto-hide","\\\\.\\DISPLAY3":"bogus","\\\\.\\DISPLAY4":4}"#,
        ));
        assert_eq!(
            resolve_behavior_mode("smart", &overrides, r"\\.\DISPLAY1"),
            "fixed"
        );
        assert_eq!(
            resolve_behavior_mode("smart", &overrides, r"\\.\display2"),
            "smart"
        );
        assert_eq!(
            resolve_behavior_mode("smart", &overrides, r"\\.\DISPLAY3"),
            "smart"
        );
        assert_eq!(
            resolve_behavior_mode("peek", &overrides, r"\\.\DISPLAY9"),
            "peek"
        );
        assert!(parse_monitor_modes(Some("not json")).is_empty());
        assert_eq!(normalize_behavior_mode(Some("auto-hide"), "fixed"), "smart");
        assert_eq!(normalize_behavior_mode(Some("unknown"), "peek"), "peek");
    }

    #[test]
    fn window_heights_use_bloom_and_effective_scale() {
        assert_eq!(notch_window_height(1.0, 1.0), 420);
        assert_eq!(notch_window_height(1.25, 1.5), 788); // 420 * 1.25 * 1.5 = 787.5
        assert_eq!(dock_window_height(1.425), 855); // includes text scaling and page zoom
        assert!(notch_window_height(0.1, 0.1) >= 1);
    }

    #[test]
    fn monitor_contains_uses_physical_bounds() {
        let left = monitor(r"\\.\DISPLAY1", 1, 0, true, 1.0);
        let right = monitor(r"\\.\DISPLAY2", 2, 1920, false, 1.25);
        assert!(left.contains(0, 0));
        assert!(left.contains(1919, 1079));
        assert!(!left.contains(1920, 0));
        assert!(right.contains(1920, 0));
        assert!(right.contains(3839, 1079));
        assert!(!right.contains(3840, 0));
    }

    #[test]
    fn monitor_lookup_by_id_is_case_insensitive() {
        let monitors = vec![
            monitor(r"\\.\DISPLAY1", 1, 0, true, 1.0),
            monitor(r"\\.\DISPLAY2", 2, 1920, false, 1.0),
        ];
        assert_eq!(
            monitor_by_id(&monitors, r"\\.\display2").map(|m| m.display_number),
            Some(2)
        );
        assert!(monitor_by_id(&monitors, r"\\.\DISPLAY3").is_none());
        assert_eq!(primary_monitor_info(&monitors).unwrap().display_number, 1);
    }
}
