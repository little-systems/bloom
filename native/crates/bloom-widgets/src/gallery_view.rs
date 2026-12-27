//! Native widget gallery painter and hit geometry. The gallery lives on the widget host's own
//! raised surface, so cards can be dragged straight onto the desktop without cross-window DnD.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::calendar::{format_clock, LocalTime, MONTHS, WEEKDAYS_SHORT_SUN0};
use crate::geometry::Rect;
use crate::gfx::Gfx;
use crate::layout::WidgetKind;
use crate::paint::{
    calendar_icon, chevron, close_icon, fill_circle, fill_round, line, stroke_round, text, Align,
    Color, WHITE,
};
use crate::settings::WidgetSettings;
use crate::theme::Palette;

pub const WIDTH: f32 = 336.0;
pub const HEIGHT: f32 = 218.0;
pub const CARD_W: f32 = 144.0;
pub const CARD_H: f32 = 134.0;
pub const CARD_Y: f32 = 68.0;
pub const CARD_GAP: f32 = 12.0;
pub const GHOST_W: f32 = 132.0;
pub const GHOST_H: f32 = 88.0;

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
    };
    Rect::new(PAD + index * (CARD_W + CARD_GAP), CARD_Y, CARD_W, CARD_H)
}

const PAD: f32 = 18.0;

fn close_rect() -> Rect {
    Rect::new(WIDTH - 34.0, 10.0, 24.0, 24.0)
}

pub fn hit_gallery(x: f32, y: f32) -> GalleryHit {
    if x < 0.0 || y < 0.0 || x >= WIDTH || y >= HEIGHT {
        return GalleryHit::Outside;
    }
    if close_rect().contains(x, y) {
        return GalleryHit::Close;
    }
    for kind in WidgetKind::ALL {
        if card_rect(kind).contains(x, y) {
            return GalleryHit::Card(kind);
        }
    }
    GalleryHit::Panel
}

#[allow(clippy::too_many_arguments)]
pub fn paint_gallery(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    now: &LocalTime,
    settings: &WidgetSettings,
    hovered: Option<WidgetKind>,
    close_hover: bool,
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
        16.0,
        600,
        palette.ink(0.96),
        Align::Left,
    );
    text(
        dc,
        dw,
        "Drag a widget onto the desktop",
        PAD,
        37.0,
        270.0,
        16.0,
        10.5,
        500,
        palette.ink(0.58),
        Align::Left,
    );

    let close = close_rect();
    if close_hover {
        fill_circle(
            dc,
            close.x + close.w / 2.0,
            close.y + close.h / 2.0,
            12.0,
            palette.ink(0.14),
        );
    }
    close_icon(
        dc,
        gfx,
        close.x + close.w / 2.0,
        close.y + close.h / 2.0,
        9.0,
        1.8,
        palette.ink(if close_hover { 0.95 } else { 0.62 }),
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
            palette.ink(if is_hovered { 0.115 } else { 0.055 }),
        );
        stroke_round(
            dc,
            r.x,
            r.y,
            r.w,
            r.h,
            14.0,
            1.0,
            if is_hovered {
                palette.accent.fade(0.75)
            } else {
                palette.ink(0.11)
            },
        );
        line(
            dc,
            gfx,
            r.x + 14.0,
            r.y + 94.0,
            r.x + r.w - 14.0,
            r.y + 94.0,
            1.0,
            palette.ink(0.09),
        );
        let label = match kind {
            WidgetKind::Clock => "Clock",
            WidgetKind::Calendar => "Calendar",
        };
        text(
            dc,
            dw,
            label,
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
                    30.0,
                    600,
                    palette.ink(0.96),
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
                    palette.ink(0.56),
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
                    palette.ink(0.62),
                    Align::Center,
                );
            }
        }
    }
}

/// Paints the drag ghost (132 x 88 DIPs). It intentionally uses a solid dark surface so it stays
/// readable while floating over any application or wallpaper.
pub fn paint_ghost(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    kind: WidgetKind,
    now: &LocalTime,
    settings: &WidgetSettings,
) {
    let accent = Palette::from_settings(settings).accent;
    fill_round(
        dc,
        0.0,
        0.0,
        GHOST_W,
        GHOST_H,
        18.0,
        Color::rgb(0.055, 0.06, 0.085).fade(0.96),
    );
    stroke_round(dc, 0.0, 0.0, GHOST_W, GHOST_H, 18.0, 1.5, accent.fade(0.85));
    let label = match kind {
        WidgetKind::Clock => "Clock",
        WidgetKind::Calendar => "Calendar",
    };
    text(
        dc,
        dw,
        label,
        14.0,
        60.0,
        GHOST_W - 28.0,
        20.0,
        10.5,
        600,
        WHITE.fade(0.86),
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
                28.0,
                600,
                WHITE.fade(0.98),
                Align::Left,
            );
        }
        WidgetKind::Calendar => {
            calendar_icon(dc, gfx, 16.0, 20.0, 34.0, 30.0, WHITE.fade(0.92));
            chevron(
                dc,
                gfx,
                GHOST_W - 22.0,
                34.0,
                11.0,
                1.0,
                2.0,
                WHITE.fade(0.6),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_hits_match_card_rects() {
        let clock = card_rect(WidgetKind::Clock);
        assert_eq!(
            hit_gallery(clock.x + 10.0, clock.y + 10.0),
            GalleryHit::Card(WidgetKind::Clock)
        );
        let cal = card_rect(WidgetKind::Calendar);
        assert_eq!(
            hit_gallery(cal.x + cal.w - 2.0, cal.y + cal.h - 2.0),
            GalleryHit::Card(WidgetKind::Calendar)
        );
        assert_eq!(hit_gallery(5.0, 5.0), GalleryHit::Panel);
        assert_eq!(hit_gallery(WIDTH - 22.0, 22.0), GalleryHit::Close);
        assert_eq!(hit_gallery(-1.0, 20.0), GalleryHit::Outside);
        assert_eq!(hit_gallery(WIDTH + 5.0, 20.0), GalleryHit::Outside);
    }
}
