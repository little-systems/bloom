//! Slot-grid placement math: widgets live in small grid slots on the display's work area with a
//! 12-DIP minimum gap between them. Dragging is continuous in pixels; on drop the nearest free
//! slot to the dropped footprint wins. Pure functions, independent of Win32/DirectComposition.

use crate::layout::{Placement, WidgetKind, WidgetSize};

/// Both widget footprints are 200 DIPs tall; a tile is exactly two squares plus the gap so two
/// adjacent squares line up flush beneath one tile.
pub const SQUARE_SIDE_DIP: f32 = 200.0;
pub const WIDGET_HEIGHT_DIP: f32 = 200.0;
/// Minimum gap between two widget footprints, macOS-style breathing room.
pub const GAP_DIP: f32 = 12.0;
/// Widgets keep the same gap to the work-area edges as they keep from each other.
pub const EDGE_MARGIN_DIP: f32 = GAP_DIP;
pub const TILE_WIDTH_DIP: f32 = SQUARE_SIDE_DIP * 2.0 + GAP_DIP;
/// Widget top-left slots are quantized to this grid, measured from the inset placement area.
pub const GRID_DIP: f32 = 4.0;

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

    /// Physical pixels of the consistent gap between widgets.
    pub fn gap_px(self) -> f32 {
        (GAP_DIP * self.scale).max(1.0)
    }

    /// Margin kept to every work-area edge, in physical pixels.
    pub fn margin_px(self) -> f32 {
        (EDGE_MARGIN_DIP * self.scale).max(1.0)
    }

    /// Full monitor rectangle inset by the edge margin: the rectangle widgets are placed and
    /// clamped inside. Anchored to the monitor rather than the work area so AppBar/taskbar
    /// registration order at startup can never change the visible edge gap.
    pub fn placement_rect(self) -> Rect {
        let margin = self.margin_px();
        Rect::new(
            self.origin_x as f32 + margin,
            self.origin_y as f32 + margin,
            (self.width as f32 - margin * 2.0).max(1.0),
            (self.height as f32 - margin * 2.0).max(1.0),
        )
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

/// Physical size of a widget on `display`.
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

/// Top-left of a widget in host-window client pixels from its stored normalized placement.
pub fn widget_rect_px(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    placement: &Placement,
) -> Rect {
    let area = display.placement_rect();
    let (w, h) = widget_size_px(display, kind, size);
    let x_range = (area.w - w).max(0.0);
    let y_range = (area.h - h).max(0.0);
    let Placement::Floating { x, y } = placement.clone().normalized();
    Rect::new(area.x + x * x_range, area.y + y * y_range, w, h)
}

/// Highest valid grid slot column/row for a footprint inside the inset placement area.
pub fn max_slot(display: DisplayMetrics, kind: WidgetKind, size: WidgetSize) -> (usize, usize) {
    let area = display.placement_rect();
    let (w, h) = widget_size_px(display, kind, size);
    let grid = display.grid_px();
    let cols = ((area.w - w).max(0.0) / grid).floor() as usize;
    let rows = ((area.h - h).max(0.0) / grid).floor() as usize;
    (cols, rows)
}

/// Rectangle of a grid slot. Slots with the same column line up vertically; slots with the same
/// row line up horizontally.
pub fn slot_rect(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    col: usize,
    row: usize,
) -> Rect {
    let area = display.placement_rect();
    let (w, h) = widget_size_px(display, kind, size);
    let grid = display.grid_px();
    let (max_col, max_row) = max_slot(display, kind, size);
    let col = col.min(max_col) as f32;
    let row = row.min(max_row) as f32;
    Rect::new(area.x + col * grid, area.y + row * grid, w, h)
}

/// Normalized placement for a grid slot.
pub fn slot_placement(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    col: usize,
    row: usize,
) -> Placement {
    let rect = slot_rect(display, kind, size, col, row);
    let area = display.placement_rect();
    let x_range = (area.w - rect.w).max(1.0);
    let y_range = (area.h - rect.h).max(1.0);
    Placement::floating((rect.x - area.x) / x_range, (rect.y - area.y) / y_range)
}

/// Top-left for a free drag preview: continuous pixels clamped inside the inset work area.
pub fn free_drag_rect(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    raw_x: f32,
    raw_y: f32,
) -> Rect {
    let area = display.placement_rect();
    let (w, h) = widget_size_px(display, kind, size);
    let x = clamp_finite(raw_x, area.x, area.x + (area.w - w).max(0.0));
    let y = clamp_finite(raw_y, area.y, area.y + (area.h - h).max(0.0));
    Rect::new(x, y, w, h)
}

/// Nearest grid slot to a target footprint, ignoring other widgets.
fn nearest_slot_ignoring_others(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    target: Rect,
) -> (usize, usize) {
    let area = display.placement_rect();
    let grid = display.grid_px();
    let (max_col, max_row) = max_slot(display, kind, size);
    let col = ((target.x - area.x) / grid)
        .round()
        .clamp(0.0, max_col as f32) as usize;
    let row = ((target.y - area.y) / grid)
        .round()
        .clamp(0.0, max_row as f32) as usize;
    (col, row)
}

/// Moves a placement to the nearest grid slot, ignoring other widgets.
pub fn quantize_placement(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    placement: &Placement,
) -> Placement {
    let target = widget_rect_px(display, kind, size, placement);
    let (col, row) = nearest_slot_ignoring_others(display, kind, size, target);
    slot_placement(display, kind, size, col, row)
}

/// True when two widget footprints are closer than `gap` on both axes (they touch or overlap).
pub fn rects_conflict(a: Rect, b: Rect, gap: f32) -> bool {
    !(a.right() + gap <= b.x
        || b.right() + gap <= a.x
        || a.bottom() + gap <= b.y
        || b.bottom() + gap <= a.y)
}

/// Finds the free grid slot closest to `target`'s top-left corner. A slot is valid when it fits in
/// the work area and keeps at least the 12-DIP gap from every rectangle in `others`. Ties resolve
/// to the top-most then left-most slot.
pub fn nearest_free_slot(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    target: Rect,
    others: &[Rect],
) -> Option<(usize, usize)> {
    let (max_col, max_row) = max_slot(display, kind, size);
    let gap = display.gap_px();
    let mut best: Option<((f32, usize, usize), usize, usize)> = None;
    for row in 0..=max_row {
        for col in 0..=max_col {
            let rect = slot_rect(display, kind, size, col, row);
            if others.iter().any(|other| rects_conflict(rect, *other, gap)) {
                continue;
            }
            let dx = rect.x - target.x;
            let dy = rect.y - target.y;
            let key = ((dx * dx + dy * dy), row, col);
            if best.as_ref().is_none_or(|(best_key, _, _)| key < *best_key) {
                best = Some((key, col, row));
            }
        }
    }
    best.map(|(_, col, row)| (col, row))
}

/// Top-left for a newly added widget when it is not dropped at a specific point. The host resolves
/// the result through [`nearest_free_slot`].
pub fn default_new_position(index: usize) -> Placement {
    let slot = (index % 4) as f32;
    Placement::floating(0.58 + slot * 0.06, 0.18 + slot * 0.07)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display() -> DisplayMetrics {
        // 1920x1080 at 125% with a 48 px taskbar at the bottom. Grid = 5 px, gap = 15 px.
        DisplayMetrics::new(0, 0, 1920, 1080, 0, 0, 1920, 1032, 1.25)
    }

    #[test]
    fn tile_and_square_footprints_share_a_height() {
        assert_eq!(
            widget_size_dip(WidgetKind::Clock, WidgetSize::Tile),
            (412.0, 200.0)
        );
        assert_eq!(
            widget_size_dip(WidgetKind::Clock, WidgetSize::Square),
            (200.0, 200.0)
        );
        assert_eq!(
            widget_size_px(display(), WidgetKind::Clock, WidgetSize::Square),
            (250.0, 250.0)
        );
    }

    #[test]
    fn tile_spans_two_adjacent_squares_and_their_gap() {
        let d = display();
        let first = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, 40, 20);
        let second = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, 40 + 53, 20);
        let tile = slot_rect(d, WidgetKind::Clock, WidgetSize::Tile, 40, 20);
        assert_eq!(second.x - first.right(), d.gap_px());
        assert_eq!(tile.x, first.x);
        assert_eq!(tile.right(), second.right());
        assert!(!rects_conflict(first, second, d.gap_px()));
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
        assert_eq!((left.x, left.y), (15.0, 15.0));
        // Monitor is 1080 tall: the bottom margin is 12 DIP from the screen edge, not the
        // AppBar-inset work area.
        assert_eq!((right.right(), right.bottom()), (1905.0, 1065.0));
        assert_eq!((right.w, right.h), (515.0, 250.0));
        // Edge margin equals the gap kept between two widgets.
        assert_eq!(left.x, d.gap_px());
        assert_eq!(left.y, d.gap_px());
        assert_eq!(1920.0 - right.right(), d.gap_px());
        assert_eq!(1080.0 - right.bottom(), d.gap_px());
    }

    #[test]
    fn slots_are_grid_aligned_and_round_trip_through_normalized_placement() {
        let d = display();
        let rect = slot_rect(d, WidgetKind::Calendar, WidgetSize::Tile, 54, 2);
        assert_eq!((rect.x, rect.y), (285.0, 25.0));
        assert_eq!((rect.w, rect.h), (515.0, 250.0));
        let placement = slot_placement(d, WidgetKind::Calendar, WidgetSize::Tile, 54, 2);
        let round_trip = widget_rect_px(d, WidgetKind::Calendar, WidgetSize::Tile, &placement);
        assert!((round_trip.x - rect.x).abs() < 0.01);
        assert!((round_trip.y - rect.y).abs() < 0.01);
        let quantized = quantize_placement(d, WidgetKind::Calendar, WidgetSize::Tile, &placement);
        assert_eq!(quantized, placement);
    }

    #[test]
    fn free_drag_moves_continuously_without_snapping() {
        let d = display();
        let rect = free_drag_rect(d, WidgetKind::Clock, WidgetSize::Square, 612.0, 318.0);
        assert_eq!((rect.x, rect.y), (612.0, 318.0));
        let clamped = free_drag_rect(d, WidgetKind::Clock, WidgetSize::Square, 5000.0, -40.0);
        assert_eq!((clamped.x, clamped.y), (1655.0, 15.0));
    }

    #[test]
    fn nearest_free_slot_never_overlaps_and_keeps_the_gap() {
        let d = display();
        // One tile at slot (54, 2): x 285..800, y 25..275.
        let existing = slot_rect(d, WidgetKind::Calendar, WidgetSize::Tile, 54, 2);
        // Dropping another tile right on top of it resolves just below it, with a full 15 px gap.
        let target = free_drag_rect(d, WidgetKind::Calendar, WidgetSize::Tile, 280.0, 20.0);
        let (col, row) = nearest_free_slot(
            d,
            WidgetKind::Calendar,
            WidgetSize::Tile,
            target,
            &[existing],
        )
        .expect("a free slot exists");
        let placed = slot_rect(d, WidgetKind::Calendar, WidgetSize::Tile, col, row);
        assert_eq!((col, row), (53, 55));
        assert_eq!(placed.y, 290.0);
        assert_eq!(placed.y - existing.bottom(), d.gap_px());
        assert!(!rects_conflict(placed, existing, d.gap_px()));
    }

    #[test]
    fn nearest_free_slot_keeps_the_gap_beside_a_neighbor() {
        // Shallow work area so there is no closer free slot below the existing widget.
        let d = DisplayMetrics::new(0, 0, 1920, 400, 0, 0, 1920, 350, 1.25);
        let existing = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, 100, 0); // x 515..765
                                                                                    // A footprint near its left side lands left of the gap (col 47, x=250).
        let target = free_drag_rect(d, WidgetKind::Clock, WidgetSize::Square, 450.0, 0.0);
        let (col, row) = nearest_free_slot(
            d,
            WidgetKind::Clock,
            WidgetSize::Square,
            target,
            &[existing],
        )
        .expect("a free slot exists");
        let placed = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, col, row);
        assert_eq!((col, row), (47, 0));
        assert_eq!(existing.x - placed.right(), d.gap_px());
        assert!(!rects_conflict(placed, existing, d.gap_px()));
    }

    #[test]
    fn conflict_check_respects_gap_on_either_axis() {
        let a = Rect::new(100.0, 100.0, 200.0, 200.0);
        let touching = Rect::new(300.0, 100.0, 200.0, 200.0);
        assert!(rects_conflict(a, touching, 25.0));
        let gap_ok = Rect::new(325.0, 100.0, 200.0, 200.0);
        assert!(!rects_conflict(a, gap_ok, 25.0));
        let diagonal_ok = Rect::new(325.0, 325.0, 200.0, 200.0);
        assert!(!rects_conflict(a, diagonal_ok, 25.0));
    }

    #[test]
    fn grid_scale_follows_monitor_dpi() {
        let d = DisplayMetrics::new(0, 0, 1920, 1080, 0, 0, 1920, 1040, 1.0);
        let rect = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, 31, 16);
        assert_eq!((rect.x, rect.y), (136.0, 76.0));
        assert_eq!(d.gap_px(), 12.0);
    }

    #[test]
    fn no_slot_is_returned_when_the_work_area_is_full() {
        let d = DisplayMetrics::new(0, 0, 400, 200, 0, 0, 400, 200, 1.0);
        let existing = Rect::new(0.0, 0.0, 400.0, 200.0);
        let target = Rect::new(0.0, 0.0, 200.0, 200.0);
        assert_eq!(
            nearest_free_slot(
                d,
                WidgetKind::Clock,
                WidgetSize::Square,
                target,
                &[existing]
            ),
            None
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
