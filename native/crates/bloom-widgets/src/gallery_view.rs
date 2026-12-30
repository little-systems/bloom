//! Native widget library painter and hit geometry.
//!
//! Styled like Bloom's Add App popup: a flat theme-coloured card (same background token as the
//! widgets and dock) attached directly to the top of the dock, with rounded top corners and a
//! square bottom edge that meets the dock. No backdrop blur or gradients.
//!
//! Cards, labels and previews are driven by [`crate::registry`] so new and future plugin widgets
//! appear here automatically.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::calendar::{format_clock, LocalTime, MONTHS, WEEKDAYS_SHORT_SUN0};
use crate::geometry::Rect;
use crate::gfx::Gfx;
use crate::layout::WidgetKind;
use crate::paint::{
    calendar_icon, chevron, fill_circle, fill_round, line, stroke_ring, stroke_round, text, Align,
};
use crate::registry::{self, PreviewCtx};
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
    panel_size(registry::all().len())
}

pub fn card_rect(kind: WidgetKind) -> Rect {
    let index = registry::all()
        .iter()
        .position(|descriptor| descriptor.kind == kind)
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
    for descriptor in registry::all() {
        if card_rect(descriptor.kind).contains(x, y) {
            return GalleryHit::Card(descriptor.kind);
        }
    }
    GalleryHit::Panel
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

fn paint_plus(dc: &ID2D1DeviceContext, gfx: &Gfx, cx: f32, cy: f32, radius: f32, palette: Palette) {
    fill_circle(dc, cx, cy, radius, palette.ink(0.07));
    let p = radius * 0.42;
    line(dc, gfx, cx - p, cy, cx + p, cy, 1.7, palette.ink(0.80));
    line(dc, gfx, cx, cy - p, cx, cy + p, 1.7, palette.ink(0.80));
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

    for descriptor in registry::all() {
        let kind = descriptor.kind;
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
            descriptor.name,
            r.x + 8.0,
            r.y + CARD_H - 32.0,
            r.w - 16.0,
            22.0,
            11.0,
            600,
            palette.ink(0.92),
            Align::Center,
        );
        let preview = PreviewCtx {
            dc,
            dw,
            gfx,
            rect: r,
            is_ghost: false,
            now,
            settings,
            palette,
        };
        (descriptor.preview)(&preview);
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
    let descriptor = registry::manifest(kind);
    fill_round(dc, 0.0, 0.0, GHOST_W, GHOST_H, 16.0, palette.bg.fade(0.96));
    stroke_round(dc, 0.0, 0.0, GHOST_W, GHOST_H, 16.0, 1.0, palette.ink(0.20));
    text(
        dc,
        dw,
        descriptor.name,
        14.0,
        60.0,
        GHOST_W - 28.0,
        20.0,
        10.5,
        500,
        palette.ink(0.62),
        Align::Left,
    );
    let ctx = PreviewCtx {
        dc,
        dw,
        gfx,
        rect: Rect::new(0.0, 0.0, GHOST_W, GHOST_H),
        is_ghost: true,
        now,
        settings,
        palette,
    };
    (descriptor.ghost)(&ctx);
}

// ── Gallery card previews and drag ghosts (one pair per registered widget) ───────────────────

pub fn preview_clock(ctx: &PreviewCtx) {
    let r = ctx.rect;
    let palette = ctx.palette;
    let time = format_clock(ctx.now.hour, ctx.now.minute, ctx.settings.time24h);
    text(
        ctx.dc,
        ctx.dw,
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
        WEEKDAYS_SHORT_SUN0[ctx.now.weekday as usize % 7],
        MONTHS[(ctx.now.month.clamp(1, 12) - 1) as usize],
        ctx.now.day
    );
    text(
        ctx.dc,
        ctx.dw,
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

pub fn ghost_clock(ctx: &PreviewCtx) {
    let r = ctx.rect;
    let time = format_clock(ctx.now.hour, ctx.now.minute, ctx.settings.time24h);
    text(
        ctx.dc,
        ctx.dw,
        &time,
        14.0,
        14.0,
        r.w - 28.0,
        42.0,
        26.0,
        600,
        ctx.palette.ink(0.95),
        Align::Left,
    );
}

pub fn preview_calendar(ctx: &PreviewCtx) {
    let r = ctx.rect;
    let palette = ctx.palette;
    let cx = r.x + r.w / 2.0;
    calendar_icon(
        ctx.dc,
        ctx.gfx,
        cx - 17.0,
        r.y + 18.0,
        34.0,
        30.0,
        palette.ink(0.88),
    );
    let month = format!(
        "{} {}",
        MONTHS[(ctx.now.month.clamp(1, 12) - 1) as usize],
        ctx.now.year
    );
    text(
        ctx.dc,
        ctx.dw,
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

pub fn ghost_calendar(ctx: &PreviewCtx) {
    let r = ctx.rect;
    calendar_icon(
        ctx.dc,
        ctx.gfx,
        16.0,
        20.0,
        34.0,
        30.0,
        ctx.palette.ink(0.90),
    );
    chevron(
        ctx.dc,
        ctx.gfx,
        r.w - 22.0,
        34.0,
        10.0,
        1.0,
        1.9,
        ctx.palette.ink(0.55),
    );
}

pub fn preview_battery(ctx: &PreviewCtx) {
    let r = ctx.rect;
    let palette = ctx.palette;
    let cx = r.x + r.w / 2.0;
    let cy = r.y + 38.0;
    crate::battery_view::paint_ring(ctx.dc, ctx.gfx, cx, cy, 23.0, 5.0, Some(0.85), palette);
    text(
        ctx.dc,
        ctx.dw,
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

pub fn ghost_battery(ctx: &PreviewCtx) {
    text(
        ctx.dc,
        ctx.dw,
        "85%",
        14.0,
        16.0,
        ctx.rect.w - 28.0,
        40.0,
        26.0,
        600,
        ctx.palette.ink(0.95),
        Align::Left,
    );
}

pub fn preview_weather(ctx: &PreviewCtx) {
    let r = ctx.rect;
    let palette = ctx.palette;
    text(
        ctx.dc,
        ctx.dw,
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
        ctx.dc,
        ctx.dw,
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

pub fn ghost_weather(ctx: &PreviewCtx) {
    text(
        ctx.dc,
        ctx.dw,
        "18°",
        14.0,
        16.0,
        ctx.rect.w - 28.0,
        42.0,
        26.0,
        600,
        ctx.palette.ink(0.95),
        Align::Left,
    );
}

pub fn preview_now_playing(ctx: &PreviewCtx) {
    let r = ctx.rect;
    let cx = r.x + r.w / 2.0;
    let palette = ctx.palette;
    paint_disc_icon(ctx.dc, ctx.gfx, cx, r.y + 34.0, 19.0, palette);
    fill_round(
        ctx.dc,
        cx - 32.0,
        r.y + 58.0,
        64.0,
        5.0,
        2.5,
        palette.ink(0.22),
    );
    fill_round(
        ctx.dc,
        cx - 21.0,
        r.y + 68.0,
        42.0,
        5.0,
        2.5,
        palette.ink(0.11),
    );
}

pub fn ghost_now_playing(ctx: &PreviewCtx) {
    paint_disc_icon(ctx.dc, ctx.gfx, 30.0, 32.0, 16.0, ctx.palette);
}

pub fn preview_photos(ctx: &PreviewCtx) {
    let r = ctx.rect;
    let cx = r.x + r.w / 2.0;
    let palette = ctx.palette;
    paint_photo_icon(ctx.dc, ctx.gfx, cx, r.y + 33.0, 50.0, 38.0, palette);
    text(
        ctx.dc,
        ctx.dw,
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

pub fn ghost_photos(ctx: &PreviewCtx) {
    paint_photo_icon(ctx.dc, ctx.gfx, 34.0, 32.0, 38.0, 30.0, ctx.palette);
}

/// Mini checklist shared by the To-Do card preview and ghost.
fn paint_todo_preview(ctx: &PreviewCtx, x: f32, y: f32, width: f32, rows: &[(bool, f32)]) {
    let palette = ctx.palette;
    let cx = x + width - 9.0;
    paint_plus(ctx.dc, ctx.gfx, cx, y + 0.0, 5.5, palette);
    for (index, (done, bar)) in rows.iter().enumerate() {
        let row_y = y + 16.0 + index as f32 * 13.0;
        let bx = x;
        if *done {
            fill_round(ctx.dc, bx, row_y - 3.5, 7.0, 7.0, 2.0, palette.ink(0.76));
        } else {
            stroke_round(
                ctx.dc,
                bx,
                row_y - 3.5,
                7.0,
                7.0,
                2.0,
                1.1,
                palette.ink(0.34),
            );
        }
        fill_round(
            ctx.dc,
            bx + 11.0,
            row_y - 1.6,
            bar.min(width - 22.0),
            3.2,
            1.6,
            palette.ink(if *done { 0.24 } else { 0.55 }),
        );
    }
}

pub fn preview_todo(ctx: &PreviewCtx) {
    let r = ctx.rect;
    let palette = ctx.palette;
    text(
        ctx.dc,
        ctx.dw,
        "To-Do",
        r.x + 16.0,
        r.y + 8.0,
        r.w - 48.0,
        18.0,
        10.5,
        600,
        palette.ink(0.86),
        Align::Left,
    );
    paint_todo_preview(
        ctx,
        r.x + 17.0,
        r.y + 21.0,
        r.w - 34.0,
        &[(true, 52.0), (false, 66.0), (false, 44.0)],
    );
}

pub fn ghost_todo(ctx: &PreviewCtx) {
    paint_todo_preview(ctx, 16.0, 19.0, 72.0, &[(true, 44.0), (false, 52.0)]);
}

pub fn preview_notes(ctx: &PreviewCtx) {
    let r = ctx.rect;
    let palette = ctx.palette;
    let sheet = Rect::new(r.x + 16.0, r.y + 10.0, r.w - 32.0, 66.0);
    fill_round(
        ctx.dc,
        sheet.x,
        sheet.y,
        sheet.w,
        sheet.h,
        10.0,
        crate::notes_view::sheet_fill(palette),
    );
    stroke_round(
        ctx.dc,
        sheet.x,
        sheet.y,
        sheet.w,
        sheet.h,
        10.0,
        1.0,
        crate::notes_view::sheet_border(palette),
    );
    for (index, fraction) in [0.72_f32, 0.52, 0.64].into_iter().enumerate() {
        fill_round(
            ctx.dc,
            sheet.x + 11.0,
            sheet.y + 15.0 + index as f32 * 12.0,
            (sheet.w - 22.0) * fraction,
            4.0,
            2.0,
            palette.ink(0.50 - index as f32 * 0.06),
        );
    }
}

pub fn ghost_notes(ctx: &PreviewCtx) {
    let palette = ctx.palette;
    let sheet = Rect::new(14.0, 10.0, 100.0, 42.0);
    fill_round(
        ctx.dc,
        sheet.x,
        sheet.y,
        sheet.w,
        sheet.h,
        9.0,
        crate::notes_view::sheet_fill(palette),
    );
    stroke_round(
        ctx.dc,
        sheet.x,
        sheet.y,
        sheet.w,
        sheet.h,
        9.0,
        1.0,
        crate::notes_view::sheet_border(palette),
    );
    for (index, fraction) in [0.68_f32, 0.46].into_iter().enumerate() {
        fill_round(
            ctx.dc,
            sheet.x + 9.0,
            sheet.y + 11.0 + index as f32 * 11.0,
            (sheet.w - 18.0) * fraction,
            3.6,
            1.8,
            palette.ink(0.50),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_fits_cards_in_three_columns_and_hits_them() {
        let (width, height) = panel_size(registry::all().len());
        assert_eq!((width, height), (480.0, 448.0));
        for descriptor in registry::all() {
            let r = card_rect(descriptor.kind);
            assert!(r.right() <= width - PAD + 0.01);
            assert!(r.bottom() <= height - BOTTOM_PAD + 0.01);
            assert_eq!(
                hit_gallery(r.x + 10.0, r.y + 10.0),
                GalleryHit::Card(descriptor.kind)
            );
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
        let (width, height) = panel_size(registry::all().len());
        assert_eq!(hit_gallery(width + 5.0, 20.0), GalleryHit::Outside);
        assert_eq!(hit_gallery(20.0, height + 5.0), GalleryHit::Outside);
    }
}
