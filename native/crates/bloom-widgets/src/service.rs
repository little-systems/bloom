//! Public API for the native widget runtime: a command channel in, change events out, and a
//! snapshot for pull-style queries. The same handle is used by Tauri today and by the future native
//! shell; no Tauri types appear in this crate.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::Serialize;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};

use crate::devices::DeviceBattery;
use crate::geometry::Rect;
use crate::host;
use crate::layout::{WidgetKind, WidgetLayout, WidgetSize};
use crate::media::{MediaAction, MediaData};
use crate::settings::WidgetSettings;

/// Thread message used to wake the host UI thread after a command is queued.
pub(crate) const WM_APP_WAKE: u32 = WM_APP + 1;

#[derive(Clone, Debug)]
pub struct StartConfig {
    pub layout: WidgetLayout,
    pub settings: WidgetSettings,
    /// Screen-space rectangles of the shell's notch pills to keep clear of widgets, if present.
    pub notch_exclusions: Vec<Rect>,
    /// Monitor device id (or `"primary"`) whose screen hosts the widget library panel.
    pub active_display: Option<String>,
    /// Start with the native gallery raised (used by the demo and "Open widget gallery" on a cold
    /// host).
    pub start_gallery: bool,
}

impl StartConfig {
    pub fn new(layout: WidgetLayout, settings: WidgetSettings) -> Self {
        Self {
            layout,
            settings,
            notch_exclusions: Vec::new(),
            active_display: None,
            start_gallery: false,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Command {
    /// Replace the persisted layout (from settings sync/import/reset).
    SetLayout(WidgetLayout),
    /// Apply theme and clock/calendar/weather settings.
    SetSettings(WidgetSettings),
    /// Width of the host shell's dock bar in DIPs. The library panel floats with rounded bottom
    /// corners when the dock is narrower than the panel; zero means there is no dock.
    SetDockWidth(f32),
    /// Screen-space rectangles occupied by the shell's notch pills on every display, recomputed
    /// from the shell's current scale/text size/notch mode. Widget placement and drag snapping keep
    /// clear of them.
    SetNotchExclusions(Vec<Rect>),
    /// Sets which display (monitor device id, or `"primary"`) hosts the widget library panel.
    SetActiveDisplay(Option<String>),
    /// Update the Now Playing snapshot from the shell's media worker.
    SetMedia(MediaData),
    /// Update the five live visualizer bands (`0.18..=1.0`) from the shell's audio worker.
    SetVisualizer([f32; 5]),
    /// Update the system output volume (`0.0..=1.0`, muted = 0) shown in the classic player.
    SetVolume(f32),
    /// Update the list of connected devices' battery levels from the shell's Bluetooth worker.
    SetBatteryDevices(Vec<DeviceBattery>),
    /// Raise the native gallery so the user can drag a widget onto the desktop.
    OpenGallery,
    CloseGallery,
    /// Add a widget at the default slot (native gallery uses drag/drop instead).
    AddWidget {
        kind: WidgetKind,
    },
    RemoveWidget {
        id: String,
    },
    /// Switch a widget between its square and wide-tile footprints.
    SetWidgetSize {
        id: String,
        size: WidgetSize,
    },
    /// Update a Photos widget's slideshow configuration (the `state.slideshow` object).
    SetSlideshow {
        id: String,
        slideshow: serde_json::Value,
    },
    /// Open the native folder picker and add the chosen folders to a Photos widget's slideshow.
    PickSlideshowFolders {
        id: String,
    },
    /// Switch a Clock widget's visual style (`signature`, `analog`, `editorial`, `split`).
    SetClockStyle {
        id: String,
        style: String,
    },
    /// Restore the starter Calendar tile + Clock square layout (persisted through LayoutChanged).
    ResetLayout,
    /// Stop the host thread and destroy its native windows.
    Shutdown,
}

#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WidgetEvent {
    Started {
        layout: WidgetLayout,
    },
    /// User-originated change (drag/snap/add/remove/resize/reset) that the settings owner should
    /// persist. Never emitted as an echo of `SetLayout`.
    LayoutChanged {
        layout: WidgetLayout,
    },
    GalleryChanged {
        open: bool,
    },
    /// A Now Playing control was clicked; the embedding shell forwards it to its media worker.
    MediaCommand {
        action: MediaAction,
    },
    /// The classic player's volume slider was dragged; the shell applies the new system volume.
    SetVolume {
        volume: f32,
    },
    Stopped,
    Error {
        message: String,
    },
}

/// Pull-style host snapshot for status commands and the native shell.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetsStatus {
    pub running: bool,
    pub layout: WidgetLayout,
    pub gallery_open: bool,
    /// Registered widgets (built-ins now, plus future plugin widgets) for the settings UI.
    pub catalog: Vec<crate::registry::WidgetCatalogEntry>,
}

pub struct WidgetsHandle {
    tx: Sender<Command>,
    thread_id: u32,
    join: Mutex<Option<JoinHandle<()>>>,
    layout: Arc<RwLock<WidgetLayout>>,
    gallery_open: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
}

impl WidgetsHandle {
    /// Starts the host thread and waits until its native windows and compositor are ready.
    pub fn start(
        config: StartConfig,
        on_event: impl Fn(WidgetEvent) + Send + 'static,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<Command>();
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<u32, String>>(1);

        let layout = Arc::new(RwLock::new(config.layout.clone()));
        let gallery_open = Arc::new(AtomicBool::new(config.start_gallery));
        let running = Arc::new(AtomicBool::new(false));

        let thread_layout = layout.clone();
        let thread_gallery = gallery_open.clone();
        let thread_running = running.clone();

        let join = thread::Builder::new()
            .name("bloom-widgets".into())
            .spawn(move || {
                let result = host::run(
                    config,
                    rx,
                    on_event,
                    thread_layout,
                    thread_gallery,
                    thread_running.clone(),
                    init_tx,
                );
                if let Err(error) = result {
                    // The init channel already reports startup failures; runtime failures after
                    // startup are printed so they remain visible in the Tauri/native logs.
                    eprintln!("bloom-widgets: host stopped with error: {error}");
                }
                thread_running.store(false, Ordering::SeqCst);
            })
            .map_err(|e| format!("could not spawn widgets host: {e}"))?;

        let thread_id = match init_rx.recv_timeout(Duration::from_secs(15)) {
            Ok(Ok(thread_id)) => thread_id,
            Ok(Err(error)) => {
                let _ = join.join();
                return Err(error);
            }
            Err(_) => {
                running.store(false, Ordering::SeqCst);
                return Err("widgets host timed out while starting".into());
            }
        };

        Ok(Self {
            tx,
            thread_id,
            join: Mutex::new(Some(join)),
            layout,
            gallery_open,
            running,
        })
    }

    /// Queues a command and wakes the host thread. Non-blocking.
    pub fn send(&self, command: Command) -> Result<(), String> {
        if !self.running.load(Ordering::SeqCst) {
            return Err("widgets host is not running".into());
        }
        self.tx
            .send(command)
            .map_err(|_| "widgets host is not running".to_string())?;
        let posted =
            unsafe { PostThreadMessageW(self.thread_id, WM_APP_WAKE, WPARAM(0), LPARAM(0)) };
        posted.map_err(|e| format!("could not wake widgets host: {e}"))
    }

    pub fn status(&self) -> WidgetsStatus {
        WidgetsStatus {
            running: self.running.load(Ordering::SeqCst),
            layout: self
                .layout
                .read()
                .map(|layout| layout.clone())
                .unwrap_or_else(|e| e.into_inner().clone()),
            gallery_open: self.gallery_open.load(Ordering::SeqCst),
            catalog: crate::registry::catalog(),
        }
    }

    pub fn layout(&self) -> WidgetLayout {
        self.layout
            .read()
            .map(|layout| layout.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Sends `Shutdown` and waits for the host thread to destroy its windows and exit.
    pub fn shutdown(self) {
        let _ = self.send(Command::Shutdown);
        let handle = self.join.lock().ok().and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for WidgetsHandle {
    fn drop(&mut self) {
        // If `shutdown` already joined the thread, there is nothing left to wake. Otherwise
        // dropping the sender lets the host exit on channel disconnect even if this wake is lost.
        let already_joined = self
            .join
            .lock()
            .map(|guard| guard.is_none())
            .unwrap_or(false);
        if already_joined {
            return;
        }
        let _ = self.tx.send(Command::Shutdown);
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_APP_WAKE, WPARAM(0), LPARAM(0)) };
    }
}
