//! Native widget library painter and hit geometry.
//!
//! Styled like Bloom's Add App popup: a flat theme-coloured card (same background token as the
//! widgets and dock) attached directly to the top of the dock, with rounded top corners and a
//! square bottom edge that meets the dock. No backdrop blur or gradients.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::calendar::{format_clock, LocalTime, MONTHS, WEEKDAYS_SHORT_SUN0};
use crate::geometry::Rect;
use crate::gfx::Gfx;
use crate::layout::WidgetKind;
use crate::paint::{
    calendar_icon, chevron, fill_circle, fill_round, line, stroke_ring, stroke_round, text, Align,
};
use crate::settings::WidgetSettings;
use crate::theme::Palette;

pub const COLUMNS: usize = 3;
pub const PAD: f32 = 18.0;
pub const CARD_W: f32 = 140.0;
pub const CARD_H: f32 = 116.0;
pub const CARD_GAP: f32 = 12.0;
pub const CARD_Y: f32 = 58.0;
pub const PANEL_RADIUS: f32 = 18.0;
pub const GHOST_W: f32 = 132.0;
pub const GHOST_H: f32 = 88.0;
const BOTTOM_PAD: f32 = 18.0;
const DONE_W: f32 = 52.0;
const DONE_H: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalleryHit {
    Card(WidgetKind),
    Close,
    Panel,
    Outside,
}

/// Panel size in DIPs for `count` widget cards; grows by rows as widgets are added.
pub fn panel_size(count: usize) -> (f32, f32) {
    let rows = count.div_ceil(COLUMNS).max(1);
    let width = PAD * 2.0 + COLUMNS as f32 * CARD_W + (COLUMNS.saturating_sub(1)) as f32 * CARD_GAP;
    let height =
        CARD_Y + rows as f32 * CARD_H + (rows.saturating_sub(1)) as f32 * CARD_GAP + BOTTOM_PAD;
    (width, height)
}

fn library_size() -> (f32, f32) {
    panel_size(WidgetKind::ALL.len())
}

pub fn card_rect(kind: WidgetKind) -> Rect {
    let index = WidgetKind::ALL
        .iter()
        .position(|candidate| *candidate == kind)
        .unwrap_or(0);
    let col = (index % COLUMNS) as f32;
    let row = (index / COLUMNS) as f32;
    Rect::new(
        PAD + col * (CARD_W + CARD_GAP),
        CARD_Y + row * (CARD_H + CARD_GAP),
        CARD_W,
        CARD_H,
    )
}

fn done_rect() -> Rect {
    let (width, _) = library_size();
    Rect::new(width - PAD - DONE_W, 14.0, DONE_W, DONE_H)
}

pub fn hit_gallery(x: f32, y: f32) -> GalleryHit {
    let (width, height) = library_size();
    if x < 0.0 || y < 0.0 || x >= width || y >= height {
        return GalleryHit::Outside;
    }
    if done_rect().contains(x, y) {
        return GalleryHit::Close;
    }
    for kind in WidgetKind::ALL {
        if card_rect(kind).contains(x, y) {
            return GalleryHit::Card(kind);
        }
    }
    GalleryHit::Panel
}

fn kind_label(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Clock => "Clock",
        WidgetKind::Calendar => "Calendar",
        WidgetKind::Battery => "Battery",
        WidgetKind::Weather => "Weather",
        WidgetKind::NowPlaying => "Now Playing",
        WidgetKind::Photos => "Photos",
    }
}

fn paint_disc_icon(dc: &ID2D1DeviceContext, gfx: &Gfx, cx: f32, cy: f32, r: f32, palette: Palette) {
    stroke_ring(dc, gfx, cx, cy, r, (r * 0.11).max(1.6), palette.ink(0.62));
    stroke_ring(
        dc,
        gfx,
        cx,
        cy,
        r * 0.60,
        (r * 0.07).max(1.0),
        palette.ink(0.28),
    );
    fill_circle(dc, cx, cy, r * 0.17, palette.ink(0.78));
}

fn paint_photo_icon(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    palette: Palette,
) {
    let x = cx - w / 2.0;
    let y = cy - h / 2.0;
    stroke_round(dc, x, y, w, h, 6.0, 1.8, palette.ink(0.62));
    fill_circle(
        dc,
        x + w * 0.70,
        y + h * 0.30,
        (w * 0.07).max(2.4),
        palette.ink(0.70),
    );
    line(
        dc,
        gfx,
        x + w * 0.14,
        y + h * 0.82,
        x + w * 0.40,
        y + h * 0.48,
        1.8,
        palette.ink(0.62),
    );
    line(
        dc,
        gfx,
        x + w * 0.40,
        y + h * 0.48,
        x + w * 0.58,
        y + h * 0.68,
        1.8,
        palette.ink(0.62),
    );
    line(
        dc,
        gfx,
        x + w * 0.58,
        y + h * 0.68,
        x + w * 0.72,
        y + h * 0.55,
        1.8,
        palette.ink(0.62),
    );
    line(
        dc,
        gfx,
        x + w * 0.72,
        y + h * 0.55,
        x + w * 0.86,
        y + h * 0.82,
        1.8,
        palette.ink(0.62),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn paint_gallery(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    now: &LocalTime,
    settings: &WidgetSettings,
    hovered: Option<WidgetKind>,
    done_hover: bool,
) {
    let palette = Palette::from_settings(settings);
    let (width, height) = library_size();

    // Flat surface matching the widget cards and dock (no blur/gradient). The rounded rectangle
    // extends below the painted layer so the bottom corners are clipped square where the panel
    // meets the top of the dock, just like the Add App popup.
    let overlay = PANEL_RADIUS;
    fill_round(
        dc,
        0.0,
        0.0,
        width,
        height + overlay,
        PANEL_RADIUS,
        palette.bg.fade(palette.opacity),
    );
    stroke_round(
        dc,
        0.0,
        0.0,
        width,
        height + overlay,
        PANEL_RADIUS,
        1.0,
        palette.border,
    );

    text(
        dc,
        dw,
        "Widgets",
        PAD,
        13.0,
        220.0,
        22.0,
        15.0,
        600,
        palette.ink(0.95),
        Align::Left,
    );
    text(
        dc,
        dw,
        "Drag out or click to add · right-click a widget resizes",
        PAD,
        34.0,
        330.0,
        16.0,
        10.5,
        500,
        palette.muted(),
        Align::Left,
    );

    let done = done_rect();
    fill_round(
        dc,
        done.x,
        done.y,
        done.w,
        done.h,
        12.0,
        palette.ink(if done_hover { 0.14 } else { 0.07 }),
    );
    text(
        dc,
        dw,
        "Done",
        done.x,
        done.y,
        done.w,
        done.h,
        10.5,
        600,
        palette.ink(if done_hover { 0.98 } else { 0.86 }),
        Align::Center,
    );

    for kind in WidgetKind::ALL {
        let r = card_rect(kind);
        let is_hovered = hovered == Some(kind);
        fill_round(
            dc,
            r.x,
            r.y,
            r.w,
            r.h,
            14.0,
            palette.ink(if is_hovered { 0.10 } else { 0.05 }),
        );
        stroke_round(
            dc,
            r.x,
            r.y,
            r.w,
            r.h,
            14.0,
            1.0,
            palette.ink(if is_hovered { 0.18 } else { 0.06 }),
        );
        text(
            dc,
            dw,
            kind_label(kind),
            r.x + 10.0,
            r.y + CARD_H - 32.0,
            r.w - 20.0,
            22.0,
            11.5,
            600,
            palette.ink(0.92),
            Align::Center,
        );
        let cx = r.x + r.w / 2.0;
        match kind {
            WidgetKind::Clock => {
                let time = format_clock(now.hour, now.minute, settings.time24h);
                text(
                    dc,
                    dw,
                    &time,
                    r.x + 8.0,
                    r.y + 10.0,
                    r.w - 16.0,
                    40.0,
                    26.0,
                    600,
                    palette.ink(0.95),
                    Align::Center,
                );
                let date = format!(
                    "{}, {} {}",
                    WEEKDAYS_SHORT_SUN0[now.weekday as usize % 7],
                    MONTHS[(now.month.clamp(1, 12) - 1) as usize],
                    now.day
                );
                text(
                    dc,
                    dw,
                    &date,
                    r.x + 8.0,
                    r.y + 51.0,
                    r.w - 16.0,
                    18.0,
                    9.5,
                    500,
                    palette.muted(),
                    Align::Center,
                );
            }
            WidgetKind::Calendar => {
                calendar_icon(
                    dc,
                    gfx,
                    cx - 17.0,
                    r.y + 18.0,
                    34.0,
                    30.0,
                    palette.ink(0.88),
                );
                let month = format!(
                    "{} {}",
                    MONTHS[(now.month.clamp(1, 12) - 1) as usize],
                    now.year
                );
                text(
                    dc,
                    dw,
                    &month,
                    r.x + 8.0,
                    r.y + 52.0,
                    r.w - 16.0,
                    18.0,
                    9.5,
                    500,
                    palette.muted(),
                    Align::Center,
                );
            }
            WidgetKind::Battery => {
                let cy = r.y + 38.0;
                crate::battery_view::paint_ring(dc, gfx, cx, cy, 23.0, 5.0, Some(0.85), palette);
                text(
                    dc,
                    dw,
                    "85%",
                    cx - 30.0,
                    cy - 13.0,
                    60.0,
                    26.0,
                    13.5,
                    600,
                    palette.ink(0.95),
                    Align::Center,
                );
            }
            WidgetKind::Weather => {
                text(
                    dc,
                    dw,
                    "18°",
                    r.x + 10.0,
                    r.y + 8.0,
                    r.w - 20.0,
                    42.0,
                    26.0,
                    600,
                    palette.ink(0.95),
                    Align::Center,
                );
                text(
                    dc,
                    dw,
                    "Partly Cloudy",
                    r.x + 8.0,
                    r.y + 51.0,
                    r.w - 16.0,
                    18.0,
                    9.5,
                    500,
                    palette.muted(),
                    Align::Center,
                );
            }
            WidgetKind::NowPlaying => {
                paint_disc_icon(dc, gfx, cx, r.y + 34.0, 19.0, palette);
                fill_round(dc, cx - 32.0, r.y + 58.0, 64.0, 5.0, 2.5, palette.ink(0.22));
                fill_round(dc, cx - 21.0, r.y + 68.0, 42.0, 5.0, 2.5, palette.ink(0.11));
            }
            WidgetKind::Photos => {
                paint_photo_icon(dc, gfx, cx, r.y + 33.0, 50.0, 38.0, palette);
                text(
                    dc,
                    dw,
                    "Your Pictures",
                    r.x + 8.0,
                    r.y + 52.0,
                    r.w - 16.0,
                    18.0,
                    9.0,
                    500,
                    palette.muted(),
                    Align::Center,
                );
            }
        }
    }
}

/// Paints the drag ghost (132 x 88 DIPs) on the flat Bloom surface color.
pub fn paint_ghost(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    kind: WidgetKind,
    now: &LocalTime,
    settings: &WidgetSettings,
) {
    let palette = Palette::from_settings(settings);
    fill_round(dc, 0.0, 0.0, GHOST_W, GHOST_H, 16.0, palette.bg.fade(0.96));
    stroke_round(dc, 0.0, 0.0, GHOST_W, GHOST_H, 16.0, 1.0, palette.ink(0.20));
    text(
        dc,
        dw,
        kind_label(kind),
        14.0,
        60.0,
        GHOST_W - 28.0,
        20.0,
        10.5,
        500,
        palette.ink(0.62),
        Align::Left,
    );
    match kind {
        WidgetKind::Clock => {
            let time = format_clock(now.hour, now.minute, settings.time24h);
            text(
                dc,
                dw,
                &time,
                14.0,
                14.0,
                GHOST_W - 28.0,
                42.0,
                26.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
        }
        WidgetKind::Calendar => {
            calendar_icon(dc, gfx, 16.0, 20.0, 34.0, 30.0, palette.ink(0.90));
            chevron(
                dc,
                gfx,
                GHOST_W - 22.0,
                34.0,
                10.0,
                1.0,
                1.9,
                palette.ink(0.55),
            );
        }
        WidgetKind::Battery => {
            text(
                dc,
                dw,
                "85%",
                14.0,
                16.0,
                GHOST_W - 28.0,
                40.0,
                26.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
        }
        WidgetKind::Weather => {
            text(
                dc,
                dw,
                "18°",
                14.0,
                16.0,
                GHOST_W - 28.0,
                42.0,
                26.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
        }
        WidgetKind::NowPlaying => {
            paint_disc_icon(dc, gfx, 30.0, 32.0, 16.0, palette);
        }
        WidgetKind::Photos => {
            paint_photo_icon(dc, gfx, 34.0, 32.0, 38.0, 30.0, palette);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_fits_cards_in_three_columns_and_hits_them() {
        let (width, height) = panel_size(WidgetKind::ALL.len());
        assert_eq!((width, height), (480.0, 320.0));
        assert_eq!(card_rect(WidgetKind::Photos).right() + PAD, width);
        assert_eq!(card_rect(WidgetKind::Photos).bottom() + BOTTOM_PAD, height);
        for kind in WidgetKind::ALL {
            let r = card_rect(kind);
            assert_eq!(hit_gallery(r.x + 10.0, r.y + 10.0), GalleryHit::Card(kind));
        }
        assert_eq!(hit_gallery(5.0, 40.0), GalleryHit::Panel);
    }

    #[test]
    fn panel_grows_by_rows_for_more_widgets() {
        let (w1, h1) = panel_size(3);
        let (w2, h2) = panel_size(4);
        let (_w3, h3) = panel_size(7);
        assert_eq!(w1, w2);
        assert!(h2 > h1);
        assert!(h3 > h2);
    }

    #[test]
    fn done_button_hit_and_outside() {
        let done = done_rect();
        assert_eq!(hit_gallery(done.x + 4.0, done.y + 4.0), GalleryHit::Close);
        assert_eq!(hit_gallery(-1.0, 20.0), GalleryHit::Outside);
        let (width, height) = panel_size(WidgetKind::ALL.len());
        assert_eq!(hit_gallery(width + 5.0, 20.0), GalleryHit::Outside);
        assert_eq!(hit_gallery(20.0, height + 5.0), GalleryHit::Outside);
    }
}
