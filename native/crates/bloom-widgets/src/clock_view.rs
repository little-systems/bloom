//! Clock widget painter for the square (200×200) and tile (412×200) footprints. Five visual styles
//! are authored on the fixed design canvas and selected per widget via state.clockStyle:
//! Signature (default digital + analog dial), Ticks (minimal digital ringed by 60 minute ticks),
//! Analog (watch face), Editorial (serif magazine typography), and Split (clean split-flap panels
//! with digit flip animations).

use std::f32::consts::PI;

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows_numerics::Matrix3x2;

use crate::calendar::LocalTime;
use crate::geometry::DESIGN_TILE_WIDTH_DIP;
use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{
    fill_circle, fill_round, line, stroke_ring, stroke_round, text, text_family, Align,
};
use crate::settings::{ClockStyle, WidgetSettings};
use crate::theme::Palette;

/// Duration of the Split-style digit flip animation in milliseconds.
pub const FLIP_DURATION_MS: u64 = 460;

/// Frame data painted by the Split style during a minute rollover.
#[derive(Clone, Debug, PartialEq)]
pub struct ClockFlipFrame {
    pub from_hour: String,
    pub from_minute: String,
    pub from_suffix: String,
    pub hour_changed: bool,
    pub minute_changed: bool,
    pub suffix_changed: bool,
    /// 0.0 at the start of the flip, 1.0 when the new digits are settled.
    pub progress: f32,
}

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

/// Splits the formatted clock into hour, minute and optional AM/PM suffix.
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

fn core_time(hour: &str, minute: &str) -> String {
    format!("{hour}:{minute}")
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

/// Position and inward normal of a point along a rounded-rectangle path at normalized path
/// position `t` (0 = top centre, clockwise).
fn tick_point(left: f32, top: f32, w: f32, h: f32, radius: f32, t: f32) -> (f32, f32, f32, f32) {
    let r = radius.min(w / 2.0).min(h / 2.0).max(0.001);
    let hlen = (w - 2.0 * r).max(0.0);
    let vlen = (h - 2.0 * r).max(0.0);
    let arc = PI * r / 2.0;
    let perim = 2.0 * hlen + 2.0 * vlen + 4.0 * arc;
    if perim <= 0.0 {
        return (left + w / 2.0, top + h / 2.0, 0.0, 1.0);
    }
    // Offset the path start so minute 0 sits at the top centre.
    let mut s = ((t + (hlen / 2.0) / perim).rem_euclid(1.0)) * perim;
    if s < hlen {
        return (left + r + s, top, 0.0, 1.0);
    }
    s -= hlen;
    if s < arc {
        let angle = -PI / 2.0 + (s / arc) * (PI / 2.0);
        let (cos, sin) = angle.sin_cos();
        let center = (left + w - r, top + r);
        return (center.0 + cos * r, center.1 + sin * r, -cos, -sin);
    }
    s -= arc;
    if s < vlen {
        return (left + w, top + r + s, -1.0, 0.0);
    }
    s -= vlen;
    if s < arc {
        let angle = (s / arc) * (PI / 2.0);
        let (cos, sin) = angle.sin_cos();
        let center = (left + w - r, top + h - r);
        return (center.0 + cos * r, center.1 + sin * r, -cos, -sin);
    }
    s -= arc;
    if s < hlen {
        return (left + w - r - s, top + h, 0.0, -1.0);
    }
    s -= hlen;
    if s < arc {
        let angle = PI / 2.0 + (s / arc) * (PI / 2.0);
        let (cos, sin) = angle.sin_cos();
        let center = (left + r, top + h - r);
        return (center.0 + cos * r, center.1 + sin * r, -cos, -sin);
    }
    s -= arc;
    if s < vlen {
        return (left, top + h - r - s, 1.0, 0.0);
    }
    s -= vlen;
    let angle = PI + (s / arc).min(1.0) * (PI / 2.0);
    let (cos, sin) = angle.sin_cos();
    let center = (left + r, top + r);
    (center.0 + cos * r, center.1 + sin * r, -cos, -sin)
}

#[allow(clippy::too_many_arguments)]
fn paint_tick_frame(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    radius: f32,
    palette: Palette,
) {
    for minute in 0..60 {
        let (px, py, nx, ny) = tick_point(left, top, w, h, radius, minute as f32 / 60.0);
        let major = minute % 5 == 0;
        let offset = 1.4;
        let len = if major { 5.2 } else { 3.4 };
        let width = if major { 1.5 } else { 1.0 };
        line(
            dc,
            gfx,
            px + nx * offset,
            py + ny * offset,
            px + nx * (offset + len),
            py + ny * (offset + len),
            width,
            palette.ink(if major { 0.78 } else { 0.38 }),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_ticks(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    now: &LocalTime,
    size: WidgetSize,
    settings: &WidgetSettings,
    palette: Palette,
) {
    let (hour, minute, suffix) = split_time_parts(settings, now);
    let time = core_time(&hour, &minute);
    match size {
        WidgetSize::Square => {
            paint_tick_frame(dc, gfx, 17.0, 17.0, 166.0, 166.0, 38.0, palette);
            let (time_y, time_h) = if suffix.is_empty() {
                (54.0, 92.0)
            } else {
                (48.0, 86.0)
            };
            text(
                dc,
                dw,
                &time,
                22.0,
                time_y,
                156.0,
                time_h,
                54.0,
                600,
                palette.ink(0.96),
                Align::Center,
            );
            if !suffix.is_empty() {
                text(
                    dc,
                    dw,
                    &suffix,
                    60.0,
                    132.0,
                    80.0,
                    14.0,
                    8.5,
                    600,
                    palette.muted(),
                    Align::Center,
                );
            }
        }
        WidgetSize::Tile => {
            paint_tick_frame(dc, gfx, 18.0, 18.0, 376.0, 164.0, 44.0, palette);
            let (time_y, time_h) = if suffix.is_empty() {
                (54.0, 92.0)
            } else {
                (48.0, 86.0)
            };
            text(
                dc,
                dw,
                &time,
                80.0,
                time_y,
                252.0,
                time_h,
                72.0,
                600,
                palette.ink(0.96),
                Align::Center,
            );
            if !suffix.is_empty() {
                text(
                    dc,
                    dw,
                    &suffix,
                    146.0,
                    136.0,
                    120.0,
                    14.0,
                    9.0,
                    600,
                    palette.muted(),
                    Align::Center,
                );
            }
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
) {
    const SERIF: &str = "Georgia";
    let strings = &settings.strings;
    let (hour, minute, suffix) = split_time_parts(settings, now);
    let time = core_time(&hour, &minute);
    let weekday = strings.weekday_long(now.weekday as usize);
    let month = strings.month_name(now.month, false);
    let month_short = strings.month_name(now.month, true);
    let short_date = format!("{month_short} {}", now.day);
    let year = now.year.to_string();
    match size {
        WidgetSize::Square => {
            text(
                dc,
                dw,
                weekday,
                18.0,
                15.0,
                94.0,
                18.0,
                9.8,
                600,
                palette.ink(0.68),
                Align::Left,
            );
            text(
                dc,
                dw,
                &short_date,
                106.0,
                15.0,
                76.0,
                18.0,
                9.8,
                600,
                palette.ink(0.68),
                Align::Right,
            );
            line(dc, gfx, 18.0, 38.0, 182.0, 38.0, 1.0, palette.ink(0.20));
            line(dc, gfx, 18.0, 41.0, 182.0, 41.0, 0.8, palette.ink(0.07));
            text_family(
                dc,
                dw,
                SERIF,
                &time,
                4.0,
                53.0,
                192.0,
                78.0,
                58.0,
                700,
                palette.ink(0.96),
                Align::Center,
            );
            if !suffix.is_empty() {
                text(
                    dc,
                    dw,
                    &suffix,
                    20.0,
                    126.0,
                    160.0,
                    14.0,
                    8.5,
                    600,
                    palette.muted(),
                    Align::Center,
                );
            }
            line(dc, gfx, 18.0, 150.0, 182.0, 150.0, 1.0, palette.ink(0.16));
            text(
                dc,
                dw,
                &year,
                18.0,
                157.0,
                164.0,
                18.0,
                9.5,
                500,
                palette.ink(0.52),
                Align::Center,
            );
        }
        WidgetSize::Tile => {
            text(
                dc,
                dw,
                weekday,
                28.0,
                21.0,
                210.0,
                18.0,
                11.0,
                600,
                palette.ink(0.68),
                Align::Left,
            );
            line(dc, gfx, 28.0, 44.0, 240.0, 44.0, 1.0, palette.ink(0.20));
            line(dc, gfx, 28.0, 47.0, 240.0, 47.0, 0.8, palette.ink(0.07));
            text_family(
                dc,
                dw,
                SERIF,
                &time,
                23.0,
                57.0,
                218.0,
                82.0,
                66.0,
                700,
                palette.ink(0.96),
                Align::Left,
            );
            if !suffix.is_empty() {
                text(
                    dc,
                    dw,
                    &suffix,
                    28.0,
                    140.0,
                    160.0,
                    16.0,
                    9.5,
                    600,
                    palette.muted(),
                    Align::Left,
                );
            }
            line(dc, gfx, 258.0, 28.0, 258.0, 172.0, 1.0, palette.ink(0.16));
            text(
                dc,
                dw,
                month,
                275.0,
                29.0,
                112.0,
                18.0,
                12.0,
                600,
                palette.ink(0.68),
                Align::Left,
            );
            let day = now.day.to_string();
            text_family(
                dc,
                dw,
                SERIF,
                &day,
                271.0,
                50.0,
                122.0,
                86.0,
                74.0,
                700,
                palette.ink(0.96),
                Align::Left,
            );
            text(
                dc,
                dw,
                &year,
                275.0,
                144.0,
                112.0,
                18.0,
                11.0,
                500,
                palette.ink(0.55),
                Align::Left,
            );
        }
    }
}

/// Draws text vertically scaled around the vertical centre of its box (used for the split-flap
/// flip frame). Restores the caller's D2D transform afterwards.
#[allow(clippy::too_many_arguments)]
fn text_with_vertical_scale(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    s: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    size: f32,
    weight: u16,
    color: crate::paint::Color,
    scale_y: f32,
) {
    if scale_y <= 0.03 {
        return;
    }
    let mut base = Matrix3x2::default();
    unsafe {
        dc.GetTransform(&mut base);
    }
    let center_y = y + h / 2.0;
    let scaled = Matrix3x2 {
        M11: base.M11,
        M12: base.M12,
        M21: base.M21,
        M22: base.M22 * scale_y,
        M31: base.M31,
        M32: base.M32 + base.M22 * (1.0 - scale_y) * center_y,
    };
    unsafe {
        dc.SetTransform(&scaled);
    }
    text(dc, dw, s, x, y, w, h, size, weight, color, Align::Center);
    unsafe {
        dc.SetTransform(&base);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_split_panel(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    digit_size: f32,
    current: &str,
    previous: &str,
    changed: bool,
    progress: f32,
    palette: Palette,
) {
    let animating = changed && progress < 1.0;
    let pulse = if animating {
        (progress * PI).sin().max(0.0)
    } else {
        0.0
    };
    fill_round(dc, x, y, w, h, radius, palette.ink(0.048 + 0.012 * pulse));
    stroke_round(
        dc,
        x,
        y,
        w,
        h,
        radius,
        1.0,
        palette.ink(0.07 + 0.025 * pulse),
    );
    if animating {
        if progress < 0.5 {
            let sy = (progress * PI).cos().clamp(0.0, 1.0);
            text_with_vertical_scale(
                dc,
                dw,
                previous,
                x,
                y,
                w,
                h,
                digit_size,
                600,
                palette.ink(0.95),
                sy,
            );
        } else {
            let sy = ((progress - 0.5) * PI).sin().clamp(0.0, 1.0);
            text_with_vertical_scale(
                dc,
                dw,
                current,
                x,
                y,
                w,
                h,
                digit_size,
                600,
                palette.ink(0.95),
                sy,
            );
        }
    } else {
        text(
            dc,
            dw,
            current,
            x,
            y,
            w,
            h,
            digit_size,
            600,
            palette.ink(0.95),
            Align::Center,
        );
    }
    let hinge_y = y + h / 2.0;
    line(
        dc,
        gfx,
        x + 12.0,
        hinge_y,
        x + w - 12.0,
        hinge_y,
        1.0,
        palette.ink(0.09 + 0.09 * pulse),
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_split(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    now: &LocalTime,
    size: WidgetSize,
    settings: &WidgetSettings,
    palette: Palette,
    flip: Option<&ClockFlipFrame>,
) {
    let (hour, minute, suffix) = split_time_parts(settings, now);
    let date = settings.strings.format_date(now);
    let progress = flip
        .map(|frame| frame.progress.clamp(0.0, 1.0))
        .unwrap_or(1.0);
    let hour_changed = flip.is_some_and(|frame| frame.hour_changed);
    let minute_changed = flip.is_some_and(|frame| frame.minute_changed);
    let suffix_changed = flip.is_some_and(|frame| frame.suffix_changed);
    let previous_hour = flip
        .map(|frame| frame.from_hour.as_str())
        .unwrap_or(hour.as_str());
    let previous_minute = flip
        .map(|frame| frame.from_minute.as_str())
        .unwrap_or(minute.as_str());
    let previous_suffix = flip
        .map(|frame| frame.from_suffix.as_str())
        .unwrap_or(suffix.as_str());
    let suffix_changing = suffix_changed && progress < 0.5;
    let shown_suffix = if suffix_changing {
        previous_suffix
    } else {
        suffix.as_str()
    };
    match size {
        WidgetSize::Square => {
            if !shown_suffix.is_empty() {
                text(
                    dc,
                    dw,
                    shown_suffix,
                    126.0,
                    7.0,
                    58.0,
                    14.0,
                    8.5,
                    600,
                    palette.muted(),
                    Align::Right,
                );
            }
            draw_split_panel(
                dc,
                dw,
                gfx,
                38.0,
                26.0,
                124.0,
                64.0,
                14.0,
                40.0,
                &hour,
                previous_hour,
                hour_changed,
                progress,
                palette,
            );
            draw_split_panel(
                dc,
                dw,
                gfx,
                38.0,
                102.0,
                124.0,
                64.0,
                14.0,
                40.0,
                &minute,
                previous_minute,
                minute_changed,
                progress,
                palette,
            );
            text(
                dc,
                dw,
                &date,
                8.0,
                174.0,
                184.0,
                16.0,
                8.8,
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
                44.0,
                14.0,
                230.0,
                16.0,
                10.2,
                500,
                palette.muted(),
                Align::Left,
            );
            if !shown_suffix.is_empty() {
                text(
                    dc,
                    dw,
                    shown_suffix,
                    320.0,
                    14.0,
                    48.0,
                    16.0,
                    9.5,
                    600,
                    palette.muted(),
                    Align::Right,
                );
            }
            draw_split_panel(
                dc,
                dw,
                gfx,
                44.0,
                46.0,
                150.0,
                110.0,
                18.0,
                64.0,
                &hour,
                previous_hour,
                hour_changed,
                progress,
                palette,
            );
            draw_split_panel(
                dc,
                dw,
                gfx,
                218.0,
                46.0,
                150.0,
                110.0,
                18.0,
                64.0,
                &minute,
                previous_minute,
                minute_changed,
                progress,
                palette,
            );
            fill_circle(dc, 206.0, 88.0, 3.4, palette.ink(0.48));
            fill_circle(dc, 206.0, 114.0, 3.4, palette.ink(0.48));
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
    flip: Option<&ClockFlipFrame>,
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
        ClockStyle::Ticks => {
            paint_ticks(dc, dw, gfx, now, size, settings, palette);
        }
        ClockStyle::Analog => {
            paint_analog(dc, dw, gfx, now, size, settings, palette);
        }
        ClockStyle::Editorial => {
            paint_editorial(dc, dw, gfx, now, size, settings, palette);
        }
        ClockStyle::Split => {
            paint_split(dc, dw, gfx, now, size, settings, palette, flip);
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
        ctx.clock_flip,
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

    #[test]
    fn tick_frame_starts_at_top_center_and_progresses_clockwise() {
        let (x, y, nx, ny) = tick_point(17.0, 17.0, 166.0, 166.0, 38.0, 0.0);
        assert!((x - 100.0).abs() < 0.01 && (y - 17.0).abs() < 0.01);
        assert!(nx.abs() < 0.01 && (ny - 1.0).abs() < 0.01);
        let (x, y, nx, ny) = tick_point(17.0, 17.0, 166.0, 166.0, 38.0, 0.25);
        assert!((x - 183.0).abs() < 0.01 && (y - 100.0).abs() < 0.01);
        assert!((nx + 1.0).abs() < 0.01 && ny.abs() < 0.01);
        let (x, y, nx, ny) = tick_point(17.0, 17.0, 166.0, 166.0, 38.0, 0.5);
        assert!((x - 100.0).abs() < 0.01 && (y - 183.0).abs() < 0.01);
        assert!(nx.abs() < 0.01 && (ny + 1.0).abs() < 0.01);
    }
}
