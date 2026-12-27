//! Placement math: normalized layout coordinates <-> physical pixels, the 20-DIP layout grid,
//! edge snapping and hit boxes. Pure functions, independent of Win32 and DirectComposition.

use crate::layout::{Edge, Placement, WidgetKind, WidgetSize};

/// Both widget footprints are 200 DIPs tall; tiles are wide, squares are square.
pub const TILE_WIDTH_DIP: f32 = 360.0;
pub const SQUARE_SIDE_DIP: f32 = 200.0;
pub const WIDGET_HEIGHT_DIP: f32 = 200.0;
/// Widget positions are quantized to this grid, measured from the display work-area origin.
pub const GRID_DIP: f32 = 20.0;
/// Edge attraction threshold in DIPs.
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
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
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

    /// Physical pixels per layout grid step on this display.
    pub fn grid_px(self) -> f32 {
        (GRID_DIP * self.scale).max(1.0)
    }
}

/// Widget footprint in DIPs. Both kinds share the tile/square footprints for now; the kind
/// parameter keeps the call sites ready for widget-specific sizes later.
pub fn widget_size_dip(_kind: WidgetKind, size: WidgetSize) -> (f32, f32) {
    match size {
        WidgetSize::Tile => (TILE_WIDTH_DIP, WIDGET_HEIGHT_DIP),
        WidgetSize::Square => (SQUARE_SIDE_DIP, SQUARE_SIDE_DIP),
    }
}

/// Physical size of a widget on `display` (rounded outwards so no painted edge is clipped).
pub fn widget_size_px(display: DisplayMetrics, kind: WidgetKind, size: WidgetSize) -> (f32, f32) {
    let (w, h) = widget_size_dip(kind, size);
    ((w * display.scale).round(), (h * display.scale).round())
}

fn clamp_finite(value: f32, low: f32, high: f32) -> f32 {
    if value.is_finite() {
        value.clamp(low, high)
    } else {
        low
    }
}

fn snap_to_grid(value: f32, origin: f32, grid: f32, low: f32, high: f32) -> f32 {
    let snapped = origin + ((value - origin) / grid).round() * grid;
    snapped.clamp(low, high)
}

/// Top-left of a widget in host-window client pixels.
pub fn widget_rect_px(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    placement: &Placement,
) -> Rect {
    let work = display.work_rect();
    let (w, h) = widget_size_px(display, kind, size);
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

/// Converts a raw drag/drop top-left (host-window client pixels) into a placement.
///
/// The top-left is always quantized to the display's 20-DIP grid, clamped to the work area, and
/// then snapped to the nearest screen edge when within `snap_px` (pass `0.0` for live drag
/// previews, `SNAP_DIP * scale` on release/drop). Edge placements keep the along-edge position on
/// the same grid.
pub fn placement_from_px(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    raw_x: f32,
    raw_y: f32,
    snap_px: f32,
) -> Placement {
    let work = display.work_rect();
    let (w, h) = widget_size_px(display, kind, size);
    let x_range = (work.w - w).max(1.0);
    let y_range = (work.h - h).max(1.0);
    let grid = display.grid_px();
    let x_min = work.x;
    let x_max = work.x + x_range;
    let y_min = work.y;
    let y_max = work.y + y_range;
    let raw_x = clamp_finite(raw_x, x_min, x_max);
    let raw_y = clamp_finite(raw_y, y_min, y_max);
    let x = snap_to_grid(raw_x, work.x, grid, x_min, x_max);
    let y = snap_to_grid(raw_y, work.y, grid, y_min, y_max);

    let left = x - x_min;
    let right = x_max - x;
    let top = y - y_min;
    let bottom = y_max - y;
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

/// Top-left for a newly added widget when it is not dropped at a specific point. The host
/// quantizes the result through [`placement_from_px`] before saving.
pub fn default_new_position(index: usize) -> Placement {
    let slot = (index % 4) as f32;
    Placement::floating(0.58 + slot * 0.06, 0.18 + slot * 0.07)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display() -> DisplayMetrics {
        // 1920x1080 at 125% with a 48 px taskbar at the bottom. Grid = 25 px.
        DisplayMetrics::new(0, 0, 1920, 1080, 0, 0, 1920, 1032, 1.25)
    }

    #[test]
    fn tile_and_square_footprints_share_a_height() {
        assert_eq!(
            widget_size_dip(WidgetKind::Clock, WidgetSize::Tile),
            (360.0, 200.0)
        );
        assert_eq!(
            widget_size_dip(WidgetKind::Clock, WidgetSize::Square),
            (200.0, 200.0)
        );
        assert_eq!(
            widget_size_dip(WidgetKind::Calendar, WidgetSize::Tile),
            (360.0, 200.0)
        );
        assert_eq!(
            widget_size_px(display(), WidgetKind::Clock, WidgetSize::Square),
            (250.0, 250.0)
        );
    }

    #[test]
    fn normalized_positions_span_the_free_travel_range() {
        let d = display();
        let left = widget_rect_px(
            d,
            WidgetKind::Clock,
            WidgetSize::Tile,
            &Placement::floating(0.0, 0.0),
        );
        let right = widget_rect_px(
            d,
            WidgetKind::Clock,
            WidgetSize::Tile,
            &Placement::floating(1.0, 1.0),
        );
        assert_eq!((left.x, left.y), (0.0, 0.0));
        assert_eq!((right.right(), right.bottom()), (1920.0, 1032.0));
        assert_eq!((right.w, right.h), (450.0, 250.0));
    }

    #[test]
    fn edges_place_flush_and_offsets_span_the_other_axis() {
        let d = display();
        let right_mid = widget_rect_px(
            d,
            WidgetKind::Clock,
            WidgetSize::Tile,
            &Placement::edge(Edge::Right, 0.5),
        );
        assert_eq!(right_mid.right(), 1920.0);
        assert!((right_mid.y - (1032.0 - 250.0) / 2.0).abs() < 0.01);
        let bottom_end = widget_rect_px(
            d,
            WidgetKind::Calendar,
            WidgetSize::Tile,
            &Placement::edge(Edge::Bottom, 1.0),
        );
        assert_eq!(bottom_end.bottom(), 1032.0);
        assert_eq!(bottom_end.right(), 1920.0);
        assert_eq!((bottom_end.w, bottom_end.h), (450.0, 250.0));
    }

    #[test]
    fn dropping_snaps_to_the_grid_and_nearby_edges() {
        let d = display();
        // Raw y = 400 is already on the 25 px grid. x = 1460 snaps to 1450, 20 px from the right
        // edge, which is inside the 30 px (24 DIP) edge threshold.
        let placement =
            placement_from_px(d, WidgetKind::Clock, WidgetSize::Tile, 1460.0, 400.0, 30.0);
        let expected_offset = 400.0 / (1032.0 - 250.0);
        match placement {
            Placement::Edge { edge, offset } => {
                assert_eq!(edge, Edge::Right);
                assert!((offset - expected_offset).abs() < 1e-5);
            }
            other => panic!("expected right edge, got {other:?}"),
        }

        // Mid-screen drop quantizes 612 -> 600 and 318 -> 325 on a 25 px grid.
        let mid = placement_from_px(d, WidgetKind::Clock, WidgetSize::Tile, 612.0, 318.0, 30.0);
        let rect = widget_rect_px(d, WidgetKind::Clock, WidgetSize::Tile, &mid);
        assert_eq!((rect.x, rect.y), (600.0, 325.0));
        assert!(matches!(mid, Placement::Floating { .. }));
    }

    #[test]
    fn grid_scale_follows_monitor_dpi() {
        let d = DisplayMetrics::new(0, 0, 1920, 1080, 0, 0, 1920, 1040, 1.0);
        let p = placement_from_px(d, WidgetKind::Clock, WidgetSize::Square, 612.0, 318.0, 0.0);
        let rect = widget_rect_px(d, WidgetKind::Clock, WidgetSize::Square, &p);
        assert_eq!((rect.x, rect.y), (620.0, 320.0));
    }

    #[test]
    fn dragging_outside_is_clamped_inside_the_work_area() {
        let d = display();
        let p = placement_from_px(d, WidgetKind::Clock, WidgetSize::Tile, 5000.0, -400.0, 0.0);
        assert_eq!(p, Placement::Floating { x: 1.0, y: 0.0 });
        let rect = widget_rect_px(d, WidgetKind::Clock, WidgetSize::Tile, &p);
        assert_eq!(rect.right(), 1920.0);
        assert_eq!(rect.y, 0.0);
    }

    #[test]
    fn edge_placements_stay_on_the_grid_after_round_trip() {
        let d = display();
        let snapped =
            placement_from_px(d, WidgetKind::Clock, WidgetSize::Square, 20.0, 317.0, 30.0);
        assert!(matches!(
            snapped,
            Placement::Edge {
                edge: Edge::Left,
                ..
            }
        ));
        let rect = widget_rect_px(d, WidgetKind::Clock, WidgetSize::Square, &snapped);
        assert_eq!(rect.x, 0.0);
        assert_eq!(rect.y % d.grid_px(), 0.0);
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
