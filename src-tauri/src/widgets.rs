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

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};

use bloom_widgets::geometry::Rect as WidgetRect;
use bloom_widgets::{
    BudsLevels, DeviceBattery, MediaAction, MediaData, WidgetEvent, WidgetKind, WidgetLayout,
    WidgetSettings, WidgetSize, WidgetUiStrings, WidgetsHandle, WidgetsStatus, ENABLED_KEY,
    LAYOUT_KEY,
};
use serde::Deserialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Listener};

static SYNC_LOCK: Mutex<()> = Mutex::new(());
static HOST: OnceLock<Mutex<Option<WidgetsHandle>>> = OnceLock::new();
static PERSIST_TX: OnceLock<Sender<WidgetLayout>> = OnceLock::new();
static LATEST_MEDIA: OnceLock<Mutex<MediaData>> = OnceLock::new();
static LATEST_VOLUME: OnceLock<Mutex<f32>> = OnceLock::new();
static VOLUME_SEEN: AtomicBool = AtomicBool::new(false);
static LATEST_DEVICES: OnceLock<Mutex<Vec<DeviceBattery>>> = OnceLock::new();
static MEDIA_ICONS: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
static MEDIA_ICONS_PENDING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
static BUDS_BY_ID: OnceLock<Mutex<HashMap<String, BudsLevels>>> = OnceLock::new();
static LAST_NOTCH_EXCLUSIONS: OnceLock<Mutex<Vec<WidgetRect>>> = OnceLock::new();

const RELEVANT_SETTINGS: [&str; 25] = [
    ENABLED_KEY,
    LAYOUT_KEY,
    "bloom-widgets-blur",
    "bloom-widgets-scale",
    "bloom-widgets-scale-match",
    "bloom-scale",
    "bloom-language",
    "bloom-time-format-24h",
    "bloom-calendar-monday-first",
    "bloom-theme-mode",
    "bloom-theme-color",
    "bloom-theme-opacity",
    "bloom-theme-saturation",
    "bloom-theme-brightness",
    "bloom-weather-cached-temp",
    "bloom-weather-cached-condition",
    "bloom-weather-city",
    "bloom-temp-unit",
    "bloom-dock-enabled",
    "bloom-notch-monitors",
    "bloom-notch-monitor-ids",
    "bloom-dock-monitors",
    "bloom-dock-monitor-ids",
    "bloom-notch-monitor-modes",
    "bloom-dock-monitor-modes",
];

fn host_slot() -> &'static Mutex<Option<WidgetsHandle>> {
    HOST.get_or_init(|| Mutex::new(None))
}

fn latest_media_slot() -> &'static Mutex<MediaData> {
    LATEST_MEDIA.get_or_init(|| Mutex::new(MediaData::default()))
}

fn latest_media() -> MediaData {
    latest_media_slot()
        .lock()
        .map(|media| media.clone())
        .unwrap_or_default()
}

/// Reads only the playback flag without cloning the (potentially large) artwork data URLs.
fn media_is_playing() -> bool {
    latest_media_slot()
        .lock()
        .map(|media| media.playing)
        .unwrap_or(false)
}

fn send_media_to_host(media: &MediaData) {
    if let Ok(slot) = host_slot().lock() {
        if let Some(handle) = slot.as_ref().filter(|handle| handle.is_running()) {
            let _ = handle.send(bloom_widgets::Command::SetMedia(media.clone()));
        }
    }
}

fn latest_volume_slot() -> &'static Mutex<f32> {
    LATEST_VOLUME.get_or_init(|| Mutex::new(0.5))
}

fn latest_volume() -> f32 {
    if !VOLUME_SEEN.load(Ordering::Relaxed) {
        return crate::state::CURRENT_VOLUME.load(Ordering::Relaxed) as f32 / 100.0;
    }
    latest_volume_slot().lock().map(|v| *v).unwrap_or(0.5)
}

fn send_volume_to_host(volume: f32) {
    if let Ok(slot) = host_slot().lock() {
        if let Some(handle) = slot.as_ref().filter(|handle| handle.is_running()) {
            let _ = handle.send(bloom_widgets::Command::SetVolume(volume));
        }
    }
}

/// Forwards live audio band energies to a visible Now Playing widget while media is playing.
fn send_visualizer_to_host(bands: [f32; 5]) {
    if !media_is_playing() {
        return;
    }
    if let Ok(slot) = host_slot().lock() {
        if let Some(handle) = slot.as_ref().filter(|handle| handle.is_running()) {
            let has_player = handle.layout().widgets.iter().any(|widget| {
                widget.kind == WidgetKind::NowPlaying && widget.size == WidgetSize::Tile
            });
            if has_player {
                let _ = handle.send(bloom_widgets::Command::SetVisualizer(bands));
            }
        }
    }
}

fn latest_devices_slot() -> &'static Mutex<Vec<DeviceBattery>> {
    LATEST_DEVICES.get_or_init(|| Mutex::new(Vec::new()))
}

fn latest_devices() -> Vec<DeviceBattery> {
    latest_devices_slot()
        .lock()
        .map(|devices| devices.clone())
        .unwrap_or_default()
}

fn send_devices_to_host(devices: &[DeviceBattery]) {
    if let Ok(slot) = host_slot().lock() {
        if let Some(handle) = slot.as_ref().filter(|handle| handle.is_running()) {
            let _ = handle.send(bloom_widgets::Command::SetBatteryDevices(devices.to_vec()));
        }
    }
}

fn media_icon_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    MEDIA_ICONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn media_icon_pending() -> &'static Mutex<HashSet<String>> {
    MEDIA_ICONS_PENDING.get_or_init(|| Mutex::new(HashSet::new()))
}

fn buds_slot() -> &'static Mutex<HashMap<String, BudsLevels>> {
    BUDS_BY_ID.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Resolves the playing app's icon once per AppUserModelID and republishes media with it when it
/// arrives (Bloom's album-art fallback rule).
fn ensure_media_source_icon(app: &AppHandle, aumid: &str) {
    let key = aumid.trim().to_string();
    if key.is_empty() {
        return;
    }
    if let Ok(cache) = media_icon_cache().lock() {
        if cache.contains_key(&key) {
            return;
        }
    }
    if let Ok(mut pending) = media_icon_pending().lock() {
        if !pending.insert(key.clone()) {
            return;
        }
    }
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let icon = crate::commands::get_media_source_icon(app_handle, key.clone())
            .await
            .ok()
            .flatten();
        if let Ok(mut cache) = media_icon_cache().lock() {
            cache.insert(key.clone(), icon);
        }
        if let Ok(mut pending) = media_icon_pending().lock() {
            pending.remove(&key);
        }
        let mut updated = None;
        if let Ok(mut latest) = latest_media_slot().lock() {
            if latest.source_app.as_deref() == Some(key.as_str()) {
                latest.source_icon = media_icon_cache()
                    .lock()
                    .ok()
                    .and_then(|cache| cache.get(&key).cloned().flatten());
                updated = Some(latest.clone());
            }
        }
        if let Some(media) = updated {
            send_media_to_host(&media);
        }
    });
}

/// Mirrors `src/devices/deviceArtFor.ts`: Bloom's existing device art key for a Bluetooth device
/// so the Battery widget uses the same visuals as the Connected devices panel.
fn device_art_key(kind: &str, form: Option<&str>, name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    let has = |needle: &str| lower.contains(needle);
    match kind {
        "audio" => {
            if has("airpods max") {
                return "headphones";
            }
            if has("airpods") || has("earpods") || has("freebuds") || has("stem") {
                return "stem-buds";
            }
            let neckband = form == Some("neckband")
                || has("neckband")
                || has("neck band")
                || has("bullets wireless")
                || has("buds wireless")
                || has("tone ")
                || has("rockerz")
                || has("wi-")
                || has("hbs-")
                || has("level u");
            if neckband {
                return "headphones";
            }
            let earbuds = form == Some("earbuds")
                || has("buds")
                || has("pods")
                || has("earbuds")
                || has("earphones")
                || has("tws")
                || has("in-ear")
                || has("in ear")
                || has("tone free");
            if earbuds {
                return "round-buds";
            }
            let speaker = form == Some("speaker")
                || has("speaker")
                || has("soundlink")
                || has("flip")
                || has("charge")
                || has("clip")
                || has("boom")
                || has("soundcore")
                || has("sound bar")
                || has("soundbar")
                || has("homepod")
                || has("echo")
                || has("nest");
            if speaker {
                return "speaker";
            }
            "headphones"
        }
        "phone" => "phone",
        "gamepad" => "controller",
        "mouse" => "mouse",
        "keyboard" => "keyboard",
        "wearable" => "watch",
        _ => "device",
    }
}

/// Refreshes the connected-device battery snapshot from Bloom's Bluetooth worker and pushes it to
/// the native widget host when it changes.
fn refresh_device_batteries(app: &AppHandle) {
    let _ = app;
    tauri::async_runtime::spawn(async move {
        let devices = crate::bluetooth::bluetooth_list_devices()
            .await
            .unwrap_or_default();
        let buds = buds_slot()
            .lock()
            .map(|map| map.clone())
            .unwrap_or_default();
        let mut entries = Vec::new();
        for device in devices.into_iter().filter(|device| device.connected) {
            let device_buds = buds.get(&device.id).cloned();
            let has_buds = device_buds.as_ref().is_some_and(|levels| {
                levels.left.is_some() || levels.right.is_some() || levels.case.is_some()
            });
            if device.battery.is_none() && !has_buds {
                continue;
            }
            let art = device_art_key(device.kind, device.form, &device.name);
            entries.push(DeviceBattery {
                name: device.name.clone(),
                kind: art.to_string(),
                level: device.battery,
                charging: false,
                buds: device_buds,
            });
        }
        let mut slot = match latest_devices_slot().lock() {
            Ok(slot) => slot,
            Err(_) => return,
        };
        if *slot == entries {
            return;
        }
        *slot = entries.clone();
        drop(slot);
        send_devices_to_host(&entries);
    });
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
                // Bloom stores most settings as strings, but cached weather numbers can be JSON
                // numbers; flatten both to strings for WidgetSettings::from_getter.
                if let Some(text) = value.as_str() {
                    values.insert(key.clone(), text.to_string());
                } else if value.is_number() || value.is_boolean() {
                    values.insert(key.clone(), value.to_string());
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
    let mut settings = WidgetSettings::from_getter(|key| values.get(key).cloned());
    let locale = crate::i18n::current_locale();
    let tr = |key: &str| crate::i18n::text(&locale, key);
    let pattern = |key: &str| crate::i18n::text_pattern(&locale, key);
    const MONTH_KEYS: [&str; 12] = [
        "/settings/desktopWidgets/monthJanuary",
        "/settings/desktopWidgets/monthFebruary",
        "/settings/desktopWidgets/monthMarch",
        "/settings/desktopWidgets/monthApril",
        "/settings/desktopWidgets/monthMay",
        "/settings/desktopWidgets/monthJune",
        "/settings/desktopWidgets/monthJuly",
        "/settings/desktopWidgets/monthAugust",
        "/settings/desktopWidgets/monthSeptember",
        "/settings/desktopWidgets/monthOctober",
        "/settings/desktopWidgets/monthNovember",
        "/settings/desktopWidgets/monthDecember",
    ];
    const MONTH_SHORT_KEYS: [&str; 12] = [
        "/settings/desktopWidgets/monthShortJanuary",
        "/settings/desktopWidgets/monthShortFebruary",
        "/settings/desktopWidgets/monthShortMarch",
        "/settings/desktopWidgets/monthShortApril",
        "/settings/desktopWidgets/monthShortMay",
        "/settings/desktopWidgets/monthShortJune",
        "/settings/desktopWidgets/monthShortJuly",
        "/settings/desktopWidgets/monthShortAugust",
        "/settings/desktopWidgets/monthShortSeptember",
        "/settings/desktopWidgets/monthShortOctober",
        "/settings/desktopWidgets/monthShortNovember",
        "/settings/desktopWidgets/monthShortDecember",
    ];
    const WEEKDAY_SHORT_KEYS: [&str; 7] = [
        "/settings/desktopWidgets/weekdayShortSunday",
        "/settings/desktopWidgets/weekdayShortMonday",
        "/settings/desktopWidgets/weekdayShortTuesday",
        "/settings/desktopWidgets/weekdayShortWednesday",
        "/settings/desktopWidgets/weekdayShortThursday",
        "/settings/desktopWidgets/weekdayShortFriday",
        "/settings/desktopWidgets/weekdayShortSaturday",
    ];
    const WEEKDAY_LONG_KEYS: [&str; 7] = [
        "/settings/desktopWidgets/weekdayLongSunday",
        "/settings/desktopWidgets/weekdayLongMonday",
        "/settings/desktopWidgets/weekdayLongTuesday",
        "/settings/desktopWidgets/weekdayLongWednesday",
        "/settings/desktopWidgets/weekdayLongThursday",
        "/settings/desktopWidgets/weekdayLongFriday",
        "/settings/desktopWidgets/weekdayLongSaturday",
    ];
    settings.strings = Box::new(WidgetUiStrings {
        gallery_title: tr("/settings/desktopWidgets/galleryTitle"),
        gallery_hint: tr("/settings/desktopWidgets/galleryHint"),
        done: tr("/settings/desktopWidgets/done"),
        name_clock: tr("/settings/desktopWidgets/widgetClock"),
        name_calendar: tr("/settings/desktopWidgets/widgetCalendar"),
        name_battery: tr("/settings/desktopWidgets/widgetBattery"),
        name_weather: tr("/settings/desktopWidgets/widgetWeather"),
        name_now_playing: tr("/settings/desktopWidgets/widgetNowPlaying"),
        name_photos: tr("/settings/desktopWidgets/widgetPhotos"),
        name_todo: tr("/settings/desktopWidgets/widgetTodo"),
        name_notes: tr("/settings/desktopWidgets/widgetNotes"),
        photos_empty_hint: tr("/settings/desktopWidgets/photosEmptyHint"),
        photos_pick_title: tr("/settings/desktopWidgets/photosPickTitle"),
        photos_choose_folders: tr("/settings/desktopWidgets/photosChooseFolders"),
        photos_filter_images: tr("/settings/desktopWidgets/photosFilterImages"),
        photos_filter_all_files: tr("/settings/desktopWidgets/photosFilterAllFiles"),
        media_empty_title: tr("/settings/desktopWidgets/mediaEmptyTitle"),
        media_empty_artist: tr("/settings/desktopWidgets/mediaEmptyArtist"),
        notes_placeholder: tr("/settings/desktopWidgets/notesPlaceholder"),
        todo_empty_title: tr("/settings/desktopWidgets/todoEmptyTitle"),
        todo_empty_square_hint: tr("/settings/desktopWidgets/todoEmptySquareHint"),
        todo_empty_tile_hint: tr("/settings/desktopWidgets/todoEmptyTileHint"),
        todo_new_task_placeholder: tr("/settings/desktopWidgets/todoNewTaskPlaceholder"),
        calendar_today: tr("/settings/desktopWidgets/calendarToday"),
        time_am: tr("/settings/desktopWidgets/timeAm"),
        time_pm: tr("/settings/desktopWidgets/timePm"),
        weather_clear: tr("/weather/conditions/clear"),
        weather_mostly_clear: tr("/weather/conditions/mostlyClear"),
        weather_partly_cloudy: tr("/weather/conditions/partlyCloudy"),
        weather_overcast: tr("/weather/conditions/overcast"),
        weather_fog: tr("/weather/conditions/fog"),
        weather_drizzle: tr("/weather/conditions/drizzle"),
        weather_rain: tr("/weather/conditions/rain"),
        weather_showers: tr("/weather/conditions/showers"),
        weather_snow: tr("/weather/conditions/snow"),
        weather_thunderstorm: tr("/weather/conditions/thunderstorm"),
        weather_unknown: tr("/settings/desktopWidgets/weatherUnknown"),
        date_format: pattern("/settings/desktopWidgets/dateFormat"),
        month_year_format: pattern("/settings/desktopWidgets/monthYearFormat"),
        months: MONTH_KEYS.map(&tr),
        months_short: MONTH_SHORT_KEYS.map(&tr),
        weekdays_short: WEEKDAY_SHORT_KEYS.map(&tr),
        weekdays_long: WEEKDAY_LONG_KEYS.map(&tr),
        sample_track_title: tr("/settings/desktopWidgets/sampleTrackTitle"),
        sample_todo_1: tr("/settings/desktopWidgets/sampleTodo1"),
        sample_todo_2: tr("/settings/desktopWidgets/sampleTodo2"),
        sample_todo_3: tr("/settings/desktopWidgets/sampleTodo3"),
        sample_note: tr("/settings/desktopWidgets/sampleNote"),
    });
    settings
}

/// Rebuilds the host's localized native strings after the UI language changes.
pub fn refresh_language(app: &AppHandle) {
    let _ = app;
    let settings = widget_settings();
    if let Ok(slot) = host_slot().lock() {
        if let Some(handle) = slot.as_ref().filter(|handle| handle.is_running()) {
            let _ = handle.send(bloom_widgets::Command::SetSettings(settings));
        }
    }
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
        catalog: bloom_widgets::registry::catalog(),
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
        WidgetEvent::MediaCommand { action } => match action {
            MediaAction::Previous => crate::commands::media_previous(),
            MediaAction::PlayPause => crate::commands::media_play_pause(),
            MediaAction::Next => crate::commands::media_next(),
            MediaAction::OpenSource => {
                tauri::async_runtime::spawn(async {
                    let _ = crate::commands::open_media_source_app().await;
                });
            }
        },
        WidgetEvent::SetVolume { volume } => crate::commands::set_volume(volume),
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
    // Wait for the startup reveal and its settling beat before the host pops widgets in, so
    // settings events during boot cannot start widgets ahead of the notch/dock animation.
    if !crate::startup::widgets_ready() {
        return;
    }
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
                let _ = handle.send(bloom_widgets::Command::SetActiveDisplay(
                    widget_active_display(app),
                ));
                let _ = handle.send(bloom_widgets::Command::SetNotchExclusions(
                    current_notch_exclusions(app),
                ));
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
                let mut config = bloom_widgets::StartConfig::new(layout, settings);
                config.notch_exclusions = current_notch_exclusions(app);
                config.active_display = widget_active_display(app);
                let app_for_events = app.clone();
                match WidgetsHandle::start(config, move |event| {
                    handle_host_event(&app_for_events, event);
                }) {
                    Ok(handle) => {
                        let _ = handle.send(bloom_widgets::Command::SetMedia(latest_media()));
                        let _ = handle.send(bloom_widgets::Command::SetVolume(latest_volume()));
                        let _ = handle
                            .send(bloom_widgets::Command::SetBatteryDevices(latest_devices()));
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

/// Starts the native widget host once the shell startup barrier opens (or reconciles it if it
/// already ran).
pub fn begin_after_startup(app: &AppHandle) {
    sync_from_settings(app);
}

pub fn init(app: &AppHandle) {
    init_persistence(app);
    {
        #[derive(Deserialize)]
        struct MediaUpdate {
            #[serde(default)]
            title: String,
            #[serde(default)]
            artist: String,
            #[serde(default)]
            is_playing: bool,
            #[serde(default)]
            has_media: bool,
            #[serde(default)]
            artwork: Option<Vec<String>>,
            #[serde(default)]
            source_app: Option<String>,
            #[serde(default)]
            position_ms: i64,
            #[serde(default)]
            duration_ms: i64,
        }
        let app_handle = app.clone();
        let listener_app = app_handle.clone();
        let _ = app_handle.listen("media-update", move |event| {
            let Ok(update) = serde_json::from_str::<MediaUpdate>(event.payload()) else {
                return;
            };
            let source_app = update
                .source_app
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty());
            let source_icon = source_app.as_deref().and_then(|aumid| {
                let cached = media_icon_cache()
                    .lock()
                    .ok()
                    .and_then(|cache| cache.get(aumid).cloned());
                match cached {
                    Some(icon) => icon,
                    None => {
                        ensure_media_source_icon(&listener_app, aumid);
                        None
                    }
                }
            });
            let media = MediaData {
                title: update.title,
                artist: update.artist,
                playing: update.is_playing,
                has_media: update.has_media,
                artwork: update
                    .artwork
                    .and_then(|mut list| (!list.is_empty()).then(|| list.remove(0))),
                source_icon,
                source_app,
                position_ms: update.position_ms.max(0),
                duration_ms: update.duration_ms.max(0),
            };
            if let Ok(mut latest) = latest_media_slot().lock() {
                if *latest == media {
                    return;
                }
                *latest = media.clone();
            }
            send_media_to_host(&media);
        });
    }
    {
        #[derive(Deserialize)]
        struct BudLevelPayload {
            #[serde(default)]
            level: u8,
        }
        #[derive(Deserialize)]
        struct BudsUpdate {
            #[serde(default)]
            id: String,
            #[serde(default)]
            left: Option<BudLevelPayload>,
            #[serde(default)]
            right: Option<BudLevelPayload>,
            #[serde(default)]
            case: Option<BudLevelPayload>,
        }
        let app_handle = app.clone();
        let listener_app = app_handle.clone();
        let _ = app_handle.listen("bluetooth-buds", move |event| {
            let Ok(update) = serde_json::from_str::<BudsUpdate>(event.payload()) else {
                return;
            };
            if update.id.is_empty() {
                return;
            }
            let levels = BudsLevels {
                left: update.left.as_ref().map(|level| level.level.min(100)),
                right: update.right.as_ref().map(|level| level.level.min(100)),
                case: update.case.as_ref().map(|level| level.level.min(100)),
            };
            if let Ok(mut buds) = buds_slot().lock() {
                buds.insert(update.id, levels);
            }
            refresh_device_batteries(&listener_app);
        });
    }
    for event_name in ["bluetooth-changed", "bluetooth-battery"] {
        let app_handle = app.clone();
        let listener_app = app_handle.clone();
        let _ = app_handle.listen(event_name, move |_event| {
            refresh_device_batteries(&listener_app);
        });
    }
    refresh_device_batteries(app);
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
    {
        #[derive(Deserialize)]
        struct VisualizerUpdate {
            #[serde(default)]
            frequencies: Vec<f32>,
        }
        let app_handle = app.clone();
        let _ = app_handle.listen("audio-visualization", move |event| {
            let Ok(update) = serde_json::from_str::<VisualizerUpdate>(event.payload()) else {
                return;
            };
            let mut bands = [0.18_f32; 5];
            for (slot, value) in bands.iter_mut().zip(update.frequencies.iter()) {
                if value.is_finite() {
                    *slot = value.clamp(0.18, 1.0);
                }
            }
            send_visualizer_to_host(bands);
        });
    }
    {
        #[derive(Deserialize)]
        struct VolumeUpdate {
            #[serde(default)]
            volume: f32,
            #[serde(default)]
            is_muted: bool,
        }
        let app_handle = app.clone();
        let _ = app_handle.listen("volume-change", move |event| {
            let Ok(update) = serde_json::from_str::<VolumeUpdate>(event.payload()) else {
                return;
            };
            let volume = if update.is_muted {
                0.0
            } else if update.volume.is_finite() {
                update.volume.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut changed = false;
            if let Ok(mut latest) = latest_volume_slot().lock() {
                changed = (*latest - volume).abs() > 0.001;
                *latest = volume;
            }
            VOLUME_SEEN.store(true, Ordering::Relaxed);
            if changed {
                send_volume_to_host(volume);
            }
        });
    }
    // The host itself starts when startup::complete opens the startup barrier.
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

/// Converts the notch window's reported CSS-pixel box into a physical screen-space blocker
/// anchored to the top of its monitor. Always keeps at least the resting 140×36 CSS pill (scaled
/// by Bloom zoom and the WebView DPR) so hidden modes and pre-report frames still reserve the
/// notch band. Height/width grow if the live notch pill is wider/taller, so it stays correct for
/// text scaling, DPI, Bloom scale and different notch content without hardcoding a screen size.
fn notch_exclusion_rect(
    win_x: f32,
    win_y: f32,
    win_w: f32,
    reported: Option<crate::types::IntRect>,
    scale: f32,
    bloom_scale: f32,
) -> WidgetRect {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let bloom_scale = if bloom_scale.is_finite() && bloom_scale > 0.0 {
        bloom_scale
    } else {
        1.0
    };
    let min_width = 140.0 * bloom_scale * scale;
    let min_height = 36.0 * bloom_scale * scale;
    let (center_x, mut width, mut height) = match reported {
        Some(rect) if rect.width > 0 && rect.height > 0 => {
            let left = win_x + rect.x as f32 * scale;
            let width = rect.width as f32 * scale;
            (left + width / 2.0, width, rect.height as f32 * scale)
        }
        _ => (win_x + win_w / 2.0, min_width, min_height),
    };
    let window_width = win_w.max(1.0);
    width = width.max(min_width).min(window_width);
    height = height.max(min_height);
    let left = (center_x - width / 2.0).clamp(win_x, win_x + (window_width - width).max(0.0));
    WidgetRect::new(left, win_y, width, height)
}

fn current_notch_exclusions(app: &AppHandle) -> Vec<WidgetRect> {
    let mut rects = Vec::new();
    for label in
        crate::monitors::labels_for_role_with_windows(app, crate::monitors::WindowRole::Notch)
    {
        let Some(monitor) = crate::monitors::monitor_for_label(app, &label) else {
            continue;
        };
        let state = crate::state::window_state(&label);
        let scale = crate::state::webview_scale(&label, monitor.scale_factor) as f32;
        let bloom_scale = crate::utils::get_bloom_scale(app) as f32;
        let (win_x, win_y, win_w) = state
            .main_window_rect
            .map(|(position, size)| {
                (
                    position.x as f32,
                    position.y as f32,
                    size.width.max(1) as f32,
                )
            })
            .unwrap_or((
                monitor.x as f32,
                monitor.y as f32,
                monitor.width.max(1) as f32,
            ));
        rects.push(notch_exclusion_rect(
            win_x,
            win_y,
            win_w,
            state.notch_rect,
            scale,
            bloom_scale,
        ));
    }
    rects
}

/// Display id that should host the widget library panel: the dock display under the pointer when
/// the dock is enabled, otherwise the primary display. `None` lets the host fall back to primary.
fn widget_active_display(app: &AppHandle) -> Option<String> {
    if crate::utils::dock_enabled() {
        if let Some(label) = crate::monitors::active_dock_label(app) {
            if let Some((_, monitor_id)) = crate::monitors::binding_for_label(&label) {
                return Some(monitor_id);
            }
        }
    }
    let mut monitors = crate::monitors::cached_monitors();
    if monitors.is_empty() {
        monitors = crate::monitors::refresh_monitor_cache(app);
    }
    crate::monitors::primary_monitor_info(&monitors).map(|monitor| monitor.id)
}

fn rects_close(a: &[WidgetRect], b: &[WidgetRect]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(a, b)| {
            (a.x - b.x).abs() < 0.5
                && (a.y - b.y).abs() < 0.5
                && (a.w - b.w).abs() < 0.5
                && (a.h - b.h).abs() < 0.5
        })
}

/// Sends updated notch blockers for every display after notch geometry/scale changes. Deduplicates
/// sub-pixel updates so hover animations do not flood the host command queue.
pub fn notify_notch_geometry_changed(app: &AppHandle) {
    let rects = current_notch_exclusions(app);
    let cache = LAST_NOTCH_EXCLUSIONS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(last) = cache.lock() {
        if rects_close(&last, &rects) {
            return;
        }
    }
    if with_host(|handle| handle.send(bloom_widgets::Command::SetNotchExclusions(rects.clone())))
        .is_ok()
    {
        if let Ok(mut last) = cache.lock() {
            *last = rects;
        }
    }
}

/// Dock bar width in DIPs for the display whose dock is active, or zero when the dock is off.
fn active_dock_width_dip(app: &AppHandle) -> Option<f32> {
    if !crate::utils::dock_enabled() {
        return Some(0.0);
    }
    let label = crate::monitors::active_dock_label(app)?;
    crate::state::window_state(&label)
        .dock_rect
        .map(|rect| rect.width.max(0) as f32)
}

/// Tells the widget host how wide the dock bar is so the library panel floats with rounded
/// bottom corners instead of overhanging a narrower dock with square edges.
pub fn set_dock_width(width_dip: f32) {
    let width = if width_dip.is_finite() {
        width_dip.max(0.0)
    } else {
        0.0
    };
    let _ = with_host(|handle| handle.send(bloom_widgets::Command::SetDockWidth(width)));
}

/// Shows the desktop and opens the native widget library (desktop edit mode). Enables desktop
/// widgets first when they were off, so the Settings button and dock menu entry always work.
#[tauri::command]
pub fn widgets_open_gallery(app: AppHandle) -> Result<(), String> {
    if !widgets_enabled(&app) {
        crate::commands::save_setting(
            app.clone(),
            ENABLED_KEY.to_string(),
            Value::String("true".to_string()),
        )?;
        // The settings-changed listener normally starts the host synchronously; call sync again so
        // this command does not depend on listener delivery order.
        sync_from_settings(&app);
    }
    if let Some(width) = active_dock_width_dip(&app) {
        set_dock_width(width);
    }
    with_host(|handle| {
        let _ = handle.send(bloom_widgets::Command::SetActiveDisplay(
            widget_active_display(&app),
        ));
        let _ = handle.send(bloom_widgets::Command::SetNotchExclusions(
            current_notch_exclusions(&app),
        ));
        handle.send(bloom_widgets::Command::OpenGallery)
    })
}

#[tauri::command]
pub fn widgets_close_gallery() -> Result<(), String> {
    with_host(|handle| handle.send(bloom_widgets::Command::CloseGallery))
}

/// Switches a placed widget between its square and wide-tile footprints from Settings.
#[tauri::command]
pub fn widgets_set_size(id: String, size: String) -> Result<(), String> {
    let size = WidgetSize::parse(&size).ok_or_else(|| format!("Unknown widget size: {size}"))?;
    with_host(|handle| handle.send(bloom_widgets::Command::SetWidgetSize { id, size }))
}

/// Updates a Photos widget's slideshow settings from Settings → Widgets.
#[tauri::command]
pub fn widgets_set_slideshow(id: String, slideshow: Value) -> Result<(), String> {
    with_host(|handle| handle.send(bloom_widgets::Command::SetSlideshow { id, slideshow }))
}

/// Opens the native folder picker and adds the selected folders to a Photos slideshow.
#[tauri::command]
pub fn widgets_pick_slideshow_folders(id: String) -> Result<(), String> {
    with_host(|handle| handle.send(bloom_widgets::Command::PickSlideshowFolders { id }))
}

/// Switches a Clock widget between its Signature, Analog, Editorial and Split styles.
#[tauri::command]
pub fn widgets_set_clock_style(id: String, style: String) -> Result<(), String> {
    with_host(|handle| handle.send(bloom_widgets::Command::SetClockStyle { id, style }))
}

#[cfg(test)]
mod tests {
    use super::notch_exclusion_rect;
    use super::rects_close;
    use crate::types::IntRect;

    #[test]
    fn notch_exclusion_lists_deduplicate_with_subpixel_tolerance() {
        let rect = |x: f32, y: f32, w: f32, h: f32| bloom_widgets::geometry::Rect::new(x, y, w, h);
        let base = vec![rect(10.0, 0.0, 200.0, 50.0), rect(1920.0, 0.0, 200.0, 50.0)];
        assert!(rects_close(&base, &base));
        let nudged = vec![rect(10.2, 0.0, 200.0, 50.0), rect(1920.0, 0.0, 200.0, 50.0)];
        assert!(rects_close(&base, &nudged));
        let moved = vec![rect(12.0, 0.0, 200.0, 50.0), rect(1920.0, 0.0, 200.0, 50.0)];
        assert!(!rects_close(&base, &moved));
        assert!(!rects_close(&base, &base[..1]));
    }

    #[test]
    fn notch_exclusion_falls_back_to_scaled_resting_pill() {
        let rect = notch_exclusion_rect(0.0, 0.0, 1920.0, None, 1.25, 1.25);
        assert_eq!(rect.y, 0.0);
        // 140×36 CSS px × Bloom zoom 1.25 × WebView DPR 1.25.
        assert!((rect.w - 218.75).abs() < 0.01);
        assert!((rect.h - 56.25).abs() < 0.01);
        assert!((rect.x - (1920.0 - rect.w) / 2.0).abs() < 0.01);
    }

    #[test]
    fn notch_exclusion_uses_reported_rect_and_handles_small_hidden_reports() {
        let reported = Some(IntRect {
            x: 698,
            y: 0,
            width: 200,
            height: 40,
        });
        let wide = notch_exclusion_rect(0.0, 0.0, 1920.0, reported, 1.25, 1.0);
        assert!((wide.w - 250.0).abs() < 0.01);
        assert!((wide.h - 50.0).abs() < 0.01);
        assert!((wide.x - 872.5).abs() < 0.01);

        // A hidden/shrunk pill report still reserves the full resting notch band centered on it.
        let tiny = Some(IntRect {
            x: 900,
            y: -100,
            width: 30,
            height: 8,
        });
        let reserved = notch_exclusion_rect(0.0, 0.0, 1920.0, tiny, 1.25, 1.0);
        assert!((reserved.w - 140.0 * 1.25).abs() < 0.01);
        assert!((reserved.h - 36.0 * 1.25).abs() < 0.01);
        assert_eq!(reserved.y, 0.0);
    }

    #[test]
    fn notch_exclusion_handles_secondary_monitor_offsets_and_narrow_widths() {
        let reported = Some(IntRect {
            x: 300,
            y: 0,
            width: 200,
            height: 36,
        });
        let rect = notch_exclusion_rect(1920.0, -200.0, 800.0, reported, 1.0, 1.0);
        assert_eq!(rect.y, -200.0);
        assert!((rect.x - 1920.0 - 300.0).abs() < 0.01);
        let clamped = notch_exclusion_rect(0.0, 0.0, 100.0, None, 1.0, 1.0);
        assert_eq!(clamped.w, 100.0);
        assert_eq!(clamped.x, 0.0);
    }
}
