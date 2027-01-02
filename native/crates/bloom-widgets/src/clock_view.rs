//! Clock widget painter for the square (200×200) and tile (412×200) footprints. Four visual
//! styles are authored on the fixed design canvas and selected per widget via state.clockStyle;
//! Signature keeps the original calm digital + analog-dial look as the default.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::calendar::LocalTime;
use crate::geometry::DESIGN_TILE_WIDTH_DIP;
use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{fill_circle, fill_round, line, stroke_ring, stroke_round, text, Align};
use crate::settings::{ClockStyle, WidgetSettings};
use crate::theme::Palette;

fn hand_end(cx: f32, cy: f32, len: f32, deg_from_noon: f32) -> (f32, f32) {
    let rad = (deg_from_noon - 90.0).to_radians();
    (cx + len * rad.cos(), cy + len * rad.sin())
}

fn paint_analog_clock(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    now: &LocalTime,
    cx: f32,
    cy: f32,
    radius: f32,
    palette: Palette,
) {
    // Calm watch face: faint filled disc, thin outer ring, minute dots and bold rounded hour bars.
    fill_circle(dc, cx, cy, radius - 1.5, palette.ink(0.045));
    stroke_ring(dc, gfx, cx, cy, radius, 1.2, palette.ink(0.15));
    for minute in 0..60 {
        if minute % 5 == 0 {
            continue;
        }
        let angle = minute as f32 * 6.0;
        let (x0, y0) = hand_end(cx, cy, radius - 6.4, angle);
        let (x1, y1) = hand_end(cx, cy, radius - 4.2, angle);
        line(dc, gfx, x0, y0, x1, y1, 1.0, palette.ink(0.20));
    }
    for hour in 0..12 {
        let angle = hour as f32 * 30.0;
        let quarter = hour % 3 == 0;
        let inner = radius - if quarter { 12.5 } else { 10.5 };
        let (x0, y0) = hand_end(cx, cy, inner, angle);
        let (x1, y1) = hand_end(cx, cy, radius - 4.5, angle);
        line(
            dc,
            gfx,
            x0,
            y0,
            x1,
            y1,
            if quarter { 3.4 } else { 2.6 },
            palette.ink(if quarter { 0.90 } else { 0.72 }),
        );
    }
    let hour_angle = ((now.hour % 12) as f32 + now.minute as f32 / 60.0) * 30.0;
    let minute_angle = now.minute as f32 * 6.0;
    let (h_tail_x, h_tail_y) = hand_end(cx, cy, radius * 0.14, hour_angle + 180.0);
    let (hx, hy) = hand_end(cx, cy, radius * 0.46, hour_angle);
    let (m_tail_x, m_tail_y) = hand_end(cx, cy, radius * 0.16, minute_angle + 180.0);
    let (mx, my) = hand_end(cx, cy, radius * 0.74, minute_angle);
    line(dc, gfx, h_tail_x, h_tail_y, hx, hy, 4.2, palette.ink(0.96));
    line(dc, gfx, m_tail_x, m_tail_y, mx, my, 2.6, palette.ink(0.96));
    fill_circle(dc, cx, cy, 4.4, palette.ink(0.95));
    fill_circle(dc, cx, cy, 1.7, palette.bg);
}

#[allow(clippy::too_many_arguments)]
fn paint_signature(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    now: &LocalTime,
    size: WidgetSize,
    palette: Palette,
    time: &str,
    date: &str,
) {
    match size {
        WidgetSize::Square => {
            text(
                dc,
                dw,
                time,
                10.0,
                54.0,
                180.0,
                60.0,
                40.0,
                600,
                palette.ink(0.95),
                Align::Center,
            );
            text(
                dc,
                dw,
                date,
                8.0,
                116.0,
                184.0,
                20.0,
                10.5,
                500,
                palette.muted(),
                Align::Center,
            );
        }
        WidgetSize::Tile => {
            text(
                dc,
                dw,
                time,
                26.0,
                44.0,
                250.0,
                72.0,
                48.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
            text(
                dc,
                dw,
                date,
                28.0,
                112.0,
                240.0,
                22.0,
                12.5,
                500,
                palette.muted(),
                Align::Left,
            );
            paint_analog_clock(
                dc,
                gfx,
                now,
                DESIGN_TILE_WIDTH_DIP - 74.0,
                100.0,
                52.0,
                palette,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_analog(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    now: &LocalTime,
    size: WidgetSize,
    settings: &WidgetSettings,
    palette: Palette,
) {
    let (cx, cy, radius) = match size {
        WidgetSize::Square => (100.0, 100.0, 82.0),
        WidgetSize::Tile => (206.0, 100.0, 82.0),
    };
    paint_analog_clock(dc, gfx, now, cx, cy, radius, palette);
    // Quiet abbreviated weekday + day under the dial? Keep the tile symmetrical and clean, with a
    // small centered date on the square's bottom edge for readability.
    if size == WidgetSize::Square {
        let date = settings.strings.format_date(now);
        text(
            dc,
            dw,
            &date,
            14.0,
            174.0,
            172.0,
            16.0,
            8.8,
            500,
            palette.muted(),
            Align::Center,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_editorial(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    now: &LocalTime,
    size: WidgetSize,
    settings: &WidgetSettings,
    palette: Palette,
    time: &str,
) {
    let strings = &settings.strings;
    let date = strings.format_date(now);
    let month_year = strings.format_month_year(now.year, now.month);
    let weekday = strings.weekday_long(now.weekday as usize);
    match size {
        WidgetSize::Square => {
            text(
                dc,
                dw,
                &date,
                20.0,
                22.0,
                160.0,
                18.0,
                9.5,
                500,
                palette.muted(),
                Align::Left,
            );
            line(dc, gfx, 20.0, 48.0, 180.0, 48.0, 1.0, palette.ink(0.16));
            text(
                dc,
                dw,
                time,
                20.0,
                60.0,
                160.0,
                58.0,
                42.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
            text(
                dc,
                dw,
                &month_year,
                20.0,
                138.0,
                160.0,
                18.0,
                10.0,
                500,
                palette.muted(),
                Align::Left,
            );
        }
        WidgetSize::Tile => {
            let day = now.day.to_string();
            line(dc, gfx, 258.0, 34.0, 258.0, 166.0, 1.0, palette.ink(0.14));
            text(
                dc,
                dw,
                time,
                30.0,
                58.0,
                212.0,
                76.0,
                56.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
            text(
                dc,
                dw,
                &date,
                32.0,
                136.0,
                210.0,
                20.0,
                10.5,
                500,
                palette.muted(),
                Align::Left,
            );
            text(
                dc,
                dw,
                weekday,
                282.0,
                34.0,
                110.0,
                20.0,
                12.5,
                500,
                palette.muted(),
                Align::Left,
            );
            text(
                dc,
                dw,
                &day,
                280.0,
                58.0,
                110.0,
                78.0,
                58.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
            text(
                dc,
                dw,
                &month_year,
                282.0,
                142.0,
                110.0,
                20.0,
                10.5,
                500,
                palette.muted(),
                Align::Left,
            );
        }
    }
}

/// Splits the formatted clock into hour, minute and optional AM/PM suffix for the Split style.
pub fn split_time_parts(settings: &WidgetSettings, now: &LocalTime) -> (String, String, String) {
    let rendered = settings
        .strings
        .format_clock(now.hour, now.minute, settings.time24h);
    if settings.time24h {
        let (hour, minute) = rendered.split_once(':').unwrap_or((&rendered, "00"));
        return (hour.to_string(), minute.to_string(), String::new());
    }
    let (clock, suffix) = rendered.rsplit_once(' ').unwrap_or((rendered.as_str(), ""));
    let (hour, minute) = clock.split_once(':').unwrap_or((clock, "00"));
    (hour.to_string(), minute.to_string(), suffix.to_string())
}

#[allow(clippy::too_many_arguments)]
fn split_panel(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    palette: Palette,
) {
    fill_round(dc, x, y, w, h, radius, palette.ink(0.065));
    stroke_round(dc, x, y, w, h, radius, 1.0, palette.ink(0.10));
}

#[allow(clippy::too_many_arguments)]
fn paint_split(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    now: &LocalTime,
    size: WidgetSize,
    settings: &WidgetSettings,
    palette: Palette,
) {
    let (hour, minute, suffix) = split_time_parts(settings, now);
    let date = settings.strings.format_date(now);
    match size {
        WidgetSize::Square => {
            split_panel(dc, 34.0, 28.0, 132.0, 64.0, 12.0, palette);
            split_panel(dc, 34.0, 104.0, 132.0, 64.0, 12.0, palette);
            text(
                dc,
                dw,
                &hour,
                34.0,
                28.0,
                132.0,
                64.0,
                40.0,
                600,
                palette.ink(0.95),
                Align::Center,
            );
            text(
                dc,
                dw,
                &minute,
                34.0,
                104.0,
                132.0,
                64.0,
                40.0,
                600,
                palette.ink(0.95),
                Align::Center,
            );
            if !suffix.is_empty() {
                text(
                    dc,
                    dw,
                    &suffix,
                    12.0,
                    8.0,
                    60.0,
                    16.0,
                    9.0,
                    600,
                    palette.muted(),
                    Align::Left,
                );
            }
            text(
                dc,
                dw,
                &date,
                8.0,
                174.0,
                184.0,
                16.0,
                9.0,
                500,
                palette.muted(),
                Align::Center,
            );
        }
        WidgetSize::Tile => {
            text(
                dc,
                dw,
                &date,
                42.0,
                14.0,
                220.0,
                18.0,
                10.5,
                500,
                palette.muted(),
                Align::Left,
            );
            if !suffix.is_empty() {
                text(
                    dc,
                    dw,
                    &suffix,
                    300.0,
                    14.0,
                    70.0,
                    18.0,
                    10.5,
                    600,
                    palette.muted(),
                    Align::Center,
                );
            }
            split_panel(dc, 42.0, 42.0, 150.0, 112.0, 16.0, palette);
            split_panel(dc, 220.0, 42.0, 150.0, 112.0, 16.0, palette);
            text(
                dc,
                dw,
                &hour,
                42.0,
                42.0,
                150.0,
                112.0,
                64.0,
                600,
                palette.ink(0.95),
                Align::Center,
            );
            text(
                dc,
                dw,
                &minute,
                220.0,
                42.0,
                150.0,
                112.0,
                64.0,
                600,
                palette.ink(0.95),
                Align::Center,
            );
            fill_circle(dc, 206.0, 82.0, 4.4, palette.ink(0.72));
            fill_circle(dc, 206.0, 114.0, 4.4, palette.ink(0.72));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_clock(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    now: &LocalTime,
    size: WidgetSize,
    settings: &WidgetSettings,
    style: ClockStyle,
) {
    let palette = Palette::from_settings(settings);
    let time = settings
        .strings
        .format_clock(now.hour, now.minute, settings.time24h);
    let date = settings.strings.format_date(now);
    match style {
        ClockStyle::Signature => {
            paint_signature(dc, dw, gfx, now, size, palette, &time, &date);
        }
        ClockStyle::Analog => {
            paint_analog(dc, dw, gfx, now, size, settings, palette);
        }
        ClockStyle::Editorial => {
            paint_editorial(dc, dw, gfx, now, size, settings, palette, &time);
        }
        ClockStyle::Split => {
            paint_split(dc, dw, now, size, settings, palette);
        }
    }
}

/// Standard registry entry point.
pub fn paint(ctx: &crate::registry::WidgetPaintCtx) {
    let style = ClockStyle::from_widget_state(ctx.state);
    paint_clock(
        ctx.dc,
        ctx.dw,
        ctx.gfx,
        ctx.now,
        ctx.size,
        ctx.settings,
        style,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analog_hand_end_uses_clockwise_clock_angles() {
        // 90 degrees from noon points right (3 o'clock); 180 points down (6 o'clock).
        let (x, y) = hand_end(0.0, 0.0, 10.0, 90.0);
        assert!((x - 10.0).abs() < 1e-4 && y.abs() < 1e-4);
        let (x, y) = hand_end(0.0, 0.0, 10.0, 180.0);
        assert!(x.abs() < 1e-4 && (y - 10.0).abs() < 1e-4);
        let (x, y) = hand_end(0.0, 0.0, 10.0, 0.0);
        assert!(x.abs() < 1e-4 && (y + 10.0).abs() < 1e-4);
    }

    #[test]
    fn split_time_parts_handle_12_and_24_hour_formats() {
        let now = LocalTime::from_ymd_hms(2026, 12, 27, 13, 7, 0);
        let mut settings = WidgetSettings::default();
        settings.strings.time_pm = "p.m.".into();
        assert_eq!(
            split_time_parts(&settings, &now),
            ("1".to_string(), "07".to_string(), "p.m.".to_string())
        );
        settings.time24h = true;
        assert_eq!(
            split_time_parts(&settings, &now),
            ("13".to_string(), "07".to_string(), String::new())
        );
        let midnight = LocalTime::from_ymd_hms(2026, 12, 27, 0, 5, 0);
        settings.time24h = false;
        assert_eq!(
            split_time_parts(&settings, &midnight),
            (
                "12".to_string(),
                "05".to_string(),
                settings.strings.time_am.clone()
            )
        );
    }
}
