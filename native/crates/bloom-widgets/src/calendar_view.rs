//! Calendar widget painter and hit geometry for the square (200×200) and tile (412×200)
//! footprints. All coordinates are DIPs. The card height is fixed; months needing fewer than six
//! rows simply leave breathing room at the bottom.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::calendar::{
    calendar_offset, days_in_month, LocalTime, MONTHS, MONTHS_SHORT, WEEKDAYS_SHORT_SUN0,
};
use crate::geometry::{design_size_dip, Rect};
use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{chevron, fill_circle, fill_round, stroke_round, text, Align};
use crate::settings::WidgetSettings;
use crate::theme::Palette;

pub const HEADER_Y: f32 = 12.0;
pub const HEADER_H: f32 = 24.0;
pub const NAV_W: f32 = 44.0;
pub const TODAY_W: f32 = 34.0;
pub const WEEKDAY_Y: f32 = 40.0;
pub const WEEKDAY_H: f32 = 12.0;
pub const GRID_Y: f32 = 54.0;
pub const ROW_H: f32 = 22.0;
pub const DAY_CELL: f32 = 22.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalAction {
    Prev,
    Next,
    Today,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarHit {
    Action(CalAction),
    Drag,
}

#[derive(Clone, Copy, Debug)]
struct CalMetrics {
    width: f32,
    pad_x: f32,
    grid_w: f32,
    col_w: f32,
    grid_y: f32,
    row_h: f32,
    day_cell: f32,
    heading_size: f32,
    weekday_size: f32,
    day_size: f32,
    small: bool,
}

fn metrics(size: WidgetSize) -> CalMetrics {
    // Painters and hit geometry live in the 200/412-DIP design space and are scaled onto the
    // actual macOS footprint when painted.
    let width = design_size_dip(size).0;
    let small = size == WidgetSize::Square;
    // The tile uses the width for a roomier seven-column grid instead of leaving wide margins.
    let (pad_x, grid_w, grid_y, row_h, day_cell, heading_size, weekday_size, day_size) = if small {
        (12.0, width - 24.0, GRID_Y, ROW_H, DAY_CELL, 11.0, 8.0, 10.5)
    } else {
        (24.0, width - 48.0, 52.0, 23.0, 24.0, 13.5, 9.5, 12.5)
    };
    CalMetrics {
        width,
        pad_x,
        grid_w,
        col_w: grid_w / 7.0,
        grid_y,
        row_h,
        day_cell,
        heading_size,
        weekday_size,
        day_size,
        small,
    }
}

fn nav_rect(m: CalMetrics) -> Rect {
    Rect::new(m.pad_x + m.grid_w - NAV_W, HEADER_Y, NAV_W, HEADER_H)
}

fn today_rect(m: CalMetrics) -> Rect {
    let nav = nav_rect(m);
    Rect::new(nav.x - 4.0 - TODAY_W, HEADER_Y + 1.0, TODAY_W, 22.0)
}

/// Hit test in widget-local DIPs. Navigation buttons win; everything else drags the widget.
pub fn hit_calendar(size: WidgetSize, x: f32, y: f32) -> CalendarHit {
    let m = metrics(size);
    let nav = nav_rect(m);
    if nav.contains(x, y) {
        return CalendarHit::Action(if x < nav.x + NAV_W / 2.0 {
            CalAction::Prev
        } else {
            CalAction::Next
        });
    }
    if today_rect(m).contains(x, y) {
        return CalendarHit::Action(CalAction::Today);
    }
    CalendarHit::Drag
}

/// Whether the viewed month equals the current month.
pub fn is_current_month(now: &LocalTime, year: i32, month: u32) -> bool {
    now.year == year && now.month == month
}

/// Paints the card content. `hover` only highlights a navigation action when it actually applies.
#[allow(clippy::too_many_arguments)]
pub fn paint_calendar(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    now: &LocalTime,
    view_year: i32,
    view_month: u32,
    size: WidgetSize,
    settings: &WidgetSettings,
    hover: Option<CalAction>,
) {
    let palette = Palette::from_settings(settings);
    let m = metrics(size);
    let current = is_current_month(now, view_year, view_month);
    let hover = hover.filter(|action| match action {
        CalAction::Today => !current,
        _ => true,
    });

    // Heading: full month name on tiles, short month on squares to leave room for Today + nav.
    let nav = nav_rect(m);
    let today = today_rect(m);
    let heading_right = if current { nav.x - 6.0 } else { today.x - 4.0 };
    let month_name = if m.small {
        MONTHS_SHORT[(view_month.clamp(1, 12) - 1) as usize]
    } else {
        MONTHS[(view_month.clamp(1, 12) - 1) as usize]
    };
    let heading = format!("{month_name} {view_year}");
    text(
        dc,
        dw,
        &heading,
        m.pad_x,
        HEADER_Y,
        (heading_right - m.pad_x).max(30.0),
        HEADER_H,
        m.heading_size,
        600,
        palette.ink(0.92),
        Align::Left,
    );

    if !current {
        if hover == Some(CalAction::Today) {
            fill_round(
                dc,
                today.x,
                today.y,
                today.w,
                today.h,
                6.0,
                palette.ink(0.10),
            );
        }
        text(
            dc,
            dw,
            "Today",
            today.x,
            today.y,
            today.w,
            today.h,
            9.5,
            500,
            palette.ink(0.72),
            Align::Center,
        );
    }

    // Prev / next pill.
    fill_round(dc, nav.x, nav.y, nav.w, nav.h, 12.0, palette.ink(0.035));
    stroke_round(dc, nav.x, nav.y, nav.w, nav.h, 12.0, 1.0, palette.ink(0.08));
    let cy = HEADER_Y + HEADER_H / 2.0;
    let prev_cx = nav.x + 11.0;
    let next_cx = nav.x + NAV_W - 11.0;
    if hover == Some(CalAction::Prev) {
        fill_circle(dc, prev_cx, cy, 9.5, palette.ink(0.12));
    }
    if hover == Some(CalAction::Next) {
        fill_circle(dc, next_cx, cy, 9.5, palette.ink(0.12));
    }
    chevron(
        dc,
        gfx,
        prev_cx,
        cy,
        8.5,
        -1.0,
        1.9,
        palette.ink(if hover == Some(CalAction::Prev) {
            0.95
        } else {
            0.58
        }),
    );
    chevron(
        dc,
        gfx,
        next_cx,
        cy,
        8.5,
        1.0,
        1.9,
        palette.ink(if hover == Some(CalAction::Next) {
            0.95
        } else {
            0.58
        }),
    );

    // Weekday heading.
    let first_col = if settings.monday_first { 1 } else { 0 };
    for i in 0..7 {
        let name = WEEKDAYS_SHORT_SUN0[(i + first_col) % 7];
        text(
            dc,
            dw,
            name,
            m.pad_x + i as f32 * m.col_w,
            WEEKDAY_Y,
            m.col_w,
            WEEKDAY_H,
            m.weekday_size,
            600,
            palette.ink(0.42),
            Align::Center,
        );
    }

    // Day grid: fixed cells, six rows maximum, today uses the neutral Bloom highlight (no accent).
    let offset = calendar_offset(view_year, view_month, settings.monday_first);
    let total = days_in_month(view_year, view_month);
    for day in 1..=total {
        let pos = offset + day as usize - 1;
        let row = (pos / 7) as f32;
        let col = (pos % 7) as f32;
        let cell_x = m.pad_x + col * m.col_w + (m.col_w - m.day_cell) / 2.0;
        let cell_y = m.grid_y + row * m.row_h;
        let is_today = current && day == now.day;
        if is_today {
            fill_round(
                dc,
                cell_x,
                cell_y,
                m.day_cell,
                m.day_cell,
                m.day_cell * 0.32,
                palette.highlight,
            );
        }
        text(
            dc,
            dw,
            &day.to_string(),
            cell_x,
            cell_y,
            m.day_cell,
            m.day_cell,
            m.day_size,
            if is_today { 600 } else { 400 },
            if is_today {
                palette.on_highlight
            } else {
                palette.ink(0.86)
            },
            Align::Center,
        );
    }
    // Six rows end inside the 200-DIP design card height on both footprints.
    debug_assert!(m.grid_y + 5.0 * m.row_h + m.day_cell <= crate::geometry::DESIGN_HEIGHT_DIP);
    debug_assert!(nav.right() <= m.width);
}

/// Standard registry entry point.
pub fn paint(ctx: &crate::registry::WidgetPaintCtx) {
    paint_calendar(
        ctx.dc,
        ctx.dw,
        ctx.gfx,
        ctx.now,
        ctx.year,
        ctx.month,
        ctx.size,
        ctx.settings,
        ctx.hover,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_hit_splits_prev_and_next_for_both_sizes() {
        for size in WidgetSize::ALL {
            let m = metrics(size);
            let nav = nav_rect(m);
            let y = nav.y + nav.h / 2.0;
            assert_eq!(
                hit_calendar(size, nav.x + 2.0, y),
                CalendarHit::Action(CalAction::Prev)
            );
            assert_eq!(
                hit_calendar(size, nav.x + NAV_W / 2.0, y),
                CalendarHit::Action(CalAction::Next)
            );
            assert_eq!(hit_calendar(size, nav.right() + 1.0, y), CalendarHit::Drag);
        }
    }

    #[test]
    fn today_button_and_grid_drag_regions() {
        for size in WidgetSize::ALL {
            let m = metrics(size);
            let t = today_rect(m);
            assert_eq!(
                hit_calendar(size, t.x + t.w / 2.0, t.y + t.h / 2.0),
                CalendarHit::Action(CalAction::Today)
            );
            assert_eq!(hit_calendar(size, m.width / 2.0, 150.0), CalendarHit::Drag);
            assert_eq!(hit_calendar(size, m.pad_x, GRID_Y + 8.0), CalendarHit::Drag);
        }
    }

    #[test]
    fn metrics_fit_six_rows_and_both_footprints() {
        for size in WidgetSize::ALL {
            let m = metrics(size);
            let last_row_bottom = m.grid_y + 5.0 * m.row_h + m.day_cell;
            assert!(last_row_bottom <= crate::geometry::DESIGN_HEIGHT_DIP);
            let heading_current = nav_rect(m).x - 6.0 - m.pad_x;
            let heading_browsing = today_rect(m).x - 4.0 - m.pad_x;
            assert!(heading_current > 90.0);
            assert!(heading_browsing > 80.0);
            assert_eq!(m.width, design_size_dip(size).0);
            assert!((m.pad_x + m.grid_w + m.pad_x - m.width).abs() < 0.01);
        }
    }

    #[test]
    fn current_month_detection() {
        let now = LocalTime::from_ymd_hms(2026, 12, 27, 12, 0, 0);
        assert!(is_current_month(&now, 2026, 12));
        assert!(!is_current_month(&now, 2027, 1));
    }
}
