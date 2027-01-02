//! Slot-grid placement math: widgets live in small grid slots on the display's monitor rect with
//! macOS-style 16-DIP gaps. Dragging is continuous in pixels; on drop the nearest free slot to the
//! dropped footprint wins. Pure functions, independent of Win32/DirectComposition.

use crate::layout::{Placement, WidgetKind, WidgetSize};

/// macOS desktop widget footprints: 164 DIP square, 164 DIP tall; a tile is exactly two squares
/// plus the 16-DIP gap so two adjacent squares line up flush beneath one tile (344 × 164).
pub const SQUARE_SIDE_DIP: f32 = 164.0;
pub const WIDGET_HEIGHT_DIP: f32 = 164.0;
/// Minimum gap between two widget footprints, matching macOS desktop widget spacing.
pub const GAP_DIP: f32 = 16.0;
/// Widgets keep the same gap to the screen edges as they keep from each other.
pub const EDGE_MARGIN_DIP: f32 = GAP_DIP;
pub const TILE_WIDTH_DIP: f32 = SQUARE_SIDE_DIP * 2.0 + GAP_DIP;
/// Widget top-left slots are quantized to this grid, measured from the inset placement area.
pub const GRID_DIP: f32 = 4.0;

/// Widget painters are authored in this original design space (200 × 200 square, 412 × 200 tile)
/// and uniformly mapped onto the macOS footprints so every inner proportion (type, padding, art,
/// controls, rings) scales with the card.
pub const DESIGN_SQUARE_DIP: f32 = 200.0;
pub const DESIGN_TILE_WIDTH_DIP: f32 = 412.0;
pub const DESIGN_HEIGHT_DIP: f32 = 200.0;

/// Painters' design-space canvas for a footprint.
pub fn design_size_dip(size: WidgetSize) -> (f32, f32) {
    match size {
        WidgetSize::Tile => (DESIGN_TILE_WIDTH_DIP, DESIGN_HEIGHT_DIP),
        WidgetSize::Square => (DESIGN_SQUARE_DIP, DESIGN_HEIGHT_DIP),
    }
}

/// Scale factors from the design canvas to the default (100%) footprint in DIPs.
pub fn design_scale(size: WidgetSize) -> (f32, f32) {
    match size {
        WidgetSize::Tile => (
            TILE_WIDTH_DIP / DESIGN_TILE_WIDTH_DIP,
            WIDGET_HEIGHT_DIP / DESIGN_HEIGHT_DIP,
        ),
        WidgetSize::Square => (
            SQUARE_SIDE_DIP / DESIGN_SQUARE_DIP,
            WIDGET_HEIGHT_DIP / DESIGN_HEIGHT_DIP,
        ),
    }
}

/// Converts a widget-local DIP point in the default footprint into design space for hit-testing.
pub fn to_design_coords(size: WidgetSize, x: f32, y: f32) -> (f32, f32) {
    let (sx, sy) = design_scale(size);
    (x / sx, y / sy)
}

/// Legacy (pre-macOS-size) footprint constants used only to migrate saved v1 layouts so existing
/// curated arrangements keep their topology and compact gaps after the size change.
pub const LEGACY_SQUARE_SIDE_DIP: f32 = 200.0;
pub const LEGACY_HEIGHT_DIP: f32 = 200.0;
pub const LEGACY_GAP_DIP: f32 = 12.0;
pub const LEGACY_TILE_WIDTH_DIP: f32 = 412.0;
/// Ratio of the old square+gap pitch (212 DIP) to the new one (180 DIP); the tile pitch scales by
/// the exact same ratio (424 → 360), so legacy top-lefts can be compacted uniformly.
pub const LEGACY_LAYOUT_SCALE: f32 =
    (SQUARE_SIDE_DIP + GAP_DIP) / (LEGACY_SQUARE_SIDE_DIP + LEGACY_GAP_DIP);

pub fn legacy_widget_size_dip(size: WidgetSize) -> (f32, f32) {
    match size {
        WidgetSize::Tile => (LEGACY_TILE_WIDTH_DIP, LEGACY_HEIGHT_DIP),
        WidgetSize::Square => (LEGACY_SQUARE_SIDE_DIP, LEGACY_SQUARE_SIDE_DIP),
    }
}

/// Top-left rectangle of a v1 layout placement on `display` (physical pixels, legacy metrics).
pub fn legacy_widget_rect_px(
    display: DisplayMetrics,
    size: WidgetSize,
    placement: &Placement,
) -> Rect {
    let margin = (LEGACY_GAP_DIP * display.scale).max(1.0);
    let (w_dip, h_dip) = legacy_widget_size_dip(size);
    let w = (w_dip * display.scale).round();
    let h = (h_dip * display.scale).round();
    let area_x = display.origin_x as f32 + margin;
    let area_y = display.origin_y as f32 + margin;
    let area_w = (display.width as f32 - margin * 2.0).max(1.0);
    let area_h = (display.height as f32 - margin * 2.0).max(1.0);
    let Placement::Floating { x, y } = placement.clone().normalized();
    Rect::new(
        area_x + x * (area_w - w).max(0.0),
        area_y + y * (area_h - h).max(0.0),
        w,
        h,
    )
}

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
    /// User-facing widget scale multiplier (1.0 = macOS default footprints). Applied to widget
    /// footprints, gaps, margins, grid steps and corner radii so layouts stay proportional.
    pub widget_scale: f32,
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
            widget_scale: 1.0,
        }
    }

    /// Returns a copy of these metrics with the user-facing widget scale applied.
    pub fn with_widget_scale(mut self, widget_scale: f32) -> Self {
        self.widget_scale = if widget_scale.is_finite() {
            widget_scale.clamp(0.5, 2.0)
        } else {
            1.0
        };
        self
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
        (GRID_DIP * self.widget_scale * self.scale).max(1.0)
    }

    /// Physical pixels of the consistent gap between widgets.
    pub fn gap_px(self) -> f32 {
        (GAP_DIP * self.widget_scale * self.scale).max(1.0)
    }

    /// Margin kept to every work-area edge, in physical pixels.
    pub fn margin_px(self) -> f32 {
        (EDGE_MARGIN_DIP * self.widget_scale * self.scale).max(1.0)
    }

    /// Footprint in DIPs after applying this display's widget scale.
    pub fn scaled_widget_size_dip(self, _kind: WidgetKind, size: WidgetSize) -> (f32, f32) {
        let (w, h) = widget_size_dip(_kind, size);
        (w * self.widget_scale, h * self.widget_scale)
    }

    /// Design-canvas to scaled-footprint scale factors.
    pub fn design_scale(self, size: WidgetSize) -> (f32, f32) {
        let (sx, sy) = design_scale(size);
        (sx * self.widget_scale, sy * self.widget_scale)
    }

    /// Converts a widget-local scaled-footprint DIP point into design space.
    pub fn to_design_coords(self, size: WidgetSize, x: f32, y: f32) -> (f32, f32) {
        let (sx, sy) = self.design_scale(size);
        (x / sx, y / sy)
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
    let (w, h) = display.scaled_widget_size_dip(kind, size);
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

/// Sub-pixel tolerance for gap checks. Placements are persisted as normalized `f32` coordinates
/// and converted back to pixels, so a slot whose neighbor is exactly one gap away can come back a
/// few thousandths of a pixel short; without tolerance that touching slot looks occupied and
/// resizing or dragging a widget back into it fails.
const CONFLICT_EPSILON_PX: f32 = 0.01;

/// True when two widget footprints are closer than `gap` on both axes (they touch or overlap).
pub fn rects_conflict(a: Rect, b: Rect, gap: f32) -> bool {
    let eps = CONFLICT_EPSILON_PX;
    !(a.right() + gap <= b.x + eps
        || b.right() + gap <= a.x + eps
        || a.bottom() + gap <= b.y + eps
        || b.bottom() + gap <= a.y + eps)
}

/// Finds the free grid slot closest to `target`'s top-left corner. A slot is valid when it fits in
/// the work area and keeps at least the 16-DIP gap from every rectangle in `others`. Ties resolve
/// to the top-most then left-most slot.
pub fn nearest_free_slot(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    target: Rect,
    others: &[Rect],
) -> Option<(usize, usize)> {
    nearest_free_slot_inner(display, kind, size, target, others, &[])
}

/// Like [`nearest_free_slot`], but also refuses slots overlapping any `blocked` rectangle (desktop
/// icon cells, so widgets never hide desktop icons).
pub fn nearest_free_slot_avoiding(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    target: Rect,
    others: &[Rect],
    blocked: &[Rect],
) -> Option<(usize, usize)> {
    nearest_free_slot_inner(display, kind, size, target, others, blocked)
}

fn nearest_free_slot_inner(
    display: DisplayMetrics,
    kind: WidgetKind,
    size: WidgetSize,
    target: Rect,
    others: &[Rect],
    blocked: &[Rect],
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
            if blocked.iter().any(|icon| rects_conflict(rect, *icon, 0.0)) {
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
            (344.0, 164.0)
        );
        assert_eq!(
            widget_size_dip(WidgetKind::Clock, WidgetSize::Square),
            (164.0, 164.0)
        );
        assert_eq!(
            widget_size_px(display(), WidgetKind::Clock, WidgetSize::Square),
            (205.0, 205.0)
        );
    }

    #[test]
    fn tile_spans_two_adjacent_squares_and_their_gap() {
        let d = display();
        let first = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, 40, 20);
        // 205 px square = 41 grid steps, 20 px gap = 4 grid steps.
        let second = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, 40 + 45, 20);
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
        assert_eq!((left.x, left.y), (20.0, 20.0));
        // Monitor is 1080 tall: the bottom margin is 16 DIP from the screen edge, not the
        // AppBar-inset work area.
        assert_eq!((right.right(), right.bottom()), (1900.0, 1060.0));
        assert_eq!((right.w, right.h), (430.0, 205.0));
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
        assert_eq!((rect.x, rect.y), (290.0, 30.0));
        assert_eq!((rect.w, rect.h), (430.0, 205.0));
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
        assert_eq!((clamped.x, clamped.y), (1695.0, 20.0));
    }

    #[test]
    fn nearest_free_slot_never_overlaps_and_keeps_the_gap() {
        let d = display();
        // One tile at slot (54, 2): x 290..720, y 30..235.
        let existing = slot_rect(d, WidgetKind::Calendar, WidgetSize::Tile, 54, 2);
        // Dropping another tile right on top of it resolves just below it, with a full 20 px gap.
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
        assert_eq!((col, row), (52, 47));
        assert_eq!(placed.y, 255.0);
        assert_eq!(placed.y - existing.bottom(), d.gap_px());
        assert!(!rects_conflict(placed, existing, d.gap_px()));
    }

    #[test]
    fn nearest_free_slot_avoiding_skips_blocked_icon_cells() {
        let d = display();
        // Block the top-left corner where an icon column sits; the slot must move right.
        let icon = Rect::new(
            d.origin_x as f32 + d.margin_px(),
            d.origin_y as f32 + d.margin_px(),
            95.0,
            141.0,
        );
        let target = Rect::new(icon.x, icon.y, 205.0, 205.0);
        let (col, row) = nearest_free_slot_avoiding(
            d,
            WidgetKind::Clock,
            WidgetSize::Square,
            target,
            &[],
            &[icon],
        )
        .expect("a slot exists");
        assert!(col > 0 || row > 0);
        let rect = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, col, row);
        assert!(!rects_conflict(rect, icon, 0.0));
    }

    #[test]
    fn round_tripped_placements_can_touch_the_exact_gap() {
        // 1536x864 at 100%: 4 px grid, 16 px gap, 164 px squares, 344 px tile. A tile at
        // (0, 0) sits directly above two squares at row 45; their stored normalized placements
        // round-trip to y = 195.99999 instead of 196.
        let d = DisplayMetrics::new(0, 0, 1536, 864, 0, 0, 1536, 864, 1.0);
        let tile_placement = slot_placement(d, WidgetKind::NowPlaying, WidgetSize::Tile, 0, 0);
        let left_square = widget_rect_px(
            d,
            WidgetKind::Weather,
            WidgetSize::Square,
            &slot_placement(d, WidgetKind::Weather, WidgetSize::Square, 0, 45),
        );
        let right_square = widget_rect_px(
            d,
            WidgetKind::Photos,
            WidgetSize::Square,
            &slot_placement(d, WidgetKind::Photos, WidgetSize::Square, 45, 45),
        );
        let tile_rect =
            widget_rect_px(d, WidgetKind::NowPlaying, WidgetSize::Tile, &tile_placement);
        assert!(left_square.y < tile_rect.bottom() + d.gap_px());
        assert!(!rects_conflict(tile_rect, left_square, d.gap_px()));
        assert!(!rects_conflict(tile_rect, right_square, d.gap_px()));
        let target = free_drag_rect(d, WidgetKind::NowPlaying, WidgetSize::Tile, 16.0, 16.0);
        let (col, row) = nearest_free_slot(
            d,
            WidgetKind::NowPlaying,
            WidgetSize::Tile,
            target,
            &[left_square, right_square],
        )
        .expect("the original top-left tile slot is still free");
        assert_eq!((col, row), (0, 0));
    }

    #[test]
    fn notch_excludes_top_center_without_increasing_the_top_gap_elsewhere() {
        let d = display();
        let gap = d.gap_px();
        // 175 px pill + 20 px gap on each side, centered on the 1920 px monitor.
        let notch = Rect::new(960.0 - 107.5, 0.0, 215.0, 65.0);
        let blocker = Rect::new(
            notch.x - gap,
            notch.y - gap,
            notch.w + gap * 2.0,
            notch.h + gap * 2.0,
        );
        let center_target = widget_rect_px(
            d,
            WidgetKind::NowPlaying,
            WidgetSize::Tile,
            &Placement::floating(0.5, 0.0),
        );
        let (col, row) = nearest_free_slot_avoiding(
            d,
            WidgetKind::NowPlaying,
            WidgetSize::Tile,
            center_target,
            &[],
            &[blocker],
        )
        .expect("free slot exists");
        let placed = slot_rect(d, WidgetKind::NowPlaying, WidgetSize::Tile, col, row);
        assert!(!rects_conflict(placed, notch, gap));
        assert!(!rects_conflict(placed, blocker, 0.0));

        // A top-left widget is unaffected and still sits exactly 16 DIP from the top edge.
        let corner_target = widget_rect_px(
            d,
            WidgetKind::Clock,
            WidgetSize::Square,
            &Placement::floating(0.0, 0.0),
        );
        let (col, row) = nearest_free_slot_avoiding(
            d,
            WidgetKind::Clock,
            WidgetSize::Square,
            corner_target,
            &[],
            &[blocker],
        )
        .expect("corner slot exists");
        let corner = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, col, row);
        assert_eq!((corner.x, corner.y), (d.margin_px(), d.margin_px()));
    }

    #[test]
    fn click_added_widgets_never_spawn_over_existing_widgets() {
        let d = display();
        // Occupied slots around the middle where default_new_position tends to aim.
        let existing: Vec<Rect> = vec![
            slot_rect(d, WidgetKind::Calendar, WidgetSize::Tile, 54, 2),
            slot_rect(d, WidgetKind::Clock, WidgetSize::Square, 54, 47),
            slot_rect(d, WidgetKind::Weather, WidgetSize::Square, 0, 2),
            slot_rect(d, WidgetKind::Battery, WidgetSize::Square, 144, 2),
        ];
        for kind in WidgetKind::ALL {
            for size in [WidgetSize::Square, WidgetSize::Tile] {
                let target = widget_rect_px(d, kind, size, &default_new_position(existing.len()));
                let (col, row) = nearest_free_slot_avoiding(d, kind, size, target, &existing, &[])
                    .or_else(|| nearest_free_slot(d, kind, size, target, &existing))
                    .expect("desktop has room for a widget");
                let rect = slot_rect(d, kind, size, col, row);
                assert!(existing
                    .iter()
                    .all(|other| !rects_conflict(rect, *other, d.gap_px())));
            }
        }
    }

    #[test]
    fn nearest_free_slot_keeps_the_gap_beside_a_neighbor() {
        // Shallow work area so there is no closer free slot below the existing widget.
        let d = DisplayMetrics::new(0, 0, 1920, 400, 0, 0, 1920, 350, 1.25);
        let existing = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, 100, 0); // x 520..725
                                                                                    // A footprint near its left side lands left of the gap (col 55, x=295).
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
        assert_eq!((col, row), (55, 0));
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
        assert_eq!((rect.x, rect.y), (140.0, 80.0));
        assert_eq!(d.gap_px(), 16.0);
    }

    #[test]
    fn placements_stay_inside_the_monitor_at_common_scales() {
        for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            let d = DisplayMetrics::new(
                0,
                0,
                (1920.0 * scale).round() as i32,
                (1080.0 * scale).round() as i32,
                0,
                0,
                (1920.0 * scale).round() as i32,
                (1080.0 * scale).round() as i32,
                scale,
            );
            for size in WidgetSize::ALL {
                let left =
                    widget_rect_px(d, WidgetKind::Clock, size, &Placement::floating(0.0, 0.0));
                let right =
                    widget_rect_px(d, WidgetKind::Clock, size, &Placement::floating(1.0, 1.0));
                assert_eq!(left.x, d.gap_px());
                assert_eq!(left.y, d.gap_px());
                assert_eq!(d.width as f32 - right.right(), d.gap_px());
                assert_eq!(d.height as f32 - right.bottom(), d.gap_px());
                let (w, h) = widget_size_px(d, WidgetKind::Clock, size);
                assert!((right.w - w).abs() < 0.01 && (right.h - h).abs() < 0.01);
            }
        }
    }

    #[test]
    fn design_space_maps_hit_coordinates_and_preserves_tile_alignment() {
        assert_eq!(design_size_dip(WidgetSize::Square), (200.0, 200.0));
        assert_eq!(design_size_dip(WidgetSize::Tile), (412.0, 200.0));
        let (sx, sy) = design_scale(WidgetSize::Tile);
        assert!((sx * DESIGN_TILE_WIDTH_DIP - TILE_WIDTH_DIP).abs() < 0.001);
        assert!((sy * DESIGN_HEIGHT_DIP - WIDGET_HEIGHT_DIP).abs() < 0.001);
        assert!((TILE_WIDTH_DIP - (SQUARE_SIDE_DIP * 2.0 + GAP_DIP)).abs() < 0.001);
        for size in WidgetSize::ALL {
            let (w, h) = widget_size_dip(WidgetKind::Clock, size);
            let (dx, dy) = to_design_coords(size, w, h);
            let (dw, dh) = design_size_dip(size);
            assert!((dx - dw).abs() < 0.01 && (dy - dh).abs() < 0.01);
        }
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
    fn widget_scale_scales_footprints_gaps_margins_and_design_mapping() {
        let base = display();
        let scaled = base.with_widget_scale(1.3);
        assert_eq!(base.widget_scale, 1.0);
        assert_eq!(scaled.widget_scale, 1.3);
        assert_eq!(
            scaled.scaled_widget_size_dip(WidgetKind::Clock, WidgetSize::Square),
            (164.0 * 1.3, 164.0 * 1.3)
        );
        assert_eq!(
            widget_size_px(scaled, WidgetKind::Clock, WidgetSize::Tile),
            (
                (344.0_f32 * 1.3 * 1.25).round(),
                (164.0_f32 * 1.3 * 1.25).round()
            )
        );
        assert!((scaled.grid_px() - base.grid_px() * 1.3).abs() < 0.001);
        assert!((scaled.gap_px() - base.gap_px() * 1.3).abs() < 0.001);
        assert!((scaled.margin_px() - base.margin_px() * 1.3).abs() < 0.001);
        let (sx, sy) = scaled.design_scale(WidgetSize::Tile);
        assert!((sx - 344.0 / 412.0 * 1.3).abs() < 0.001);
        assert!((sy - 164.0 / 200.0 * 1.3).abs() < 0.001);
        let (w, h) = scaled.scaled_widget_size_dip(WidgetKind::Clock, WidgetSize::Tile);
        let (dx, dy) = scaled.to_design_coords(WidgetSize::Tile, w, h);
        assert!((dx - 412.0).abs() < 0.001 && (dy - 200.0).abs() < 0.001);
        // Out-of-range scale requests clamp to the supported range.
        assert_eq!(base.with_widget_scale(9.0).widget_scale, 2.0);
        assert_eq!(base.with_widget_scale(0.1).widget_scale, 0.5);
        assert_eq!(base.with_widget_scale(f32::NAN).widget_scale, 1.0);
    }

    #[test]
    fn widget_scale_keeps_layouts_inside_the_monitor_and_non_overlapping() {
        let d = display().with_widget_scale(1.3);
        for size in WidgetSize::ALL {
            let left = widget_rect_px(d, WidgetKind::Clock, size, &Placement::floating(0.0, 0.0));
            let right = widget_rect_px(d, WidgetKind::Clock, size, &Placement::floating(1.0, 1.0));
            assert_eq!(left.x, d.margin_px());
            assert_eq!(left.y, d.margin_px());
            assert!((d.width as f32 - right.right() - d.margin_px()).abs() < 0.01);
            assert!((d.height as f32 - right.bottom() - d.margin_px()).abs() < 0.01);
        }
        let first = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, 40, 20);
        let (col, row) =
            nearest_free_slot(d, WidgetKind::Clock, WidgetSize::Square, first, &[first])
                .expect("a free slot exists");
        let placed = slot_rect(d, WidgetKind::Clock, WidgetSize::Square, col, row);
        assert!(!rects_conflict(placed, first, d.gap_px()));
    }

    #[test]
    fn display_coordinates_place_widgets_on_secondary_monitors_in_one_window_space() {
        // A 1080p monitor on the left (window-local 0..1920) and the 1440p primary on the right
        // (window-local 1920..4480) at 150% DPI.
        let left = DisplayMetrics::new(0, 0, 1920, 1080, 0, 0, 1920, 1040, 1.0);
        let primary = DisplayMetrics::new(1920, 0, 3840, 2160, 1920, 0, 3840, 2100, 1.5);
        let left_rect = slot_rect(left, WidgetKind::Clock, WidgetSize::Square, 0, 0);
        let right_rect = slot_rect(primary, WidgetKind::Clock, WidgetSize::Square, 0, 0);
        assert_eq!(left_rect.x, left.margin_px());
        assert_eq!(right_rect.x, 1920.0 + primary.margin_px());
        assert!(left_rect.right() < 1920.0);
        let (left_w, _) = widget_size_px(left, WidgetKind::Clock, WidgetSize::Square);
        let (right_w, _) = widget_size_px(primary, WidgetKind::Clock, WidgetSize::Square);
        assert!((left_w - 164.0).abs() < 0.01);
        assert!((right_w - 164.0 * 1.5).abs() < 0.01);
        // Placements stay normalized within each display regardless of its DPI or offsets.
        let placement = slot_placement(primary, WidgetKind::Clock, WidgetSize::Square, 2, 3);
        let round_trip = widget_rect_px(primary, WidgetKind::Clock, WidgetSize::Square, &placement);
        let expected = slot_rect(primary, WidgetKind::Clock, WidgetSize::Square, 2, 3);
        assert!((round_trip.x - expected.x).abs() < 0.01);
        assert!((round_trip.y - expected.y).abs() < 0.01);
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
