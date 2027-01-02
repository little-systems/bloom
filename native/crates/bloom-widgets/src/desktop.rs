//! Win32 monitor, window and input-region helpers for the widget host. No Tauri dependency.

use std::ffi::c_void;

use windows::core::{w, Interface, BOOL, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CombineRgn, CreateRectRgn, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW,
    SetWindowRgn, HDC, MONITORINFO, MONITORINFOEXW, RGN_OR,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IServiceProvider, CLSCTX_ALL};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    IFolderView, IShellBrowser, IShellWindows, IUnknown_GetWindow, SID_STopLevelBrowser,
    SVGIO_ALLVIEW, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameA, GetClassNameW, GetForegroundWindow,
    GetShellWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, LoadCursorW, RegisterClassExW,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA,
    GWL_EXSTYLE, GW_HWNDPREV, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SW_MINIMIZE, SW_RESTORE, WNDCLASSEXW, WNDPROC,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

use crate::geometry::{DisplayMetrics, Rect};

/// One physical display known to the widget host.
#[derive(Clone, Debug)]
pub struct DisplayInfo {
    /// Windows device name (e.g. `\\.\DISPLAY1`), matching Bloom's monitor ids.
    pub id: String,
    /// Monitor geometry converted into the host window's client coordinates.
    pub metrics: DisplayMetrics,
    pub is_primary: bool,
}

/// All displays plus the virtual bounding box that the single host window spans. `origin_x`/`origin_y`
/// are the screen coordinates of the window's top-left; one host window covers every monitor so
/// widgets can be dragged across displays and mixed-DPI monitors paint at their own scale.
#[derive(Clone, Debug)]
pub struct DesktopLayout {
    pub displays: Vec<DisplayInfo>,
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: i32,
    pub height: i32,
}

struct RawDisplay {
    id: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    work_x: i32,
    work_y: i32,
    work_w: i32,
    work_h: i32,
    scale: f32,
    is_primary: bool,
}

unsafe extern "system" fn monitor_enum_proc(
    monitor: windows::Win32::Graphics::Gdi::HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<RawDisplay>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if !GetMonitorInfoW(monitor, &mut info.monitorInfo as *mut MONITORINFO).as_bool() {
        return BOOL(1);
    }
    let len = info
        .szDevice
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(info.szDevice.len());
    let id = String::from_utf16_lossy(&info.szDevice[..len]);
    let id = if id.trim().is_empty() {
        format!("DISPLAY{}", list.len() + 1)
    } else {
        id
    };
    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
    let scale = if dpi_x > 0 { dpi_x as f32 / 96.0 } else { 1.0 };
    let rc = info.monitorInfo.rcMonitor;
    let work = info.monitorInfo.rcWork;
    list.push(RawDisplay {
        id,
        x: rc.left,
        y: rc.top,
        width: (rc.right - rc.left).max(1),
        height: (rc.bottom - rc.top).max(1),
        work_x: work.left,
        work_y: work.top,
        work_w: (work.right - work.left).max(1),
        work_h: (work.bottom - work.top).max(1),
        scale,
        is_primary: info.monitorInfo.dwFlags
            & windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY
            != 0,
    });
    BOOL(1)
}

/// Enumerates every monitor into one virtual host-window coordinate space.
pub fn desktop_layout() -> Result<DesktopLayout, String> {
    let mut raw: Vec<RawDisplay> = Vec::new();
    unsafe {
        if !EnumDisplayMonitors(
            None,
            None,
            Some(monitor_enum_proc),
            LPARAM(&mut raw as *mut Vec<RawDisplay> as isize),
        )
        .as_bool()
            && raw.is_empty()
        {
            return Err("EnumDisplayMonitors failed".into());
        }
    }
    if raw.is_empty() {
        return Err("no monitors found".into());
    }
    let min_x = raw.iter().map(|display| display.x).min().unwrap_or(0);
    let min_y = raw.iter().map(|display| display.y).min().unwrap_or(0);
    let max_x = raw
        .iter()
        .map(|display| display.x + display.width)
        .max()
        .unwrap_or(1);
    let max_y = raw
        .iter()
        .map(|display| display.y + display.height)
        .max()
        .unwrap_or(1);
    raw.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| a.id.to_ascii_lowercase().cmp(&b.id.to_ascii_lowercase()))
    });
    if !raw.iter().any(|display| display.is_primary) {
        if let Some(first) = raw.first_mut() {
            first.is_primary = true;
        }
    }
    let displays = raw
        .into_iter()
        .map(|display| DisplayInfo {
            id: display.id,
            metrics: DisplayMetrics::new(
                display.x - min_x,
                display.y - min_y,
                display.width,
                display.height,
                display.work_x - min_x,
                display.work_y - min_y,
                display.work_w,
                display.work_h,
                display.scale,
            ),
            is_primary: display.is_primary,
        })
        .collect();
    Ok(DesktopLayout {
        displays,
        origin_x: min_x,
        origin_y: min_y,
        width: (max_x - min_x).max(1),
        height: (max_y - min_y).max(1),
    })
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
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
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

/// True when the foreground window is the desktop shell or another window owned by this process
/// (dock, notch, overlay, or the widget host itself). The gallery panel should only stay raised
/// above the shell band in that state; a normal app focused via Alt+Tab (or a capture tool) must
/// cover the panel instead of having it float on top.
pub fn foreground_is_desktop_or_own() -> bool {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() {
            return true;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(foreground, Some(&mut pid));
        if pid == std::process::id() {
            return true;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(foreground, &mut class);
        let class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
        matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    }
}

/// Temporarily raises the gallery host above every other topmost window without activating it.
/// Toggling topmost is required: `SetWindowPos(HWND_TOPMOST)` alone does not move an already
/// topmost window above the always-on-top Tauri dock/notch windows.
pub fn raise_for_gallery(hwnd: HWND) {
    unsafe {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
    }
}

/// Small helpers for decoding `WM_*` client coordinates (work for negative coordinates too).
pub fn loword_x(lparam: LPARAM) -> i32 {
    (lparam.0 & 0xffff) as u16 as i16 as i32
}

pub fn hiword_y(lparam: LPARAM) -> i32 {
    ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32
}

/// Enables Windows 11 host-backdrop brush access for a window (needed by
/// `Compositor::CreateHostBackdropBrush` on Win32 desktop windows). Returns false on older builds.
pub fn enable_host_backdrop(hwnd: HWND) -> bool {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
    let enabled = BOOL(1);
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            &enabled as *const BOOL as *const c_void,
            std::mem::size_of::<BOOL>() as u32,
        )
        .is_ok()
    }
}

/// Screen-space rectangles occupied by visible desktop icon cells on the primary desktop. Used so
/// widget slots avoid covering desktop icons. Returns an empty list when icons are hidden or the
/// shell view cannot be queried.
pub fn desktop_icon_rects() -> Vec<Rect> {
    const CLSID_SHELL_WINDOWS: GUID = GUID::from_u128(0x9ba05972_f6a8_11cf_a442_00a0c90a8f39);
    unsafe {
        let Ok(windows) =
            CoCreateInstance::<_, IShellWindows>(&CLSID_SHELL_WINDOWS, None, CLSCTX_ALL)
        else {
            return Vec::new();
        };
        let mut hwnd = 0i32;
        let empty = VARIANT::default();
        let Ok(dispatch) =
            windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)
        else {
            return Vec::new();
        };
        let Ok(provider) = dispatch.cast::<IServiceProvider>() else {
            return Vec::new();
        };
        let Ok(browser) = provider.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else {
            return Vec::new();
        };
        let Ok(view) = browser.QueryActiveShellView() else {
            return Vec::new();
        };
        let Ok(folder) = view.cast::<IFolderView>() else {
            return Vec::new();
        };
        let Ok(view_hwnd) = IUnknown_GetWindow(&view) else {
            return Vec::new();
        };
        if !IsWindowVisible(view_hwnd).as_bool() {
            return Vec::new();
        }
        let mut origin = POINT::default();
        if !ClientToScreen(view_hwnd, &mut origin).as_bool() {
            return Vec::new();
        }
        let mut spacing = POINT::default();
        if folder.GetSpacing(&mut spacing).is_err() || spacing.x <= 0 || spacing.y <= 0 {
            spacing = folder.GetDefaultSpacing().unwrap_or(POINT { x: 96, y: 96 });
        }
        let cell_w = spacing.x.max(32) as f32;
        let cell_h = spacing.y.max(32) as f32;
        let Ok(count) = folder.ItemCount(SVGIO_ALLVIEW) else {
            return Vec::new();
        };
        let mut rects = Vec::new();
        for index in 0..count {
            let Ok(pidl) = folder.Item(index) else {
                continue;
            };
            if let Ok(position) = folder.GetItemPosition(pidl) {
                rects.push(Rect::new(
                    (origin.x + position.x) as f32,
                    (origin.y + position.y) as f32,
                    cell_w,
                    cell_h,
                ));
            }
            CoTaskMemFree(Some(pidl as *const c_void));
        }
        rects
    }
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

struct EditModeScan {
    handles: Vec<isize>,
    shell: HWND,
}

unsafe extern "system" fn minimize_normal_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let scan = &mut *(lparam.0 as *mut EditModeScan);
    if hwnd == scan.shell || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }
    // Skip DWM-cloaked windows: suspended UWP apps (including Settings after closing its window),
    // windows on other virtual desktops, and cloaked shell helpers. Minimizing and restoring
    // those would pop previously closed apps back onto the desktop when edit mode ends.
    let mut cloaked = 0u32;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
    {
        return BOOL(1);
    }
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if ex_style & WS_EX_TOOLWINDOW.0 != 0
        || (ex_style & WS_EX_APPWINDOW.0 == 0 && GetWindowTextLengthW(hwnd) == 0)
    {
        return BOOL(1);
    }
    let mut class = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut class);
    let class_name = String::from_utf16_lossy(&class[..len.max(0) as usize]);
    if matches!(
        class_name.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
    ) {
        return BOOL(1);
    }
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err()
        || rect.right - rect.left < 80
        || rect.bottom - rect.top < 80
    {
        return BOOL(1);
    }
    // Minimize only ordinary visible app windows; restore exactly these handles when Done closes
    // edit mode, so the user's previous window layout comes back deterministically.
    if ShowWindow(hwnd, SW_MINIMIZE).as_bool() {
        scan.handles.push(hwnd.0 as isize);
    }
    BOOL(1)
}

/// Shows the desktop for widget edit mode by minimizing ordinary app windows. Returns the handles
/// that were minimized; pass them to [`restore_windows_after_edit_mode`] on Done.
pub fn minimize_windows_for_edit_mode() -> Vec<isize> {
    let mut scan = EditModeScan {
        handles: Vec::new(),
        shell: unsafe { GetShellWindow() },
    };
    unsafe {
        let _ = EnumWindows(
            Some(minimize_normal_window),
            LPARAM(&mut scan as *mut EditModeScan as isize),
        );
    }
    scan.handles
}

/// Restores windows minimized when edit mode started, provided they are still minimized.
pub fn restore_windows_after_edit_mode(handles: &[isize]) {
    for raw in handles {
        let hwnd = HWND(*raw as *mut std::ffi::c_void);
        unsafe {
            if IsWindow(Some(hwnd)).as_bool() && IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
        }
    }
}

/// True while Windows' screen-capture UI (Snipping Tool / Print Screen overlay) has a visible
/// window. Mirrors the detection used by Bloom's Tauri shell so edit-mode widgets can step out of
/// the way of the capture overlay.
pub fn is_capture_ui_present() -> bool {
    struct Scan {
        found: bool,
        own_pid: u32,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let scan = &mut *(lparam.0 as *mut Scan);
        if scan.found {
            return BOOL(0);
        }
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != 0 && pid != scan.own_pid {
            if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut buf = [0u16; 512];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(
                    handle,
                    PROCESS_NAME_WIN32,
                    PWSTR(buf.as_mut_ptr()),
                    &mut len,
                )
                .is_ok()
                {
                    let path = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
                    let name = path.rsplit('\\').next().unwrap_or("");
                    if matches!(
                        name,
                        "snippingtool.exe" | "screenclippinghost.exe" | "screensketch.exe"
                    ) {
                        scan.found = true;
                    }
                }
                let _ = CloseHandle(handle);
            }
        }
        if !scan.found {
            let mut class_buf = [0u8; 256];
            let len = GetClassNameA(hwnd, &mut class_buf);
            let class = std::str::from_utf8(&class_buf[..len.max(0) as usize])
                .unwrap_or("")
                .to_lowercase();
            if class.contains("snipping") {
                scan.found = true;
            }
        }
        BOOL(1)
    }
    let mut scan = Scan {
        found: false,
        own_pid: std::process::id(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut scan as *mut Scan as isize));
    }
    scan.found
}
