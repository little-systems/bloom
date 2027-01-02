//! Native widget library painter and hit geometry.
//!
//! Styled like Bloom's Add App popup: a flat theme-coloured card (same background token as the
//! widgets and dock). When the dock is at least as wide as the panel it attaches directly to the
//! dock with rounded top corners and a square bottom edge; when the dock is narrower the panel
//! floats above it with all four corners rounded and a small gap, without shrinking its width. No
//! backdrop blur or gradients.
//!
//! Items and previews are driven by [`crate::registry`] so new and future plugin widgets appear
//! here automatically. Each preview is rendered by the widget's real painter with neutral sample
//! data (never the user's current media, weather, photos or notes), so it stays private while
//! matching exactly what the widget looks like on the desktop.

use std::mem::ManuallyDrop;

use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1Geometry, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_LAYER_OPTIONS1_NONE,
    D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows_numerics::Matrix3x2;

use crate::battery_view::BatteryInfo;
use crate::calendar::LocalTime;
use crate::geometry::{widget_size_dip, Rect};
use crate::gfx::Gfx;
use crate::layout::{WidgetKind, WidgetSize};
use crate::media::MediaData;
use crate::media_view::MediaInteraction;
use crate::paint::{fill_round, stroke_round, text, Align};
use crate::registry::{self, PreviewCtx, WidgetPaintCtx};
use crate::settings::{WeatherData, WidgetSettings};
use crate::theme::Palette;

/// Five square-preview columns; a tile widget spans two columns so it stays the same preview
/// height as a square widget (masonry-style library grid).
pub const COLUMNS: usize = 5;
pub const PAD: f32 = 20.0;
/// One column width; a square preview fills it at `PREVIEW_H` tall.
pub const COL_W: f32 = 120.0;
pub const PREVIEW_H: f32 = 120.0;
pub const CARD_H: f32 = 142.0;
pub const CARD_GAP: f32 = 16.0;
pub const CARD_Y: f32 = 54.0;
pub const PANEL_RADIUS: f32 = 18.0;
pub const GHOST_W: f32 = 132.0;
pub const GHOST_H: f32 = 88.0;
const BOTTOM_PAD: f32 = 18.0;
const DONE_W: f32 = 52.0;
const DONE_H: f32 = 24.0;
/// Gap above the dock when the panel is wider than the dock and floats as its own card.
pub const FLOATING_DOCK_GAP_DIP: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalleryHit {
    Card(WidgetKind),
    Close,
    Panel,
    Outside,
}

/// Places every registered widget left-to-right on full rows. Square widgets take one column;
/// tiles take two columns plus the inter-column gap, keeping every preview the same height while
/// tiles stay true to their wide desktop footprint.
fn item_layout() -> Vec<(WidgetKind, Rect)> {
    let mut items = Vec::with_capacity(registry::all().len());
    let mut col = 0usize;
    let mut row = 0usize;
    for descriptor in registry::all() {
        let span = if descriptor.default_size == WidgetSize::Tile {
            2
        } else {
            1
        };
        if col + span > COLUMNS {
            col = 0;
            row += 1;
        }
        let x = PAD + col as f32 * (COL_W + CARD_GAP);
        let y = CARD_Y + row as f32 * (CARD_H + CARD_GAP);
        let w = span as f32 * COL_W + (span.saturating_sub(1)) as f32 * CARD_GAP;
        items.push((descriptor.kind, Rect::new(x, y, w, CARD_H)));
        col += span;
    }
    items
}

/// Panel size in DIPs for the current registry; height follows the packed rows.
pub fn panel_size() -> (f32, f32) {
    let items = item_layout();
    let bottom = items
        .iter()
        .map(|(_, rect)| rect.bottom())
        .fold(CARD_Y + CARD_H, f32::max);
    let width = PAD * 2.0 + COLUMNS as f32 * COL_W + (COLUMNS.saturating_sub(1)) as f32 * CARD_GAP;
    (width, bottom + BOTTOM_PAD)
}

fn library_size() -> (f32, f32) {
    panel_size()
}

/// True when the dock is narrower than the library panel. The panel then floats with rounded
/// bottom corners and a small gap instead of ending in unattached square edges beyond the dock.
/// `None` (dock width not reported, e.g. a standalone host) keeps the attached layout.
pub fn overhangs_dock(dock_width_dip: Option<f32>) -> bool {
    dock_width_dip.is_some_and(|dock| dock + 0.5 < panel_size().0)
}

pub fn card_rect(kind: WidgetKind) -> Rect {
    item_layout()
        .into_iter()
        .find(|(candidate, _)| *candidate == kind)
        .map(|(_, rect)| rect)
        .unwrap_or_default()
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

/// Runs `draw` clipped to a rounded rectangle, falling back to unclipped drawing if the D2D
/// factory or layer cannot be created.
fn with_rounded_clip(dc: &ID2D1DeviceContext, rect: Rect, radius: f32, draw: impl FnOnce()) {
    unsafe {
        let Ok(factory) = dc.GetFactory() else {
            draw();
            return;
        };
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x,
                top: rect.y,
                right: rect.right(),
                bottom: rect.bottom(),
            },
            radiusX: radius,
            radiusY: radius,
        };
        let Ok(geometry) = factory.CreateRoundedRectangleGeometry(&rounded) else {
            draw();
            return;
        };
        let Ok(mask) = geometry.cast::<ID2D1Geometry>() else {
            draw();
            return;
        };
        let Ok(layer) = dc.CreateLayer(None) else {
            draw();
            return;
        };
        let params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: rounded.rect,
            geometricMask: ManuallyDrop::new(Some(mask)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2 {
                M11: 1.0,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: 0.0,
                M32: 0.0,
            },
            opacity: 1.0,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        dc.PushLayer(&params, &layer);
        draw();
        dc.PopLayer();
    }
}

/// Paints the widget's actual painter as a miniature card inside the preview/ghost area.
fn paint_widget_thumbnail(ctx: &PreviewCtx, kind: WidgetKind) {
    let descriptor = registry::manifest(kind);
    let size = descriptor.default_size;
    let (dip_w, dip_h) = widget_size_dip(kind, size);
    let (avail_x, avail_y, avail_w, avail_h) = if ctx.is_ghost {
        (ctx.rect.x + 14.0, 8.0, ctx.rect.w - 28.0, 46.0)
    } else {
        let r = ctx.rect;
        // Preview fills the item above the caption: square items are COL_W×PREVIEW_H, tiles span
        // two columns and fit their 344×164 ratio within the same height.
        (r.x, r.y, r.w, PREVIEW_H)
    };
    let scale = (avail_w / dip_w).min(avail_h / dip_h);
    let pw = dip_w * scale;
    let ph = dip_h * scale;
    let px = avail_x + (avail_w - pw) / 2.0;
    let py = avail_y + (avail_h - ph) / 2.0;
    let radius = 22.0 * scale;
    let palette = ctx.palette;
    fill_round(
        ctx.dc,
        px,
        py,
        pw,
        ph,
        radius,
        palette.bg.fade(palette.opacity),
    );
    stroke_round(ctx.dc, px, py, pw, ph, radius, 1.0, palette.border);

    let clip_rect = Rect::new(px, py, pw, ph);
    with_rounded_clip(ctx.dc, clip_rect, radius, || unsafe {
        let (design_w, design_h) = match size {
            WidgetSize::Square => (200.0, 200.0),
            WidgetSize::Tile => (412.0, 200.0),
        };
        let sx = pw / design_w;
        let sy = ph / design_h;
        let mut base = Matrix3x2::default();
        ctx.dc.GetTransform(&mut base);
        let transform = Matrix3x2 {
            M11: base.M11 * sx,
            M12: base.M12,
            M21: base.M21,
            M22: base.M22 * sy,
            M31: base.M31 + base.M11 * px + base.M21 * py,
            M32: base.M32 + base.M12 * px + base.M22 * py,
        };
        ctx.dc.SetTransform(&transform);
        let interaction = MediaInteraction::default();

        // Neutral sample data only: previews never read the user's media, weather location,
        // photos or personal notes/tasks.
        let mut preview_settings = ctx.settings.clone();
        preview_settings.weather = WeatherData {
            temperature: Some(if preview_settings.weather.unit_fahrenheit {
                64.0
            } else {
                18.0
            }),
            unit_fahrenheit: preview_settings.weather.unit_fahrenheit,
            condition: "weather.conditions.partlyCloudy".to_string(),
            city: String::new(),
        };
        let battery = BatteryInfo {
            percent: Some(85),
            charging: false,
            plugged_in: false,
        };
        let media = MediaData {
            title: preview_settings.strings.sample_track_title.clone(),
            artist: "Bloom".to_string(),
            playing: true,
            has_media: true,
            ..Default::default()
        };
        let visualizer = [0.45, 0.78, 0.32, 0.68, 0.5];
        let todo_state = serde_json::json!({
            "items": [
                { "text": preview_settings.strings.sample_todo_1, "done": true },
                { "text": preview_settings.strings.sample_todo_2, "done": false },
                { "text": preview_settings.strings.sample_todo_3, "done": false }
            ]
        });
        let notes_state = serde_json::json!({ "text": preview_settings.strings.sample_note });
        let null_state = serde_json::Value::Null;
        let state = match kind {
            WidgetKind::Todo => &todo_state,
            WidgetKind::Notes => &notes_state,
            _ => &null_state,
        };
        let paint_ctx = WidgetPaintCtx {
            dc: ctx.dc,
            dw: ctx.dw,
            gfx: ctx.gfx,
            size,
            settings: &preview_settings,
            now: ctx.now,
            hover: None,
            year: ctx.now.year,
            month: ctx.now.month,
            battery,
            battery_devices: &[],
            media: &media,
            media_image: None,
            media_image_cover: false,
            visualizer: &visualizer,
            volume: 0.6,
            media_interaction: &interaction,
            photo: None,
            photo_focus: [0.5, 0.5],
            photo_zoom: 1.0,
            clock_flip: None,
            state,
            edit: None,
        };
        (descriptor.paint)(&paint_ctx);
        ctx.dc.SetTransform(&base);
    });
    // Redraw the border above the clipped content so Photos (which fills the canvas) keeps a rim.
    stroke_round(ctx.dc, px, py, pw, ph, radius, 1.0, palette.border);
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
    floating_over_dock: bool,
) {
    let palette = Palette::from_settings(settings);
    let (width, height) = library_size();

    if floating_over_dock {
        // The dock is narrower than the library: end as a floating card with all four corners
        // rounded so the panel's bottom edge never sticks out past the dock with square corners.
        fill_round(
            dc,
            0.0,
            0.0,
            width,
            height,
            PANEL_RADIUS,
            palette.bg.fade(palette.opacity),
        );
        stroke_round(
            dc,
            0.0,
            0.0,
            width,
            height,
            PANEL_RADIUS,
            1.0,
            palette.border,
        );
    } else {
        // Flat surface matching the widget cards and dock (no blur/gradient). The rounded
        // rectangle extends below the painted layer so the bottom corners are clipped square
        // where the panel meets the top of the dock, just like the Add App popup.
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
    }

    text(
        dc,
        dw,
        &settings.strings.gallery_title,
        PAD,
        11.0,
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
        &settings.strings.gallery_hint,
        PAD,
        31.0,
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
        palette.ink(if done_hover { 0.14 } else { 0.07 }),
    );
    text(
        dc,
        dw,
        &settings.strings.done,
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
        if is_hovered {
            // Only a soft hover backdrop: the thumbnail is the item, with just its caption below.
            fill_round(
                dc,
                r.x - 4.0,
                r.y - 4.0,
                r.w + 8.0,
                r.h + 8.0,
                15.0,
                palette.ink(0.07),
            );
        }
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
        paint_widget_thumbnail(&preview, kind);
        text(
            dc,
            dw,
            settings
                .strings
                .widget_name(descriptor.kind, descriptor.name),
            r.x + 2.0,
            r.y + PREVIEW_H + 2.0,
            r.w - 4.0,
            18.0,
            11.0,
            500,
            palette.ink(if is_hovered { 0.96 } else { 0.82 }),
            Align::Center,
        );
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
        settings
            .strings
            .widget_name(descriptor.kind, descriptor.name),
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
    paint_widget_thumbnail(&ctx, kind);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masonry_grid_spans_tiles_two_columns_and_hits_them() {
        let (width, height) = panel_size();
        assert_eq!((width, height), (704.0, 372.0));
        let clock = card_rect(WidgetKind::Clock);
        let calendar = card_rect(WidgetKind::Calendar);
        let battery = card_rect(WidgetKind::Battery);
        let weather = card_rect(WidgetKind::Weather);
        assert_eq!(clock.w, COL_W);
        assert_eq!(calendar.w, COL_W * 2.0 + CARD_GAP);
        assert_eq!(calendar.x, clock.right() + CARD_GAP);
        assert_eq!(battery.x, calendar.right() + CARD_GAP);
        assert_eq!(weather.x, battery.right() + CARD_GAP);
        assert_eq!(clock.y, weather.y);
        let now_playing = card_rect(WidgetKind::NowPlaying);
        assert_eq!(now_playing.w, COL_W * 2.0 + CARD_GAP);
        assert_eq!(now_playing.y, clock.y + CARD_H + CARD_GAP);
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
    fn narrower_dock_floats_the_panel_without_shrinking_it() {
        let (panel_width, _) = panel_size();
        assert!(!overhangs_dock(None));
        assert!(!overhangs_dock(Some(panel_width)));
        assert!(overhangs_dock(Some(panel_width - 1.0)));
        assert!(overhangs_dock(Some(0.0)));
    }

    #[test]
    fn done_button_hit_and_outside() {
        let done = done_rect();
        assert_eq!(hit_gallery(done.x + 4.0, done.y + 4.0), GalleryHit::Close);
        assert_eq!(hit_gallery(-1.0, 20.0), GalleryHit::Outside);
        let (width, height) = panel_size();
        assert_eq!(hit_gallery(width + 5.0, 20.0), GalleryHit::Outside);
        assert_eq!(hit_gallery(20.0, height + 5.0), GalleryHit::Outside);
    }
}
