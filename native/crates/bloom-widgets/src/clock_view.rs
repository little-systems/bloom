//! Clock widget painter for the square (200×200) and tile (412×200) footprints. Minimal: the
//! square is a calm digital clock; the tile pairs a large digital time/date with an analog dial.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::calendar::{format_clock, format_date, LocalTime};
use crate::geometry::TILE_WIDTH_DIP;
use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{fill_circle, line, stroke_ring, text, Align};
use crate::settings::WidgetSettings;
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
    stroke_ring(dc, gfx, cx, cy, radius, 1.5, palette.ink(0.16));
    for hour in 0..12 {
        let angle = hour as f32 * 30.0;
        let major = hour % 3 == 0;
        let inner = radius - if major { 9.0 } else { 6.0 };
        let (x0, y0) = hand_end(cx, cy, inner, angle);
        let (x1, y1) = hand_end(cx, cy, radius - 2.5, angle);
        line(
            dc,
            gfx,
            x0,
            y0,
            x1,
            y1,
            if major { 2.0 } else { 1.4 },
            palette.ink(if major { 0.72 } else { 0.38 }),
        );
    }
    let hour_angle = ((now.hour % 12) as f32 + now.minute as f32 / 60.0) * 30.0;
    let minute_angle = now.minute as f32 * 6.0;
    let (hx, hy) = hand_end(cx, cy, radius * 0.48, hour_angle);
    let (mx, my) = hand_end(cx, cy, radius * 0.72, minute_angle);
    line(dc, gfx, cx, cy, hx, hy, 3.4, palette.ink(0.94));
    line(dc, gfx, cx, cy, mx, my, 2.2, palette.ink(0.94));
    fill_circle(dc, cx, cy, 3.0, palette.ink(0.94));
}

pub fn paint_clock(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    now: &LocalTime,
    size: WidgetSize,
    settings: &WidgetSettings,
) {
    let palette = Palette::from_settings(settings);
    let time = format_clock(now.hour, now.minute, settings.time24h);
    let date = format_date(now);
    match size {
        WidgetSize::Square => {
            text(
                dc,
                dw,
                &time,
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
                &date,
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
                &time,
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
                &date,
                28.0,
                112.0,
                240.0,
                22.0,
                12.5,
                500,
                palette.muted(),
                Align::Left,
            );
            paint_analog_clock(dc, gfx, now, TILE_WIDTH_DIP - 76.0, 100.0, 50.0, palette);
        }
    }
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
}
