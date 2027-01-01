//! One coordinated startup barrier shared by Bloom's shell windows and the native widget host.
//!
//! The notch (main) window finishes its first dock/notch/AppBar reconciliation and calls
//! `complete_startup`; a fallback timer completes startup if the UI never reports back. Overlay
//! HUDs stay hidden and desktop widgets stay unstarted until the barrier opens, so nothing pops in
//! before the notch and dock have settled.
//!
//! Once the barrier opens, the notch and dock windows receive a single `startup-reveal` event
//! from this module so their dot-to-edge travel and expansion start on the same beat instead of
//! each window polling its own visibility on different timers. The native widget host is started
//! a beat after the reveal so its pop-in lands after the notch and dock have taken shape.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Emitter};

static STARTUP_COMPLETE: AtomicBool = AtomicBool::new(false);
static STARTUP_REVEALED: AtomicBool = AtomicBool::new(false);
static WIDGETS_RELEASED: AtomicBool = AtomicBool::new(false);
static NOTCH_READY: AtomicBool = AtomicBool::new(false);
static DOCK_READY: AtomicBool = AtomicBool::new(false);

/// Fallback if a shell window never signals readiness for the shared reveal.
const REVEAL_FALLBACK: Duration = Duration::from_millis(350);
/// Delay from the notch/dock reveal to starting the widget host's staggered pop-in.
const WIDGETS_AFTER_REVEAL: Duration = Duration::from_millis(1000);

pub fn is_complete() -> bool {
    STARTUP_COMPLETE.load(Ordering::SeqCst)
}

/// Whether the widget host is allowed to start. Becomes true once the delayed startup release
/// fires; settings events before then must not pop widgets in ahead of the shell animation.
pub fn widgets_ready() -> bool {
    WIDGETS_RELEASED.load(Ordering::SeqCst)
}

/// Arms the fallback timer. Called once from Tauri's setup hook after window services are ready.
pub fn init(app: &AppHandle) {
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(4000)).await;
        complete(&app_handle);
    });
}

/// Completes startup exactly once: opens the barrier for overlays and, once the notch and dock
/// frontends are listening, emits their shared reveal and schedules the widget host afterwards.
pub fn complete(app: &AppHandle) {
    if STARTUP_COMPLETE.swap(true, Ordering::SeqCst) {
        return;
    }
    crate::diagnostics::record("startup", "complete");
    let _ = app.emit("startup-ready", ());
    if !try_reveal(app) {
        let fallback = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(REVEAL_FALLBACK).await;
            let _ = try_reveal(&fallback);
        });
    }
}

fn can_reveal() -> bool {
    STARTUP_COMPLETE.load(Ordering::SeqCst)
        && NOTCH_READY.load(Ordering::SeqCst)
        && (!crate::utils::dock_enabled() || DOCK_READY.load(Ordering::SeqCst))
}

fn try_reveal(app: &AppHandle) -> bool {
    if !can_reveal() {
        return false;
    }
    if STARTUP_REVEALED.swap(true, Ordering::SeqCst) {
        return true;
    }
    crate::diagnostics::record("startup", "reveal");
    let _ = app.emit("startup-reveal", ());

    // Let the notch/dock dots travel, touch their edges and expand before widgets pop in.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(WIDGETS_AFTER_REVEAL).await;
        if crate::state::SHUTTING_DOWN.load(Ordering::Relaxed) {
            return;
        }
        let handle = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            release_widgets();
            crate::widgets::begin_after_startup(&handle);
        })
        .await;
    });
    true
}

fn release_widgets() {
    WIDGETS_RELEASED.store(true, Ordering::SeqCst);
}

/// Called by the notch and dock frontends after registering their `startup-reveal` listener.
/// Returns true when the reveal already happened (for example a webview that mounted late), in
/// which case the caller runs its startup animation immediately.
#[tauri::command]
pub fn startup_window_ready(app: AppHandle, role: String) -> bool {
    match role.as_str() {
        "notch" => NOTCH_READY.store(true, Ordering::SeqCst),
        "dock" => DOCK_READY.store(true, Ordering::SeqCst),
        _ => {}
    }
    let _ = try_reveal(&app);
    STARTUP_REVEALED.load(Ordering::SeqCst)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_requires_complete_and_ready_notch() {
        STARTUP_COMPLETE.store(false, Ordering::SeqCst);
        NOTCH_READY.store(false, Ordering::SeqCst);
        DOCK_READY.store(false, Ordering::SeqCst);
        assert!(!can_reveal());
        NOTCH_READY.store(true, Ordering::SeqCst);
        assert!(!can_reveal());
        DOCK_READY.store(true, Ordering::SeqCst);
        assert!(!can_reveal());
        STARTUP_COMPLETE.store(true, Ordering::SeqCst);
        assert!(can_reveal());
        STARTUP_COMPLETE.store(false, Ordering::SeqCst);
    }
}
