//! Native widget library painter and hit geometry: a flat Bloom-styled bottom drawer shown in
//! desktop edit mode, where cards can be dragged straight onto the grid.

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

pub const WIDTH: f32 = 960.0;
pub const HEIGHT: f32 = 218.0;
pub const CARD_W: f32 = 144.0;
pub const CARD_H: f32 = 134.0;
pub const CARD_Y: f32 = 68.0;
pub const CARD_GAP: f32 = 12.0;
pub const GHOST_W: f32 = 132.0;
pub const GHOST_H: f32 = 88.0;

const PAD: f32 = 18.0;
const DONE_W: f32 = 54.0;
const DONE_H: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalleryHit {
    Card(WidgetKind),
    Close,
    Panel,
    Outside,
}

pub fn card_rect(kind: WidgetKind) -> Rect {
    let index = match kind {
        WidgetKind::Clock => 0.0,
        WidgetKind::Calendar => 1.0,
        WidgetKind::Battery => 2.0,
        WidgetKind::Weather => 3.0,
        WidgetKind::NowPlaying => 4.0,
        WidgetKind::Photos => 5.0,
    };
    Rect::new(PAD + index * (CARD_W + CARD_GAP), CARD_Y, CARD_W, CARD_H)
}

fn done_rect() -> Rect {
    Rect::new(WIDTH - PAD - DONE_W, 12.0, DONE_W, DONE_H)
}

pub fn hit_gallery(x: f32, y: f32) -> GalleryHit {
    if x < 0.0 || y < 0.0 || x >= WIDTH || y >= HEIGHT {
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
    text(
        dc,
        dw,
        "Widgets",
        PAD,
        12.0,
        220.0,
        24.0,
        15.0,
        600,
        palette.ink(0.95),
        Align::Left,
    );
    text(
        dc,
        dw,
        "Drag a card out · right-click resizes · hover a widget to remove",
        PAD,
        36.0,
        380.0,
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
        palette.ink(if done_hover { 0.14 } else { 0.08 }),
    );
    stroke_round(
        dc,
        done.x,
        done.y,
        done.w,
        done.h,
        12.0,
        1.0,
        palette.ink(0.10),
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
            12.0,
            palette.ink(if is_hovered { 0.09 } else { 0.045 }),
        );
        stroke_round(
            dc,
            r.x,
            r.y,
            r.w,
            r.h,
            12.0,
            1.0,
            palette.ink(if is_hovered { 0.20 } else { 0.08 }),
        );
        line(
            dc,
            gfx,
            r.x + 14.0,
            r.y + 94.0,
            r.x + r.w - 14.0,
            r.y + 94.0,
            1.0,
            palette.ink(0.08),
        );
        text(
            dc,
            dw,
            kind_label(kind),
            r.x + 14.0,
            r.y + 99.0,
            r.w - 28.0,
            26.0,
            11.5,
            600,
            palette.ink(0.92),
            Align::Left,
        );
        match kind {
            WidgetKind::Clock => {
                let time = format_clock(now.hour, now.minute, settings.time24h);
                text(
                    dc,
                    dw,
                    &time,
                    r.x + 12.0,
                    r.y + 17.0,
                    r.w - 24.0,
                    46.0,
                    28.0,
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
                    r.y + 62.0,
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
                    r.x + r.w / 2.0 - 16.0,
                    r.y + 24.0,
                    32.0,
                    28.0,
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
                    r.y + 61.0,
                    r.w - 16.0,
                    20.0,
                    10.0,
                    500,
                    palette.muted(),
                    Align::Center,
                );
            }
            WidgetKind::Battery => {
                let (cx, cy) = (r.x + r.w / 2.0, r.y + 45.0);
                crate::battery_view::paint_ring(dc, gfx, cx, cy, 26.0, 5.0, Some(0.85), palette);
                text(
                    dc,
                    dw,
                    "85%",
                    cx - 34.0,
                    cy - 15.0,
                    68.0,
                    30.0,
                    15.0,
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
                    r.x + 12.0,
                    r.y + 14.0,
                    r.w - 24.0,
                    48.0,
                    28.0,
                    600,
                    palette.ink(0.95),
                    Align::Center,
                );
                text(
                    dc,
                    dw,
                    "Partly Cloudy",
                    r.x + 8.0,
                    r.y + 62.0,
                    r.w - 16.0,
                    20.0,
                    9.5,
                    500,
                    palette.muted(),
                    Align::Center,
                );
            }
            WidgetKind::NowPlaying => {
                paint_disc_icon(dc, gfx, r.x + r.w / 2.0, r.y + 40.0, 21.0, palette);
                fill_round(
                    dc,
                    r.x + 38.0,
                    r.y + 68.0,
                    68.0,
                    6.0,
                    3.0,
                    palette.ink(0.22),
                );
                fill_round(
                    dc,
                    r.x + 50.0,
                    r.y + 79.0,
                    44.0,
                    5.0,
                    2.5,
                    palette.ink(0.11),
                );
            }
            WidgetKind::Photos => {
                paint_photo_icon(dc, gfx, r.x + r.w / 2.0, r.y + 42.0, 54.0, 42.0, palette);
                text(
                    dc,
                    dw,
                    "Your Pictures",
                    r.x + 8.0,
                    r.y + 68.0,
                    r.w - 16.0,
                    16.0,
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
                14.0,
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
    fn gallery_fits_six_cards_and_hits_them() {
        assert_eq!(card_rect(WidgetKind::Photos).right() + PAD, WIDTH);
        for kind in WidgetKind::ALL {
            let r = card_rect(kind);
            assert_eq!(hit_gallery(r.x + 10.0, r.y + 10.0), GalleryHit::Card(kind));
        }
        assert_eq!(hit_gallery(5.0, 40.0), GalleryHit::Panel);
    }

    #[test]
    fn done_button_hit_and_outside() {
        let done = done_rect();
        assert_eq!(hit_gallery(done.x + 4.0, done.y + 4.0), GalleryHit::Close);
        assert_eq!(hit_gallery(-1.0, 20.0), GalleryHit::Outside);
        assert_eq!(hit_gallery(WIDTH + 5.0, 20.0), GalleryHit::Outside);
    }
}
