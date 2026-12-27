//! Native widget library painter and hit geometry: a flat Bloom-styled bottom drawer shown in
//! desktop edit mode, where cards can be dragged straight onto the grid.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::calendar::{format_clock, LocalTime, MONTHS, WEEKDAYS_SHORT_SUN0};
use crate::geometry::Rect;
use crate::gfx::Gfx;
use crate::layout::WidgetKind;
use crate::paint::{calendar_icon, chevron, fill_round, line, stroke_round, text, Align};
use crate::settings::WidgetSettings;
use crate::theme::Palette;

pub const WIDTH: f32 = 492.0;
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
    }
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
        "Drag widgets onto the desktop, then click Done",
        PAD,
        36.0,
        360.0,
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
                text(
                    dc,
                    dw,
                    "85%",
                    r.x + 12.0,
                    r.y + 17.0,
                    r.w - 24.0,
                    46.0,
                    28.0,
                    600,
                    palette.ink(0.95),
                    Align::Center,
                );
                let bar_x = r.x + 44.0;
                let bar_y = r.y + 76.0;
                fill_round(dc, bar_x, bar_y, 56.0, 5.0, 2.5, palette.ink(0.14));
                fill_round(dc, bar_x, bar_y, 47.6, 5.0, 2.5, palette.ink(0.86));
                text(
                    dc,
                    dw,
                    "On battery",
                    r.x + 8.0,
                    r.y + 58.0,
                    r.w - 16.0,
                    18.0,
                    9.5,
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_fits_three_cards_and_hits_them() {
        assert_eq!(card_rect(WidgetKind::Battery).right() + PAD, WIDTH);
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
