//! Thread-safe window access for Bloom's high-frequency worker threads.
//!
//! `AppHandle::get_webview_window` clones Tauri's runtime context, which holds
//! tao's `Rc<EventLoopRunner>`. That reference count is not atomic, so cloning
//! it from the cursor worker and edge watchdogs (dozens of times a second)
//! races the event loop thread and corrupts it: Bloom then aborts in
//! `Context::clone` (0xC000001D) or frees the runner while it is in use
//! (0xC0000374). These helpers answer the same questions from HWNDs captured
//! once on the main thread, through plain Win32 calls.

use std::sync::atomic::{AtomicIsize, Ordering};

use tauri::{PhysicalPosition, PhysicalSize};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible};

static MAIN: AtomicIsize = AtomicIsize::new(0);
static OVERLAY: AtomicIsize = AtomicIsize::new(0);

fn slot(label: &str) -> Option<&'static AtomicIsize> {
    match label {
        "main" => Some(&MAIN),
        "dock" => Some(&crate::state::DOCK_HWND),
        "overlay" => Some(&OVERLAY),
        _ => None,
    }
}

/// Records a window's handle. Call on the main thread, once it exists.
pub fn register(app: &tauri::AppHandle, label: &str) {
    use tauri::Manager;
    if let (Some(slot), Some(window)) = (slot(label), app.get_webview_window(label)) {
        if let Ok(hwnd) = window.hwnd() {
            slot.store(hwnd.0 as isize, Ordering::Relaxed);
        }
    }
}

/// A registered Bloom window, or `None` if it is not (or no longer) open.
pub fn get(label: &str) -> Option<NativeWindow> {
    let raw = slot(label)?.load(Ordering::Relaxed);
    let hwnd = HWND(raw as *mut _);
    (raw != 0 && unsafe { IsWindow(Some(hwnd)) }.as_bool()).then_some(NativeWindow(hwnd))
}

#[derive(Clone, Copy)]
pub struct NativeWindow(HWND);

impl NativeWindow {
    pub fn hwnd(&self) -> Result<HWND, ()> {
        Ok(self.0)
    }

    pub fn is_visible(&self) -> Result<bool, ()> {
        Ok(unsafe { IsWindowVisible(self.0) }.as_bool())
    }

    /// Same as tao's scale factor: the window's DPI over 96.
    pub fn scale_factor(&self) -> Result<f64, ()> {
        match unsafe { GetDpiForWindow(self.0) } {
            0 => Err(()),
            dpi => Ok(dpi as f64 / 96.0),
        }
    }

    pub fn primary_monitor(&self) -> Result<Option<Monitor>, ()> {
        Ok(primary_monitor())
    }
}

pub struct Monitor {
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    scale: f64,
}

impl Monitor {
    pub fn position(&self) -> &PhysicalPosition<i32> {
        &self.position
    }
    pub fn size(&self) -> &PhysicalSize<u32> {
        &self.size
    }
    pub fn scale_factor(&self) -> f64 {
        self.scale
    }
}

/// The primary monitor's bounds and DPI scale, as `AppHandle::primary_monitor`
/// reports them.
pub fn primary_monitor() -> Option<Monitor> {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let r = info.rcMonitor;
        Some(Monitor {
            position: PhysicalPosition::new(r.left, r.top),
            size: PhysicalSize::new((r.right - r.left) as u32, (r.bottom - r.top) as u32),
            scale: dpi_x as f64 / 96.0,
        })
    }
}
