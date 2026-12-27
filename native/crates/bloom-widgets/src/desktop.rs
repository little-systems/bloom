//! Win32 monitor, window and input-region helpers for the widget host. No Tauri dependency.

use std::ffi::c_void;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, GetMonitorInfoW, MonitorFromPoint, SetWindowRgn,
    MONITORINFO, MONITOR_DEFAULTTOPRIMARY, RGN_OR,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetWindow, GetWindowLongPtrW,
    IsWindowVisible, RegisterClassExW, SetWindowLongPtrW, SetWindowPos, CS_HREDRAW, CS_VREDRAW,
    GWLP_USERDATA, GW_HWNDPREV, HWND_TOP, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, WNDCLASSEXW, WNDPROC,
};

use crate::geometry::{DisplayMetrics, Rect};

/// Usable work area and physical geometry of the primary display.
pub fn primary_display() -> Result<DisplayMetrics, String> {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if monitor.is_invalid() {
            return Err("no primary monitor".into());
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err("GetMonitorInfoW failed".into());
        }
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let scale = if dpi_x > 0 { dpi_x as f32 / 96.0 } else { 1.0 };
        let rc = info.rcMonitor;
        let work = info.rcWork;
        Ok(DisplayMetrics::new(
            rc.left,
            rc.top,
            rc.right - rc.left,
            rc.bottom - rc.top,
            work.left,
            work.top,
            work.right - work.left,
            work.bottom - work.top,
            scale,
        ))
    }
}

pub fn register_class(
    name: PCWSTR,
    proc: WNDPROC,
    instance: windows::Win32::Foundation::HINSTANCE,
) -> Result<(), String> {
    unsafe {
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: proc,
            hInstance: instance,
            lpszClassName: name,
            ..Default::default()
        };
        // A second host in the same process reuses the class; any other failure surfaces when
        // CreateWindowExW returns null.
        let _ = RegisterClassExW(&class);
        Ok(())
    }
}

/// Full-monitor region while the gallery is open.
pub fn set_full_region(hwnd: HWND, width: i32, height: i32) {
    unsafe {
        let region = CreateRectRgn(0, 0, width, height);
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
}

/// Region = union of rectangles (host-window client pixels). Empty input leaves an empty region so
/// the invisible input window takes no clicks until a widget is placed.
pub fn set_union_region(hwnd: HWND, rects: &[Rect]) {
    unsafe {
        let region = CreateRectRgn(0, 0, 0, 0);
        for r in rects {
            if r.w <= 0.0 || r.h <= 0.0 {
                continue;
            }
            let part = CreateRectRgn(
                r.x.floor() as i32,
                r.y.floor() as i32,
                r.right().ceil() as i32,
                r.bottom().ceil() as i32,
            );
            let _ = CombineRgn(Some(region), Some(region), Some(part), RGN_OR);
            let _ = DeleteObject(part.into());
        }
        // The system owns the region after a successful SetWindowRgn.
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
}

unsafe extern "system" fn workerw_with_icons(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
    let found = &mut *(lparam.0 as *mut Option<HWND>);
    if found.is_some() || !IsWindowVisible(hwnd).as_bool() {
        return windows::core::BOOL(1);
    }
    let mut class = [0u16; 32];
    let len = GetClassNameW(hwnd, &mut class);
    if String::from_utf16_lossy(&class[..len as usize]) != "WorkerW" {
        return windows::core::BOOL(1);
    }
    if FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None).is_ok() {
        *found = Some(hwnd);
    }
    windows::core::BOOL(1)
}

/// Top-level shell window that currently owns the desktop icons. Widgets are inserted directly
/// above it, which puts them above the wallpaper/icons and below every normal app window.
///
/// Windows 11 24H2 moved `SHELLDLL_DefView` under `Progman`; earlier shells keep it under a
/// `WorkerW`. The check is done live so an Explorer restart or shell update heals automatically.
pub fn desktop_host_window() -> Option<HWND> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        if FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None).is_ok() {
            return Some(progman);
        }
        let mut found: Option<HWND> = None;
        let _ = EnumWindows(
            Some(workerw_with_icons),
            LPARAM(&mut found as *mut _ as isize),
        );
        found.or(Some(progman))
    }
}

/// Window to pass as `hWndInsertAfter` so `hwnd` lands directly above the desktop shell and below
/// every normal window. `hWndInsertAfter` means "place below this window", so we need the window
/// that currently sits immediately above the desktop. Pass `hwnd` to skip it when it is already
/// that window (for example while reordering the second host window).
pub fn desktop_above_anchor(hwnd: HWND) -> Option<HWND> {
    unsafe {
        let desktop = desktop_host_window()?;
        let mut above = GetWindow(desktop, GW_HWNDPREV).ok()?;
        if above == hwnd {
            above = GetWindow(above, GW_HWNDPREV).ok()?;
        }
        if above == desktop || above == hwnd || above.0.is_null() {
            None
        } else {
            Some(above)
        }
    }
}

/// Places a host window on the desktop layer: directly above the desktop shell (wallpaper/icons)
/// and below every normal window, without activating it.
pub fn send_to_desktop(hwnd: HWND) {
    unsafe {
        let after = desktop_above_anchor(hwnd).unwrap_or(HWND_TOP);
        let _ = SetWindowPos(
            hwnd,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

/// Temporarily raises the gallery host above normal windows without activating it.
pub fn raise_for_gallery(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

/// Small helpers for decoding `WM_*` client coordinates (work for negative coordinates too).
pub fn loword_x(lparam: LPARAM) -> i32 {
    (lparam.0 & 0xffff) as u16 as i16 as i32
}

pub fn hiword_y(lparam: LPARAM) -> i32 {
    ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32
}

/// Raw pointer round-trip for `GWLP_USERDATA`; kept here so host.rs stays free of `c_void` casts.
pub fn store_window_pointer(hwnd: HWND, pointer: *const c_void) {
    unsafe {
        let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, pointer as isize);
    }
}

pub fn load_window_pointer(hwnd: HWND) -> *const c_void {
    unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const c_void }
}
