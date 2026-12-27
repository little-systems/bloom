//! Placement math: normalized layout coordinates <-> physical pixels, edge snapping and hit boxes.
//! Pure functions, independent of Win32 and DirectComposition.

use crate::calendar::calendar_rows;
use crate::layout::{Edge, Placement, WidgetKind};

pub const CLOCK_WIDTH_DIP: f32 = 280.0;
pub const CLOCK_HEIGHT_DIP: f32 = 112.0;
pub const CALENDAR_WIDTH_DIP: f32 = 304.0;
/// Header + weekday row + bottom padding around the 30-DIP rows.
pub const CALENDAR_CHROME_DIP: f32 = 82.0;
pub const CALENDAR_ROW_DIP: f32 = 30.0;
/// Snap distance in DIPs.
pub const SNAP_DIP: f32 = 24.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
}

/// Physical monitor geometry for one widget host. `work` excludes the taskbar and other AppBars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayMetrics {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: i32,
    pub height: i32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_w: i32,
    pub work_h: i32,
    /// Physical pixels per DIP (monitor DPI / 96).
    pub scale: f32,
}

impl DisplayMetrics {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        origin_x: i32,
        origin_y: i32,
        width: i32,
        height: i32,
        work_x: i32,
        work_y: i32,
        work_w: i32,
        work_h: i32,
        scale: f32,
    ) -> Self {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale.clamp(0.5, 4.0)
        } else {
            1.0
        };
        Self {
            origin_x,
            origin_y,
            width: width.max(1),
            height: height.max(1),
            work_x,
            work_y,
            work_w: work_w.max(1),
            work_h: work_h.max(1),
            scale,
        }
    }

    /// The usable work area in host-window client pixels.
    pub fn work_rect(self) -> Rect {
        Rect::new(
            (self.work_x - self.origin_x) as f32,
            (self.work_y - self.origin_y) as f32,
            self.work_w as f32,
            self.work_h as f32,
        )
    }
}

pub fn calendar_size_dip(rows: usize) -> (f32, f32) {
    (
        CALENDAR_WIDTH_DIP,
        CALENDAR_CHROME_DIP + CALENDAR_ROW_DIP * rows as f32,
    )
}

/// Widget size in DIPs for the month currently displayed by a Calendar.
pub fn widget_size_dip(kind: WidgetKind, year: i32, month: u32, monday_first: bool) -> (f32, f32) {
    match kind {
        WidgetKind::Clock => (CLOCK_WIDTH_DIP, CLOCK_HEIGHT_DIP),
        WidgetKind::Calendar => calendar_size_dip(calendar_rows(year, month, monday_first)),
    }
}

/// Physical size of a widget on `display` (rounded outwards so no painted edge is clipped).
pub fn widget_size_px(
    display: DisplayMetrics,
    kind: WidgetKind,
    year: i32,
    month: u32,
    monday_first: bool,
) -> (f32, f32) {
    let (w, h) = widget_size_dip(kind, year, month, monday_first);
    ((w * display.scale).round(), (h * display.scale).round())
}

fn clamp_finite(value: f32, low: f32, high: f32) -> f32 {
    if value.is_finite() {
        value.clamp(low, high)
    } else {
        low
    }
}

/// Top-left of a widget in host-window client pixels.
pub fn widget_rect_px(
    display: DisplayMetrics,
    kind: WidgetKind,
    placement: &Placement,
    year: i32,
    month: u32,
    monday_first: bool,
) -> Rect {
    let work = display.work_rect();
    let (w, h) = widget_size_px(display, kind, year, month, monday_first);
    let x_range = (work.w - w).max(0.0);
    let y_range = (work.h - h).max(0.0);
    match placement.clone().normalized() {
        Placement::Floating { x, y } => Rect::new(work.x + x * x_range, work.y + y * y_range, w, h),
        Placement::Edge { edge, offset } => match edge {
            Edge::Left => Rect::new(work.x, work.y + offset * y_range, w, h),
            Edge::Right => Rect::new(work.x + x_range, work.y + offset * y_range, w, h),
            Edge::Top => Rect::new(work.x + offset * x_range, work.y, w, h),
            Edge::Bottom => Rect::new(work.x + offset * x_range, work.y + y_range, w, h),
        },
    }
}

/// Converts a raw drag/drop top-left (host-window client pixels) into a placement, snapping to the
/// nearest screen edge when within `snap_px`. Widgets are always clamped inside the work area.
#[allow(clippy::too_many_arguments)]
pub fn placement_from_px(
    display: DisplayMetrics,
    kind: WidgetKind,
    raw_x: f32,
    raw_y: f32,
    year: i32,
    month: u32,
    monday_first: bool,
    snap_px: f32,
) -> Placement {
    let work = display.work_rect();
    let (w, h) = widget_size_px(display, kind, year, month, monday_first);
    let x_range = (work.w - w).max(1.0);
    let y_range = (work.h - h).max(1.0);
    let x = clamp_finite(raw_x, work.x, work.x + x_range);
    let y = clamp_finite(raw_y, work.y, work.y + y_range);

    let left = x - work.x;
    let right = (work.x + x_range) - x;
    let top = y - work.y;
    let bottom = (work.y + y_range) - y;
    let nearest = [
        (left, Edge::Left),
        (right, Edge::Right),
        (top, Edge::Top),
        (bottom, Edge::Bottom),
    ]
    .into_iter()
    .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((distance, edge)) = nearest {
        if snap_px.is_finite() && snap_px > 0.0 && distance <= snap_px {
            let offset = match edge {
                Edge::Left | Edge::Right => (y - work.y) / y_range,
                Edge::Top | Edge::Bottom => (x - work.x) / x_range,
            };
            return Placement::edge(edge, offset);
        }
    }
    Placement::floating((x - work.x) / x_range, (y - work.y) / y_range)
}

/// Top-left for a newly added widget when it is not dropped at a specific point.
pub fn default_new_position(index: usize) -> Placement {
    let slot = (index % 4) as f32;
    Placement::floating(0.58 + slot * 0.06, 0.18 + slot * 0.07)
}

/// Topmost widget under a point, in layout order (last widget wins, matching paint order).
pub fn widget_at<'a>(
    layout: &'a crate::layout::WidgetLayout,
    rects: &[(String, Rect)],
    x: f32,
    y: f32,
) -> Option<&'a crate::layout::WidgetInstance> {
    for (id, rect) in rects.iter().rev() {
        if rect.contains(x, y) {
            if let Some(widget) = layout.get(id) {
                return Some(widget);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display() -> DisplayMetrics {
        // 1920x1080 at 125% with a 48 px taskbar at the bottom.
        DisplayMetrics::new(0, 0, 1920, 1080, 0, 0, 1920, 1032, 1.25)
    }

    #[test]
    fn normalized_positions_span_the_free_travel_range() {
        let d = display();
        let left = widget_rect_px(
            d,
            WidgetKind::Clock,
            &Placement::floating(0.0, 0.0),
            2026,
            12,
            false,
        );
        let right = widget_rect_px(
            d,
            WidgetKind::Clock,
            &Placement::floating(1.0, 1.0),
            2026,
            12,
            false,
        );
        assert_eq!((left.x, left.y), (0.0, 0.0));
        assert_eq!((right.right(), right.bottom()), (1920.0, 1032.0));
        assert_eq!((right.w, right.h), (350.0, 140.0));
    }

    #[test]
    fn edges_place_flush_and_offsets_span_the_other_axis() {
        let d = display();
        let right_mid = widget_rect_px(
            d,
            WidgetKind::Clock,
            &Placement::edge(Edge::Right, 0.5),
            2026,
            12,
            false,
        );
        assert_eq!(right_mid.right(), 1920.0);
        assert!((right_mid.y - (1032.0 - 140.0) / 2.0).abs() < 0.01);
        let bottom_end = widget_rect_px(
            d,
            WidgetKind::Calendar,
            &Placement::edge(Edge::Bottom, 1.0),
            2026,
            12,
            false,
        );
        assert_eq!(bottom_end.bottom(), 1032.0);
        assert_eq!(bottom_end.right(), 1920.0);
        assert_eq!((bottom_end.w, bottom_end.h), (380.0, 290.0)); // 5 rows * 30 + 82 = 232 DIP
    }

    #[test]
    fn dropping_near_an_edge_snaps_to_it() {
        let d = display();
        // 10 px from the right edge at 125% scale (< 24 DIP = 30 px).
        let placement = placement_from_px(
            d,
            WidgetKind::Clock,
            1920.0 - 350.0 - 10.0,
            400.0,
            2026,
            12,
            false,
            30.0,
        );
        assert_eq!(
            placement,
            Placement::edge(Edge::Right, 400.0 / (1032.0 - 140.0))
        );
        // Far from any edge stays floating at the same normalized position.
        let mid = placement_from_px(d, WidgetKind::Clock, 600.0, 300.0, 2026, 12, false, 30.0);
        assert_eq!(
            mid,
            Placement::floating(600.0 / (1920.0 - 350.0), 300.0 / (1032.0 - 140.0))
        );
    }

    #[test]
    fn dragging_outside_is_clamped_inside_the_work_area() {
        let d = display();
        let p = placement_from_px(d, WidgetKind::Clock, 5000.0, -400.0, 2026, 12, false, 0.0);
        assert_eq!(p, Placement::Floating { x: 1.0, y: 0.0 });
        let rect = widget_rect_px(d, WidgetKind::Clock, &p, 2026, 12, false);
        assert_eq!(rect.right(), 1920.0);
        assert_eq!(rect.y, 0.0);
    }

    #[test]
    fn calendar_height_follows_row_count() {
        // Dec 2026: 5 rows; Feb 2026 Sunday-first: 4 rows; Monday-first: 5 rows.
        assert_eq!(
            calendar_size_dip(calendar_rows(2026, 12, false)),
            (304.0, 232.0)
        );
        assert_eq!(
            calendar_size_dip(calendar_rows(2026, 2, false)),
            (304.0, 202.0)
        );
        assert_eq!(
            calendar_size_dip(calendar_rows(2026, 2, true)),
            (304.0, 232.0)
        );
    }

    #[test]
    fn rect_contains_is_half_open() {
        let r = Rect::new(10.0, 10.0, 20.0, 20.0);
        assert!(r.contains(10.0, 10.0));
        assert!(r.contains(29.9, 29.9));
        assert!(!r.contains(30.0, 10.0));
        assert!(!r.contains(10.0, 30.0));
    }
}
