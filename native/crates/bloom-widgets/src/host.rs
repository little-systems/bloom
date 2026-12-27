//! Native widget host: one desktop-layer DirectComposition/Direct2D window per display (primary
//! display in this slice), its input window, gallery, and the widget UI loop.
//!
//! The host owns no persistence. User-originated layout changes are reported as
//! [`WidgetEvent::LayoutChanged`] so the embedding app can save them through its settings path.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex, RwLock};

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK};
use windows::Win32::Graphics::Gdi::UpdateWindow;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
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
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer, PeekMessageW,
    PostMessageW, SetLayeredWindowAttributes, SetTimer, ShowWindow, TranslateMessage,
    EVENT_SYSTEM_FOREGROUND, HWND_TOP, LWA_ALPHA, MA_NOACTIVATE, MSG, PM_NOREMOVE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOWNOACTIVATE, WINDOWPOS, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ERASEBKGND,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCHITTEST,
    WM_RBUTTONUP, WM_TIMER, WM_WINDOWPOSCHANGING, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::UI::Composition::{ContainerVisual, SpriteVisual, Visual};
use windows_numerics::{Vector2, Vector3};

use crate::calendar::{move_month, next_minute_delay_ms, same_day, LocalTime};
use crate::calendar_view::{self, CalAction, CalendarHit};
use crate::clock_view;
use crate::desktop::{
    desktop_above_anchor, hiword_y, load_window_pointer, loword_x, primary_display,
    raise_for_gallery, register_class, send_to_desktop, set_full_region, set_union_region,
    store_window_pointer,
};
use crate::fonts;
use crate::gallery_view::{self, GalleryHit};
use crate::geometry::{
    placement_from_px, widget_rect_px, widget_size_px, DisplayMetrics, Rect, SNAP_DIP,
};
use crate::gfx::{Gfx, Layer};
use crate::glass::{Glass, Shape};
use crate::layout::{WidgetInstance, WidgetKind, WidgetLayout, WidgetSize};
use crate::motion::Spring;
use crate::service::{Command, StartConfig, WidgetEvent};
use crate::settings::WidgetSettings;
use crate::theme::Palette;

const SHOW_CLASS: PCWSTR = w!("BloomWidgetsShow");
const INPUT_CLASS: PCWSTR = w!("BloomWidgetsInput");
const TIMER_ID: usize = 1;
const REASSERT_TIMER_ID: usize = 2;
const WIDGET_RADIUS_DIP: f32 = 24.0;
const GALLERY_RADIUS_DIP: f32 = 20.0;
const WM_APP_WAKE: u32 = crate::service::WM_APP_WAKE;
const WM_APP_REASSERT: u32 = WM_APP + 2;
/// WM_MOUSELEAVE (defined in Win32::UI::Controls in windows-rs; kept local so this module does
/// not need that feature).
const WM_MOUSELEAVE: u32 = 0x02a3;

/// Input HWND woken by the foreground WinEvent hook. The first slice runs one host, so one target
/// is sufficient; multi-display hosts should replace this with an HWND -> host map.
static FOREGROUND_TARGET: AtomicIsize = AtomicIsize::new(0);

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
    RUp(i32, i32),
    Timer,
    /// Put the host back in the desktop layer, then run `followups` short delayed passes so the
    /// shell's Win+D / Show Desktop animation cannot finish by raising itself above the widgets.
    Reassert {
        followups: u8,
    },
}

pub(crate) struct HostShared {
    queue: Mutex<VecDeque<InputEvent>>,
    gallery_open: Arc<AtomicBool>,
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
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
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
        WM_RBUTTONUP => {
            push_event(hwnd, InputEvent::RUp(loword_x(lparam), hiword_y(lparam)));
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ID {
                push_event(hwnd, InputEvent::Timer);
            } else if wparam.0 == REASSERT_TIMER_ID {
                push_event(hwnd, InputEvent::Reassert { followups: 0 });
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            push_event(hwnd, InputEvent::Reassert { followups: 2 });
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        WM_KEYDOWN => LRESULT(0),
        _ => windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn ui_color(r: f32, g: f32, b: f32, a: f32) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color {
        A: q(a),
        R: q(r),
        G: q(g),
        B: q(b),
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

fn err<T>(result: windows::core::Result<T>) -> Result<T, String> {
    result.map_err(|e| e.to_string())
}

fn snap_spring() -> Spring {
    // Framer-style magnetic snap: quick, gently overdamped.
    Spring::from_framer(420.0, 32.0, 1.0)
}

/// Newly added Clock widgets start as squares and Calendar widgets as wide tiles; both can be
/// toggled afterwards.
fn default_size(kind: WidgetKind) -> WidgetSize {
    match kind {
        WidgetKind::Clock => WidgetSize::Square,
        WidgetKind::Calendar => WidgetSize::Tile,
    }
}

struct WidgetView {
    id: String,
    kind: WidgetKind,
    size: WidgetSize,
    glass: Glass,
    content: Layer,
    year: i32,
    month: u32,
    /// Committed/target rectangle in host-window physical pixels (used for hit-testing and region).
    rect: Rect,
}

struct WidgetDrag {
    id: String,
    grab_dx: f32,
    grab_dy: f32,
    start_x: f32,
    start_y: f32,
    moved: bool,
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
    glass: Glass,
    content: Layer,
    ghost: Layer,
    scrim: SpriteVisual,
    open: bool,
    hovered: Option<WidgetKind>,
    close_hover: bool,
    drag: Option<GalleryDrag>,
    panel_rect: Rect,
}

pub(crate) struct Host {
    gfx: std::rc::Rc<Gfx>,
    root: ContainerVisual,
    show: HWND,
    input: HWND,
    display: DisplayMetrics,
    shared: Arc<HostShared>,
    settings: WidgetSettings,
    layout: WidgetLayout,
    views: Vec<WidgetView>,
    gallery: GalleryState,
    hover: Option<(String, CalAction)>,
    drag: Option<WidgetDrag>,
    now: LocalTime,
    /// Remaining delayed desktop-layer reassert passes after a foreground change.
    reassert_left: u8,
    layout_shared: Arc<RwLock<WidgetLayout>>,
    gallery_shared: Arc<AtomicBool>,
    on_event: Box<dyn Fn(WidgetEvent) + Send>,
    _target: Box<dyn std::any::Any>,
}

impl Host {
    fn emit(&self, event: WidgetEvent) {
        (self.on_event)(event);
    }

    fn overlay_size(&self) -> (f32, f32) {
        (self.display.width as f32, self.display.height as f32)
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

    fn shape_for(&self, rect: Rect, radius_dip: f32) -> Shape {
        Shape {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            r: radius_dip * self.display.scale,
        }
    }

    fn widget_shape(&self, rect: Rect) -> Shape {
        self.shape_for(rect, WIDGET_RADIUS_DIP)
    }

    fn gallery_panel_rect(&self) -> Rect {
        let work = self.display.work_rect();
        let w = gallery_view::WIDTH * self.display.scale;
        let h = gallery_view::HEIGHT * self.display.scale;
        Rect::new(
            (work.x + (work.w - w) / 2.0).round(),
            (work.y + (work.h - h) / 2.0).round(),
            w,
            h,
        )
    }

    fn paint_view(&self, view: &WidgetView) -> Result<(), String> {
        let (w, h) = crate::geometry::widget_size_dip(view.kind, view.size);
        let hover = match (&self.hover, view.kind) {
            (Some((id, action)), WidgetKind::Calendar) if id == &view.id => Some(*action),
            _ => None,
        };
        let scale = self.display.scale;
        let now = self.now;
        let settings = &self.settings;
        let gfx = &self.gfx;
        err(view.content.paint(w, h, scale, |dc| match view.kind {
            WidgetKind::Clock => {
                clock_view::paint_clock(dc, &gfx.dwrite, gfx, &now, view.size, settings)
            }
            WidgetKind::Calendar => calendar_view::paint_calendar(
                dc,
                &gfx.dwrite,
                gfx,
                &now,
                view.year,
                view.month,
                view.size,
                settings,
                hover,
            ),
        }))
    }

    fn paint_gallery(&self) -> Result<(), String> {
        let scale = self.display.scale;
        let now = self.now;
        let settings = &self.settings;
        let hovered = self.gallery.hovered;
        let close_hover = self.gallery.close_hover;
        let gfx = &self.gfx;
        err(self
            .gallery
            .content
            .paint(gallery_view::WIDTH, gallery_view::HEIGHT, scale, |dc| {
                gallery_view::paint_gallery(
                    dc,
                    &gfx.dwrite,
                    gfx,
                    &now,
                    settings,
                    hovered,
                    close_hover,
                )
            }))
    }

    fn paint_ghost(&self, kind: WidgetKind) -> Result<(), String> {
        let scale = self.display.scale;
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
        err(glass.apply_theme(&palette))?;
        let content = err(self.gfx.layer())?;
        err(glass.attach_content(&err(content.visual.cast::<Visual>())?))?;
        Ok(WidgetView {
            id: instance.id.clone(),
            kind: instance.kind,
            size: instance.size,
            glass,
            content,
            year: self.now.year,
            month: self.now.month,
            rect: Rect::default(),
        })
    }

    /// Quantizes every layout placement onto the display grid (and nearby edges). Called once at
    /// startup and after external layout replacement so saved/starter layouts also align.
    fn quantize_layout(&mut self) {
        let scale = self.display.scale;
        for widget in &mut self.layout.widgets {
            let rect = widget_rect_px(self.display, widget.kind, widget.size, &widget.placement);
            widget.placement = placement_from_px(
                self.display,
                widget.kind,
                widget.size,
                rect.x,
                rect.y,
                SNAP_DIP * scale,
            );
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
            let rect = widget_rect_px(self.display, view.kind, view.size, &instance.placement);
            view.rect = rect;
            view.size = instance.size;
            view.glass
                .apply_theme(&self.palette())
                .map_err(|e| e.to_string())?;
            let shape = self.widget_shape(rect);
            err(view.glass.move_to(shape, [None; 5]))
                .map_err(|e| format!("move view {}: {e}", view.id))?;
            // Hidden while the native gallery is raised; re-shown when the gallery closes.
            err(view.glass.set_visible(!self.gallery.open))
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
        // Paint after the view list is complete so hover lookups see the new set.
        for view in &self.views {
            self.paint_view(view)?;
        }
        Ok(())
    }

    fn refresh_region(&self) {
        if self.gallery.open {
            set_full_region(self.input, self.display.width, self.display.height);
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

    fn widget_hover_at(&self, x: f32, y: f32) -> Option<(String, CalAction)> {
        let index = self.view_at(x, y)?;
        let view = &self.views[index];
        if view.kind != WidgetKind::Calendar {
            return None;
        }
        let scale = self.display.scale;
        let lx = (x - view.rect.x) / scale;
        let ly = (y - view.rect.y) / scale;
        match calendar_view::hit_calendar(view.size, lx, ly) {
            CalendarHit::Action(action) => Some((view.id.clone(), action)),
            CalendarHit::Drag => None,
        }
    }

    fn open_gallery(&mut self) -> Result<(), String> {
        if self.gallery.open {
            return Ok(());
        }
        if self.drag.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.hover = None;
        self.gallery.open = true;
        self.gallery.hovered = None;
        self.gallery.close_hover = false;
        self.gallery.drag = None;
        self.gallery_shared.store(true, Ordering::SeqCst);
        self.shared.gallery_open.store(true, Ordering::SeqCst);

        for view in &self.views {
            let _ = view.glass.set_visible(false);
        }
        self.paint_gallery()?;
        self.gallery.panel_rect = self.gallery_panel_rect();
        let shape = self.shape_for(self.gallery.panel_rect, GALLERY_RADIUS_DIP);
        err(self.gallery.glass.move_to(shape, [None; 5]))?;
        err(self.gallery.glass.set_visible(true))?;
        err(self.gallery.ghost.visual.SetIsVisible(false))?;
        err(self.gallery.scrim.SetIsVisible(true))?;

        set_full_region(self.input, self.display.width, self.display.height);
        raise_for_gallery(self.show);
        raise_for_gallery(self.input);
        unsafe {
            let _ = UpdateWindow(self.input);
        }
        self.emit(WidgetEvent::GalleryChanged { open: true });
        Ok(())
    }

    fn close_gallery(&mut self) -> Result<(), String> {
        if !self.gallery.open {
            return Ok(());
        }
        if self.gallery.drag.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        let _ = self.gallery.ghost.visual.SetIsVisible(false);
        let _ = self.gallery.scrim.SetIsVisible(false);
        let _ = self.gallery.glass.set_visible(false);
        for view in &self.views {
            let _ = view.glass.set_visible(true);
        }
        self.gallery.open = false;
        self.gallery.hovered = None;
        self.gallery.close_hover = false;
        self.gallery_shared.store(false, Ordering::SeqCst);
        self.shared.gallery_open.store(false, Ordering::SeqCst);
        send_to_desktop(self.show);
        send_to_desktop(self.input);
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
        let scale = self.display.scale;
        let placement = match drop_center {
            Some((cx, cy)) => {
                let (w_px, h_px) = widget_size_px(self.display, kind, size);
                placement_from_px(
                    self.display,
                    kind,
                    size,
                    cx - w_px / 2.0,
                    cy - h_px / 2.0,
                    SNAP_DIP * scale,
                )
            }
            None => {
                let initial = crate::geometry::default_new_position(self.layout.widgets.len());
                let rect = widget_rect_px(self.display, kind, size, &initial);
                placement_from_px(self.display, kind, size, rect.x, rect.y, SNAP_DIP * scale)
            }
        };
        self.layout.add(kind, size, placement);
        self.sync_views().map_err(|e| format!("sync views: {e}"))?;
        if self.gallery.open {
            self.close_gallery()
                .map_err(|e| format!("close gallery: {e}"))?;
        }
        self.refresh_region();
        self.commit_layout();
        Ok(())
    }

    fn on_gallery_move(&mut self, x: f32, y: f32) -> Result<(), String> {
        if let Some(drag) = self.gallery.drag.as_mut() {
            drag.cur_x = x;
            drag.cur_y = y;
            if !drag.dragging {
                let dx = x - drag.start_x;
                let dy = y - drag.start_y;
                if dx * dx + dy * dy > (4.0 * self.display.scale) * (4.0 * self.display.scale) {
                    drag.dragging = true;
                }
            }
            let kind = drag.kind;
            let scale = self.display.scale;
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
        let scale = self.display.scale;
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
        let scale = self.display.scale;
        let lx = (x - panel.x) / scale;
        let ly = (y - panel.y) / scale;
        match gallery_view::hit_gallery(lx, ly) {
            GalleryHit::Close | GalleryHit::Outside => self.close_gallery(),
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
        let scale = self.display.scale;
        let lx = (x - panel.x) / scale;
        let ly = (y - panel.y) / scale;
        let outside = matches!(gallery_view::hit_gallery(lx, ly), GalleryHit::Outside);
        if drag.dragging && outside {
            self.add_widget(drag.kind, Some((drag.cur_x, drag.cur_y)))?;
        } else if !drag.dragging {
            // Clicking a gallery card adds it at the next free default slot.
            self.add_widget(drag.kind, None)?;
        } else {
            // Dragged out and dropped back inside the palette: cancel.
            self.gallery.hovered = None;
            self.paint_gallery()?;
        }
        Ok(())
    }

    fn on_widget_move(&mut self, x: f32, y: f32) -> Result<(), String> {
        let scale = self.display.scale;
        let Some(drag) = self.drag.as_mut() else {
            let next = self.widget_hover_at(x, y);
            return self.set_hover(next);
        };
        if !drag.moved {
            let dx = x - drag.start_x;
            let dy = y - drag.start_y;
            if dx * dx + dy * dy > (3.0 * scale) * (3.0 * scale) {
                drag.moved = true;
            } else {
                return Ok(());
            }
        }
        let (id, grab_dx, grab_dy) = (drag.id.clone(), drag.grab_dx, drag.grab_dy);
        let Some(index) = self.view_index(&id) else {
            return Ok(());
        };
        let (kind, size) = {
            let view = &self.views[index];
            (view.kind, view.size)
        };
        // Live drag previews stay on the layout grid (snap_px = 0 keeps edge-mode changes for drop).
        let placement = placement_from_px(self.display, kind, size, x - grab_dx, y - grab_dy, 0.0);
        let rect = widget_rect_px(self.display, kind, size, &placement);
        self.views[index].rect = rect;
        let shape = self.widget_shape(rect);
        err(self.views[index].glass.move_to(shape, [None; 5]))
    }

    fn on_widget_down(&mut self, x: f32, y: f32) -> Result<(), String> {
        if self.drag.is_some() {
            return Ok(());
        }
        let Some(index) = self.view_at(x, y) else {
            return Ok(());
        };
        let scale = self.display.scale;
        let view = &self.views[index];
        if view.kind == WidgetKind::Calendar {
            let lx = (x - view.rect.x) / scale;
            let ly = (y - view.rect.y) / scale;
            if let CalendarHit::Action(action) = calendar_view::hit_calendar(view.size, lx, ly) {
                return self.apply_calendar_action(index, action);
            }
        }
        let (id, rect) = (view.id.clone(), view.rect);
        self.hover = None;
        self.drag = Some(WidgetDrag {
            id,
            grab_dx: x - rect.x,
            grab_dy: y - rect.y,
            start_x: x,
            start_y: y,
            moved: false,
        });
        unsafe {
            let _ = SetCapture(self.input);
        }
        Ok(())
    }

    fn on_widget_up(&mut self, x: f32, y: f32) -> Result<(), String> {
        let Some(drag) = self.drag.take() else {
            return Ok(());
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        if !drag.moved {
            let next = self.widget_hover_at(x, y);
            return self.set_hover(next);
        }
        let Some(index) = self.view_index(&drag.id) else {
            self.refresh_region();
            return Ok(());
        };
        let (kind, size, raw_x, raw_y) = {
            let view = &self.views[index];
            (view.kind, view.size, view.rect.x, view.rect.y)
        };
        let placement = placement_from_px(
            self.display,
            kind,
            size,
            raw_x,
            raw_y,
            SNAP_DIP * self.display.scale,
        );
        let rect = widget_rect_px(self.display, kind, size, &placement);
        self.views[index].rect = rect;
        let shape = self.widget_shape(rect);
        let spring = snap_spring();
        err(self.views[index]
            .glass
            .move_to(shape, [Some(spring), Some(spring), None, None, None]))?;
        self.layout.set_placement(&drag.id, placement);
        self.refresh_region();
        self.commit_layout();
        let next = self.widget_hover_at(x, y);
        self.set_hover(next)?;
        Ok(())
    }

    /// Right-click toggles a widget between its square and wide-tile footprints.
    fn on_widget_right_click(&mut self, x: f32, y: f32) -> Result<(), String> {
        if self.drag.is_some() {
            return Ok(());
        }
        let Some(index) = self.view_at(x, y) else {
            return Ok(());
        };
        let id = self.views[index].id.clone();
        let size = self.views[index].size.toggled();
        self.set_widget_size(&id, size, true)
    }

    /// Resizes a widget in place: the old top-left stays put (quantized to the grid), and the
    /// compositor animates the footprint while the content is repainted for the new size.
    fn set_widget_size(&mut self, id: &str, size: WidgetSize, commit: bool) -> Result<(), String> {
        let Some(index) = self.view_index(id) else {
            return Ok(());
        };
        if self.views[index].size == size {
            return Ok(());
        }
        let (kind, old_rect) = {
            let view = &self.views[index];
            (view.kind, view.rect)
        };
        let placement = placement_from_px(
            self.display,
            kind,
            size,
            old_rect.x,
            old_rect.y,
            SNAP_DIP * self.display.scale,
        );
        let rect = widget_rect_px(self.display, kind, size, &placement);
        self.layout.set_size(id, size, placement);
        if self
            .hover
            .as_ref()
            .is_some_and(|(hover_id, _)| hover_id == id)
        {
            self.hover = None;
        }
        {
            let view = &mut self.views[index];
            view.size = size;
            view.rect = rect;
        }
        self.paint_view(&self.views[index])?;
        let shape = self.widget_shape(rect);
        let spring = snap_spring();
        err(self.views[index].glass.move_to(
            shape,
            [Some(spring), Some(spring), Some(spring), Some(spring), None],
        ))?;
        self.refresh_region();
        if commit {
            self.commit_layout();
        }
        Ok(())
    }

    fn on_input(&mut self, event: InputEvent) -> Result<(), String> {
        match event {
            InputEvent::Timer => Ok(()),
            InputEvent::Reassert { followups } => {
                if !self.gallery.open {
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
                if self.gallery.open {
                    if self.gallery.drag.is_none() {
                        self.set_gallery_hover(None, false)?;
                    }
                } else if self.drag.is_none() {
                    self.set_hover(None)?;
                }
                Ok(())
            }
            InputEvent::Move(x, y) => {
                if self.gallery.open {
                    self.on_gallery_move(x as f32, y as f32)
                } else {
                    self.on_widget_move(x as f32, y as f32)
                }
            }
            InputEvent::LDown(x, y) => {
                if self.gallery.open {
                    self.on_gallery_down(x as f32, y as f32)
                } else {
                    self.on_widget_down(x as f32, y as f32)
                }
            }
            InputEvent::LUp(x, y) => {
                if self.gallery.open {
                    self.on_gallery_up(x as f32, y as f32)
                } else {
                    self.on_widget_up(x as f32, y as f32)
                }
            }
            InputEvent::RUp(x, y) => {
                if !self.gallery.open {
                    self.on_widget_right_click(x as f32, y as f32)
                } else {
                    Ok(())
                }
            }
        }
    }

    /// Checks the wall clock and repaints only what changed (minute/day boundaries).
    fn update_time(&mut self) -> Result<(), String> {
        let now = now_local();
        let minute_changed = now.minute != self.now.minute
            || now.hour != self.now.hour
            || !same_day(&now, &self.now);
        let day_changed = !same_day(&now, &self.now);
        self.now = now;
        if !minute_changed {
            return Ok(());
        }
        // Repaint hidden widgets too, so closing the gallery always reveals a current time/day.
        for view in &self.views {
            if view.kind == WidgetKind::Clock || (day_changed && view.kind == WidgetKind::Calendar)
            {
                self.paint_view(view)?;
            }
        }
        if self.gallery.open {
            self.paint_gallery()?;
            if let Some(drag) = &self.gallery.drag {
                self.paint_ghost(drag.kind)?;
            }
        }
        Ok(())
    }

    /// Applies theme and clock/calendar settings. Theme changes update the flat surface fill,
    /// opacity and text colours; calendar weekday ordering can change grid padding via repaint.
    fn apply_settings(&mut self, settings: WidgetSettings) -> Result<(), String> {
        self.settings = settings;
        let palette = self.palette();
        err(self.gallery.glass.apply_theme(&palette))?;
        self.sync_views()?;
        self.paint_gallery()?;
        if let Some(drag) = &self.gallery.drag {
            self.paint_ghost(drag.kind)?;
        }
        self.refresh_region();
        Ok(())
    }

    /// Handles one queued command. Returns `Ok(true)` when the host should exit.
    fn apply_command(&mut self, command: Command) -> Result<bool, String> {
        match command {
            Command::SetLayout(layout) => {
                let sanitized = WidgetLayout::parse(Some(&layout.to_json()));
                if let Some(drag) = self.drag.take() {
                    let _ = drag;
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                self.layout = sanitized;
                self.quantize_layout();
                self.sync_views()?;
                self.publish_layout();
                self.refresh_region();
                Ok(false)
            }
            Command::SetSettings(settings) => {
                self.apply_settings(settings)?;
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
                if self.drag.as_ref().is_some_and(|drag| drag.id == id) {
                    self.drag = None;
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                if self.layout.remove(&id) {
                    self.sync_views()?;
                    self.refresh_region();
                    self.commit_layout();
                }
                Ok(false)
            }
            Command::SetWidgetSize { id, size } => {
                self.set_widget_size(&id, size, true)?;
                Ok(false)
            }
            Command::ResetLayout => {
                if self.drag.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                self.layout = WidgetLayout::starter();
                self.quantize_layout();
                self.sync_views()?;
                self.refresh_region();
                self.commit_layout();
                Ok(false)
            }
            Command::Shutdown => {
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
    let display = primary_display()?;
    let instance: HINSTANCE = err(unsafe { GetModuleHandleW(None) }).map(Into::into)?;
    register_class(SHOW_CLASS, Some(wnd_proc), instance)?;
    register_class(INPUT_CLASS, Some(wnd_proc), instance)?;

    let shared = Arc::new(HostShared {
        queue: Mutex::new(VecDeque::new()),
        gallery_open: gallery_shared.clone(),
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
            display.origin_x,
            display.origin_y,
            display.width,
            display.height,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|e| format!("create widget surface window: {e}"))?;
    let input = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            INPUT_CLASS,
            w!("Bloom Widgets"),
            WS_POPUP,
            display.origin_x,
            display.origin_y,
            display.width,
            display.height,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|e| format!("create widget input window: {e}"))?;

    store_window_pointer(show, shared_ptr);
    store_window_pointer(input, shared_ptr);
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

    let on = windows::core::BOOL(1);
    unsafe {
        // Keep the widgets out of taskbar window peeks; the surface is a flat DirectComposition
        // card fill (no host-backdrop blur).
        let _ = DwmSetWindowAttribute(
            show,
            DWMWA_EXCLUDED_FROM_PEEK,
            &on as *const _ as *const _,
            std::mem::size_of::<windows::core::BOOL>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            input,
            DWMWA_EXCLUDED_FROM_PEEK,
            &on as *const _ as *const _,
            std::mem::size_of::<windows::core::BOOL>() as u32,
        );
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
    let palette = Palette::from_settings(&settings);
    let overlay = (display.width as f32, display.height as f32);

    // Scrim: full-monitor dim while the gallery is raised.
    let scrim = err(gfx.compositor.CreateSpriteVisual())?;
    err(scrim.SetSize(Vector2 {
        X: overlay.0,
        Y: overlay.1,
    }))?;
    err(scrim.SetOffset(Vector3 {
        X: 0.0,
        Y: 0.0,
        Z: 0.0,
    }))?;
    err(scrim.SetBrush(&err(gfx
        .compositor
        .CreateColorBrushWithColor(ui_color(0.0, 0.0, 0.0, 0.30)))?))?;
    err(scrim.SetIsVisible(false))?;
    err(err(root.Children())?.InsertAtTop(&scrim))?;

    let gallery_glass = err(Glass::new(&gfx, overlay))?;
    err(gallery_glass.apply_theme(&palette))?;
    let gallery_content = err(gfx.layer())?;
    err(gallery_glass.attach_content(&err(gallery_content.visual.cast::<Visual>())?))?;
    err(gallery_glass.set_visible(false))?;
    err(err(root.Children())?.InsertAtTop(&gallery_glass.root))?;

    let ghost = err(gfx.layer())?;
    err(ghost.visual.SetIsVisible(false))?;
    err(err(root.Children())?.InsertAtTop(&ghost.visual))?;

    let mut host = Host {
        gfx: gfx.clone(),
        root,
        show,
        input,
        display,
        shared: shared.clone(),
        settings,
        layout: config.layout.clone(),
        views: Vec::new(),
        gallery: GalleryState {
            glass: gallery_glass,
            content: gallery_content,
            ghost,
            scrim,
            open: false,
            hovered: None,
            close_hover: false,
            drag: None,
            panel_rect: Rect::default(),
        },
        hover: None,
        drag: None,
        now,
        reassert_left: 0,
        layout_shared,
        gallery_shared: gallery_shared.clone(),
        on_event,
        _target: Box::new(target),
    };

    host.quantize_layout();
    host.publish_layout();
    host.sync_views()?;
    host.refresh_region();

    unsafe {
        let _ = ShowWindow(show, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(input, SW_SHOWNOACTIVATE);
    }
    send_to_desktop(show);
    send_to_desktop(input);
    host.emit(WidgetEvent::Started {
        layout: host.layout.clone(),
    });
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

        // One timer wake per minute boundary: clock/calendar updates happen on wake, never in an
        // idle polling loop.
        let delay = next_minute_delay_ms(host.now.second, host.now.millis);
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
    }
    let _ = host.close_gallery();
    host.emit(WidgetEvent::Stopped);
    drop(host);
    unsafe {
        if !foreground_hook.0.is_null() {
            let _ = UnhookWinEvent(foreground_hook);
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
