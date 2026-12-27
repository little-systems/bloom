//! Calendar widget painter and hit geometry. All coordinates are DIPs in a 304-wide card whose
//! height follows the displayed month's row count.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::calendar::{
    calendar_offset, calendar_rows, days_in_month, LocalTime, MONTHS, WEEKDAYS_SHORT_SUN0,
};
use crate::geometry::{Rect, CALENDAR_ROW_DIP, CALENDAR_WIDTH_DIP};
use crate::gfx::Gfx;
use crate::paint::{chevron, fill_circle, fill_round, stroke_round, text, Align};
use crate::settings::WidgetSettings;
use crate::theme::Palette;

pub const PAD: f32 = 18.0;
pub const HEADER_Y: f32 = 12.0;
pub const HEADER_H: f32 = 28.0;
pub const NAV_W: f32 = 64.0;
pub const TODAY_W: f32 = 46.0;
pub const WEEKDAY_Y: f32 = 50.0;
pub const WEEKDAY_H: f32 = 16.0;
pub const GRID_Y: f32 = 70.0;
pub const DAY_W: f32 = 28.0;
pub const DAY_H: f32 = 26.0;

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

fn nav_x() -> f32 {
    CALENDAR_WIDTH_DIP - PAD - NAV_W
}

fn today_rect() -> Rect {
    Rect::new(nav_x() - 6.0 - TODAY_W, HEADER_Y + 2.0, TODAY_W, 24.0)
}

/// Hit test in widget-local DIPs. Navigation buttons win; everything else drags the widget.
pub fn hit_calendar(x: f32, y: f32) -> CalendarHit {
    let nav = Rect::new(nav_x(), HEADER_Y, NAV_W, HEADER_H);
    if nav.contains(x, y) {
        return CalendarHit::Action(if x < nav.x + NAV_W / 2.0 {
            CalAction::Prev
        } else {
            CalAction::Next
        });
    }
    if today_rect().contains(x, y) {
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
    settings: &WidgetSettings,
    hover: Option<CalAction>,
) {
    let palette = Palette::from_settings(settings);
    let w = CALENDAR_WIDTH_DIP;
    let h = crate::geometry::calendar_size_dip(calendar_rows(
        view_year,
        view_month,
        settings.monday_first,
    ))
    .1;
    let current = is_current_month(now, view_year, view_month);
    let hover = hover.filter(|action| match action {
        CalAction::Today => !current,
        _ => true,
    });

    // Heading: "December 2026".
    let heading_right = if current {
        nav_x() - 6.0
    } else {
        today_rect().x - 6.0
    };
    let heading = format!(
        "{} {}",
        MONTHS[(view_month.clamp(1, 12) - 1) as usize],
        view_year
    );
    text(
        dc,
        dw,
        &heading,
        PAD,
        HEADER_Y,
        (heading_right - PAD).max(40.0),
        HEADER_H,
        13.5,
        600,
        palette.ink(0.95),
        Align::Left,
    );

    // Today pill appears only while browsing another month.
    if !current {
        let today = today_rect();
        if hover == Some(CalAction::Today) {
            fill_round(
                dc,
                today.x,
                today.y,
                today.w,
                today.h,
                7.0,
                palette.ink(0.12),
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
            10.5,
            500,
            palette.ink(0.78),
            Align::Center,
        );
    }

    // Prev / next pill.
    let nx = nav_x();
    let nav = Rect::new(nx, HEADER_Y, NAV_W, HEADER_H);
    let hovered_nav = matches!(hover, Some(CalAction::Prev | CalAction::Next));
    fill_round(
        dc,
        nav.x,
        nav.y,
        nav.w,
        nav.h,
        14.0,
        palette.ink(if hovered_nav { 0.075 } else { 0.05 }),
    );
    stroke_round(dc, nav.x, nav.y, nav.w, nav.h, 14.0, 1.0, palette.ink(0.11));
    let cy = HEADER_Y + HEADER_H / 2.0;
    let prev_cx = nx + 16.0;
    let next_cx = nx + NAV_W - 16.0;
    if hover == Some(CalAction::Prev) {
        fill_circle(dc, prev_cx, cy, 11.5, palette.ink(0.14));
    }
    if hover == Some(CalAction::Next) {
        fill_circle(dc, next_cx, cy, 11.5, palette.ink(0.14));
    }
    chevron(
        dc,
        gfx,
        prev_cx,
        cy,
        11.0,
        -1.0,
        2.0,
        palette.ink(if hover == Some(CalAction::Prev) {
            0.98
        } else {
            0.64
        }),
    );
    chevron(
        dc,
        gfx,
        next_cx,
        cy,
        11.0,
        1.0,
        2.0,
        palette.ink(if hover == Some(CalAction::Next) {
            0.98
        } else {
            0.64
        }),
    );

    // Weekday heading.
    let grid_w = w - 2.0 * PAD;
    let col_w = grid_w / 7.0;
    let first_col = if settings.monday_first { 1 } else { 0 };
    for i in 0..7 {
        let name = WEEKDAYS_SHORT_SUN0[(i + first_col) % 7];
        text(
            dc,
            dw,
            name,
            PAD + i as f32 * col_w,
            WEEKDAY_Y,
            col_w,
            WEEKDAY_H,
            9.5,
            600,
            palette.ink(0.42),
            Align::Center,
        );
    }

    // Day grid.
    let offset = calendar_offset(view_year, view_month, settings.monday_first);
    let total = days_in_month(view_year, view_month);
    for day in 1..=total {
        let pos = offset + day as usize - 1;
        let row = (pos / 7) as f32;
        let col = (pos % 7) as f32;
        let cell_x = PAD + col * col_w + (col_w - DAY_W) / 2.0;
        let cell_y = GRID_Y + row * CALENDAR_ROW_DIP + 2.0;
        let is_today = current && day == now.day;
        if is_today {
            fill_round(dc, cell_x, cell_y, DAY_W, DAY_H, 8.0, palette.accent);
        }
        text(
            dc,
            dw,
            &day.to_string(),
            cell_x,
            cell_y,
            DAY_W,
            DAY_H,
            11.5,
            if is_today { 600 } else { 400 },
            if is_today {
                palette.on_accent
            } else {
                palette.ink(0.86)
            },
            Align::Center,
        );
    }

    // Keep `h` used in debug builds as the authoritative card height.
    debug_assert!(h >= GRID_Y + CALENDAR_ROW_DIP);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_hit_splits_prev_and_next() {
        let y = HEADER_Y + HEADER_H / 2.0;
        assert_eq!(
            hit_calendar(nav_x() + 2.0, y),
            CalendarHit::Action(CalAction::Prev)
        );
        assert_eq!(
            hit_calendar(nav_x() + NAV_W / 2.0, y),
            CalendarHit::Action(CalAction::Next)
        );
        assert_eq!(hit_calendar(nav_x() + NAV_W + 1.0, y), CalendarHit::Drag);
    }

    #[test]
    fn today_button_and_grid_drag_regions() {
        let t = today_rect();
        assert_eq!(
            hit_calendar(t.x + t.w / 2.0, t.y + t.h / 2.0),
            CalendarHit::Action(CalAction::Today)
        );
        assert_eq!(hit_calendar(60.0, 150.0), CalendarHit::Drag);
        assert_eq!(hit_calendar(18.0, 80.0), CalendarHit::Drag);
    }

    #[test]
    fn current_month_detection() {
        let now = LocalTime::from_ymd_hms(2026, 12, 27, 12, 0, 0);
        assert!(is_current_month(&now, 2026, 12));
        assert!(!is_current_month(&now, 2027, 1));
    }
}
