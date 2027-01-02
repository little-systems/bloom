//! Native widget host: one desktop-layer DirectComposition/Direct2D window per display (primary
//! display in this slice), its input window, gallery, and the widget UI loop.
//!
//! The host owns no persistence. User-originated layout changes are reported as
//! [`WidgetEvent::LayoutChanged`] so the embedding app can save them through its settings path.

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{ScreenToClient, UpdateWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, RoInitialize, DQTAT_COM_STA,
    DQTYPE_THREAD_CURRENT, RO_INIT_SINGLETHREADED,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetCursorPos, GetForegroundWindow,
    GetMessageW, IsWindow, KillTimer, LoadCursorW, PeekMessageW, PostMessageW, SetCursor,
    SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow,
    TranslateMessage, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, HWND_TOP, IDC_ARROW, IDC_HAND,
    IDC_IBEAM, IDC_SIZEALL, LWA_ALPHA, MA_ACTIVATE, MA_NOACTIVATE, MSG, PM_NOREMOVE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOWNOACTIVATE, WINDOWPOS,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CHAR, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_SETCURSOR, WM_SETTINGCHANGE,
    WM_TIMER, WM_WINDOWPOSCHANGING, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::UI::Composition::{ContainerVisual, Visual};
use windows_numerics::{Matrix3x2, Vector3};

use crate::battery_view::BatteryInfo;
use crate::calendar::{move_month, next_minute_delay_ms, same_day, LocalTime};
use crate::calendar_view::{self, CalAction, CalendarHit};
use crate::clock_view;
use crate::desktop::{
    desktop_above_anchor, desktop_layout, enable_host_backdrop, foreground_is_desktop_or_own,
    hiword_y, is_capture_ui_present, load_window_pointer, loword_x, minimize_windows_for_edit_mode,
    raise_for_gallery, register_class, restore_windows_after_edit_mode, send_to_desktop,
    set_full_region, set_union_region, store_window_pointer, DesktopLayout, DisplayInfo,
};
use crate::devices::DeviceBattery;
use crate::fonts;
use crate::gallery_view::{self, GalleryHit};
use crate::geometry::{
    default_new_position, design_size_dip, free_drag_rect, legacy_widget_rect_px,
    legacy_widget_size_dip, nearest_free_slot, nearest_free_slot_avoiding, quantize_placement,
    slot_placement, slot_rect, widget_rect_px, widget_size_px, DisplayMetrics, Rect, GAP_DIP,
    LEGACY_GAP_DIP, LEGACY_LAYOUT_SCALE,
};
use crate::gfx::{Gfx, Layer};
use crate::glass::{Glass, Shape};
use crate::layout::{Placement, WidgetInstance, WidgetKind, WidgetLayout, WidgetSize};
use crate::media::{MediaAction, MediaData};
use crate::media_view::{self, MediaInteraction, MediaPart};
use crate::motion::{Animated, Spring};
use crate::notes_view::{self, NotesState};
use crate::photo::{self, ImageFrame};
use crate::photos::{self, SlideshowState};
use crate::registry::{self, WidgetPaintCtx};
use crate::service::{Command, StartConfig, WidgetEvent};
use crate::settings::{ClockStyle, WidgetSettings};
use crate::text_edit::{TextEdit, TextTarget};
use crate::theme::Palette;
use crate::todo_view::{self, TodoHit, TodoState};
use serde_json::Value;

const SHOW_CLASS: PCWSTR = w!("BloomWidgetsShow");
const INPUT_CLASS: PCWSTR = w!("BloomWidgetsInput");
const TIMER_ID: usize = 1;
const REASSERT_TIMER_ID: usize = 2;
const MORPH_TIMER_ID: usize = 3;
const GALLERY_TOP_TIMER_ID: usize = 4;
const MEDIA_ANIM_TIMER_ID: usize = 5;
const PRESS_TIMER_ID: usize = 6;
const CLOCK_FLIP_TIMER_ID: usize = 7;
/// Press-and-hold duration before a widget press shows the move cursor / arms dragging.
const PRESS_HOLD_MS: u32 = 340;
const CLOCK_FLIP_TICK_MS: u32 = 24;
/// Remove badge centre offset from the card's top-right rounded corner (DIPs), and its hit radius.
const REMOVE_BADGE_OFFSET_DIP: f32 = 20.0;
const REMOVE_BADGE_HIT_DIP: f32 = 14.0;
const BADGE_RADIUS_DIP: f32 = 11.0;
const WIDGET_RADIUS_DIP: f32 = 22.0;
/// Bloom dock pill height; the widget library panel sits on top of it like the Add App popup,
/// overlapping by 1 DIP so there is no hairline seam where the surfaces meet.
const GALLERY_DOCK_HEIGHT_DIP: f32 = 52.0;
const GALLERY_DOCK_OVERLAP_DIP: f32 = 1.0;
const MORPH_MS: u64 = 240;
/// Spacing between the edit-mode badges on Photos (move, change-photo, remove).
const PHOTO_BADGE_SPACING_DIP: f32 = 30.0;
const WM_APP_WAKE: u32 = crate::service::WM_APP_WAKE;
const WM_APP_REASSERT: u32 = WM_APP + 2;
const WM_APP_CAPTURE: u32 = WM_APP + 3;
/// WM_MOUSELEAVE (defined in Win32::UI::Controls in windows-rs; kept local so this module does
/// not need that feature).
const WM_MOUSELEAVE: u32 = 0x02a3;

/// Input HWND woken by the foreground WinEvent hook. The first slice runs one host, so one target
/// is sufficient; multi-display hosts should replace this with an HWND -> host map.
static FOREGROUND_TARGET: AtomicIsize = AtomicIsize::new(0);

/// Top-level windows appearing (Snipping Tool overlay, Print Screen host) wake the host
/// immediately so edit-mode capture hiding does not wait for the fallback poll timer.
unsafe extern "system" fn capture_window_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if hwnd.0.is_null() || id_object != 0 || id_child != 0 {
        return;
    }
    let target = FOREGROUND_TARGET.load(Ordering::Relaxed);
    if target != 0 {
        let _ = PostMessageW(
            Some(HWND(target as *mut c_void)),
            WM_APP_CAPTURE,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

unsafe extern "system" fn foreground_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    let target = FOREGROUND_TARGET.load(Ordering::Relaxed);
    if target != 0 {
        let _ = PostMessageW(
            Some(HWND(target as *mut _)),
            WM_APP_REASSERT,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum InputEvent {
    Move(i32, i32),
    Leave,
    LDown(i32, i32),
    LUp(i32, i32),
    Wheel(i32, i32, i32),
    Timer,
    /// Retire finished square/tile morph snapshots.
    CleanupMorph,
    /// Keep the gallery host above the always-on-top dock/notch windows while editing.
    KeepGalleryTop,
    /// Advance hover/press spring animations on the classic media player.
    MediaAnimTick,
    /// Press-and-hold elapsed on a desktop widget press: arm the move gesture.
    PressHold,
    /// Advance the Split-style clock digit flip animation.
    ClockFlipTick,
    /// Monitor resolution/DPI (or display settings) changed; re-read metrics and repaint at scale.
    DisplayChanged,
    /// WM_CHAR from the active inline text editor.
    Char(u32),
    /// WM_KEYDOWN (navigation keys only; text input arrives through `Char`).
    Key(u32),
    /// Input window lost focus; commit any active inline edit.
    Blur,
    /// Put the host back in the desktop layer, then run `followups` short delayed passes so the
    /// shell's Win+D / Show Desktop animation cannot finish by raising itself above the widgets.
    Reassert {
        followups: u8,
    },
}

pub(crate) struct HostShared {
    queue: Mutex<VecDeque<InputEvent>>,
    gallery_open: Arc<AtomicBool>,
    /// Cursor shown by WM_SETCURSOR: 0 = arrow, 1 = four-way pan, 2 = hand, 3 = I-beam.
    cursor: AtomicU8,
    /// Host-client rectangles of widgets that accept inline text input (To-Do/Notes). Clicks there
    /// may activate the input window so Windows delivers keyboard messages.
    activatable: Mutex<Vec<Rect>>,
    /// Foreground window before the input window was activated for inline editing.
    previous_foreground: AtomicIsize,
}

fn shared_from_hwnd(hwnd: HWND) -> Option<&'static HostShared> {
    let pointer = load_window_pointer(hwnd);
    if pointer.is_null() {
        None
    } else {
        // The Arc<HostShared> is owned by Host and outlives both windows; window procedures run on
        // the host thread while that Arc is alive.
        Some(unsafe { &*(pointer as *const HostShared) })
    }
}

fn push_event(hwnd: HWND, event: InputEvent) {
    let Some(shared) = shared_from_hwnd(hwnd) else {
        return;
    };
    if let Ok(mut queue) = shared.queue.lock() {
        match event {
            InputEvent::Move(x, y) => {
                if let Some(InputEvent::Move(_, _)) = queue.back() {
                    queue.pop_back();
                }
                queue.push_back(InputEvent::Move(x, y));
            }
            InputEvent::Reassert { .. } => {
                let already = queue
                    .iter()
                    .any(|e| matches!(e, InputEvent::Reassert { .. }));
                if !already {
                    queue.push_back(event);
                }
            }
            _ => queue.push_back(event),
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let shared = shared_from_hwnd(hwnd);
    match msg {
        WM_NCHITTEST => LRESULT(1), // HTCLIENT (region already limits where the input window exists)
        WM_MOUSEACTIVATE => {
            let activate = shared.is_some_and(|shared| {
                if shared.gallery_open.load(Ordering::SeqCst) {
                    return false;
                }
                let mut point = POINT::default();
                if unsafe { GetCursorPos(&mut point) }.is_err() {
                    return false;
                }
                let _ = unsafe { ScreenToClient(hwnd, &mut point) };
                let (x, y) = (point.x as f32, point.y as f32);
                shared
                    .activatable
                    .lock()
                    .map(|rects| rects.iter().any(|rect| rect.contains(x, y)))
                    .unwrap_or(false)
            });
            if activate {
                if let Some(shared) = shared {
                    let current = unsafe { GetForegroundWindow() };
                    if current != hwnd && !current.0.is_null() {
                        shared
                            .previous_foreground
                            .store(current.0 as isize, Ordering::SeqCst);
                    }
                }
                LRESULT(MA_ACTIVATE as isize)
            } else {
                LRESULT(MA_NOACTIVATE as isize)
            }
        }
        WM_SETCURSOR => {
            // A null class cursor makes Windows show the busy/app-starting arrow over the widget
            // host. Show the hand over interactive controls, four-way cursor while panning, I-beam
            // over text widgets.
            let mode = shared.map_or(0, |shared| shared.cursor.load(Ordering::Relaxed));
            let cursor = match mode {
                1 => IDC_SIZEALL,
                2 => IDC_HAND,
                3 => IDC_IBEAM,
                _ => IDC_ARROW,
            };
            if let Ok(cursor) = unsafe { LoadCursorW(None, cursor) } {
                unsafe {
                    SetCursor(Some(cursor));
                }
            }
            LRESULT(1)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_WINDOWPOSCHANGING => {
            if let Some(shared) = shared {
                if !shared.gallery_open.load(Ordering::SeqCst) {
                    let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                    // Win+D / Show Desktop minimizes windows to -32000,-32000. Refuse the move/size
                    // so desktop widgets stay where they are.
                    if wp.x == -32000 || wp.y == -32000 {
                        wp.flags |= SWP_NOMOVE | SWP_NOSIZE;
                    }
                    // Windows has no public "always on bottom" style. Insert the widget host
                    // directly above the desktop shell window (Progman / the WorkerW that owns
                    // SHELLDLL_DefView), which keeps it above the wallpaper and icons but below
                    // every normal app window. A foreground hook re-anchors it after Win+D /
                    // Show Desktop raises the shell above ordinary bottom-most windows.
                    wp.hwndInsertAfter = desktop_above_anchor(hwnd).unwrap_or(HWND_TOP);
                    wp.flags &= !SWP_NOZORDER;
                    wp.flags |= SWP_NOACTIVATE;
                }
            }
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_APP_REASSERT => {
            push_event(hwnd, InputEvent::Reassert { followups: 2 });
            LRESULT(0)
        }
        WM_APP_CAPTURE => {
            push_event(hwnd, InputEvent::KeepGalleryTop);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut track);
            push_event(hwnd, InputEvent::Move(loword_x(lparam), hiword_y(lparam)));
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            push_event(hwnd, InputEvent::Leave);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let _ = SetCapture(hwnd);
            push_event(hwnd, InputEvent::LDown(loword_x(lparam), hiword_y(lparam)));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            push_event(hwnd, InputEvent::LUp(loword_x(lparam), hiword_y(lparam)));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xffff) as u16 as i16 as i32;
            // WM_MOUSEWHEEL carries screen coordinates; convert them to host-client coordinates.
            let mut point = POINT {
                x: loword_x(lparam),
                y: hiword_y(lparam),
            };
            let _ = ScreenToClient(hwnd, &mut point);
            push_event(hwnd, InputEvent::Wheel(point.x, point.y, delta));
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ID {
                push_event(hwnd, InputEvent::Timer);
            } else if wparam.0 == REASSERT_TIMER_ID {
                push_event(hwnd, InputEvent::Reassert { followups: 0 });
            } else if wparam.0 == MORPH_TIMER_ID {
                push_event(hwnd, InputEvent::CleanupMorph);
            } else if wparam.0 == GALLERY_TOP_TIMER_ID {
                push_event(hwnd, InputEvent::KeepGalleryTop);
            } else if wparam.0 == MEDIA_ANIM_TIMER_ID {
                push_event(hwnd, InputEvent::MediaAnimTick);
            } else if wparam.0 == PRESS_TIMER_ID {
                push_event(hwnd, InputEvent::PressHold);
            } else if wparam.0 == CLOCK_FLIP_TIMER_ID {
                push_event(hwnd, InputEvent::ClockFlipTick);
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            push_event(hwnd, InputEvent::DisplayChanged);
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        WM_CHAR => {
            push_event(hwnd, InputEvent::Char(wparam.0 as u32));
            LRESULT(0)
        }
        WM_KEYDOWN => {
            push_event(hwnd, InputEvent::Key(wparam.0 as u32));
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            push_event(hwnd, InputEvent::Blur);
            LRESULT(0)
        }
        _ => windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn now_local() -> LocalTime {
    let raw = unsafe { GetLocalTime() };
    LocalTime {
        year: raw.wYear as i32,
        month: raw.wMonth as u32,
        day: raw.wDay as u32,
        weekday: raw.wDayOfWeek as u32,
        hour: raw.wHour as u32,
        minute: raw.wMinute as u32,
        second: raw.wSecond as u32,
        millis: raw.wMilliseconds as u32,
    }
}

/// Reads Unicode text from the Windows clipboard for Ctrl+V in To-Do/Notes inline editors.
fn read_clipboard_text() -> Option<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    let format = CF_UNICODETEXT.0 as u32;
    unsafe {
        if IsClipboardFormatAvailable(format).is_err() || OpenClipboard(None).is_err() {
            return None;
        }
        let result = (|| {
            let handle = GetClipboardData(format).ok()?;
            let hglobal = HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let len = GlobalSize(hglobal) / 2;
            let slice = std::slice::from_raw_parts(ptr, len);
            let end = slice.iter().position(|unit| *unit == 0).unwrap_or(len);
            let text = String::from_utf16_lossy(&slice[..end]);
            let _ = GlobalUnlock(hglobal);
            Some(text)
        })();
        let _ = CloseClipboard();
        result
    }
}

fn read_battery() -> BatteryInfo {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return BatteryInfo::default();
    }
    let no_battery = status.BatteryFlag & 128 != 0 || status.BatteryLifePercent > 100;
    let percent = (!no_battery).then_some(status.BatteryLifePercent);
    BatteryInfo {
        percent,
        charging: !no_battery && status.BatteryFlag & 8 != 0,
        plugged_in: status.ACLineStatus == 1,
    }
}

fn err<T>(result: windows::core::Result<T>) -> Result<T, String> {
    result.map_err(|e| e.to_string())
}

fn snap_spring() -> Spring {
    // Framer-style magnetic snap: quick, gently overdamped.
    Spring::from_framer(420.0, 32.0, 1.0)
}

/// Newly added Clock/Battery/Weather/Photos widgets start as squares, Calendar and Now Playing as
/// wide tiles; every widget can be toggled afterwards.
fn default_size(kind: WidgetKind) -> WidgetSize {
    crate::registry::manifest(kind).default_size
}

struct WidgetView {
    id: String,
    kind: WidgetKind,
    size: WidgetSize,
    /// Monitor device id of the display this widget currently lives on.
    display_id: String,
    /// Cached metrics of that display (window-local coordinates, its own DPI and widget scale).
    display: DisplayMetrics,
    glass: Glass,
    /// Active painted content layer.
    content: Layer,
    /// Old-size snapshots fading out after a square/tile morph resize.
    outgoing: Vec<Layer>,
    year: i32,
    month: u32,
    /// Committed/target rectangle in host-window physical pixels (used for hit-testing and region).
    rect: Rect,
    /// Photos: loaded image path (`None` = empty placeholder), decoded image, and visible crop
    /// centre (`0.5` = centre) plus zoom (`1.0` = fill the card).
    photo_path: Option<String>,
    photo: Option<ImageFrame>,
    photo_focus: [f32; 2],
    photo_zoom: f32,
    /// Photos slideshow mirror of `state.slideshow` plus scanned playlist and next tick deadline.
    slideshow: SlideshowRuntime,
    /// Split-style clock minute rollover animation state.
    clock_flip: Option<ClockFlipState>,
    /// Widget-owned JSON state mirrored from `WidgetInstance::state` (To-Do/Notes/etc.).
    state: Value,
}

struct ClockFlipState {
    from_hour: String,
    from_minute: String,
    from_suffix: String,
    hour_changed: bool,
    minute_changed: bool,
    suffix_changed: bool,
    started: Instant,
}

struct SlideshowRuntime {
    state: Option<SlideshowState>,
    playlist: Vec<std::path::PathBuf>,
    index: usize,
    rng: u64,
    next_due: Option<Instant>,
}

impl SlideshowRuntime {
    fn new(id: &str) -> Self {
        Self {
            state: None,
            playlist: Vec::new(),
            index: 0,
            rng: photos::seed_rng(id),
            next_due: None,
        }
    }

    fn configured(&self) -> bool {
        self.state.as_ref().is_some_and(SlideshowState::configured)
    }

    fn badge_visible(&self) -> bool {
        self.configured()
    }
}

/// Loads (or clears) a Photos view's image only when its path changed. `create_view` starts with
/// `photo_path: None` so a persisted photo or slideshow slide is decoded on the first sync.
fn load_view_photo(view: &mut WidgetView, path: Option<&str>) {
    if view.kind != WidgetKind::Photos {
        return;
    }
    let custom = path
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_string);
    if view.photo_path == custom {
        return;
    }
    view.photo_path = custom.clone();
    view.photo = custom
        .as_deref()
        .and_then(|path| photo::decode_file(std::path::Path::new(path), 1024));
}

/// Reconciles a Photos view with its slideshow state and single-photo fallback. Inactive
/// slideshows and paused/viewing-edit-mode widgets carry no deadline, so the host falls back to
/// its minute wake timer and never polls while idle.
fn refresh_view_photos(
    view: &mut WidgetView,
    state: &Value,
    custom_photo: Option<&str>,
    gallery_open: bool,
    now: Instant,
) {
    if view.kind != WidgetKind::Photos {
        return;
    }
    let desired = SlideshowState::from_widget_state(state);
    let changed = view.slideshow.state.as_ref() != Some(&desired);
    if changed {
        view.slideshow.state = Some(desired.clone());
        view.slideshow.playlist = if desired.enabled {
            photos::discover_images(&desired.folders, photos::MAX_IMAGES)
        } else {
            Vec::new()
        };
        view.slideshow.index = 0;
        if desired.configured() && !view.slideshow.playlist.is_empty() && desired.shuffle {
            view.slideshow.index =
                photos::random_start(view.slideshow.playlist.len(), &mut view.slideshow.rng);
        }
    }
    let active = view
        .slideshow
        .state
        .as_ref()
        .is_some_and(SlideshowState::configured)
        && !view.slideshow.playlist.is_empty();
    if active {
        if let Some(path) = view.slideshow.playlist.get(view.slideshow.index) {
            let path = path.to_string_lossy().to_string();
            if view.photo_path.as_deref() != Some(path.as_str()) || view.photo.is_none() {
                load_view_photo(view, Some(&path));
            }
        }
        let interval = view
            .slideshow
            .state
            .as_ref()
            .map(SlideshowState::interval)
            .unwrap_or_else(|| Duration::from_secs(photos::DEFAULT_INTERVAL_SECS as u64));
        let paused = view
            .slideshow
            .state
            .as_ref()
            .is_some_and(|state| state.paused);
        let should_run = !paused && !gallery_open && view.slideshow.playlist.len() > 1;
        view.slideshow.next_due = if should_run {
            if changed || view.slideshow.next_due.is_none() {
                Some(now + interval)
            } else {
                view.slideshow.next_due
            }
        } else {
            None
        };
    } else {
        view.slideshow.next_due = None;
        load_view_photo(view, custom_photo);
    }
}

/// The interactive action a normal-mode widget click will perform on release, unless the press
/// turns into a drag first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NormalClick {
    None,
    Media(MediaPart),
    Calendar(CalAction),
    Todo(TodoHit),
    Notes,
}

/// A left-button press on a desktop widget in normal mode. Control actions are deferred to
/// release so the same press can become a widget move (drag) like macOS desktop widgets.
struct NormalPress {
    id: String,
    start_x: f32,
    start_y: f32,
    rect: Rect,
    scale: f32,
    design: (f32, f32),
    click: NormalClick,
    hold_armed: bool,
}

struct PhotoPanDrag {
    id: String,
    start_x: f32,
    start_y: f32,
    start_focus: [f32; 2],
    scale: f32,
    moved: bool,
}

struct WidgetDrag {
    id: String,
    grab_dx: f32,
    grab_dy: f32,
    start_x: f32,
    start_y: f32,
    moved: bool,
    /// Placement and display before the drag, restored if no free slot exists at the drop point.
    original: Placement,
    original_display: String,
}

struct GalleryDrag {
    kind: WidgetKind,
    start_x: f32,
    start_y: f32,
    cur_x: f32,
    cur_y: f32,
    dragging: bool,
}

struct GalleryState {
    content: Layer,
    ghost: Layer,
    open: bool,
    /// True while a Snipping Tool capture is active: the panel is hidden and the host is demoted
    /// to the desktop layer so the capture overlay works and widgets can be captured cleanly.
    capture_hidden: bool,
    /// True while the edit-mode host is currently raised above the always-on-top dock/notch band.
    raised: bool,
    hovered: Option<WidgetKind>,
    close_hover: bool,
    drag: Option<GalleryDrag>,
    panel_rect: Rect,
    /// Ordinary app windows minimized when edit mode opened; restored on Done.
    minimized_windows: Vec<isize>,
}

/// Where the current gallery mouse press started, so releasing a badge click on a widget never
/// counts as an "outside the panel" click that leaves edit mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GalleryPress {
    /// Press started on the library panel (a release on Done closes edit mode).
    Panel,
    /// Press started on empty desktop (a release on empty desktop closes edit mode).
    Outside,
}

pub(crate) struct Host {
    gfx: std::rc::Rc<Gfx>,
    root: ContainerVisual,
    show: HWND,
    input: HWND,
    /// Every monitor in the host window's client coordinates (window-local, sorted primary first).
    displays: Vec<DisplayInfo>,
    /// Screen coordinates of the spanning host window's top-left.
    window_origin_x: i32,
    window_origin_y: i32,
    window_width: i32,
    window_height: i32,
    /// Device id of the display whose screen hosts the widget library panel.
    active_display: String,
    shared: Arc<HostShared>,
    settings: WidgetSettings,
    /// True when Windows enabled host-backdrop brush access for the show window.
    backdrop_available: bool,
    /// Dock bar width in DIPs reported by the shell, used to float the library panel when the
    /// dock is narrower; `None` keeps the attached square-bottom layout.
    dock_width_dip: Option<f32>,
    /// Screen-space notch pill bounds in physical pixels; widget slots keep a full gap clear of them.
    notch_rects_screen: Vec<Rect>,
    /// Screen-space desktop icon cells so widget slots never cover icons.
    icon_rects_screen: Vec<Rect>,
    layout: WidgetLayout,
    views: Vec<WidgetView>,
    gallery: GalleryState,
    gallery_press: Option<GalleryPress>,
    /// Widget hovered in edit mode; paints the remove badge on top of that card.
    edit_hover: Option<String>,
    hover: Option<(String, CalAction)>,
    /// Active normal-mode press/drag gesture on a desktop widget.
    normal_press: Option<NormalPress>,
    drag: Option<WidgetDrag>,
    photo_pan: Option<PhotoPanDrag>,
    now: LocalTime,
    battery: BatteryInfo,
    /// Connected-device battery list fed by the shell's Bluetooth worker.
    battery_devices: Vec<DeviceBattery>,
    media: MediaData,
    /// Smoothed five-bar visualizer values (`0.10..=1.15`) for the classic Now Playing player,
    /// plus the spring target/velocity/time state matching Bloom's Framer spring
    /// (stiffness 600, damping 30, mass 0.5).
    visualizer: [f32; 5],
    visualizer_target: [f32; 5],
    visualizer_velocity: [f32; 5],
    visualizer_at: Option<Instant>,
    visualizer_last_paint: Option<Instant>,
    /// System output volume (`0.0..=1.0`, muted = 0) shown by the classic volume row.
    volume: f32,
    /// Interactive Now Playing hover/press/drag state.
    media_hover: Option<(String, MediaPart)>,
    media_pressed: Option<(String, MediaPart)>,
    media_volume_drag: Option<String>,
    /// Widget whose Now Playing hover/press spring animations are currently being painted.
    media_anim_id: Option<String>,
    media_anim_running: bool,
    media_prev_scale: Animated,
    media_play_scale: Animated,
    media_next_scale: Animated,
    media_art_scale: Animated,
    media_title_hover: Animated,
    media_volume_hover: Animated,
    /// Decoded artwork/source icon for Now Playing and the URL key it was decoded from.
    media_image: Option<ImageFrame>,
    media_image_key: Option<(String, bool)>,
    media_image_cover: bool,
    /// Active inline text editor for a To-Do or Notes widget, if any.
    text_edit: Option<TextEdit>,
    /// Remaining delayed desktop-layer reassert passes after a foreground change.
    reassert_left: u8,
    layout_shared: Arc<RwLock<WidgetLayout>>,
    gallery_shared: Arc<AtomicBool>,
    on_event: Box<dyn Fn(WidgetEvent) + Send>,
    _target: Box<dyn std::any::Any>,
}

fn load_desktop_layout(widget_scale: f32) -> Result<DesktopLayout, String> {
    let mut layout = desktop_layout()?;
    for display in &mut layout.displays {
        display.metrics = display.metrics.with_widget_scale(widget_scale);
    }
    Ok(layout)
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// Movement threshold (in physical pixels) before a desktop press becomes a widget drag. A
/// press-and-hold arms a smaller threshold so slow, deliberate drags respond quickly.
fn normal_press_passed_threshold(hold_armed: bool, dx: f32, dy: f32, scale: f32) -> bool {
    let threshold = if hold_armed { 2.0 } else { 5.0 } * scale;
    dx * dx + dy * dy > threshold * threshold
}

/// Desktop icon cells and notch pills that belong to `display`, converted from screen space into
/// host-window client coordinates. Widget slots on this display must stay clear of them.
fn blocked_rects_for(
    display: &DisplayInfo,
    icons_screen: &[Rect],
    notches_screen: &[Rect],
    window_origin: (i32, i32),
) -> Vec<Rect> {
    let metrics = display.metrics;
    let bounds = Rect::new(
        metrics.origin_x as f32,
        metrics.origin_y as f32,
        metrics.width as f32,
        metrics.height as f32,
    );
    let (ox, oy) = (window_origin.0 as f32, window_origin.1 as f32);
    let mut blocked = Vec::new();
    for rect in icons_screen {
        let local = Rect::new(rect.x - ox, rect.y - oy, rect.w, rect.h);
        if rects_overlap(local, bounds) {
            blocked.push(local);
        }
    }
    let gap = metrics.gap_px();
    for rect in notches_screen {
        let local = Rect::new(rect.x - ox, rect.y - oy, rect.w, rect.h);
        if rects_overlap(local, bounds) {
            blocked.push(Rect::new(
                local.x - gap,
                local.y - gap,
                local.w + gap * 2.0,
                local.h + gap * 2.0,
            ));
        }
    }
    blocked
}

fn primary_display_index_in(displays: &[DisplayInfo]) -> usize {
    displays
        .iter()
        .position(|display| display.is_primary)
        .unwrap_or(0)
}

fn display_index_for_ref_in(displays: &[DisplayInfo], reference: &str) -> Option<usize> {
    let reference = reference.trim();
    if reference.eq_ignore_ascii_case("primary") {
        return displays
            .iter()
            .position(|display| display.is_primary)
            .or(Some(0));
    }
    displays
        .iter()
        .position(|display| display.id.eq_ignore_ascii_case(reference))
}

fn display_index_in(displays: &[DisplayInfo], reference: &str) -> usize {
    display_index_for_ref_in(displays, reference)
        .unwrap_or_else(|| primary_display_index_in(displays))
}

fn display_ref_for_index_in(displays: &[DisplayInfo], index: usize) -> String {
    let display = &displays[index.min(displays.len() - 1)];
    if display.is_primary {
        "primary".to_string()
    } else {
        display.id.clone()
    }
}

impl Host {
    fn resolve_display_index(&self, reference: &str) -> usize {
        display_index_in(&self.displays, reference)
    }

    fn display_ref_for_index(&self, index: usize) -> String {
        display_ref_for_index_in(&self.displays, index)
    }

    fn display_at_point(&self, x: f32, y: f32) -> usize {
        for (index, display) in self.displays.iter().enumerate() {
            let metrics = display.metrics;
            if x >= metrics.origin_x as f32
                && x < (metrics.origin_x + metrics.width) as f32
                && y >= metrics.origin_y as f32
                && y < (metrics.origin_y + metrics.height) as f32
            {
                return index;
            }
        }
        self.displays
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let center = |display: &DisplayInfo| {
                    let metrics = display.metrics;
                    (
                        metrics.origin_x as f32 + metrics.width as f32 / 2.0,
                        metrics.origin_y as f32 + metrics.height as f32 / 2.0,
                    )
                };
                let (ax, ay) = center(a);
                let (bx, by) = center(b);
                let da = (x - ax) * (x - ax) + (y - ay) * (y - ay);
                let db = (x - bx) * (x - bx) + (y - by) * (y - by);
                da.total_cmp(&db)
            })
            .map(|(index, _)| index)
            .unwrap_or(0)
    }

    fn active_display_index(&self) -> usize {
        self.resolve_display_index(&self.active_display)
    }

    fn active_metrics(&self) -> DisplayMetrics {
        self.displays[self.active_display_index()].metrics
    }

    fn view_display(&self, reference: &str) -> (String, DisplayMetrics) {
        let index = self.resolve_display_index(reference);
        let display = &self.displays[index];
        (display.id.clone(), display.metrics)
    }

    fn display_blocked_rects(&self, display: &DisplayInfo) -> Vec<Rect> {
        blocked_rects_for(
            display,
            &self.icon_rects_screen,
            &self.notch_rects_screen,
            (self.window_origin_x, self.window_origin_y),
        )
    }

    fn emit(&self, event: WidgetEvent) {
        (self.on_event)(event);
    }

    fn set_cursor_mode(&self, mode: u8) {
        self.shared.cursor.store(mode, Ordering::Relaxed);
    }

    /// True when the pointer is over a loaded Photos card in edit mode (widget library open),
    /// where dragging pans the crop and the wheel zooms — excluding the edit-mode badges.
    fn photo_pan_affordance_at(&self, x: f32, y: f32) -> bool {
        if !self.gallery.open {
            return false;
        }
        let Some(index) = self.view_at(x, y) else {
            return false;
        };
        let view = &self.views[index];
        if view.kind != WidgetKind::Photos || view.photo.is_none() {
            return false;
        }
        let display = view.display;
        let scale = display.scale;
        let lx = (x - view.rect.x) / scale;
        let ly = (y - view.rect.y) / scale;
        let (w, h) = display.scaled_widget_size_dip(view.kind, view.size);
        let r2 = REMOVE_BADGE_HIT_DIP * REMOVE_BADGE_HIT_DIP;
        let near = |cx: f32, cy: f32| (lx - cx) * (lx - cx) + (ly - cy) * (ly - cy) <= r2;
        !(near(REMOVE_BADGE_OFFSET_DIP, REMOVE_BADGE_OFFSET_DIP)
            || near(w - REMOVE_BADGE_OFFSET_DIP, REMOVE_BADGE_OFFSET_DIP)
            || near(
                w - REMOVE_BADGE_OFFSET_DIP - PHOTO_BADGE_SPACING_DIP,
                REMOVE_BADGE_OFFSET_DIP,
            )
            || near(w - REMOVE_BADGE_OFFSET_DIP, h - REMOVE_BADGE_OFFSET_DIP)
            || (view.slideshow.badge_visible()
                && near(REMOVE_BADGE_OFFSET_DIP, h - REMOVE_BADGE_OFFSET_DIP)))
    }

    /// The Now Playing interactive part under a host-client point, if any.
    fn media_hover_target_at(&self, x: f32, y: f32) -> Option<(String, MediaPart)> {
        if self.gallery.open || !self.media.has_media {
            return None;
        }
        let index = self.view_at(x, y)?;
        let view = &self.views[index];
        if view.kind != WidgetKind::NowPlaying {
            return None;
        }
        let display = view.display;
        let scale = display.scale;
        let lx = (x - view.rect.x) / scale;
        let ly = (y - view.rect.y) / scale;
        let (dx, dy) = display.to_design_coords(view.size, lx, ly);
        media_view::hit_media_part(view.size, dx, dy).map(|part| (view.id.clone(), part))
    }

    fn media_interaction_for(&self, id: &str, now: Instant) -> MediaInteraction {
        let active = self.media_anim_id.as_deref() == Some(id)
            || self.media_hover.as_ref().is_some_and(|(hid, _)| hid == id)
            || self
                .media_pressed
                .as_ref()
                .is_some_and(|(pid, _)| pid == id);
        if !active {
            return MediaInteraction::default();
        }
        MediaInteraction {
            prev_scale: self.media_prev_scale.value(now),
            play_scale: self.media_play_scale.value(now),
            next_scale: self.media_next_scale.value(now),
            art_scale: self.media_art_scale.value(now),
            title_hover: self.media_title_hover.value(now).clamp(0.0, 1.0),
            volume_hover: self.media_volume_hover.value(now).clamp(0.0, 1.0),
        }
    }

    fn media_anim_active(&self, now: Instant) -> bool {
        [
            &self.media_prev_scale,
            &self.media_play_scale,
            &self.media_next_scale,
            &self.media_art_scale,
            &self.media_title_hover,
            &self.media_volume_hover,
        ]
        .iter()
        .any(|anim| !anim.settled(now))
    }

    /// Retargets the hover/press springs with Bloom's Framer spring parameters (stiffness 400,
    /// damping 25 for buttons/art; a slightly quicker spring for the title/volume hovers).
    fn retarget_media_animation(&mut self) {
        let now = Instant::now();
        let hover = self.media_hover.as_ref().map(|(_, part)| *part);
        let pressed = self.media_pressed.as_ref().map(|(_, part)| *part);
        let hovered = |part: MediaPart| hover == Some(part);
        let is_pressed = |part: MediaPart| pressed == Some(part);
        let button_spring = Spring::from_framer(400.0, 25.0, 1.0);
        let soft_spring = Spring::from_framer(500.0, 35.0, 1.0);
        let retarget = |anim: &mut Animated, target: f32, spring: Spring| {
            if (anim.target() - target).abs() > 0.001 {
                let _ = anim.go(now, target, Some(spring));
            }
        };
        let prev_target = if is_pressed(MediaPart::Previous) {
            0.90
        } else if hovered(MediaPart::Previous) {
            1.20
        } else {
            1.0
        };
        let play_target = if is_pressed(MediaPart::PlayPause) {
            0.95
        } else if hovered(MediaPart::PlayPause) {
            1.20
        } else {
            1.0
        };
        let next_target = if is_pressed(MediaPart::Next) {
            0.90
        } else if hovered(MediaPart::Next) {
            1.20
        } else {
            1.0
        };
        let art_hover = hovered(MediaPart::Art) || hovered(MediaPart::Track);
        let art_press = is_pressed(MediaPart::Art) || is_pressed(MediaPart::Track);
        let art_target = if art_press {
            0.95
        } else if art_hover {
            1.05
        } else {
            1.0
        };
        let title_target = if hovered(MediaPart::Track) { 1.0 } else { 0.0 };
        let volume_target = if hovered(MediaPart::Volume) || self.media_volume_drag.is_some() {
            1.0
        } else {
            0.0
        };
        retarget(&mut self.media_prev_scale, prev_target, button_spring);
        retarget(&mut self.media_play_scale, play_target, button_spring);
        retarget(&mut self.media_next_scale, next_target, button_spring);
        retarget(&mut self.media_art_scale, art_target, button_spring);
        retarget(&mut self.media_title_hover, title_target, soft_spring);
        retarget(&mut self.media_volume_hover, volume_target, soft_spring);
    }

    fn schedule_media_animation(&mut self) {
        let now = Instant::now();
        let active = self.media_anim_active(now);
        if active && !self.media_anim_running {
            self.media_anim_running = true;
            unsafe {
                let _ = SetTimer(Some(self.input), MEDIA_ANIM_TIMER_ID, 15, None);
            }
        }
    }

    fn repaint_now_playing(&self) -> Result<(), String> {
        for index in 0..self.views.len() {
            if self.views[index].kind == WidgetKind::NowPlaying {
                let view = &self.views[index];
                self.paint_view(view)?;
            }
        }
        Ok(())
    }

    fn update_media_hover_at(&mut self, x: f32, y: f32) -> Result<(), String> {
        let target = self.media_hover_target_at(x, y);
        if self.media_hover == target {
            return Ok(());
        }
        if let Some((id, _)) = &target {
            self.media_anim_id = Some(id.clone());
        }
        self.media_hover = target;
        self.retarget_media_animation();
        self.schedule_media_animation();
        self.repaint_now_playing()
    }

    fn clear_media_interaction(&mut self) {
        let had_hover = self.media_hover.take().is_some();
        let had_press = self.media_pressed.take().is_some();
        let had_drag = self.media_volume_drag.take().is_some();
        if had_hover || had_press || had_drag {
            self.retarget_media_animation();
            self.schedule_media_animation();
        }
    }

    /// Clears all hover/press state and snaps the media interaction springs to rest.
    fn reset_media_interaction(&mut self) {
        self.media_hover = None;
        self.media_pressed = None;
        self.media_volume_drag = None;
        self.media_anim_id = None;
        self.media_prev_scale.set(1.0);
        self.media_play_scale.set(1.0);
        self.media_next_scale.set(1.0);
        self.media_art_scale.set(1.0);
        self.media_title_hover.set(0.0);
        self.media_volume_hover.set(0.0);
        if self.media_anim_running {
            self.media_anim_running = false;
            unsafe {
                let _ = KillTimer(Some(self.input), MEDIA_ANIM_TIMER_ID);
            }
        }
    }

    fn apply_volume_from_x(&mut self, id: &str, design_x: f32) -> Result<(), String> {
        let Some(index) = self.view_index(id) else {
            return Ok(());
        };
        let size = self.views[index].size;
        let volume = media_view::volume_from_x(size, design_x);
        if (volume - self.volume).abs() > 0.002 {
            self.volume = volume;
            self.emit(WidgetEvent::SetVolume { volume });
            self.repaint_now_playing()?;
        }
        Ok(())
    }

    fn overlay_size(&self) -> (f32, f32) {
        (self.window_width as f32, self.window_height as f32)
    }

    fn publish_layout(&self) {
        if let Ok(mut guard) = self.layout_shared.write() {
            *guard = self.layout.clone();
        }
    }

    fn commit_layout(&self) {
        self.publish_layout();
        self.emit(WidgetEvent::LayoutChanged {
            layout: self.layout.clone(),
        });
    }

    fn palette(&self) -> Palette {
        Palette::from_settings(&self.settings)
    }

    fn blur_active(&self) -> bool {
        self.settings.blur && self.backdrop_available
    }

    fn refresh_desktop_icons(&mut self) {
        // Kept in screen coordinates; converted into host-window client space per display.
        self.icon_rects_screen = crate::desktop::desktop_icon_rects();
    }

    fn shape_for(&self, display: DisplayMetrics, rect: Rect, radius_dip: f32) -> Shape {
        Shape {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            r: radius_dip * display.widget_scale * display.scale,
        }
    }

    fn widget_shape(&self, display: DisplayMetrics, rect: Rect) -> Shape {
        self.shape_for(display, rect, WIDGET_RADIUS_DIP)
    }

    fn gallery_floats(&self) -> bool {
        gallery_view::overhangs_dock(self.dock_width_dip)
    }

    fn gallery_panel_rect(&self) -> Rect {
        let (w_dip, h_dip) = gallery_view::panel_size();
        let display = self.active_metrics();
        let scale = display.scale;
        let w = w_dip * scale;
        let h = h_dip * scale;
        let screen_left = display.origin_x as f32;
        let screen_bottom = (display.origin_y + display.height) as f32;
        let dock_top = screen_bottom - GALLERY_DOCK_HEIGHT_DIP * scale;
        let bottom = if self.gallery_floats() {
            dock_top - gallery_view::FLOATING_DOCK_GAP_DIP * scale
        } else {
            dock_top + GALLERY_DOCK_OVERLAP_DIP * scale
        };
        Rect::new(
            (screen_left + (display.width as f32 - w) / 2.0).round(),
            (bottom - h).round(),
            w,
            h,
        )
    }

    fn paint_view(&self, view: &WidgetView) -> Result<(), String> {
        self.paint_view_layer(view, &view.content, None)
    }

    /// Paints a view into a specific content layer. `photo_override` lets the slideshow crossfade
    /// paint the incoming slide into a fresh layer while the view already points at the new image.
    fn paint_view_layer(
        &self,
        view: &WidgetView,
        layer: &Layer,
        photo_override: Option<Option<&ImageFrame>>,
    ) -> Result<(), String> {
        let display = view.display;
        let (w, h) = display.scaled_widget_size_dip(view.kind, view.size);
        let hover = match (&self.hover, view.kind) {
            (Some((id, action)), WidgetKind::Calendar) if id == &view.id => Some(*action),
            _ => None,
        };
        let scale = display.scale;
        let now = self.now;
        let settings = &self.settings;
        let gfx = &self.gfx;
        let battery = self.battery;
        let kind = view.kind;
        let size = view.size;
        let year = view.year;
        let month = view.month;
        let media = &self.media;
        let media_image = self.media_image.as_ref();
        let media_image_cover = self.media_image_cover;
        let visualizer = &self.visualizer;
        let volume = self.volume;
        let media_interaction = if kind == WidgetKind::NowPlaying {
            self.media_interaction_for(&view.id, Instant::now())
        } else {
            MediaInteraction::default()
        };
        let battery_devices = &self.battery_devices;
        let photo = match photo_override {
            Some(photo) => photo,
            None => view.photo.as_ref(),
        };
        let photo_focus = view.photo_focus;
        let photo_zoom = view.photo_zoom;
        let state = &view.state;
        let edit = self
            .text_edit
            .as_ref()
            .filter(|edit| edit.widget_id == view.id);
        let show_remove = self.gallery.open && self.edit_hover.as_deref() == Some(view.id.as_str());
        let show_photo_badge = show_remove && kind == WidgetKind::Photos;
        let show_pause_badge = show_photo_badge && view.slideshow.badge_visible();
        let (sx, sy) = display.design_scale(size);
        let clock_flip_frame = view.clock_flip.as_ref().map(|flip| {
            let progress = (flip.started.elapsed().as_secs_f32() * 1000.0
                / crate::clock_view::FLIP_DURATION_MS as f32)
                .clamp(0.0, 1.0);
            crate::clock_view::ClockFlipFrame {
                from_hour: flip.from_hour.clone(),
                from_minute: flip.from_minute.clone(),
                from_suffix: flip.from_suffix.clone(),
                hour_changed: flip.hour_changed,
                minute_changed: flip.minute_changed,
                suffix_changed: flip.suffix_changed,
                progress,
            }
        });
        err(layer.paint(w, h, scale, |dc| {
            // Painters are authored on the 200×200 / 412×200 design canvas; map that canvas onto
            // the current macOS footprint so type, padding, art and controls scale proportionally.
            let mut base = Matrix3x2::default();
            unsafe {
                dc.GetTransform(&mut base);
                let scaled = Matrix3x2 {
                    M11: base.M11 * sx,
                    M12: base.M12,
                    M21: base.M21,
                    M22: base.M22 * sy,
                    M31: base.M31,
                    M32: base.M32,
                };
                dc.SetTransform(&scaled);
            }
            let ctx = WidgetPaintCtx {
                dc,
                dw: &gfx.dwrite,
                gfx,
                size,
                settings,
                now: &now,
                hover,
                year,
                month,
                battery,
                battery_devices,
                media,
                media_image,
                media_image_cover,
                visualizer,
                volume,
                media_interaction: &media_interaction,
                photo,
                photo_focus,
                photo_zoom,
                clock_flip: clock_flip_frame.as_ref(),
                state,
                edit,
            };
            (registry::manifest(kind).paint)(&ctx);
            unsafe {
                dc.SetTransform(&base);
            }
            if show_remove {
                let palette = Palette::from_settings(settings);
                if show_photo_badge {
                    crate::paint::move_badge(
                        dc,
                        gfx,
                        REMOVE_BADGE_OFFSET_DIP,
                        REMOVE_BADGE_OFFSET_DIP,
                        BADGE_RADIUS_DIP,
                        palette.ink(0.92),
                        palette.bg,
                    );
                    crate::paint::photo_badge(
                        dc,
                        gfx,
                        w - REMOVE_BADGE_OFFSET_DIP - PHOTO_BADGE_SPACING_DIP,
                        REMOVE_BADGE_OFFSET_DIP,
                        BADGE_RADIUS_DIP,
                        palette.ink(0.92),
                        palette.bg,
                    );
                    if show_pause_badge {
                        crate::paint::pause_badge(
                            dc,
                            REMOVE_BADGE_OFFSET_DIP,
                            h - REMOVE_BADGE_OFFSET_DIP,
                            BADGE_RADIUS_DIP,
                            palette.ink(0.92),
                            palette.bg,
                        );
                    }
                }
                crate::paint::remove_badge(
                    dc,
                    gfx,
                    w - REMOVE_BADGE_OFFSET_DIP,
                    REMOVE_BADGE_OFFSET_DIP,
                    BADGE_RADIUS_DIP,
                    palette.ink(0.92),
                    palette.bg,
                );
                crate::paint::resize_badge(
                    dc,
                    gfx,
                    w - REMOVE_BADGE_OFFSET_DIP,
                    h - REMOVE_BADGE_OFFSET_DIP,
                    BADGE_RADIUS_DIP,
                    palette.ink(0.92),
                    palette.bg,
                );
            }
        }))
    }

    fn paint_gallery(&self) -> Result<(), String> {
        let scale = self.active_metrics().scale;
        let now = self.now;
        let settings = &self.settings;
        let hovered = self.gallery.hovered;
        let close_hover = self.gallery.close_hover;
        let gfx = &self.gfx;
        let (w, h) = gallery_view::panel_size();
        let floating = self.gallery_floats();
        err(self.gallery.content.paint(w, h, scale, |dc| {
            gallery_view::paint_gallery(
                dc,
                &gfx.dwrite,
                gfx,
                &now,
                settings,
                hovered,
                close_hover,
                floating,
            )
        }))
    }

    fn position_gallery_layer(&self) -> Result<(), String> {
        let panel = self.gallery.panel_rect;
        err(self.gallery.content.visual.SetOffset(Vector3 {
            X: panel.x,
            Y: panel.y,
            Z: 0.0,
        }))
    }

    fn paint_ghost(&self, kind: WidgetKind) -> Result<(), String> {
        let scale = self.active_metrics().scale;
        let now = self.now;
        let settings = &self.settings;
        let gfx = &self.gfx;
        err(self
            .gallery
            .ghost
            .paint(gallery_view::GHOST_W, gallery_view::GHOST_H, scale, |dc| {
                gallery_view::paint_ghost(dc, &gfx.dwrite, gfx, kind, &now, settings)
            }))
    }

    fn create_view(&self, instance: &WidgetInstance) -> Result<WidgetView, String> {
        let palette = self.palette();
        let glass = err(Glass::new(&self.gfx, self.overlay_size()))?;
        err(glass.apply_theme(&palette, self.blur_active()))?;
        let content = err(self.gfx.layer())?;
        err(glass.attach_content(&err(content.visual.cast::<Visual>())?))?;
        let (display_id, display) = self.view_display(&instance.display);
        Ok(WidgetView {
            id: instance.id.clone(),
            kind: instance.kind,
            size: instance.size,
            display_id,
            display,
            glass,
            content,
            outgoing: Vec::new(),
            year: self.now.year,
            month: self.now.month,
            rect: Rect::default(),
            // Start unloaded so the first sync decodes a persisted custom photo.
            photo_path: None,
            photo: None,
            photo_focus: instance.photo_focus.unwrap_or([0.5, 0.5]),
            photo_zoom: instance.photo_zoom.unwrap_or(1.0).clamp(1.0, 4.0),
            slideshow: SlideshowRuntime::new(&instance.id),
            clock_flip: None,
            state: instance.state.clone(),
        })
    }

    /// Migrates a legacy v1 layout (200/412 DIP widgets with 12-DIP gaps) to the current macOS
    /// footprints (164/344 DIP with 16-DIP gaps), keeping each widget's side/centre anchoring and
    /// compacting adjacent rows/columns so saved curated arrangements stay tight instead of
    /// spreading apart. Returns true when the layout was migrated.
    fn migrate_legacy_layout(&mut self) -> bool {
        if !self.layout.is_legacy() {
            return false;
        }
        let displays = self.displays.clone();
        let icons = self.icon_rects_screen.clone();
        let notches = self.notch_rects_screen.clone();
        let origin = (self.window_origin_x, self.window_origin_y);
        let mut entries: Vec<(usize, String, WidgetKind, WidgetSize, Rect)> = self
            .layout
            .widgets
            .iter()
            .map(|widget| {
                let index = display_index_in(&displays, &widget.display);
                let display = displays[index].metrics;
                (
                    index,
                    widget.id.clone(),
                    widget.kind,
                    widget.size,
                    legacy_widget_rect_px(display, widget.size, &widget.placement),
                )
            })
            .collect();
        entries.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.4.y.total_cmp(&b.4.y))
                .then_with(|| a.4.x.total_cmp(&b.4.x))
        });
        let k = LEGACY_LAYOUT_SCALE;
        let mut placed: HashMap<String, Vec<Rect>> = HashMap::new();
        let mut blocked_by: HashMap<String, Vec<Rect>> = HashMap::new();
        for (display_index, id, kind, size, old_rect) in entries {
            let info = &displays[display_index];
            let display = info.metrics;
            let old_scale = display.scale;
            let width_dip = display.width as f32 / old_scale;
            let height_dip = display.height as f32 / old_scale;
            let origin_x = display.origin_x as f32;
            let origin_y = display.origin_y as f32;
            let margin = GAP_DIP * display.widget_scale;
            let k = k * display.widget_scale;
            let (old_w_dip, old_h_dip) = legacy_widget_size_dip(size);
            let (new_w_dip, new_h_dip) = display.scaled_widget_size_dip(kind, size);
            let old_x = (old_rect.x - origin_x) / old_scale;
            let old_y = (old_rect.y - origin_y) / old_scale;
            let center_x = old_x + old_w_dip / 2.0;
            let center_y = old_y + old_h_dip / 2.0;
            let edge_tol = 1.0;
            let old_right = old_x + old_w_dip;
            let old_bottom = old_y + old_h_dip;
            let new_x = if (old_x - LEGACY_GAP_DIP).abs() <= edge_tol {
                // Flush to the left screen edge: keep the same left margin.
                margin
            } else if (width_dip - LEGACY_GAP_DIP - old_right).abs() <= edge_tol {
                // Flush to the right screen edge (e.g. a right-hand tile column).
                width_dip - margin - new_w_dip
            } else if (center_x - width_dip / 2.0).abs() <= edge_tol {
                (width_dip - new_w_dip) / 2.0
            } else {
                // Interior grid column: compact from the top-left origin by the pitch ratio.
                margin + (old_x - LEGACY_GAP_DIP) * k
            };
            let new_y = if (old_y - LEGACY_GAP_DIP).abs() <= edge_tol {
                margin
            } else if (height_dip - LEGACY_GAP_DIP - old_bottom).abs() <= edge_tol {
                height_dip - margin - new_h_dip
            } else if (center_y - height_dip / 2.0).abs() <= edge_tol {
                (height_dip - new_h_dip) / 2.0
            } else {
                margin + (old_y - LEGACY_GAP_DIP) * k
            };
            let target = Rect::new(
                origin_x + new_x * old_scale,
                origin_y + new_y * old_scale,
                new_w_dip * old_scale,
                new_h_dip * old_scale,
            );
            let placed_for = placed.entry(info.id.clone()).or_default();
            let blocked = blocked_by
                .entry(info.id.clone())
                .or_insert_with(|| blocked_rects_for(info, &icons, &notches, origin));
            if let Some((col, row)) =
                nearest_free_slot_avoiding(display, kind, size, target, placed_for, blocked)
                    .or_else(|| nearest_free_slot(display, kind, size, target, placed_for))
            {
                let placement = slot_placement(display, kind, size, col, row);
                self.layout.set_placement(&id, placement);
                placed_for.push(slot_rect(display, kind, size, col, row));
            } else {
                placed_for.push(target);
            }
        }
        self.layout.set_current_version();
        true
    }

    /// Resolves every widget in layout order onto the nearest non-overlapping grid slot on its own
    /// display, keeping the consistent 16-DIP gap. Also snaps older free/overlapping layouts on
    /// startup or sync, and re-homes widgets whose monitor was disconnected onto the primary.
    fn resolve_layout_overlaps(&mut self) {
        self.refresh_desktop_icons();
        let displays = self.displays.clone();
        let icons = self.icon_rects_screen.clone();
        let notches = self.notch_rects_screen.clone();
        let origin = (self.window_origin_x, self.window_origin_y);
        let mut placed_by: HashMap<String, Vec<Rect>> = HashMap::new();
        let mut blocked_by: HashMap<String, Vec<Rect>> = HashMap::new();
        for widget in &mut self.layout.widgets {
            let index = if let Some(index) = display_index_for_ref_in(&displays, &widget.display) {
                index
            } else {
                widget.display = "primary".to_string();
                primary_display_index_in(&displays)
            };
            let info = &displays[index];
            let display = info.metrics;
            let placed = placed_by.entry(info.id.clone()).or_default();
            let blocked = blocked_by
                .entry(info.id.clone())
                .or_insert_with(|| blocked_rects_for(info, &icons, &notches, origin));
            let target = widget_rect_px(display, widget.kind, widget.size, &widget.placement);
            let slot = nearest_free_slot_avoiding(
                display,
                widget.kind,
                widget.size,
                target,
                placed,
                blocked,
            )
            .or_else(|| nearest_free_slot(display, widget.kind, widget.size, target, placed));
            if let Some((col, row)) = slot {
                widget.placement = slot_placement(display, widget.kind, widget.size, col, row);
                placed.push(slot_rect(display, widget.kind, widget.size, col, row));
            } else {
                let quantized =
                    quantize_placement(display, widget.kind, widget.size, &widget.placement);
                placed.push(widget_rect_px(
                    display,
                    widget.kind,
                    widget.size,
                    &quantized,
                ));
                widget.placement = quantized;
            }
        }
    }

    /// Keeps the gallery panel and drag ghost above every widget visual (used after adding widgets
    /// or syncing during edit mode).
    fn raise_gallery_layers(&self) -> Result<(), String> {
        let children = err(self.root.Children())?;
        for visual in [
            self.gallery.content.visual.clone(),
            self.gallery.ghost.visual.clone(),
        ] {
            let _ = children.Remove(&visual);
            err(children.InsertAtTop(&visual))?;
        }
        Ok(())
    }

    fn cleanup_morphs(&mut self) {
        for view in &mut self.views {
            for layer in view.outgoing.drain(..) {
                if let Ok(visual) = layer.visual.cast::<Visual>() {
                    let _ = view.glass.detach_content(&visual);
                }
            }
        }
    }

    /// Reconciles widget views with `self.layout`: prunes removed, creates added, updates sizes and
    /// placements, repaints every view, and restores layout paint order.
    fn sync_views(&mut self) -> Result<(), String> {
        let mut old: Vec<Option<WidgetView>> = self.views.drain(..).map(Some).collect();
        let mut next_views = Vec::with_capacity(self.layout.widgets.len());

        for instance in &self.layout.widgets {
            let slot = old.iter_mut().find(|slot| {
                slot.as_ref()
                    .is_some_and(|view| view.id == instance.id && view.kind == instance.kind)
            });
            let existing = slot.and_then(Option::take);
            let is_new = existing.is_none();
            let mut view = match existing {
                Some(view) => view,
                None => self
                    .create_view(instance)
                    .map_err(|e| format!("create view {}: {e}", instance.id))?,
            };
            let (display_id, display) = self.view_display(&instance.display);
            view.display_id = display_id;
            view.display = display;
            let rect = widget_rect_px(display, view.kind, view.size, &instance.placement);
            view.rect = rect;
            view.size = instance.size;
            view.photo_focus = instance.photo_focus.unwrap_or([0.5, 0.5]);
            view.photo_zoom = instance.photo_zoom.unwrap_or(1.0).clamp(1.0, 4.0);
            let editing_this = self
                .text_edit
                .as_ref()
                .is_some_and(|edit| edit.widget_id == view.id);
            if !editing_this {
                view.state = instance.state.clone();
            }
            refresh_view_photos(
                &mut view,
                &instance.state,
                instance.photo.as_deref(),
                self.gallery.open,
                Instant::now(),
            );
            view.glass
                .apply_theme(&self.palette(), self.blur_active())
                .map_err(|e| e.to_string())?;
            let shape = self.widget_shape(view.display, rect);
            err(view.glass.move_to(shape, [None; 5]))
                .map_err(|e| format!("move view {}: {e}", view.id))?;
            // Existing widgets stay visible in edit mode; the gallery panel floats above them.
            err(view.glass.set_visible(true))
                .map_err(|e| format!("visibility {}: {e}", view.id))?;
            // Keep paint order and hit order in layout order (last = topmost). InsertAtTop fails
            // for an existing child on Windows, so detach existing visuals before re-inserting.
            if let Ok(visual) = view.glass.root.cast::<Visual>() {
                let children = err(self.root.Children())?;
                if !is_new {
                    let _ = children.Remove(&visual);
                }
                err(children.InsertAtTop(&visual))
                    .map_err(|e| format!("insert view {}: {e}", view.id))?;
            }
            next_views.push(view);
        }

        // Drop visuals of removed widgets from the composition tree before their surfaces go away.
        for leftover in old.into_iter().flatten() {
            if let Ok(children) = self.root.Children() {
                if let Ok(visual) = leftover.glass.root.cast::<Visual>() {
                    let _ = children.Remove(&visual);
                }
            }
        }

        self.views = next_views;
        self.update_activatable_rects();
        if self
            .edit_hover
            .as_ref()
            .is_some_and(|id| self.view_index(id).is_none())
        {
            self.edit_hover = None;
        }
        // Paint after the view list is complete so hover lookups see the new set.
        for view in &self.views {
            self.paint_view(view)?;
        }
        if self.gallery.open {
            self.raise_gallery_layers()?;
        }
        Ok(())
    }

    /// Publishes the rectangles of text-editable widgets so `WM_MOUSEACTIVATE` activates the
    /// input window only for To-Do/Notes clicks.
    fn update_activatable_rects(&self) {
        let rects: Vec<Rect> = self
            .views
            .iter()
            .filter(|view| matches!(view.kind, WidgetKind::Todo | WidgetKind::Notes))
            .map(|view| view.rect)
            .collect();
        if let Ok(mut slot) = self.shared.activatable.lock() {
            *slot = rects;
        }
    }

    /// Returns focus to the app that was active before inline editing started.
    fn release_keyboard_focus(&self) {
        if unsafe { GetForegroundWindow() } != self.input {
            let _ = self.shared.previous_foreground.swap(0, Ordering::SeqCst);
            return;
        }
        let previous = self.shared.previous_foreground.swap(0, Ordering::SeqCst);
        if previous != 0 {
            let hwnd = HWND(previous as *mut core::ffi::c_void);
            unsafe {
                if IsWindow(Some(hwnd)).as_bool() {
                    let _ = SetForegroundWindow(hwnd);
                }
            }
        }
    }

    fn refresh_region(&self) {
        if self.gallery.open {
            set_full_region(self.input, self.window_width, self.window_height);
        } else {
            let rects: Vec<Rect> = self.views.iter().map(|view| view.rect).collect();
            set_union_region(self.input, &rects);
        }
    }

    fn view_index(&self, id: &str) -> Option<usize> {
        self.views.iter().position(|view| view.id == id)
    }

    fn view_at(&self, x: f32, y: f32) -> Option<usize> {
        self.views.iter().rposition(|view| view.rect.contains(x, y))
    }

    fn repaint_view_by_id(&self, id: &str) -> Result<(), String> {
        if let Some(index) = self.view_index(id) {
            self.paint_view(&self.views[index])?;
        }
        Ok(())
    }

    fn set_hover(&mut self, next: Option<(String, CalAction)>) -> Result<(), String> {
        if self.hover == next {
            return Ok(());
        }
        let previous = self.hover.take();
        let previous_id = previous.as_ref().map(|(id, _)| id.clone());
        let next_id = next.as_ref().map(|(id, _)| id.clone());
        self.hover = next;
        if let Some(id) = previous_id {
            self.repaint_view_by_id(&id)?;
        }
        if let Some(id) = next_id {
            if self.view_index(&id).is_some() {
                self.repaint_view_by_id(&id)?;
            }
        }
        Ok(())
    }

    /// Tracks which widget is hovered in edit mode so its remove badge shows/hides.
    fn set_edit_hover(&mut self, next: Option<String>) -> Result<(), String> {
        if self.edit_hover == next {
            return Ok(());
        }
        let previous = self.edit_hover.take();
        self.edit_hover = next;
        if let Some(id) = previous {
            self.repaint_view_by_id(&id)?;
        }
        if let Some(id) = self.edit_hover.clone() {
            if self.view_index(&id).is_some() {
                self.repaint_view_by_id(&id)?;
            }
        }
        Ok(())
    }

    fn edit_hover_at(&self, x: f32, y: f32) -> Option<String> {
        let index = self.view_at(x, y)?;
        Some(self.views[index].id.clone())
    }

    fn remove_widget(&mut self, id: &str) -> Result<(), String> {
        if self
            .text_edit
            .as_ref()
            .is_some_and(|edit| edit.widget_id == id)
        {
            self.text_edit = None;
            self.release_keyboard_focus();
        }
        if self.drag.as_ref().is_some_and(|drag| drag.id == id) {
            self.drag = None;
            self.set_cursor_mode(0);
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        if self
            .normal_press
            .as_ref()
            .is_some_and(|press| press.id == id)
        {
            self.cancel_normal_press();
        }
        if self.edit_hover.as_deref() == Some(id) {
            self.edit_hover = None;
        }
        if self
            .hover
            .as_ref()
            .is_some_and(|(hover_id, _)| hover_id == id)
        {
            self.hover = None;
        }
        if self.layout.remove(id) {
            self.sync_views()?;
            self.refresh_region();
            self.commit_layout();
        }
        Ok(())
    }

    fn widget_hover_at(&self, x: f32, y: f32) -> Option<(String, CalAction)> {
        let index = self.view_at(x, y)?;
        let view = &self.views[index];
        if view.kind != WidgetKind::Calendar {
            return None;
        }
        let display = view.display;
        let scale = display.scale;
        let lx = (x - view.rect.x) / scale;
        let ly = (y - view.rect.y) / scale;
        let (dx, dy) = display.to_design_coords(view.size, lx, ly);
        match calendar_view::hit_calendar(view.size, dx, dy) {
            CalendarHit::Action(action) => Some((view.id.clone(), action)),
            CalendarHit::Drag => None,
        }
    }

    fn open_gallery(&mut self) -> Result<(), String> {
        if self.gallery.open {
            return Ok(());
        }
        self.refresh_desktop_icons();
        if self.text_edit.is_some() {
            self.finish_text_edit(true, true)?;
        }
        if self.drag.take().is_some() || self.photo_pan.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.hover = None;
        self.edit_hover = None;
        self.gallery_press = None;
        self.gallery.capture_hidden = false;
        self.cancel_normal_press();
        self.reset_media_interaction();
        self.set_cursor_mode(0);
        self.gallery.open = true;
        self.suspend_slideshow_timers();
        self.gallery.hovered = None;
        self.gallery.close_hover = false;
        self.gallery.drag = None;
        self.gallery_shared.store(true, Ordering::SeqCst);
        self.shared.gallery_open.store(true, Ordering::SeqCst);

        // Enter desktop edit mode like macOS: minimize ordinary app windows so the desktop and
        // existing widgets are visible, keeping the library panel raised until Done.
        self.gallery.minimized_windows = minimize_windows_for_edit_mode();
        if !self.gallery.minimized_windows.is_empty() {
            std::thread::sleep(Duration::from_millis(220));
        }
        self.gallery.panel_rect = self.gallery_panel_rect();
        self.paint_gallery()?;
        self.position_gallery_layer()?;
        err(self
            .gallery
            .content
            .fade(Some(0.0), 1.0, Duration::from_millis(140), Duration::ZERO))?;
        err(self.gallery.content.visual.SetIsVisible(true))?;
        err(self.gallery.ghost.visual.SetIsVisible(false))?;
        self.raise_gallery_layers()?;

        set_full_region(self.input, self.window_width, self.window_height);
        raise_for_gallery(self.show);
        raise_for_gallery(self.input);
        self.gallery.raised = true;
        unsafe {
            let _ = UpdateWindow(self.input);
            // The Tauri dock/notch stay always-on-top and can re-raise themselves; keep the edit
            // mode host at the top of that band until Done so clicks never fall through to them.
            // Also serves as the capture-UI fallback poll while edit mode is open.
            let _ = SetTimer(Some(self.input), GALLERY_TOP_TIMER_ID, 80, None);
        }
        self.refresh_gallery_capture_state()?;
        self.emit(WidgetEvent::GalleryChanged { open: true });
        Ok(())
    }

    /// While a Snipping Tool capture is open, hide the library panel and demote the host to the
    /// desktop layer so the capture overlay appears above the widgets and can be used; restore the
    /// panel as soon as the capture UI goes away, only raising it again when the desktop is
    /// foreground.
    fn refresh_gallery_capture_state(&mut self) -> Result<(), String> {
        if !self.gallery.open {
            return Ok(());
        }
        let capture = is_capture_ui_present();
        if capture == self.gallery.capture_hidden {
            return Ok(());
        }
        if capture {
            self.gallery.capture_hidden = true;
            if self.drag.take().is_some()
                || self.photo_pan.take().is_some()
                || self.gallery.drag.take().is_some()
            {
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            self.gallery_press = None;
            self.media_pressed = None;
            self.media_volume_drag = None;
            self.gallery.hovered = None;
            self.gallery.close_hover = false;
            if let Some(id) = self.edit_hover.take() {
                self.repaint_view_by_id(&id)?;
            }
            self.reset_media_interaction();
            self.set_cursor_mode(0);
            let _ = self.gallery.ghost.visual.SetIsVisible(false);
            self.gallery
                .content
                .visual
                .SetIsVisible(false)
                .map_err(|e| e.to_string())?;
            send_to_desktop(self.show);
            send_to_desktop(self.input);
            self.gallery.raised = false;
        } else {
            self.gallery.capture_hidden = false;
            self.position_gallery_layer()?;
            let _ = self.gallery.content.fade(
                Some(0.0),
                1.0,
                Duration::from_millis(120),
                Duration::ZERO,
            );
            self.gallery
                .content
                .visual
                .SetIsVisible(true)
                .map_err(|e| e.to_string())?;
            self.raise_gallery_layers()?;
            // Restore on the desktop layer first. The panel only rises back above the shell band
            // when the desktop (or Bloom itself) owns the foreground; if a capture tool or another
            // app is focused after the screenshot, that app must cover the panel instead.
            self.sync_gallery_z_order();
            unsafe {
                let _ = UpdateWindow(self.input);
            }
        }
        Ok(())
    }

    /// Keeps the edit-mode host above the always-on-top dock/notch band only while the desktop or
    /// Bloom itself is foreground. When another app (or capture UI) takes focus, the host drops to
    /// the desktop layer so the focused window covers the library instead of the library sticking
    /// over it after Alt+Tab or a screenshot.
    fn sync_gallery_z_order(&mut self) {
        if !self.gallery.open {
            return;
        }
        if self.gallery.capture_hidden || !foreground_is_desktop_or_own() {
            if self.gallery.raised {
                send_to_desktop(self.show);
                send_to_desktop(self.input);
                self.gallery.raised = false;
            }
            return;
        }
        raise_for_gallery(self.show);
        raise_for_gallery(self.input);
        self.gallery.raised = true;
    }

    fn close_gallery(&mut self) -> Result<(), String> {
        if !self.gallery.open {
            return Ok(());
        }
        if self.text_edit.is_some() {
            self.finish_text_edit(true, false)?;
        }
        if self.gallery.drag.take().is_some() || self.drag.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        let _ = self.gallery.ghost.visual.SetIsVisible(false);
        let _ = self.gallery.content.visual.SetIsVisible(false);
        self.gallery.open = false;
        self.resume_slideshow_timers(Instant::now());
        self.gallery.capture_hidden = false;
        self.gallery.raised = false;
        self.gallery_press = None;
        self.reset_media_interaction();
        self.set_cursor_mode(0);
        unsafe {
            let _ = ReleaseCapture();
        }
        self.edit_hover = None;
        self.gallery.hovered = None;
        self.gallery.close_hover = false;
        self.gallery_shared.store(false, Ordering::SeqCst);
        self.shared.gallery_open.store(false, Ordering::SeqCst);
        unsafe {
            let _ = KillTimer(Some(self.input), GALLERY_TOP_TIMER_ID);
        }
        // Leave edit mode: put the host back on the desktop layer, then restore the app windows
        // that edit mode minimized so the previous workspace comes back.
        send_to_desktop(self.show);
        send_to_desktop(self.input);
        let minimized = std::mem::take(&mut self.gallery.minimized_windows);
        if !minimized.is_empty() {
            restore_windows_after_edit_mode(&minimized);
            self.reassert_left = 2;
        }
        self.refresh_region();
        self.emit(WidgetEvent::GalleryChanged { open: false });
        Ok(())
    }

    fn set_gallery_hover(
        &mut self,
        hovered: Option<WidgetKind>,
        close_hover: bool,
    ) -> Result<(), String> {
        if self.gallery.hovered == hovered && self.gallery.close_hover == close_hover {
            return Ok(());
        }
        self.gallery.hovered = hovered;
        self.gallery.close_hover = close_hover;
        self.paint_gallery()
    }

    /// Stops slideshow countdowns while edit mode temporarily suspends playback.
    fn suspend_slideshow_timers(&mut self) {
        for view in &mut self.views {
            view.slideshow.next_due = None;
        }
    }

    /// Restarts slideshow countdowns after edit mode closes (paused slideshows stay idle).
    fn resume_slideshow_timers(&mut self, now: Instant) {
        for view in &mut self.views {
            if view.kind != WidgetKind::Photos {
                continue;
            }
            let interval = view
                .slideshow
                .state
                .as_ref()
                .filter(|state| state.configured() && !state.paused)
                .map(SlideshowState::interval);
            view.slideshow.next_due = interval
                .filter(|_| view.slideshow.playlist.len() > 1)
                .map(|interval| now + interval);
        }
    }

    fn set_photo_slideshow(&mut self, id: &str, slideshow: SlideshowState) -> Result<(), String> {
        let Some(widget) = self.layout.get(id) else {
            return Ok(());
        };
        if widget.kind != WidgetKind::Photos {
            return Ok(());
        }
        let mut state = widget.state.clone();
        slideshow.write_into_state(&mut state);
        self.layout.set_state(id, state);
        self.sync_views()?;
        self.refresh_region();
        self.commit_layout();
        Ok(())
    }

    fn set_clock_style(&mut self, id: &str, style: &str) -> Result<(), String> {
        let Some(style) = ClockStyle::parse(style) else {
            return Err(format!("Unknown clock style: {style}"));
        };
        let Some(widget) = self.layout.get(id) else {
            return Ok(());
        };
        if widget.kind != WidgetKind::Clock {
            return Ok(());
        }
        let mut state = widget.state.clone();
        style.write_into_state(&mut state);
        self.layout.set_state(id, state);
        self.sync_views()?;
        self.refresh_region();
        self.commit_layout();
        Ok(())
    }

    fn pick_slideshow_folders(&mut self, id: &str) -> Result<(), String> {
        let Some(widget) = self.layout.get(id) else {
            return Ok(());
        };
        if widget.kind != WidgetKind::Photos {
            return Ok(());
        }
        let state = widget.state.clone();
        let strings = self.settings.strings.clone();
        let picked = photo::pick_folders(self.input.0 as isize, &strings.photos_choose_folders);
        if picked.is_empty() {
            return Ok(());
        }
        let mut slideshow = SlideshowState::from_widget_state(&state);
        photos::add_folders(&mut slideshow.folders, picked);
        slideshow.enabled = true;
        slideshow.paused = false;
        self.set_photo_slideshow(id, slideshow)
    }

    fn advance_slideshow(&mut self, index: usize, now: Instant) -> Result<(), String> {
        let Some(state) = self.views[index].slideshow.state.clone() else {
            return Ok(());
        };
        let len = self.views[index].slideshow.playlist.len();
        if len <= 1 {
            self.views[index].slideshow.next_due = None;
            return Ok(());
        }
        let mut decoded: Option<(usize, String, ImageFrame)> = None;
        {
            let view = &mut self.views[index];
            for _ in 0..len {
                let next = photos::next_slide_index(
                    view.slideshow.index,
                    len,
                    state.shuffle,
                    &mut view.slideshow.rng,
                );
                view.slideshow.index = next;
                let Some(path) = view.slideshow.playlist.get(next).cloned() else {
                    continue;
                };
                if let Some(frame) = photo::decode_file(&path, 1024) {
                    decoded = Some((next, path.to_string_lossy().to_string(), frame));
                    break;
                }
            }
        }
        let Some((next, path, frame)) = decoded else {
            self.views[index].slideshow.next_due = Some(now + state.interval());
            return Ok(());
        };
        let previous_photo = self.views[index].photo.is_some();
        {
            let view = &mut self.views[index];
            view.slideshow.index = next;
            view.photo_path = Some(path);
            view.photo = Some(frame);
            view.slideshow.next_due = Some(now + state.interval());
        }
        if state.fade && previous_photo {
            let new_layer = err(self.gfx.layer())?;
            let visual = err(new_layer.visual.cast::<Visual>())?;
            err(self.views[index].glass.attach_content(&visual))?;
            self.paint_view_layer(&self.views[index], &new_layer, None)?;
            err(new_layer.visual.SetOpacity(0.0))?;
            let old = std::mem::replace(&mut self.views[index].content, new_layer);
            self.views[index].outgoing.push(old);
            let new_content = &self.views[index].content;
            err(new_content.fade(Some(0.0), 1.0, Duration::from_millis(450), Duration::ZERO))?;
            unsafe {
                let _ = SetTimer(Some(self.input), MORPH_TIMER_ID, 570, None);
            }
        } else {
            self.paint_view(&self.views[index])?;
        }
        Ok(())
    }

    /// Advances any Photos slideshow whose interval elapsed. Callers schedule the next wake from
    /// `next_wakeup_delay_ms`; paused or inactive widgets are never polled.
    fn update_slideshow(&mut self) -> Result<(), String> {
        if self.gallery.open {
            return Ok(());
        }
        let now = Instant::now();
        let due: Vec<usize> = self
            .views
            .iter()
            .enumerate()
            .filter_map(|(index, view)| {
                if view.kind != WidgetKind::Photos {
                    return None;
                }
                let state = view.slideshow.state.as_ref()?;
                (state.configured()
                    && !state.paused
                    && view.slideshow.playlist.len() > 1
                    && view.slideshow.next_due.is_some_and(|due| due <= now))
                .then_some(index)
            })
            .collect();
        for index in due {
            self.advance_slideshow(index, now)?;
        }
        Ok(())
    }

    fn next_wakeup_delay_ms(&self, now: Instant, minute_delay: u32) -> u32 {
        let mut delay = minute_delay;
        if self.gallery.open {
            return delay;
        }
        for view in &self.views {
            if view.kind != WidgetKind::Photos {
                continue;
            }
            let running = view
                .slideshow
                .state
                .as_ref()
                .is_some_and(|state| state.configured() && !state.paused)
                && view.slideshow.playlist.len() > 1;
            if !running {
                continue;
            }
            if let Some(due) = view.slideshow.next_due {
                let remaining = due.saturating_duration_since(now);
                let ms = remaining.as_millis().min(u32::MAX as u128) as u32;
                delay = delay.min(ms.max(50));
            }
        }
        delay
    }

    fn apply_calendar_action(&mut self, index: usize, action: CalAction) -> Result<(), String> {
        let (year, month) = {
            let view = &self.views[index];
            (view.year, view.month)
        };
        let (next_year, next_month) = match action {
            CalAction::Prev => move_month(year, month, -1),
            CalAction::Next => move_month(year, month, 1),
            CalAction::Today => (self.now.year, self.now.month),
        };
        if (next_year, next_month) == (year, month) {
            return Ok(());
        }
        let view = &mut self.views[index];
        view.year = next_year;
        view.month = next_month;
        // Both footprints are fixed height, so only the painted content changes.
        self.paint_view(&self.views[index])?;
        Ok(())
    }

    fn add_widget(
        &mut self,
        kind: WidgetKind,
        drop_center: Option<(f32, f32)>,
    ) -> Result<(), String> {
        let size = default_size(kind);
        let target_index = match drop_center {
            Some((cx, cy)) => self.display_at_point(cx, cy),
            None => self.active_display_index(),
        };
        let target_info = self.displays[target_index].clone();
        let display = target_info.metrics;
        let display_ref = self.display_ref_for_index(target_index);
        let target = match drop_center {
            Some((cx, cy)) => {
                let (w_px, h_px) = widget_size_px(display, kind, size);
                free_drag_rect(display, kind, size, cx - w_px / 2.0, cy - h_px / 2.0)
            }
            None => {
                let initial = default_new_position(self.layout.widgets.len());
                widget_rect_px(display, kind, size, &initial)
            }
        };
        self.refresh_desktop_icons();
        // Resolve against every widget currently on the same display so a click-added widget can
        // never land on top of an existing one, even when the default spawn point is occupied.
        let others: Vec<Rect> = self
            .layout
            .widgets
            .iter()
            .filter(|widget| self.resolve_display_index(&widget.display) == target_index)
            .map(|widget| widget_rect_px(display, widget.kind, widget.size, &widget.placement))
            .collect();
        let mut blocked = self.display_blocked_rects(&target_info);
        // Click-adding a widget must not hide it behind the open gallery drawer; it stays
        // draggable anywhere once the library closes.
        if drop_center.is_none() && self.gallery.open && target_index == self.active_display_index()
        {
            let panel = self.gallery.panel_rect;
            let gap = display.gap_px();
            blocked.push(Rect::new(
                panel.x - gap,
                panel.y - gap,
                panel.w + gap * 2.0,
                panel.h + gap * 2.0,
            ));
        }
        let (col, row) = nearest_free_slot_avoiding(display, kind, size, target, &others, &blocked)
            .or_else(|| nearest_free_slot(display, kind, size, target, &others))
            .ok_or_else(|| "No room on the desktop for another widget".to_string())?;
        let placement = slot_placement(display, kind, size, col, row);
        let rect = slot_rect(display, kind, size, col, row);
        debug_assert!(others.iter().all(|other| !crate::geometry::rects_conflict(
            rect,
            *other,
            display.gap_px()
        )));
        let id = self.layout.add(kind, size, placement);
        self.layout.set_display(&id, &display_ref);
        self.sync_views().map_err(|e| format!("sync views: {e}"))?;
        self.refresh_region();
        self.commit_layout();
        Ok(())
    }

    fn on_gallery_move(&mut self, x: f32, y: f32) -> Result<(), String> {
        let active_scale = self.active_metrics().scale;
        if let Some(drag) = self.gallery.drag.as_mut() {
            drag.cur_x = x;
            drag.cur_y = y;
            if !drag.dragging {
                let dx = x - drag.start_x;
                let dy = y - drag.start_y;
                if dx * dx + dy * dy > (4.0 * active_scale) * (4.0 * active_scale) {
                    drag.dragging = true;
                }
            }
            let kind = drag.kind;
            let scale = active_scale;
            let ghost_w = gallery_view::GHOST_W * scale;
            let ghost_h = gallery_view::GHOST_H * scale;
            let _ = self.gallery.ghost.visual.SetOffset(Vector3 {
                X: x - ghost_w / 2.0,
                Y: y - ghost_h / 2.0,
                Z: 0.0,
            });
            let _ = self.gallery.ghost.visual.SetIsVisible(true);
            let _ = kind;
            return Ok(());
        }
        let panel = self.gallery.panel_rect;
        let scale = active_scale;
        let lx = (x - panel.x) / scale;
        let ly = (y - panel.y) / scale;
        let (hovered, close_hover) = match gallery_view::hit_gallery(lx, ly) {
            GalleryHit::Card(kind) => (Some(kind), false),
            GalleryHit::Close => (None, true),
            _ => (None, false),
        };
        self.set_gallery_hover(hovered, close_hover)
    }

    fn on_gallery_down(&mut self, x: f32, y: f32) -> Result<(), String> {
        if self.gallery.drag.is_some() {
            return Ok(());
        }
        let panel = self.gallery.panel_rect;
        let scale = self.active_metrics().scale;
        let lx = (x - panel.x) / scale;
        let ly = (y - panel.y) / scale;
        match gallery_view::hit_gallery(lx, ly) {
            // Close on mouse-up instead of mouse-down so the release can never fall through to a
            // window underneath after the host returns to the desktop layer.
            GalleryHit::Close | GalleryHit::Outside => Ok(()),
            GalleryHit::Card(kind) => {
                self.gallery.hovered = Some(kind);
                self.gallery.close_hover = false;
                self.gallery.drag = Some(GalleryDrag {
                    kind,
                    start_x: x,
                    start_y: y,
                    cur_x: x,
                    cur_y: y,
                    dragging: false,
                });
                self.paint_ghost(kind)?;
                self.paint_gallery()?;
                let ghost_w = gallery_view::GHOST_W * scale;
                let ghost_h = gallery_view::GHOST_H * scale;
                let _ = self.gallery.ghost.visual.SetOffset(Vector3 {
                    X: x - ghost_w / 2.0,
                    Y: y - ghost_h / 2.0,
                    Z: 0.0,
                });
                let _ = self.gallery.ghost.visual.SetIsVisible(true);
                unsafe {
                    let _ = SetCapture(self.input);
                }
                Ok(())
            }
            GalleryHit::Panel => Ok(()),
        }
    }

    fn on_gallery_up(&mut self, x: f32, y: f32) -> Result<(), String> {
        let Some(drag) = self.gallery.drag.take() else {
            return Ok(());
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        let _ = self.gallery.ghost.visual.SetIsVisible(false);
        let panel = self.gallery.panel_rect;
        let scale = self.active_metrics().scale;
        let lx = (x - panel.x) / scale;
        let ly = (y - panel.y) / scale;
        let outside = matches!(gallery_view::hit_gallery(lx, ly), GalleryHit::Outside);
        if drag.dragging && outside {
            self.add_widget(drag.kind, Some((drag.cur_x, drag.cur_y)))?;
        } else if !drag.dragging {
            // Clicking a gallery card adds it at the next free default slot.
            self.add_widget(drag.kind, None)?;
        }
        // Edit mode stays open after adding so several widgets can be placed before clicking Done.
        self.gallery.hovered = None;
        self.gallery.close_hover = false;
        self.paint_gallery()?;
        Ok(())
    }

    fn on_widget_move(&mut self, x: f32, y: f32) -> Result<(), String> {
        if self.drag.is_none() {
            if self.gallery.open {
                return Ok(());
            }
            let next = self.widget_hover_at(x, y);
            return self.set_hover(next);
        }
        let target_index = self.display_at_point(x, y);
        let target_id = self.displays[target_index].id.clone();
        let target_display = self.displays[target_index].metrics;
        {
            let drag = self.drag.as_mut().expect("checked above");
            if !drag.moved {
                let dx = x - drag.start_x;
                let dy = y - drag.start_y;
                let threshold = 3.0 * target_display.scale;
                if dx * dx + dy * dy > threshold * threshold {
                    drag.moved = true;
                } else {
                    return Ok(());
                }
            }
        }
        let (id, grab_dx, grab_dy) = {
            let drag = self.drag.as_ref().expect("checked above");
            (drag.id.clone(), drag.grab_dx, drag.grab_dy)
        };
        let Some(index) = self.view_index(&id) else {
            return Ok(());
        };
        let (kind, size) = {
            let view = &self.views[index];
            (view.kind, view.size)
        };
        // Free, continuous cursor-following while dragging; slot resolution happens on release.
        let rect = free_drag_rect(target_display, kind, size, x - grab_dx, y - grab_dy);
        let switched = self.views[index].display_id != target_id;
        if switched {
            // Crossing onto a monitor with a different DPI repaints the card at that display's
            // scale before it is dropped there.
            self.views[index].display_id = target_id;
            self.views[index].display = target_display;
        }
        self.views[index].rect = rect;
        if switched {
            self.paint_view(&self.views[index])?;
        }
        let shape = self.widget_shape(target_display, rect);
        err(self.views[index].glass.move_to(shape, [None; 5]))
    }

    fn on_photo_pan_move(&mut self, x: f32, y: f32) -> Result<(), String> {
        let Some(pan) = self.photo_pan.as_mut() else {
            return Ok(());
        };
        let (pan_scale, pan_id) = (pan.scale, pan.id.clone());
        let dx = x - pan.start_x;
        let dy = y - pan.start_y;
        if !pan.moved {
            if dx * dx + dy * dy > (3.0 * pan_scale) * (3.0 * pan_scale) {
                pan.moved = true;
            } else {
                return Ok(());
            }
        }
        let id = pan_id;
        let start_focus = pan.start_focus;
        let Some(index) = self.view_index(&id) else {
            return Ok(());
        };
        let (size, display, frame_dims, zoom) = {
            let view = &self.views[index];
            let Some(frame) = view.photo.as_ref() else {
                return Ok(());
            };
            (
                view.size,
                view.display,
                (frame.width as f32, frame.height as f32),
                view.photo_zoom.clamp(1.0, 4.0),
            )
        };
        let (w, h) = design_size_dip(size);
        let (sx_scale, sy_scale) = display.design_scale(size);
        let (iw, ih) = frame_dims;
        let dest_aspect = w / h;
        let (sw, sh) = if iw / ih > dest_aspect {
            (ih * dest_aspect, ih)
        } else {
            (iw, iw / dest_aspect)
        };
        let sw = (sw / zoom).max(1.0);
        let sh = (sh / zoom).max(1.0);
        // Convert cursor travel in physical pixels to the painter's design canvas.
        let dx_design = dx / pan_scale / sx_scale;
        let dy_design = dy / pan_scale / sy_scale;
        let x_range = (iw - sw).max(0.0);
        let y_range = (ih - sh).max(0.0);
        let focus_x = if x_range > 0.0 {
            start_focus[0] - dx_design * (sw / w) / x_range
        } else {
            0.5
        };
        let focus_y = if y_range > 0.0 {
            start_focus[1] - dy_design * (sh / h) / y_range
        } else {
            0.5
        };
        let focus = [focus_x.clamp(0.0, 1.0), focus_y.clamp(0.0, 1.0)];
        self.layout.set_photo_focus(&id, focus);
        self.views[index].photo_focus = focus;
        self.repaint_view_by_id(&id)
    }

    fn on_photo_pan_up(&mut self) -> Result<(), String> {
        let Some(pan) = self.photo_pan.take() else {
            return Ok(());
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        if pan.moved {
            let id = pan.id;
            if self.layout.get(&id).is_some() {
                self.commit_layout();
            }
        }
        Ok(())
    }

    /// Mouse wheel over a loaded Photos card in edit mode zooms the crop (`1.0` fill .. `4.0`).
    fn on_wheel(&mut self, x: f32, y: f32, delta: i32) -> Result<(), String> {
        if !self.gallery.open || self.drag.is_some() || self.photo_pan.is_some() {
            return Ok(());
        }
        let Some(index) = self.view_at(x, y) else {
            return Ok(());
        };
        let view = &self.views[index];
        if view.kind != WidgetKind::Photos || view.photo.is_none() {
            return Ok(());
        }
        let id = view.id.clone();
        let old = view.photo_zoom.clamp(1.0, 4.0);
        let steps = delta as f32 / 120.0;
        let next = (old * 1.12_f32.powf(steps)).clamp(1.0, 4.0);
        if (next - old).abs() < 0.001 {
            return Ok(());
        }
        self.layout.set_photo_zoom(&id, next);
        self.views[index].photo_zoom = next;
        self.repaint_view_by_id(&id)?;
        self.commit_layout();
        Ok(())
    }

    fn start_widget_drag(&mut self, id: &str, x: f32, y: f32, rect: Rect) -> Result<(), String> {
        let id = id.to_string();
        let original_display = self
            .layout
            .get(&id)
            .map(|widget| widget.display.clone())
            .unwrap_or_else(|| "primary".to_string());
        let original = self
            .layout
            .get(&id)
            .map(|widget| widget.placement.clone())
            .unwrap_or_else(|| Placement::floating(0.0, 0.0));
        self.hover = None;
        self.edit_hover = None;
        self.gallery.hovered = None;
        self.drag = Some(WidgetDrag {
            id,
            grab_dx: x - rect.x,
            grab_dy: y - rect.y,
            start_x: x,
            start_y: y,
            moved: false,
            original,
            original_display,
        });
        unsafe {
            let _ = SetCapture(self.input);
        }
        Ok(())
    }

    fn focus_input(&self) {
        unsafe {
            let current = GetForegroundWindow();
            if current != self.input && !current.0.is_null() {
                let stored = self.shared.previous_foreground.swap(0, Ordering::SeqCst);
                if stored == 0 {
                    self.shared
                        .previous_foreground
                        .store(current.0 as isize, Ordering::SeqCst);
                } else {
                    self.shared
                        .previous_foreground
                        .store(stored, Ordering::SeqCst);
                }
            }
            let _ = SetForegroundWindow(self.input);
            let _ = SetFocus(Some(self.input));
        }
    }

    /// Moves the caret to the clicked position for fields that support point-to-caret mapping.
    fn reposition_text_caret(&mut self, x: f32, y: f32) -> Result<(), String> {
        let Some(edit) = self.text_edit.as_ref() else {
            return Ok(());
        };
        if edit.target != TextTarget::Notes {
            return Ok(());
        }
        let Some(index) = self.view_index(&edit.widget_id) else {
            return Ok(());
        };
        let view = &self.views[index];
        let display = view.display;
        let scale = display.scale;
        let lx = (x - view.rect.x) / scale;
        let ly = (y - view.rect.y) / scale;
        let (dx, dy) = display.to_design_coords(view.size, lx, ly);
        let id = view.id.clone();
        let size = view.size;
        let cursor = {
            let text: String = edit.chars.iter().collect();
            notes_view::caret_from_point(&self.gfx.dwrite, size, &text, dx, dy)
        };
        if let Some(edit) = self.text_edit.as_mut() {
            edit.cursor = cursor;
        }
        self.repaint_view_by_id(&id)
    }

    /// True when a host-client point lies inside the currently edited field (so clicking there
    /// during editing keeps the caret position instead of committing and reopening the editor).
    fn edit_click_inside(&self, x: f32, y: f32) -> bool {
        let Some(edit) = &self.text_edit else {
            return false;
        };
        let Some(index) = self.view_index(&edit.widget_id) else {
            return false;
        };
        let view = &self.views[index];
        let display = view.display;
        let scale = display.scale;
        let lx = (x - view.rect.x) / scale;
        let ly = (y - view.rect.y) / scale;
        let (dx, dy) = display.to_design_coords(view.size, lx, ly);
        match edit.target {
            TextTarget::Notes => notes_view::hit_notes(view.size, dx, dy),
            TextTarget::TodoAdd => todo_view::add_input_rect(view.size).contains(dx, dy),
            TextTarget::TodoItem(index) => {
                let state = TodoState::from_value(&view.state);
                todo_view::visible_rows(view.size, &state, false)
                    .into_iter()
                    .any(|(row, item, _)| item == index && row.contains(dx, dy))
            }
        }
    }

    fn begin_text_edit(&mut self, id: &str, target: TextTarget, text: &str) -> Result<(), String> {
        self.text_edit = Some(TextEdit::new(id, target, text));
        self.repaint_view_by_id(id)?;
        self.focus_input();
        Ok(())
    }

    /// Commits or cancels the active inline edit. `restore_focus` returns focus to the app that
    /// was active before editing (false when focus already moved elsewhere, e.g. WM_KILLFOCUS).
    fn finish_text_edit(&mut self, commit: bool, restore_focus: bool) -> Result<(), String> {
        let Some(edit) = self.text_edit.take() else {
            return Ok(());
        };
        if let Some(index) = self.view_index(&edit.widget_id) {
            let id = self.views[index].id.clone();
            let kind = self.views[index].kind;
            let mut state_changed = false;
            if commit {
                match kind {
                    WidgetKind::Todo => {
                        let mut state = TodoState::from_value(&self.views[index].state);
                        let before = state.clone();
                        match edit.target {
                            TextTarget::TodoAdd => state.add(&edit.text()),
                            TextTarget::TodoItem(item) => state.set_text(item, &edit.text()),
                            TextTarget::Notes => {}
                        }
                        if state != before {
                            let value = state.to_value();
                            self.views[index].state = value.clone();
                            self.layout.set_state(&id, value);
                            state_changed = true;
                        }
                    }
                    WidgetKind::Notes => {
                        let mut state = NotesState::from_value(&self.views[index].state);
                        let text = edit.text();
                        if state.text != text {
                            state.text = text;
                            let value = state.to_value();
                            self.views[index].state = value.clone();
                            self.layout.set_state(&id, value);
                            state_changed = true;
                        }
                    }
                    _ => {}
                }
            }
            self.repaint_view_by_id(&id)?;
            if state_changed {
                self.commit_layout();
            }
        }
        if restore_focus {
            self.release_keyboard_focus();
        }
        Ok(())
    }

    fn handle_text_char(&mut self, code: u32) -> Result<(), String> {
        let mut commit: Option<bool> = None;
        {
            let Some(edit) = self.text_edit.as_mut() else {
                return Ok(());
            };
            let is_notes = edit.target == TextTarget::Notes;
            match code {
                0x08 => edit.backspace(),
                0x1B => commit = Some(is_notes),
                0x0D => {
                    if is_notes {
                        edit.insert_char('\n');
                    } else {
                        commit = Some(true);
                    }
                }
                0x09 => {}
                _ => {
                    if let Some(ch) = char::from_u32(code) {
                        if ch >= ' ' && ch != '\u{7f}' && (is_notes || ch != '\n') {
                            edit.insert_char(ch);
                        }
                    }
                }
            }
        }
        if let Some(commit) = commit {
            return self.finish_text_edit(commit, true);
        }
        if let Some(edit) = &self.text_edit {
            let id = edit.widget_id.clone();
            self.repaint_view_by_id(&id)?;
        }
        Ok(())
    }

    fn handle_text_key(&mut self, vk: u32) -> Result<(), String> {
        if vk == 0x56 && unsafe { GetKeyState(0x11) } < 0 {
            let Some(text) = read_clipboard_text() else {
                return Ok(());
            };
            {
                let Some(edit) = self.text_edit.as_mut() else {
                    return Ok(());
                };
                if edit.target == TextTarget::Notes {
                    edit.insert_str(&text);
                } else {
                    let single_line: String = text
                        .chars()
                        .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
                        .collect();
                    edit.insert_str(&single_line);
                }
            }
            if let Some(edit) = &self.text_edit {
                let id = edit.widget_id.clone();
                self.repaint_view_by_id(&id)?;
            }
            return Ok(());
        }
        {
            let Some(edit) = self.text_edit.as_mut() else {
                return Ok(());
            };
            match vk {
                0x25 => edit.move_left(),  // VK_LEFT
                0x27 => edit.move_right(), // VK_RIGHT
                0x24 => edit.home(),       // VK_HOME
                0x23 => edit.end(),        // VK_END
                0x2E => edit.delete(),     // VK_DELETE
                _ => return Ok(()),
            }
        }
        if let Some(edit) = &self.text_edit {
            let id = edit.widget_id.clone();
            self.repaint_view_by_id(&id)?;
        }
        Ok(())
    }

    /// Applies a new JSON state to a widget view and persists it through LayoutChanged.
    fn write_view_state(&mut self, index: usize, state: Value) -> Result<(), String> {
        let id = self.views[index].id.clone();
        if self.views[index].state == state {
            return Ok(());
        }
        self.views[index].state = state.clone();
        self.layout.set_state(&id, state);
        self.repaint_view_by_id(&id)?;
        self.commit_layout();
        Ok(())
    }

    /// Widget under a host-client point in normal desktop mode, with design-space coordinates.
    fn normal_widget_at(
        &self,
        x: f32,
        y: f32,
    ) -> Option<(usize, WidgetKind, WidgetSize, f32, f32)> {
        if self.gallery.open {
            return None;
        }
        let index = self.view_at(x, y)?;
        let view = &self.views[index];
        let display = view.display;
        let scale = display.scale;
        let lx = (x - view.rect.x) / scale;
        let ly = (y - view.rect.y) / scale;
        let (dx, dy) = display.to_design_coords(view.size, lx, ly);
        Some((index, view.kind, view.size, dx, dy))
    }

    fn pointer_is_text(&self, x: f32, y: f32) -> bool {
        match self.normal_widget_at(x, y) {
            Some((_, WidgetKind::Notes, size, dx, dy)) => notes_view::hit_notes(size, dx, dy),
            _ => false,
        }
    }

    fn pointer_is_hand(&self, x: f32, y: f32) -> bool {
        let Some((index, kind, size, dx, dy)) = self.normal_widget_at(x, y) else {
            return false;
        };
        match kind {
            WidgetKind::Todo => {
                let state = TodoState::from_value(&self.views[index].state);
                let adding = self.text_edit.as_ref().is_some_and(|edit| {
                    edit.widget_id == self.views[index].id && edit.target == TextTarget::TodoAdd
                });
                todo_view::hit_todo(size, dx, dy, &state, adding).is_some()
            }
            WidgetKind::Notes => notes_view::hit_notes(size, dx, dy),
            _ => false,
        }
    }

    fn on_widget_down(&mut self, x: f32, y: f32) -> Result<(), String> {
        if self.drag.is_some() || self.photo_pan.is_some() {
            return Ok(());
        }
        let Some(index) = self.view_at(x, y) else {
            return Ok(());
        };
        let (scale, display, (id, kind, size, rect, photo_focus, has_photo)) = {
            let view = &self.views[index];
            (
                view.display.scale,
                view.display,
                (
                    view.id.clone(),
                    view.kind,
                    view.size,
                    view.rect,
                    view.photo_focus,
                    view.photo.is_some(),
                ),
            )
        };
        let lx = (x - rect.x) / scale;
        let ly = (y - rect.y) / scale;
        if self.gallery.open {
            // In edit mode the top-right badge removes the widget; Photos also gets a change-photo
            // badge to its left and a move badge at the top-left so dragging the photo can pan its
            // crop instead of moving the card.
            let (w, h) = display.scaled_widget_size_dip(kind, size);
            let hit_radius = REMOVE_BADGE_HIT_DIP * REMOVE_BADGE_HIT_DIP;
            if kind == WidgetKind::Photos {
                let mx = lx - REMOVE_BADGE_OFFSET_DIP;
                let my = ly - REMOVE_BADGE_OFFSET_DIP;
                if mx * mx + my * my <= hit_radius {
                    self.gallery_press = None;
                    return self.start_widget_drag(&id, x, y, rect);
                }
                let px = lx - (w - REMOVE_BADGE_OFFSET_DIP - PHOTO_BADGE_SPACING_DIP);
                let py = ly - REMOVE_BADGE_OFFSET_DIP;
                if px * px + py * py <= hit_radius {
                    self.gallery_press = None;
                    let strings = self.settings.strings.clone();
                    if let Some(path) = photo::pick_photo_file(
                        self.input.0 as isize,
                        &strings.photos_pick_title,
                        &strings.photos_filter_images,
                        &strings.photos_filter_all_files,
                    ) {
                        // Picking a single photo switches the widget out of slideshow mode so the
                        // chosen image is what appears on the card.
                        if let Some(widget) = self.layout.get(&id) {
                            let slideshow = SlideshowState::from_widget_state(&widget.state);
                            if slideshow.enabled {
                                let mut state = widget.state.clone();
                                let mut disabled = slideshow;
                                disabled.enabled = false;
                                disabled.write_into_state(&mut state);
                                self.layout.set_state(&id, state);
                            }
                        }
                        self.layout.set_photo(&id, Some(path));
                        if let Some(index) = self.view_index(&id) {
                            // Force `sync_views` to decode the newly picked file even when it is
                            // the same path as before.
                            self.views[index].photo_path = None;
                            self.views[index].photo = None;
                        }
                        self.sync_views()?;
                        self.commit_layout();
                        return self.set_edit_hover(self.edit_hover_at(x, y));
                    }
                    return Ok(());
                }
            }
            let dx = lx - (w - REMOVE_BADGE_OFFSET_DIP);
            let dy = ly - REMOVE_BADGE_OFFSET_DIP;
            if dx * dx + dy * dy <= hit_radius {
                return self.remove_widget(&id);
            }
            let rx = lx - (w - REMOVE_BADGE_OFFSET_DIP);
            let ry = ly - (h - REMOVE_BADGE_OFFSET_DIP);
            if rx * rx + ry * ry <= hit_radius {
                self.gallery_press = None;
                return self.set_widget_size(&id, size.toggled(), true);
            }
            if kind == WidgetKind::Photos && has_photo {
                // Crop dragging lives in edit mode (widget library open); the move badge repositions
                // the card instead.
                self.hover = None;
                self.gallery.hovered = None;
                self.photo_pan = Some(PhotoPanDrag {
                    id,
                    start_x: x,
                    start_y: y,
                    start_focus: photo_focus,
                    scale,
                    moved: false,
                });
                self.set_cursor_mode(1);
                unsafe {
                    let _ = SetCapture(self.input);
                }
                return Ok(());
            }
            return self.start_widget_drag(&id, x, y, rect);
        }

        // Normal desktop mode: defer control activation and allow press/drag to move the card,
        // like macOS desktop widgets.
        self.begin_normal_press(x, y)
    }

    fn on_media_down(&mut self, id: &str, part: MediaPart, design_x: f32) -> Result<(), String> {
        self.media_hover = Some((id.to_string(), part));
        self.media_anim_id = Some(id.to_string());
        match part {
            MediaPart::Volume => {
                self.media_pressed = None;
                self.media_volume_drag = Some(id.to_string());
                self.retarget_media_animation();
                self.schedule_media_animation();
                self.apply_volume_from_x(id, design_x)?;
                unsafe {
                    let _ = SetCapture(self.input);
                }
            }
            _ => {
                self.media_volume_drag = None;
                self.media_pressed = Some((id.to_string(), part));
                self.retarget_media_animation();
                self.schedule_media_animation();
                self.repaint_now_playing()?;
                unsafe {
                    let _ = SetCapture(self.input);
                }
            }
        }
        Ok(())
    }

    fn on_media_volume_move(&mut self, x: f32, y: f32) -> Result<(), String> {
        let Some(id) = self.media_volume_drag.clone() else {
            return Ok(());
        };
        let Some(index) = self.view_index(&id) else {
            self.media_volume_drag = None;
            return Ok(());
        };
        let display = self.views[index].display;
        let scale = display.scale;
        let rect = self.views[index].rect;
        let size = self.views[index].size;
        let lx = (x - rect.x) / scale;
        let (design_x, _) = display.to_design_coords(size, lx, 0.0);
        self.media_hover = Some((id.clone(), MediaPart::Volume));
        self.apply_volume_from_x(&id, design_x)?;
        let _ = y;
        Ok(())
    }

    fn on_media_up(&mut self, x: f32, y: f32) -> Result<(), String> {
        if self.media_volume_drag.take().is_some() {
            self.media_pressed = None;
            self.retarget_media_animation();
            self.schedule_media_animation();
            return self.repaint_now_playing();
        }
        let Some((id, part)) = self.media_pressed.take() else {
            return Ok(());
        };
        let released = self.media_hover_target_at(x, y);
        let activate = released.is_some_and(|(rid, rpart)| rid == id && rpart == part);
        self.retarget_media_animation();
        self.schedule_media_animation();
        if activate {
            match part {
                MediaPart::Previous => self.emit(WidgetEvent::MediaCommand {
                    action: MediaAction::Previous,
                }),
                MediaPart::PlayPause => self.emit(WidgetEvent::MediaCommand {
                    action: MediaAction::PlayPause,
                }),
                MediaPart::Next => self.emit(WidgetEvent::MediaCommand {
                    action: MediaAction::Next,
                }),
                MediaPart::Art | MediaPart::Track => self.emit(WidgetEvent::MediaCommand {
                    action: MediaAction::OpenSource,
                }),
                MediaPart::Volume => {}
            }
        }
        self.repaint_now_playing()
    }

    fn on_widget_up(&mut self, x: f32, y: f32) -> Result<(), String> {
        let Some(drag) = self.drag.take() else {
            return Ok(());
        };
        self.set_cursor_mode(0);
        unsafe {
            let _ = ReleaseCapture();
        }
        if !drag.moved {
            if self.gallery.open {
                let next = self.edit_hover_at(x, y);
                return self.set_edit_hover(next);
            }
            let next = self.widget_hover_at(x, y);
            return self.set_hover(next);
        }
        let Some(index) = self.view_index(&drag.id) else {
            self.refresh_region();
            return Ok(());
        };
        let (kind, size, target, display, display_id) = {
            let view = &self.views[index];
            (
                view.kind,
                view.size,
                view.rect,
                view.display,
                view.display_id.clone(),
            )
        };
        let target_index = display_index_in(&self.displays, &display_id);
        let target_info = self.displays[target_index].clone();
        let target_ref = self.display_ref_for_index(target_index);
        let others: Vec<Rect> = self
            .views
            .iter()
            .enumerate()
            .filter(|(other_index, view)| *other_index != index && view.display_id == display_id)
            .map(|(_, view)| view.rect)
            .collect();
        // Snap to the nearest slot that leaves the consistent gap and keeps desktop icons visible;
        // if the target display is full, return to the widget's previous slot instead of overlapping.
        self.refresh_desktop_icons();
        let blocked = self.display_blocked_rects(&target_info);
        let (placement, rect, moved) = if let Some((col, row)) =
            nearest_free_slot_avoiding(display, kind, size, target, &others, &blocked)
        {
            let placement = slot_placement(display, kind, size, col, row);
            let moved = placement != drag.original || target_ref != drag.original_display;
            (placement, slot_rect(display, kind, size, col, row), moved)
        } else {
            let original_index = self.resolve_display_index(&drag.original_display);
            let original_info = self.displays[original_index].clone();
            let original_display = original_info.metrics;
            let rect = widget_rect_px(original_display, kind, size, &drag.original);
            if display_id != original_info.id {
                let view = &mut self.views[index];
                view.display_id = original_info.id.clone();
                view.display = original_display;
                self.paint_view(&self.views[index])?;
            }
            (drag.original.clone(), rect, false)
        };
        self.views[index].rect = rect;
        let shape = self.widget_shape(self.views[index].display, rect);
        let spring = snap_spring();
        err(self.views[index]
            .glass
            .move_to(shape, [Some(spring), Some(spring), None, None, None]))?;
        if moved {
            self.layout.set_display(&drag.id, &target_ref);
            self.layout.set_placement(&drag.id, placement);
            self.commit_layout();
        }
        self.refresh_region();
        if self.gallery.open {
            self.hover = None;
            let next = self.edit_hover_at(x, y);
            self.set_edit_hover(next)?;
        } else {
            let next = self.widget_hover_at(x, y);
            self.set_hover(next)?;
        }
        Ok(())
    }

    /// Morphs a widget between square and tile: the old content fades out while the new content
    /// fades in and the compositor springs the card footprint. The old top-left is kept on the
    /// grid; if growing would overlap a neighbour, the nearest free slot around it is used instead
    /// (or the resize is ignored when the desktop is full).
    fn set_widget_size(&mut self, id: &str, size: WidgetSize, commit: bool) -> Result<(), String> {
        let Some(index) = self.view_index(id) else {
            return Ok(());
        };
        if self.views[index].size == size {
            return Ok(());
        }
        if self
            .text_edit
            .as_ref()
            .is_some_and(|edit| edit.widget_id == id)
        {
            self.finish_text_edit(true, true)?;
        }
        let (kind, old_rect, display, display_id) = {
            let view = &self.views[index];
            (view.kind, view.rect, view.display, view.display_id.clone())
        };
        let display_index = display_index_in(&self.displays, &display_id);
        let display_info = self.displays[display_index].clone();
        let target = free_drag_rect(display, kind, size, old_rect.x, old_rect.y);
        let others: Vec<Rect> = self
            .views
            .iter()
            .enumerate()
            .filter(|(other_index, view)| *other_index != index && view.display_id == display_id)
            .map(|(_, view)| view.rect)
            .collect();
        self.refresh_desktop_icons();
        let blocked = self.display_blocked_rects(&display_info);
        let Some((col, row)) =
            nearest_free_slot_avoiding(display, kind, size, target, &others, &blocked)
        else {
            return Ok(());
        };
        let placement = slot_placement(display, kind, size, col, row);
        let rect = slot_rect(display, kind, size, col, row);
        self.cleanup_morphs();
        self.layout.set_size(id, size, placement);
        if self
            .hover
            .as_ref()
            .is_some_and(|(hover_id, _)| hover_id == id)
        {
            self.hover = None;
        }
        if self.edit_hover.as_deref() == Some(id) {
            self.edit_hover = None;
        }

        // Crossfade two content layers: the old footprint stays painted as the outgoing layer, the
        // new footprint is a fresh layer painted for the new size.
        let new_layer = err(self.gfx.layer())?;
        let glass = &self.views[index].glass;
        err(glass.attach_content(&err(new_layer.visual.cast::<Visual>())?))?;
        err(new_layer.visual.SetOpacity(0.0))?;
        let old_layer = std::mem::replace(&mut self.views[index].content, new_layer);
        {
            let view = &mut self.views[index];
            view.outgoing.push(old_layer);
            view.size = size;
            view.rect = rect;
        }
        self.paint_view(&self.views[index])?;

        let outgoing = self.views[index]
            .outgoing
            .last()
            .ok_or_else(|| "missing morph snapshot".to_string())?;
        err(outgoing.fade(
            Some(1.0),
            0.0,
            Duration::from_millis(MORPH_MS),
            Duration::ZERO,
        ))?;
        err(self.views[index].content.fade(
            Some(0.0),
            1.0,
            Duration::from_millis(180),
            Duration::from_millis(20),
        ))?;

        let shape = self.widget_shape(display, rect);
        let spring = Spring::from_framer(360.0, 30.0, 1.0);
        err(self.views[index].glass.move_to(
            shape,
            [Some(spring), Some(spring), Some(spring), Some(spring), None],
        ))?;
        unsafe {
            let _ = SetTimer(
                Some(self.input),
                MORPH_TIMER_ID,
                (MORPH_MS + 80) as u32,
                None,
            );
        }
        self.refresh_region();
        if commit {
            self.commit_layout();
        }
        Ok(())
    }

    fn in_gallery_panel(&self, x: f32, y: f32) -> bool {
        self.gallery.panel_rect.contains(x, y)
    }

    /// Cancels a pending normal-mode press (e.g. before entering edit mode or when settings/layout
    /// change mid-press), clearing any deferred media press visuals.
    fn cancel_normal_press(&mut self) {
        let Some(press) = self.normal_press.take() else {
            return;
        };
        unsafe {
            let _ = KillTimer(Some(self.input), PRESS_TIMER_ID);
            let _ = ReleaseCapture();
        }
        self.set_cursor_mode(0);
        if matches!(press.click, NormalClick::Media(part) if part != MediaPart::Volume) {
            self.media_pressed = None;
            self.media_hover = None;
            self.media_anim_id = None;
            self.reset_media_interaction();
            let _ = self.repaint_now_playing();
        }
    }

    /// Starts a normal desktop-mode press on a widget. Non-volume controls keep their action until
    /// release; moving past a small threshold or holding arms a move drag instead.
    fn begin_normal_press(&mut self, x: f32, y: f32) -> Result<(), String> {
        if self.gallery.open || self.drag.is_some() || self.photo_pan.is_some() {
            return Ok(());
        }
        let Some(index) = self.view_at(x, y) else {
            return Ok(());
        };
        let (id, kind, size, rect, display, state) = {
            let view = &self.views[index];
            (
                view.id.clone(),
                view.kind,
                view.size,
                view.rect,
                view.display,
                view.state.clone(),
            )
        };
        let scale = display.scale;
        let lx = (x - rect.x) / scale;
        let ly = (y - rect.y) / scale;
        let (dx, dy) = display.to_design_coords(size, lx, ly);
        let mut click = NormalClick::None;
        match kind {
            WidgetKind::NowPlaying if self.media.has_media => {
                if let Some(part) = media_view::hit_media_part(size, dx, dy) {
                    if part == MediaPart::Volume {
                        // The volume slider is a continuous drag control; it never moves the card.
                        self.on_media_down(&id, part, dx)?;
                        return Ok(());
                    }
                    // Keep the press spring/visual feedback; the command fires on release.
                    self.on_media_down(&id, part, dx)?;
                    click = NormalClick::Media(part);
                }
            }
            WidgetKind::Calendar => {
                if let CalendarHit::Action(action) = calendar_view::hit_calendar(size, dx, dy) {
                    click = NormalClick::Calendar(action);
                }
            }
            WidgetKind::Todo => {
                let state = TodoState::from_value(&state);
                let adding = self
                    .text_edit
                    .as_ref()
                    .is_some_and(|edit| edit.widget_id == id && edit.target == TextTarget::TodoAdd);
                if let Some(hit) = todo_view::hit_todo(size, dx, dy, &state, adding) {
                    click = NormalClick::Todo(hit);
                }
            }
            WidgetKind::Notes if notes_view::hit_notes(size, dx, dy) => {
                click = NormalClick::Notes;
            }
            _ => {}
        }
        self.normal_press = Some(NormalPress {
            id,
            start_x: x,
            start_y: y,
            rect,
            scale,
            design: (dx, dy),
            click,
            hold_armed: false,
        });
        unsafe {
            let _ = SetCapture(self.input);
            let _ = SetTimer(Some(self.input), PRESS_TIMER_ID, PRESS_HOLD_MS, None);
        }
        Ok(())
    }

    fn on_normal_press_move(&mut self, x: f32, y: f32) -> Result<(), String> {
        let Some(press) = self.normal_press.as_ref() else {
            return Ok(());
        };
        if !normal_press_passed_threshold(
            press.hold_armed,
            x - press.start_x,
            y - press.start_y,
            press.scale,
        ) {
            return Ok(());
        }
        self.start_drag_from_normal_press(x, y)
    }

    /// Converts an active normal-mode press into a widget drag once the pointer moved (or the press
    /// was held). Any deferred media click feedback is cancelled first.
    fn start_drag_from_normal_press(&mut self, x: f32, y: f32) -> Result<(), String> {
        let Some(press) = self.normal_press.take() else {
            return Ok(());
        };
        unsafe {
            let _ = KillTimer(Some(self.input), PRESS_TIMER_ID);
        }
        if matches!(press.click, NormalClick::Media(part) if part != MediaPart::Volume) {
            self.media_pressed = None;
            self.media_hover = None;
            self.media_anim_id = None;
            self.reset_media_interaction();
            self.repaint_now_playing()?;
        }
        self.set_cursor_mode(1);
        self.start_widget_drag(&press.id, press.start_x, press.start_y, press.rect)?;
        if let Some(drag) = self.drag.as_mut() {
            drag.moved = true;
        }
        self.on_widget_move(x, y)
    }

    /// Completes a normal-mode press that did not become a drag. A held press with no movement is
    /// treated as an aborted drag (no control action); a normal click runs the deferred action.
    fn finish_normal_press(&mut self, press: NormalPress, x: f32, y: f32) -> Result<(), String> {
        self.set_cursor_mode(0);
        if press.hold_armed {
            if matches!(press.click, NormalClick::Media(part) if part != MediaPart::Volume) {
                self.media_pressed = None;
                self.media_hover = None;
                self.media_anim_id = None;
                self.reset_media_interaction();
                self.repaint_now_playing()?;
            }
            return Ok(());
        }
        match press.click {
            NormalClick::None => Ok(()),
            NormalClick::Media(_) => self.on_media_up(x, y),
            NormalClick::Calendar(action) => {
                if let Some(index) = self.view_index(&press.id) {
                    self.apply_calendar_action(index, action)
                } else {
                    Ok(())
                }
            }
            NormalClick::Todo(hit) => {
                let Some(index) = self.view_index(&press.id) else {
                    return Ok(());
                };
                let state = TodoState::from_value(&self.views[index].state);
                match hit {
                    TodoHit::Add => self.begin_text_edit(&press.id, TextTarget::TodoAdd, ""),
                    TodoHit::Toggle(item) => {
                        let mut next = state;
                        next.toggle(item);
                        self.write_view_state(index, next.to_value())
                    }
                    TodoHit::Delete(item) => {
                        let mut next = state;
                        next.remove(item);
                        self.write_view_state(index, next.to_value())
                    }
                    TodoHit::Edit(item) => {
                        let Some(entry) = state.items.get(item) else {
                            return Ok(());
                        };
                        let text = entry.text.clone();
                        self.begin_text_edit(&press.id, TextTarget::TodoItem(item), &text)
                    }
                }
            }
            NormalClick::Notes => {
                let Some(index) = self.view_index(&press.id) else {
                    return Ok(());
                };
                let size = self.views[index].size;
                let state = NotesState::from_value(&self.views[index].state);
                let (dx, dy) = (press.design.0, press.design.1);
                self.begin_text_edit(&press.id, TextTarget::Notes, &state.text)?;
                let cursor =
                    notes_view::caret_from_point(&self.gfx.dwrite, size, &state.text, dx, dy);
                if let Some(edit) = self.text_edit.as_mut() {
                    edit.cursor = cursor;
                }
                self.repaint_view_by_id(&press.id)
            }
        }
    }

    fn on_input(&mut self, event: InputEvent) -> Result<(), String> {
        match event {
            InputEvent::Timer => Ok(()),
            InputEvent::PressHold => {
                unsafe {
                    let _ = KillTimer(Some(self.input), PRESS_TIMER_ID);
                }
                if let Some(press) = self.normal_press.as_mut() {
                    press.hold_armed = true;
                    self.set_cursor_mode(1);
                }
                Ok(())
            }
            InputEvent::ClockFlipTick => {
                let now = Instant::now();
                let mut active = false;
                for index in 0..self.views.len() {
                    let Some(flip) = self.views[index].clock_flip.as_ref() else {
                        continue;
                    };
                    let elapsed = now.saturating_duration_since(flip.started).as_millis() as u64;
                    if elapsed >= crate::clock_view::FLIP_DURATION_MS {
                        self.views[index].clock_flip = None;
                        self.paint_view(&self.views[index])?;
                    } else {
                        active = true;
                        self.paint_view(&self.views[index])?;
                    }
                }
                unsafe {
                    if active {
                        let _ = SetTimer(
                            Some(self.input),
                            CLOCK_FLIP_TIMER_ID,
                            CLOCK_FLIP_TICK_MS,
                            None,
                        );
                    } else {
                        let _ = KillTimer(Some(self.input), CLOCK_FLIP_TIMER_ID);
                    }
                }
                Ok(())
            }
            InputEvent::CleanupMorph => {
                self.cleanup_morphs();
                Ok(())
            }
            InputEvent::MediaAnimTick => {
                let now = Instant::now();
                if self.media_anim_active(now) {
                    self.repaint_now_playing()?;
                } else {
                    if self.media_anim_running {
                        self.media_anim_running = false;
                        unsafe {
                            let _ = KillTimer(Some(self.input), MEDIA_ANIM_TIMER_ID);
                        }
                    }
                    self.repaint_now_playing()?;
                    if self.media_hover.is_none()
                        && self.media_pressed.is_none()
                        && self.media_volume_drag.is_none()
                    {
                        self.media_anim_id = None;
                    }
                }
                Ok(())
            }
            InputEvent::DisplayChanged => self.on_display_changed(),
            InputEvent::Char(code) => self.handle_text_char(code),
            InputEvent::Key(vk) => self.handle_text_key(vk),
            InputEvent::Blur => {
                self.cancel_normal_press();
                if self.text_edit.is_some() {
                    self.finish_text_edit(true, false)?;
                }
                Ok(())
            }
            InputEvent::KeepGalleryTop => {
                if self.gallery.open {
                    self.refresh_gallery_capture_state()?;
                    self.sync_gallery_z_order();
                }
                Ok(())
            }
            InputEvent::Reassert { followups } => {
                if self.gallery.open {
                    self.refresh_gallery_capture_state()?;
                    self.sync_gallery_z_order();
                } else {
                    send_to_desktop(self.show);
                    send_to_desktop(self.input);
                    if followups > 0 {
                        self.reassert_left = followups;
                    }
                    let remaining = self.reassert_left;
                    if remaining > 0 {
                        // 0 ms, 150 ms, 600 ms after a foreground change; then nothing until the
                        // next event. Win+D's shell animation often finishes after the first pass.
                        let delay = if remaining >= 2 { 150 } else { 450 };
                        self.reassert_left -= 1;
                        unsafe {
                            let _ = SetTimer(Some(self.input), REASSERT_TIMER_ID, delay, None);
                        }
                    }
                }
                Ok(())
            }
            InputEvent::Leave => {
                if self.photo_pan.is_none() {
                    self.set_cursor_mode(0);
                }
                if self.media_pressed.is_none() && self.media_volume_drag.is_none() {
                    self.clear_media_interaction();
                }
                if self.drag.is_none() && self.gallery.drag.is_none() && self.photo_pan.is_none() {
                    if self.gallery.open {
                        self.set_gallery_hover(None, false)?;
                        self.set_edit_hover(None)?;
                    } else {
                        self.set_hover(None)?;
                    }
                }
                Ok(())
            }
            InputEvent::Move(x, y) => {
                let (fx, fy) = (x as f32, y as f32);
                if self.photo_pan.is_some() {
                    self.set_cursor_mode(1);
                    return self.on_photo_pan_move(fx, fy);
                }
                if self.media_volume_drag.is_some() {
                    self.set_cursor_mode(2);
                    return self.on_media_volume_move(fx, fy);
                }
                if self.normal_press.is_some() {
                    return self.on_normal_press_move(fx, fy);
                }
                if self.gallery.drag.is_some() || self.drag.is_some() {
                    self.set_cursor_mode(if !self.gallery.open { 1 } else { 0 });
                    if self.gallery.drag.is_some() {
                        return self.on_gallery_move(fx, fy);
                    }
                    return self.on_widget_move(fx, fy);
                }
                if self.gallery.open {
                    if self.in_gallery_panel(fx, fy) {
                        self.set_cursor_mode(0);
                        self.set_edit_hover(None)?;
                        self.on_gallery_move(fx, fy)
                    } else {
                        self.set_gallery_hover(None, false)?;
                        self.set_cursor_mode(if self.photo_pan_affordance_at(fx, fy) {
                            1
                        } else {
                            0
                        });
                        let next = self.edit_hover_at(fx, fy);
                        self.set_edit_hover(next)
                    }
                } else {
                    self.update_media_hover_at(fx, fy)?;
                    let text_mode = (self.text_edit.is_some() && self.edit_click_inside(fx, fy))
                        || self.pointer_is_text(fx, fy);
                    let mode = if self.media_hover.is_some() {
                        2
                    } else if text_mode {
                        3
                    } else if self.pointer_is_hand(fx, fy) {
                        2
                    } else {
                        0
                    };
                    self.set_cursor_mode(mode);
                    self.on_widget_move(fx, fy)
                }
            }
            InputEvent::LDown(x, y) => {
                let (fx, fy) = (x as f32, y as f32);
                if self.drag.is_some() || self.gallery.drag.is_some() || self.photo_pan.is_some() {
                    return Ok(());
                }
                if self.media_pressed.is_some()
                    || self.media_volume_drag.is_some()
                    || self.normal_press.is_some()
                {
                    return Ok(());
                }
                self.gallery_press = None;
                if self.gallery.open {
                    if self.in_gallery_panel(fx, fy) {
                        self.gallery_press = Some(GalleryPress::Panel);
                        return self.on_gallery_down(fx, fy);
                    }
                    if self.view_at(fx, fy).is_some() {
                        // Existing widgets can be rearranged while the library is open. Badge
                        // clicks on a widget never count as outside clicks.
                        return self.on_widget_down(fx, fy);
                    }
                    // Clicking empty desktop leaves edit mode on release, only when the press also
                    // started on empty desktop.
                    self.gallery_press = Some(GalleryPress::Outside);
                    return Ok(());
                }
                if self.text_edit.is_some() {
                    if self.edit_click_inside(fx, fy) {
                        return self.reposition_text_caret(fx, fy);
                    }
                    self.finish_text_edit(true, false)?;
                }
                let result = self.on_widget_down(fx, fy);
                if self.text_edit.is_none() && unsafe { GetForegroundWindow() } == self.input {
                    self.release_keyboard_focus();
                }
                result
            }
            InputEvent::LUp(x, y) => {
                let (fx, fy) = (x as f32, y as f32);
                if let Some(press) = self.normal_press.take() {
                    unsafe {
                        let _ = KillTimer(Some(self.input), PRESS_TIMER_ID);
                        let _ = ReleaseCapture();
                    }
                    return self.finish_normal_press(press, fx, fy);
                }
                let press = self.gallery_press.take();
                if self.media_pressed.is_some() || self.media_volume_drag.is_some() {
                    return self.on_media_up(fx, fy);
                }
                if self.photo_pan.is_some() {
                    self.on_photo_pan_up()
                } else if self.gallery.drag.is_some() {
                    self.on_gallery_up(fx, fy)
                } else if self.drag.is_some() {
                    self.on_widget_up(fx, fy)
                } else if self.gallery.open {
                    let panel = self.gallery.panel_rect;
                    let scale = self.active_metrics().scale;
                    let lx = (fx - panel.x) / scale;
                    let ly = (fy - panel.y) / scale;
                    let hit = gallery_view::hit_gallery(lx, ly);
                    let close = match press {
                        Some(GalleryPress::Panel) => matches!(hit, GalleryHit::Close),
                        Some(GalleryPress::Outside) => matches!(hit, GalleryHit::Outside),
                        None => false,
                    };
                    if close {
                        self.close_gallery()
                    } else {
                        Ok(())
                    }
                } else {
                    Ok(())
                }
            }
            InputEvent::Wheel(x, y, delta) => self.on_wheel(x as f32, y as f32, delta),
        }
    }

    /// Checks the wall clock and battery, repainting only what changed (minute/day boundaries).
    fn update_time(&mut self) -> Result<(), String> {
        let old_now = self.now;
        let now = now_local();
        let minute_changed =
            now.minute != old_now.minute || now.hour != old_now.hour || !same_day(&now, &old_now);
        let day_changed = !same_day(&now, &old_now);
        if minute_changed {
            let (old_hour, old_minute, old_suffix) =
                clock_view::split_time_parts(&self.settings, &old_now);
            let (new_hour, new_minute, new_suffix) =
                clock_view::split_time_parts(&self.settings, &now);
            let started = Instant::now();
            let time_changed =
                old_hour != new_hour || old_minute != new_minute || old_suffix != new_suffix;
            let mut flip_active = false;
            for view in &mut self.views {
                if view.kind != WidgetKind::Clock {
                    continue;
                }
                let split = ClockStyle::from_widget_state(&view.state) == ClockStyle::Split;
                if split && time_changed {
                    view.clock_flip = Some(ClockFlipState {
                        from_hour: old_hour.clone(),
                        from_minute: old_minute.clone(),
                        from_suffix: old_suffix.clone(),
                        hour_changed: old_hour != new_hour,
                        minute_changed: old_minute != new_minute,
                        suffix_changed: old_suffix != new_suffix,
                        started,
                    });
                    flip_active = true;
                } else {
                    view.clock_flip = None;
                }
            }
            if flip_active {
                unsafe {
                    let _ = SetTimer(
                        Some(self.input),
                        CLOCK_FLIP_TIMER_ID,
                        CLOCK_FLIP_TICK_MS,
                        None,
                    );
                }
            }
        }
        self.now = now;
        let battery = read_battery();
        let battery_changed = battery != self.battery;
        self.battery = battery;
        if !minute_changed && !battery_changed {
            return Ok(());
        }
        for view in &self.views {
            let repaint = match view.kind {
                WidgetKind::Clock => minute_changed,
                WidgetKind::Calendar => minute_changed && day_changed,
                WidgetKind::Battery => battery_changed,
                WidgetKind::Weather
                | WidgetKind::NowPlaying
                | WidgetKind::Photos
                | WidgetKind::Todo
                | WidgetKind::Notes => false,
            };
            if repaint {
                self.paint_view(view)?;
            }
        }
        if self.gallery.open && minute_changed {
            self.paint_gallery()?;
            if let Some(drag) = &self.gallery.drag {
                self.paint_ghost(drag.kind)?;
            }
        }
        Ok(())
    }

    /// Re-reads every monitor after a DPI/resolution/display-setting change and rebuilds the native
    /// surfaces, hit regions and layout placements at the new per-display scales.
    fn on_display_changed(&mut self) -> Result<(), String> {
        if self.text_edit.is_some() {
            self.finish_text_edit(true, true)?;
        }
        let Ok(layout) = load_desktop_layout(self.settings.widget_scale) else {
            return Ok(());
        };
        let same = layout.displays.len() == self.displays.len()
            && layout.width == self.window_width
            && layout.height == self.window_height
            && layout.origin_x == self.window_origin_x
            && layout.origin_y == self.window_origin_y
            && layout
                .displays
                .iter()
                .zip(self.displays.iter())
                .all(|(a, b)| {
                    a.id == b.id && a.is_primary == b.is_primary && a.metrics == b.metrics
                });
        if same {
            // Settings can change without altering the monitors; still keep desktop anchoring.
            self.reassert_left = 1;
            return Ok(());
        }
        let old_overlay = self.overlay_size();
        let previous_active = self.active_display.clone();
        self.displays = layout.displays;
        self.window_origin_x = layout.origin_x;
        self.window_origin_y = layout.origin_y;
        self.window_width = layout.width;
        self.window_height = layout.height;
        if display_index_for_ref_in(&self.displays, &previous_active).is_none() {
            let primary = primary_display_index_in(&self.displays);
            self.active_display = self.displays[primary].id.clone();
        } else {
            let index = display_index_in(&self.displays, &previous_active);
            self.active_display = self.displays[index].id.clone();
        }
        self.refresh_desktop_icons();
        let overlay = self.overlay_size();
        unsafe {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(
                self.show,
                None,
                layout.origin_x,
                layout.origin_y,
                layout.width,
                layout.height,
                flags,
            );
            let _ = SetWindowPos(
                self.input,
                None,
                layout.origin_x,
                layout.origin_y,
                layout.width,
                layout.height,
                flags,
            );
        }
        if overlay != old_overlay {
            for view in &self.views {
                err(view.glass.set_overlay_size(overlay))?;
            }
        }
        // Painters are scale-agnostic DIPs: re-sync moves every card to the new DPI-scaled slot
        // and repaints each surface at the new pixel size.
        self.reset_media_interaction();
        self.cancel_normal_press();
        let cancelled = self.photo_pan.take().is_some()
            | self.drag.take().is_some()
            | self.gallery.drag.take().is_some();
        if cancelled {
            let _ = self.gallery.ghost.visual.SetIsVisible(false);
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.gallery_press = None;
        self.resolve_layout_overlaps();
        self.publish_layout();
        self.sync_views()?;
        self.refresh_region();
        if self.gallery.open {
            self.gallery.panel_rect = self.gallery_panel_rect();
            self.paint_gallery()?;
            self.position_gallery_layer()?;
            if !self.gallery.capture_hidden {
                self.raise_gallery_layers()?;
            }
            if let Some(drag) = &self.gallery.drag {
                self.paint_ghost(drag.kind)?;
            }
            self.sync_gallery_z_order();
        } else {
            send_to_desktop(self.show);
            send_to_desktop(self.input);
        }
        self.set_cursor_mode(0);
        self.reassert_left = 1;
        Ok(())
    }

    /// Applies theme and clock/calendar settings. Theme changes update the flat surface fill,
    /// opacity and text colours; calendar weekday ordering can change grid padding via repaint.
    fn apply_settings(&mut self, settings: WidgetSettings) -> Result<(), String> {
        let scale_changed = (self.settings.widget_scale - settings.widget_scale).abs() > 0.0001;
        let widget_scale = settings.widget_scale;
        self.settings = settings;
        for display in &mut self.displays {
            display.metrics = display.metrics.with_widget_scale(widget_scale);
        }
        if scale_changed {
            self.cancel_normal_press();
            let cancelled = self.drag.take().is_some()
                | self.photo_pan.take().is_some()
                | self.gallery.drag.take().is_some();
            if cancelled {
                let _ = self.gallery.ghost.visual.SetIsVisible(false);
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            self.gallery_press = None;
            self.resolve_layout_overlaps();
            self.sync_views()?;
            self.refresh_region();
            self.commit_layout();
            if self.gallery.open {
                self.gallery.panel_rect = self.gallery_panel_rect();
                self.paint_gallery()?;
                self.position_gallery_layer()?;
            }
        } else {
            self.sync_views()?;
        }
        self.paint_gallery()?;
        if let Some(drag) = &self.gallery.drag {
            self.paint_ghost(drag.kind)?;
        }
        if !scale_changed {
            self.refresh_region();
        }
        Ok(())
    }

    /// Advances the classic player's visualizer spring toward a new live band snapshot, matching
    /// Bloom's Framer spring (stiffness 600, damping 30, mass 0.5) so bars feel fluid rather than
    /// jumping with every audio frame.
    fn advance_visualizer(&mut self, target: [f32; 5]) -> Result<(), String> {
        // The square player has no visualizer, so live audio frames must not repaint it.
        let has_tile_eq = self
            .views
            .iter()
            .any(|view| view.kind == WidgetKind::NowPlaying && view.size == WidgetSize::Tile);
        if !has_tile_eq || !self.media.has_media || !self.media.playing {
            return Ok(());
        }
        let clamped = target.map(|value| {
            if value.is_finite() {
                value.clamp(0.18, 1.0)
            } else {
                0.18
            }
        });
        let now = Instant::now();
        let dt = self
            .visualizer_at
            .map(|last| (now - last).as_secs_f32().clamp(0.0, 0.05))
            .unwrap_or(0.0);
        self.visualizer_at = Some(now);
        self.visualizer_target = clamped;
        let (stiffness, damping, mass) = (600.0_f32, 30.0_f32, 0.5_f32);
        let steps = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 24);
        let h = dt / steps as f32;
        let before = self.visualizer;
        for (index, goal) in clamped.into_iter().enumerate() {
            let mut x = self.visualizer[index];
            let mut v = self.visualizer_velocity[index];
            for _ in 0..steps {
                let accel = (-stiffness * (x - goal) - damping * v) / mass;
                v += accel * h;
                x += v * h;
            }
            self.visualizer[index] = x.clamp(0.10, 1.15);
            self.visualizer_velocity[index] = v;
        }
        let changed = before
            .iter()
            .zip(self.visualizer.iter())
            .any(|(old, new)| (old - new).abs() > 0.0005);
        // Cap visualizer repaints at ~30 fps even if the audio worker emits faster frames.
        let due = self
            .visualizer_last_paint
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(28));
        if changed && due {
            self.visualizer_last_paint = Some(now);
            for index in 0..self.views.len() {
                if self.views[index].kind == WidgetKind::NowPlaying
                    && self.views[index].size == WidgetSize::Tile
                {
                    let view = &self.views[index];
                    self.paint_view(view)?;
                }
            }
        }
        Ok(())
    }

    /// Handles one queued command. Returns `Ok(true)` when the host should exit.
    fn apply_command(&mut self, command: Command) -> Result<bool, String> {
        match command {
            Command::SetLayout(layout) => {
                self.cancel_normal_press();
                if self.text_edit.is_some() {
                    self.finish_text_edit(true, true)?;
                }
                let sanitized = WidgetLayout::parse(Some(&layout.to_json()));
                if let Some(drag) = self.drag.take() {
                    let _ = drag;
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                if self.photo_pan.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                self.gallery_press = None;
                self.reset_media_interaction();
                self.layout = sanitized;
                let migrated = self.migrate_legacy_layout();
                self.resolve_layout_overlaps();
                self.sync_views()?;
                if migrated {
                    self.commit_layout();
                } else {
                    self.publish_layout();
                }
                self.refresh_region();
                Ok(false)
            }
            Command::SetSettings(settings) => {
                self.apply_settings(settings)?;
                Ok(false)
            }
            Command::SetNotchExclusions(rects) => {
                self.notch_rects_screen = rects
                    .into_iter()
                    .filter(|rect| {
                        rect.w.is_finite() && rect.h.is_finite() && rect.w > 0.0 && rect.h > 0.0
                    })
                    .collect();
                Ok(false)
            }
            Command::SetActiveDisplay(reference) => {
                let index = reference
                    .as_deref()
                    .map(|reference| display_index_in(&self.displays, reference))
                    .unwrap_or_else(|| primary_display_index_in(&self.displays));
                let id = self.displays[index].id.clone();
                if self.active_display != id {
                    self.active_display = id;
                    if self.gallery.open {
                        self.gallery.panel_rect = self.gallery_panel_rect();
                        self.paint_gallery()?;
                        self.position_gallery_layer()?;
                        if !self.gallery.capture_hidden {
                            self.raise_gallery_layers()?;
                        }
                        self.refresh_region();
                    }
                }
                Ok(false)
            }
            Command::SetDockWidth(width) => {
                let width = if width.is_finite() {
                    width.max(0.0)
                } else {
                    0.0
                };
                if self.dock_width_dip != Some(width) {
                    self.dock_width_dip = Some(width);
                    if self.gallery.open {
                        self.gallery.panel_rect = self.gallery_panel_rect();
                        self.paint_gallery()?;
                        self.position_gallery_layer()?;
                        if !self.gallery.capture_hidden {
                            self.raise_gallery_layers()?;
                        }
                        self.refresh_region();
                    }
                }
                Ok(false)
            }
            Command::SetMedia(media) => {
                if self.media != media {
                    self.media = media;
                    if !self.media.has_media || !self.media.playing {
                        // Pause/stop collapses the bars; restart the spring cleanly on resume.
                        self.visualizer = [0.18; 5];
                        self.visualizer_target = [0.18; 5];
                        self.visualizer_velocity = [0.0; 5];
                        self.visualizer_at = None;
                        self.visualizer_last_paint = None;
                    }
                    if !self.media.has_media {
                        self.reset_media_interaction();
                    }
                    let source_key = self
                        .media
                        .image_source()
                        .map(|(url, cover)| (url.to_string(), cover));
                    if self.media_image_key != source_key {
                        let mut decoded: Option<ImageFrame> = None;
                        let mut cover = source_key.as_ref().is_some_and(|(_, c)| *c);
                        if let Some((url, is_cover)) = self.media.image_source() {
                            if let Some(frame) = photo::decode_data_url(url, 512) {
                                decoded = Some(frame);
                                cover = is_cover;
                            } else if is_cover {
                                // Artwork failed to decode: fall back to the source app icon.
                                if let Some(icon) = self.media.source_icon.as_deref() {
                                    if let Some(frame) = photo::decode_data_url(icon, 512) {
                                        decoded = Some(frame);
                                        cover = false;
                                    }
                                }
                            }
                        }
                        self.media_image = decoded;
                        self.media_image_cover = cover;
                        self.media_image_key = source_key;
                    }
                    for index in 0..self.views.len() {
                        if self.views[index].kind == WidgetKind::NowPlaying {
                            let view = &self.views[index];
                            self.paint_view(view)?;
                        }
                    }
                }
                Ok(false)
            }
            Command::SetVisualizer(bands) => {
                self.advance_visualizer(bands)?;
                Ok(false)
            }
            Command::SetVolume(volume) => {
                let volume = if volume.is_finite() {
                    volume.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                if (self.volume - volume).abs() > 0.001 {
                    self.volume = volume;
                    for index in 0..self.views.len() {
                        if self.views[index].kind == WidgetKind::NowPlaying {
                            let view = &self.views[index];
                            self.paint_view(view)?;
                        }
                    }
                }
                Ok(false)
            }
            Command::SetBatteryDevices(devices) => {
                if self.battery_devices != devices {
                    self.battery_devices = devices;
                    for index in 0..self.views.len() {
                        if self.views[index].kind == WidgetKind::Battery {
                            let view = &self.views[index];
                            self.paint_view(view)?;
                        }
                    }
                }
                Ok(false)
            }
            Command::OpenGallery => {
                self.open_gallery()?;
                Ok(false)
            }
            Command::CloseGallery => {
                self.close_gallery()?;
                Ok(false)
            }
            Command::AddWidget { kind } => {
                self.add_widget(kind, None)?;
                Ok(false)
            }
            Command::RemoveWidget { id } => {
                self.remove_widget(&id)?;
                Ok(false)
            }
            Command::SetWidgetSize { id, size } => {
                self.set_widget_size(&id, size, true)?;
                Ok(false)
            }
            Command::SetSlideshow { id, slideshow } => {
                self.set_photo_slideshow(&id, SlideshowState::from_value(&slideshow))?;
                Ok(false)
            }
            Command::PickSlideshowFolders { id } => {
                self.pick_slideshow_folders(&id)?;
                Ok(false)
            }
            Command::SetClockStyle { id, style } => {
                self.set_clock_style(&id, &style)?;
                Ok(false)
            }
            Command::ResetLayout => {
                self.cancel_normal_press();
                if self.text_edit.is_some() {
                    self.finish_text_edit(true, true)?;
                }
                if self.drag.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                self.layout = WidgetLayout::starter();
                self.resolve_layout_overlaps();
                self.sync_views()?;
                self.refresh_region();
                self.commit_layout();
                Ok(false)
            }
            Command::Shutdown => {
                self.cancel_normal_press();
                if self.text_edit.is_some() {
                    self.finish_text_edit(false, false)?;
                }
                self.close_gallery()?;
                Ok(true)
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    config: StartConfig,
    rx: Receiver<Command>,
    on_event: impl Fn(WidgetEvent) + Send + 'static,
    layout_shared: Arc<RwLock<WidgetLayout>>,
    gallery_shared: Arc<AtomicBool>,
    running_shared: Arc<AtomicBool>,
    init_tx: SyncSender<Result<u32, String>>,
) -> Result<(), String> {
    let mut init_tx = Some(init_tx);
    let result = run_inner(
        config,
        rx,
        Box::new(on_event),
        layout_shared,
        gallery_shared,
        running_shared,
        &mut init_tx,
    );
    if let Err(error) = &result {
        if let Some(tx) = init_tx.take() {
            let _ = tx.send(Err(error.clone()));
        }
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn run_inner(
    config: StartConfig,
    rx: Receiver<Command>,
    on_event: Box<dyn Fn(WidgetEvent) + Send>,
    layout_shared: Arc<RwLock<WidgetLayout>>,
    gallery_shared: Arc<AtomicBool>,
    running_shared: Arc<AtomicBool>,
    init_tx: &mut Option<SyncSender<Result<u32, String>>>,
) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = RoInitialize(RO_INIT_SINGLETHREADED);
    }
    let queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })
    }
    .map_err(|e| format!("dispatcher queue: {e}"))?;
    let _font_installed = fonts::install();
    let desktop = load_desktop_layout(config.settings.widget_scale)?;
    let displays = desktop.displays;
    let (window_origin_x, window_origin_y) = (desktop.origin_x, desktop.origin_y);
    let (window_width, window_height) = (desktop.width, desktop.height);
    let active_index = config
        .active_display
        .as_deref()
        .map(|reference| display_index_in(&displays, reference))
        .unwrap_or_else(|| primary_display_index_in(&displays));
    let active_display = displays[active_index].id.clone();
    let notch_rects_screen: Vec<Rect> = config
        .notch_exclusions
        .into_iter()
        .filter(|rect| rect.w.is_finite() && rect.h.is_finite() && rect.w > 0.0 && rect.h > 0.0)
        .collect();
    let instance: HINSTANCE = err(unsafe { GetModuleHandleW(None) }).map(Into::into)?;
    register_class(SHOW_CLASS, Some(wnd_proc), instance)?;
    register_class(INPUT_CLASS, Some(wnd_proc), instance)?;

    let shared = Arc::new(HostShared {
        queue: Mutex::new(VecDeque::new()),
        gallery_open: gallery_shared.clone(),
        cursor: AtomicU8::new(0),
        activatable: Mutex::new(Vec::new()),
        previous_foreground: AtomicIsize::new(0),
    });
    // Keep the Arc alive for the whole function; windows hold a raw pointer to it.
    let shared_ptr = Arc::as_ptr(&shared) as *const c_void;

    let show = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE
                | WS_EX_TRANSPARENT
                | WS_EX_LAYERED,
            SHOW_CLASS,
            w!("Bloom Widgets Surface"),
            WS_POPUP,
            window_origin_x,
            window_origin_y,
            window_width,
            window_height,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|e| format!("create widget surface window: {e}"))?;
    let input = unsafe {
        CreateWindowExW(
            // No WS_EX_NOACTIVATE on the input window: clicking a text widget (To-Do/Notes) may
            // activate it so Windows delivers keyboard messages. WM_MOUSEACTIVATE still returns
            // MA_NOACTIVATE for all other widgets, preserving Bloom's non-activating behavior.
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW,
            INPUT_CLASS,
            w!("Bloom Widgets"),
            WS_POPUP,
            window_origin_x,
            window_origin_y,
            window_width,
            window_height,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|e| format!("create widget input window: {e}"))?;

    store_window_pointer(show, shared_ptr);
    store_window_pointer(input, shared_ptr);
    // Enables host-backdrop brush access on Windows 11; harmless (returns false) on older builds.
    let backdrop_available = enable_host_backdrop(show);
    FOREGROUND_TARGET.store(input.0 as isize, Ordering::SeqCst);
    let foreground_hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(foreground_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    let capture_hook = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_SHOW,
            None,
            Some(capture_window_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };

    unsafe {
        // Do not mark the widget surface DWMWA_EXCLUDED_FROM_PEEK: Windows' Show Desktop gesture
        // renders a desktop-peek frame, and excluding the widgets makes them vanish for a frame
        // (a visible flash) before reappearing once the animation ends.
        let _ = SetLayeredWindowAttributes(show, COLORREF(0), 255, LWA_ALPHA);
    }

    let gfx = err(Gfx::new())?;
    let root = err(gfx.compositor.CreateContainerVisual())?;
    let target = err(unsafe {
        gfx.compositor
            .cast::<ICompositorDesktopInterop>()
            .and_then(|interop| interop.CreateDesktopWindowTarget(show, false))
    })?;
    err(target.SetRoot(&root))?;

    let now = now_local();
    let settings = config.settings.clone();
    let battery = read_battery();

    let gallery_content = err(gfx.layer())?;
    err(gallery_content.visual.SetIsVisible(false))?;
    err(err(root.Children())?.InsertAtTop(&gallery_content.visual))?;

    let ghost = err(gfx.layer())?;
    err(ghost.visual.SetIsVisible(false))?;
    err(err(root.Children())?.InsertAtTop(&ghost.visual))?;

    let mut host = Host {
        gfx: gfx.clone(),
        root,
        show,
        input,
        displays,
        window_origin_x,
        window_origin_y,
        window_width,
        window_height,
        active_display,
        shared: shared.clone(),
        settings,
        backdrop_available,
        dock_width_dip: None,
        notch_rects_screen,
        icon_rects_screen: Vec::new(),
        layout: config.layout.clone(),
        views: Vec::new(),
        gallery: GalleryState {
            content: gallery_content,
            ghost,
            open: false,
            capture_hidden: false,
            raised: false,
            hovered: None,
            close_hover: false,
            drag: None,
            panel_rect: Rect::default(),
            minimized_windows: Vec::new(),
        },
        gallery_press: None,
        hover: None,
        edit_hover: None,
        normal_press: None,
        drag: None,
        photo_pan: None,
        now,
        battery,
        battery_devices: Vec::new(),
        media: MediaData::default(),
        visualizer: [0.18; 5],
        visualizer_target: [0.18; 5],
        visualizer_velocity: [0.0; 5],
        visualizer_at: None,
        visualizer_last_paint: None,
        volume: 0.5,
        media_hover: None,
        media_pressed: None,
        media_volume_drag: None,
        media_anim_id: None,
        media_anim_running: false,
        media_prev_scale: Animated::new(1.0),
        media_play_scale: Animated::new(1.0),
        media_next_scale: Animated::new(1.0),
        media_art_scale: Animated::new(1.0),
        media_title_hover: Animated::new(0.0),
        media_volume_hover: Animated::new(0.0),
        media_image: None,
        media_image_key: None,
        media_image_cover: false,
        text_edit: None,
        reassert_left: 0,
        layout_shared,
        gallery_shared: gallery_shared.clone(),
        on_event,
        _target: Box::new(target),
    };

    host.refresh_desktop_icons();
    let migrated = host.migrate_legacy_layout();
    let before_resolve = host.layout.clone();
    host.resolve_layout_overlaps();
    let resolved_moved = host.layout != before_resolve;
    host.publish_layout();
    host.sync_views()?;
    host.refresh_region();

    // Prepare the staggered pop-in before the window becomes visible so the first frame never
    // flashes fully-formed cards at the top of the z-order.
    for view in &host.views {
        let shape = host.widget_shape(view.display, view.rect);
        let _ = view.glass.prepare_pop_in(shape, 0.82);
    }
    send_to_desktop(show);
    send_to_desktop(input);
    unsafe {
        let _ = ShowWindow(show, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(input, SW_SHOWNOACTIVATE);
    }
    send_to_desktop(show);
    send_to_desktop(input);
    // Re-assert backdrop access once the window is visible; some Windows builds only honour
    // DWMWA_USE_HOSTBACKDROPBRUSH after the HWND has been shown.
    host.backdrop_available = enable_host_backdrop(show);
    for view in &host.views {
        let _ = view.glass.apply_theme(&host.palette(), host.blur_active());
    }
    for (index, view) in host.views.iter().enumerate() {
        if view
            .glass
            .play_pop_in(Duration::from_millis(index as u64 * 45))
            .is_err()
        {
            let _ = view.glass.cancel_pop_in();
        }
    }
    // Startup often races Explorer/Bloom's AppBars being created and raised; schedule the same
    // finite settle passes used after a foreground change so widgets land above the desktop
    // shell even when the desktop was not focused when Bloom started.
    host.reassert_left = 2;
    push_event(show, InputEvent::Reassert { followups: 0 });
    host.emit(WidgetEvent::Started {
        layout: host.layout.clone(),
    });
    if migrated || resolved_moved {
        host.commit_layout();
    }
    if config.start_gallery {
        host.open_gallery()?;
    }

    // Create this thread's message queue before publishing the thread id, so `PostThreadMessageW`
    // from `WidgetsHandle::send` always lands in an existing queue.
    let mut msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
    }
    let thread_id = unsafe { GetCurrentThreadId() };
    running_shared.store(true, Ordering::SeqCst);
    if let Some(tx) = init_tx.take() {
        let _ = tx.send(Ok(thread_id));
    }

    let mut quit = false;
    while !quit {
        // Drain commands.
        loop {
            match rx.try_recv() {
                Ok(command) => match host.apply_command(command) {
                    Ok(true) => {
                        quit = true;
                        break;
                    }
                    Ok(false) => {}
                    Err(error) => {
                        let _ = host.apply_command(Command::CloseGallery);
                        host.emit(WidgetEvent::Error { message: error });
                    }
                },
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    quit = true;
                    break;
                }
            }
        }
        if quit {
            break;
        }

        // Drain window/input events.
        let events: Vec<InputEvent> = {
            let mut queue = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            queue.drain(..).collect()
        };
        for event in events {
            if let Err(error) = host.on_input(event) {
                host.emit(WidgetEvent::Error { message: error });
            }
        }
        if let Err(error) = host.update_time() {
            host.emit(WidgetEvent::Error { message: error });
        }
        if let Err(error) = host.update_slideshow() {
            host.emit(WidgetEvent::Error { message: error });
        }

        // One timer wake at the next minute boundary or active slideshow slide, whichever is
        // sooner. Paused slideshows, edit mode and empty playlists leave only the minute wake.
        let minute_delay = next_minute_delay_ms(host.now.second, host.now.millis);
        let delay = host.next_wakeup_delay_ms(Instant::now(), minute_delay);
        unsafe {
            let _ = SetTimer(Some(host.input), TIMER_ID, delay.max(50), None);
            let got = GetMessageW(&mut msg, None, 0, 0);
            if !got.as_bool() {
                break;
            }
            if msg.message == WM_APP_WAKE {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    unsafe {
        let _ = KillTimer(Some(input), TIMER_ID);
        let _ = KillTimer(Some(input), MEDIA_ANIM_TIMER_ID);
        let _ = KillTimer(Some(input), PRESS_TIMER_ID);
        let _ = KillTimer(Some(input), CLOCK_FLIP_TIMER_ID);
    }
    let _ = host.close_gallery();
    host.emit(WidgetEvent::Stopped);
    drop(host);
    unsafe {
        if !foreground_hook.0.is_null() {
            let _ = UnhookWinEvent(foreground_hook);
        }
        if !capture_hook.0.is_null() {
            let _ = UnhookWinEvent(capture_hook);
        }
        FOREGROUND_TARGET.store(0, Ordering::SeqCst);
        let _ = DestroyWindow(input);
        let _ = DestroyWindow(show);
    }
    gallery_shared.store(false, Ordering::SeqCst);
    running_shared.store(false, Ordering::SeqCst);
    drop(queue);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(id: &str, primary: bool, x: i32, w: i32, scale: f32) -> DisplayInfo {
        DisplayInfo {
            id: id.to_string(),
            metrics: DisplayMetrics::new(x, 0, w, 1080, x, 0, w, 1040, scale)
                .with_widget_scale(1.0),
            is_primary: primary,
        }
    }

    #[test]
    fn normal_press_drag_thresholds_scale_with_dpi_and_tighten_after_hold() {
        assert!(!normal_press_passed_threshold(false, 4.0, 0.0, 1.0));
        assert!(normal_press_passed_threshold(false, 6.0, 0.0, 1.0));
        assert!(!normal_press_passed_threshold(false, 6.0, 0.0, 1.5));
        assert!(normal_press_passed_threshold(false, 8.0, 0.0, 1.5));
        assert!(!normal_press_passed_threshold(true, 1.5, 0.0, 1.0));
        assert!(normal_press_passed_threshold(true, 2.5, 0.0, 1.0));
    }

    #[test]
    fn display_refs_resolve_primary_and_monitor_device_ids() {
        let displays = vec![
            display("\\\\.\\DISPLAY1", true, 1920, 2560, 1.5),
            display("\\\\.\\DISPLAY2", false, 0, 1920, 1.0),
        ];
        assert_eq!(display_index_in(&displays, "primary"), 0);
        assert_eq!(display_index_in(&displays, "\\\\.\\display2"), 1);
        assert_eq!(display_index_in(&displays, "missing"), 0);
        assert_eq!(display_ref_for_index_in(&displays, 0), "primary");
        assert_eq!(display_ref_for_index_in(&displays, 1), "\\\\.\\DISPLAY2");
    }

    #[test]
    fn blockers_convert_screen_rects_to_each_monitors_window_local_space() {
        // The host window starts at the left monitor's screen x = -1920, so window-local x runs
        // 0..5760: secondary monitor 0..1920, primary monitor 1920..4480.
        let secondary = display("\\\\.\\DISPLAY2", false, 0, 1920, 1.0);
        let primary = display("\\\\.\\DISPLAY1", true, 1920, 2560, 1.5);
        let icons = vec![
            Rect::new(-1920.0 + 100.0, 100.0, 96.0, 96.0),
            Rect::new(2000.0, 100.0, 96.0, 96.0),
        ];
        let notches = vec![
            Rect::new(-1920.0 + 300.0, 0.0, 200.0, 36.0),
            Rect::new(2000.0, 0.0, 260.0, 48.0),
        ];
        let origin = (-1920, 0);
        let secondary_blocked = blocked_rects_for(&secondary, &icons, &notches, origin);
        // Only the secondary icon and notch apply, converted to window-local coordinates.
        assert_eq!(secondary_blocked.len(), 2);
        assert!(secondary_blocked.contains(&Rect::new(100.0, 100.0, 96.0, 96.0)));
        let gap = secondary.metrics.gap_px();
        assert!(secondary_blocked.contains(&Rect::new(
            300.0 - gap,
            -gap,
            200.0 + gap * 2.0,
            36.0 + gap * 2.0
        )));

        let primary_blocked = blocked_rects_for(&primary, &icons, &notches, origin);
        assert_eq!(primary_blocked.len(), 2);
        assert!(primary_blocked.contains(&Rect::new(3920.0, 100.0, 96.0, 96.0)));
        let gap = primary.metrics.gap_px();
        let notch = primary_blocked
            .into_iter()
            .find(|rect| rect.y < 0.0)
            .expect("primary notch blocker");
        assert!((notch.x - (3920.0 - gap)).abs() < 0.01);
        assert!((notch.y + gap).abs() < 0.01);
        assert!((notch.w - (260.0 + gap * 2.0)).abs() < 0.01);
        assert!((notch.h - (48.0 + gap * 2.0)).abs() < 0.01);
    }
}
