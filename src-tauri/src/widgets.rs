//! Thin Tauri glue for the native `bloom-widgets` crate.
//!
//! All platform logic (window, compositor, layout, grid/snapping, painting) lives in the standalone
//! crate under `native/crates/bloom-widgets`. This module only:
//! - starts/stops the host from `bloom-widgets-enabled`,
//! - queues user-originated layout changes to one background persistence worker,
//! - forwards relevant `settings-changed` values into the host,
//! - exposes `widgets_*` commands and `widgets-changed` / `widgets-gallery` events to React.
//!
//! Persistence never runs on the host thread or inside a `save_setting` listener: both would
//! deadlock against `commands::save_setting`'s non-reentrant command lock.
//!
//! The future all-Rust shell links `bloom-widgets` directly and deletes this module.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};

use bloom_widgets::{
    WidgetEvent, WidgetKind, WidgetLayout, WidgetSettings, WidgetSize, WidgetsHandle,
    WidgetsStatus, ENABLED_KEY, LAYOUT_KEY,
};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Listener};

static SYNC_LOCK: Mutex<()> = Mutex::new(());
static HOST: OnceLock<Mutex<Option<WidgetsHandle>>> = OnceLock::new();
static PERSIST_TX: OnceLock<Sender<WidgetLayout>> = OnceLock::new();

const RELEVANT_SETTINGS: [&str; 9] = [
    ENABLED_KEY,
    LAYOUT_KEY,
    "bloom-time-format-24h",
    "bloom-calendar-monday-first",
    "bloom-theme-mode",
    "bloom-theme-color",
    "bloom-theme-opacity",
    "bloom-theme-saturation",
    "bloom-theme-brightness",
];

fn host_slot() -> &'static Mutex<Option<WidgetsHandle>> {
    HOST.get_or_init(|| Mutex::new(None))
}

fn lock_slot() -> std::sync::MutexGuard<'static, Option<WidgetsHandle>> {
    host_slot().lock().unwrap_or_else(|e| e.into_inner())
}

fn is_relevant_setting(key: &str) -> bool {
    RELEVANT_SETTINGS.contains(&key)
}

fn widgets_enabled(app: &AppHandle) -> bool {
    crate::utils::get_setting_str(app, ENABLED_KEY).as_deref() == Some("true")
}

fn widget_settings() -> WidgetSettings {
    let mut values: HashMap<String, String> = HashMap::new();
    if let Some(cache) = crate::state::SETTINGS_CACHE.get() {
        if let Ok(settings) = cache.lock() {
            for (key, value) in settings.iter() {
                if let Some(text) = value.as_str() {
                    values.insert(key.clone(), text.to_string());
                }
            }
        }
    }
    // Adaptive theme follows the live Windows accent, matching `src/theme.ts`.
    if values.get("bloom-theme-mode").map(String::as_str) == Some("adaptive") {
        if let Ok(accent) = crate::commands::get_system_accent_color() {
            values.insert("bloom-theme-color".to_string(), accent);
        }
    }
    WidgetSettings::from_getter(|key| values.get(key).cloned())
}

pub fn widgets_status_impl() -> WidgetsStatus {
    if let Ok(slot) = host_slot().lock() {
        if let Some(handle) = slot.as_ref() {
            return handle.status();
        }
    }
    WidgetsStatus {
        running: false,
        layout: WidgetLayout::empty(),
        gallery_open: false,
    }
}

fn emit_widgets_changed(app: &AppHandle) {
    let _ = app.emit("widgets-changed", widgets_status_impl());
}

/// Starts the single background worker that serializes `bloom-widgets` writes. The worker uses the
/// canonical `save_setting` path, so the settings cache and frontends stay in sync.
fn init_persistence(app: &AppHandle) {
    let (tx, rx) = mpsc::channel::<WidgetLayout>();
    let worker_app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("bloom-widgets-save".into())
        .spawn(move || {
            while let Ok(layout) = rx.recv() {
                if crate::state::SHUTTING_DOWN.load(Ordering::Relaxed) {
                    continue;
                }
                if let Err(error) = crate::commands::save_setting(
                    worker_app.clone(),
                    LAYOUT_KEY.to_string(),
                    Value::String(layout.to_json()),
                ) {
                    crate::diagnostics::record("widgets_save_failed", &error);
                }
                emit_widgets_changed(&worker_app);
            }
        });
    match spawned {
        Ok(_) => {
            let _ = PERSIST_TX.set(tx);
        }
        Err(error) => {
            crate::diagnostics::record("widgets_worker_failed", &error.to_string());
            eprintln!("Bloom widgets: failed to start layout save worker: {error}");
        }
    }
}

/// Queues a layout write on the background worker. Never blocks the host thread or the caller.
fn queue_layout_persist(layout: WidgetLayout) {
    if let Some(tx) = PERSIST_TX.get() {
        if tx.send(layout).is_err() {
            crate::diagnostics::record("widgets_save_queue", "layout worker disconnected");
        }
    } else {
        crate::diagnostics::record("widgets_save_queue", "layout worker unavailable");
    }
}

fn handle_host_event(app: &AppHandle, event: WidgetEvent) {
    match event {
        WidgetEvent::LayoutChanged { layout } => {
            // Off-thread persistence: the host thread must never wait on settings IO or locks.
            queue_layout_persist(layout);
        }
        WidgetEvent::GalleryChanged { open } => {
            let _ = app.emit("widgets-gallery", open);
        }
        WidgetEvent::Started { .. } | WidgetEvent::Stopped => emit_widgets_changed(app),
        WidgetEvent::Error { message } => {
            crate::diagnostics::record("widgets_error", &message);
            eprintln!("Bloom widgets: {message}");
        }
    }
}

/// Reconciles the native host with the settings cache. Serialized so simultaneous settings events
/// cannot create two hosts. Never calls `save_setting`: persistence is queued to the worker, so a
/// settings-changed listener cannot deadlock on the command lock held by its emitter.
fn sync_from_settings(app: &AppHandle) {
    let mut seed_layout: Option<WidgetLayout> = None;
    let mut stop_handle: Option<WidgetsHandle> = None;
    {
        let _guard = SYNC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if crate::state::SHUTTING_DOWN.load(Ordering::Relaxed) {
            return;
        }
        if !widgets_enabled(app) {
            stop_handle = lock_slot().take();
        } else {
            let raw_layout = crate::utils::get_setting_str(app, LAYOUT_KEY);
            let parsed = WidgetLayout::parse(raw_layout.as_deref());
            let settings = widget_settings();

            let mut slot = lock_slot();
            if let Some(handle) = slot.as_ref().filter(|handle| handle.is_running()) {
                let _ = handle.send(bloom_widgets::Command::SetSettings(settings));
                // If the key is temporarily absent (starter seed still queued), keep the running
                // host's layout instead of clearing it. An explicit empty layout is still applied.
                if raw_layout.is_some() && parsed != handle.layout() {
                    let _ = handle.send(bloom_widgets::Command::SetLayout(parsed));
                }
                drop(slot);
            } else {
                // No host yet, or a stopped handle is still stored: drop the stale handle before
                // creating a replacement. Drop the slot guard first so callbacks during start can
                // query status.
                let stale = slot.take();
                drop(slot);
                if let Some(stale) = stale {
                    stale.shutdown();
                }

                let (layout, seed) = if parsed.is_empty() {
                    (WidgetLayout::starter(), true)
                } else {
                    (parsed, false)
                };
                let config = bloom_widgets::StartConfig::new(layout, settings);
                let app_for_events = app.clone();
                match WidgetsHandle::start(config, move |event| {
                    handle_host_event(&app_for_events, event);
                }) {
                    Ok(handle) => {
                        let saved_layout = handle.layout();
                        *lock_slot() = Some(handle);
                        if seed {
                            seed_layout = Some(saved_layout);
                        }
                    }
                    Err(error) => {
                        crate::diagnostics::record("widgets_start_failed", &error);
                        eprintln!("Bloom widgets: failed to start desktop widgets: {error}");
                    }
                }
            }
        }
    }

    // Joining a stopped host and queueing starter persistence happen outside SYNC_LOCK.
    if let Some(handle) = stop_handle {
        handle.shutdown();
    }
    if let Some(layout) = seed_layout {
        queue_layout_persist(layout);
    }
    emit_widgets_changed(app);
}

fn with_host(command: impl FnOnce(&WidgetsHandle) -> Result<(), String>) -> Result<(), String> {
    let slot = lock_slot();
    let Some(handle) = slot.as_ref() else {
        return Err("Desktop widgets are off".into());
    };
    command(handle)
}

pub fn init(app: &AppHandle) {
    init_persistence(app);
    {
        let app_handle = app.clone();
        app.listen("settings-changed", move |event| {
            let key = serde_json::from_str::<Value>(event.payload())
                .ok()
                .and_then(|value| value.get("key").and_then(Value::as_str).map(str::to_string));
            if key.as_deref().is_some_and(is_relevant_setting) {
                sync_from_settings(&app_handle);
            }
        });
    }
    {
        let app_handle = app.clone();
        app.listen("settings-external-changed", move |event| {
            let key = serde_json::from_str::<Value>(event.payload())
                .ok()
                .and_then(|value| value.get("key").and_then(Value::as_str).map(str::to_string));
            if key.as_deref().is_some_and(is_relevant_setting) {
                sync_from_settings(&app_handle);
            }
        });
    }
    sync_from_settings(app);
}

/// Stops the native host and joins its thread. Safe to call from every exit/restart path.
pub fn shutdown() {
    let handle = {
        let _guard = SYNC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        lock_slot().take()
    };
    if let Some(handle) = handle {
        handle.shutdown();
    }
}

#[tauri::command]
pub fn widgets_status() -> WidgetsStatus {
    widgets_status_impl()
}

#[tauri::command]
pub fn widgets_open_gallery() -> Result<(), String> {
    with_host(|handle| handle.send(bloom_widgets::Command::OpenGallery))
}

#[tauri::command]
pub fn widgets_close_gallery() -> Result<(), String> {
    with_host(|handle| handle.send(bloom_widgets::Command::CloseGallery))
}

#[tauri::command]
pub fn widgets_add(kind: String) -> Result<(), String> {
    let kind = WidgetKind::parse(&kind).ok_or_else(|| format!("Unknown widget kind: {kind}"))?;
    with_host(|handle| handle.send(bloom_widgets::Command::AddWidget { kind }))
}

#[tauri::command]
pub fn widgets_remove(id: String) -> Result<(), String> {
    with_host(|handle| handle.send(bloom_widgets::Command::RemoveWidget { id }))
}

#[tauri::command]
pub fn widgets_set_size(id: String, size: String) -> Result<(), String> {
    let size = WidgetSize::parse(&size).ok_or_else(|| format!("Unknown widget size: {size}"))?;
    with_host(|handle| handle.send(bloom_widgets::Command::SetWidgetSize { id, size }))
}

#[tauri::command]
pub fn widgets_reset_layout() -> Result<(), String> {
    with_host(|handle| handle.send(bloom_widgets::Command::ResetLayout))
}
