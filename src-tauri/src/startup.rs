//! One coordinated startup barrier shared by Bloom's shell windows and the native widget host.
//!
//! The notch (main) window finishes its first dock/notch/AppBar reconciliation and calls
//! `complete_startup`; a fallback timer completes startup if the UI never reports back. Overlay
//! HUDs stay hidden and desktop widgets stay unstarted until the barrier opens, so nothing pops in
//! before the notch and dock have settled.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Emitter};

static STARTUP_COMPLETE: AtomicBool = AtomicBool::new(false);

pub fn is_complete() -> bool {
    STARTUP_COMPLETE.load(Ordering::SeqCst)
}

/// Arms the fallback timer. Called once from Tauri's setup hook after window services are ready.
pub fn init(app: &AppHandle) {
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(4000)).await;
        complete(&app_handle);
    });
}

/// Completes startup exactly once: brings up the native widget host, then tells the frontends
/// (notably the overlay HUDs) that startup is finished.
pub fn complete(app: &AppHandle) {
    if STARTUP_COMPLETE.swap(true, Ordering::SeqCst) {
        return;
    }
    crate::diagnostics::record("startup", "complete");
    crate::widgets::begin_after_startup(app);
    let _ = app.emit("startup-ready", ());
}

/// Called by the notch frontend once the first window reconciliation (dock, notch, AppBars) has
/// landed. Idempotent; runs off the UI thread so starting the widget host cannot stall paint.
#[tauri::command]
pub async fn complete_startup(app: AppHandle) {
    let _ = tauri::async_runtime::spawn_blocking(move || complete(&app)).await;
}

/// Lets the overlay know whether the startup barrier already opened before it mounted.
#[tauri::command]
pub fn startup_complete() -> bool {
    is_complete()
}
