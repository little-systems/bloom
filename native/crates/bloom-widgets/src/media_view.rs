//! Now Playing widget painter: a compact version of Bloom's media player — album art (or source app
//! icon fallback), title/artist, equalizer bars, SF-style transport controls and a progress row.

use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1Geometry, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_NONE,
    D2D1_BITMAP_PROPERTIES1, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LAYER_OPTIONS1_NONE,
    D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::{Matrix3x2, Vector2};

use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::media::{format_time_ms, MediaAction, MediaData};
use crate::paint::{
    fill_circle, fill_round, fill_rounded_polygon, stroke_ring, stroke_round, text, Align,
};
use crate::photo::ImageFrame;
use crate::settings::WidgetSettings;
use crate::theme::Palette;

struct MediaLayout {
    art: (f32, f32, f32, f32),
    art_radius: f32,
    title: (f32, f32, f32, f32),
    title_size: f32,
    artist: (f32, f32, f32, f32),
    artist_size: f32,
    eq: Option<(f32, f32)>,
    controls_y: f32,
    prev_cx: f32,
    play_cx: f32,
    next_cx: f32,
    skip_w: f32,
    play_h: f32,
    progress: Option<(f32, f32, f32)>, // x, y, w
    time_y: f32,
    time_size: f32,
    empty_centered: bool,
}

fn layout_for(size: WidgetSize) -> MediaLayout {
    match size {
        WidgetSize::Square => MediaLayout {
            art: (16.0, 16.0, 66.0, 66.0),
            art_radius: 14.0,
            title: (94.0, 14.0, 90.0, 32.0),
            title_size: 13.0,
            artist: (94.0, 44.0, 90.0, 18.0),
            artist_size: 10.5,
            eq: None,
            controls_y: 110.0,
            prev_cx: 66.0,
            play_cx: 100.0,
            next_cx: 134.0,
            skip_w: 22.0,
            play_h: 18.0,
            progress: Some((16.0, 142.0, 168.0)),
            time_y: 149.0,
            time_size: 9.0,
            empty_centered: true,
        },
        WidgetSize::Tile => MediaLayout {
            art: (24.0, 46.0, 108.0, 108.0),
            art_radius: 18.0,
            title: (152.0, 26.0, 196.0, 34.0),
            title_size: 20.0,
            artist: (152.0, 60.0, 196.0, 20.0),
            artist_size: 12.5,
            eq: Some((355.0, 28.0)),
            controls_y: 108.0,
            prev_cx: 232.0,
            play_cx: 270.0,
            next_cx: 308.0,
            skip_w: 27.0,
            play_h: 22.0,
            progress: Some((152.0, 146.0, 234.0)),
            time_y: 153.0,
            time_size: 9.5,
            empty_centered: false,
        },
    }
}

/// Hit test in widget-local DIPs for the transport buttons.
pub fn hit_media(size: WidgetSize, x: f32, y: f32) -> Option<MediaAction> {
    let l = layout_for(size);
    let hit = |cx: f32| {
        let dx = x - cx;
        let dy = y - l.controls_y;
        dx * dx + dy * dy <= 16.0 * 16.0
    };
    if hit(l.play_cx) {
        Some(MediaAction::PlayPause)
    } else if hit(l.prev_cx) {
        Some(MediaAction::Previous)
    } else if hit(l.next_cx) {
        Some(MediaAction::Next)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_bitmap_in_rounded_box(
    dc: &ID2D1DeviceContext,
    frame: &ImageFrame,
    clip: (f32, f32, f32, f32, f32),
    dest: D2D_RECT_F,
    src: D2D_RECT_F,
) {
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
        colorContext: core::mem::ManuallyDrop::new(None),
    };
    let Ok(bitmap) = dc.CreateBitmap(
        D2D_SIZE_U {
            width: frame.width,
            height: frame.height,
        },
        Some(frame.pixels.as_ptr() as *const core::ffi::c_void),
        frame.width * 4,
        &props,
    ) else {
        return;
    };
    let (x, y, w, h, r) = clip;
    let Ok(factory) = dc.GetFactory() else { return };
    let bounds = D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    let Ok(geometry) = factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
        rect: bounds,
        radiusX: r,
        radiusY: r,
    }) else {
        return;
    };
    let Ok(mask) = geometry.cast::<ID2D1Geometry>() else {
        return;
    };
    let Ok(layer) = dc.CreateLayer(None) else {
        return;
    };
    let params = D2D1_LAYER_PARAMETERS1 {
        contentBounds: bounds,
        geometricMask: core::mem::ManuallyDrop::new(Some(mask)),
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
        opacityBrush: core::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    dc.PushLayer(&params, &layer);
    dc.DrawBitmap(
        &bitmap,
        Some(&dest),
        1.0,
        D2D1_INTERPOLATION_MODE_LINEAR,
        Some(&src),
        None,
    );
    dc.PopLayer();
}

#[allow(clippy::too_many_arguments)]
fn paint_album_box(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    image: Option<(&ImageFrame, bool)>,
    palette: Palette,
    active: bool,
) {
    fill_round(dc, x, y, w, h, radius, palette.ink(0.065));
    if let Some((frame, cover)) = image {
        let iw = frame.width as f32;
        let ih = frame.height as f32;
        if cover {
            let (sx, sy, sw, sh) = crate::photo_view::cover_crop(frame, w, h, [0.5, 0.5]);
            let dest = D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            let src = D2D_RECT_F {
                left: sx,
                top: sy,
                right: sx + sw,
                bottom: sy + sh,
            };
            unsafe {
                draw_bitmap_in_rounded_box(dc, frame, (x, y, w, h, radius), dest, src);
            }
        } else {
            // Source app icon: fit at 68% of the box, preserving aspect ratio (Bloom's rule).
            let inner = w.min(h) * 0.68;
            let scale = (inner / iw).min(inner / ih);
            let dw = iw * scale;
            let dh = ih * scale;
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            let dest = D2D_RECT_F {
                left: cx - dw / 2.0,
                top: cy - dh / 2.0,
                right: cx + dw / 2.0,
                bottom: cy + dh / 2.0,
            };
            let src = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: iw,
                bottom: ih,
            };
            unsafe {
                draw_bitmap_in_rounded_box(dc, frame, (x, y, w, h, radius), dest, src);
            }
        }
    } else {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let r = w.min(h) * 0.24;
        let alpha = if active { 0.55 } else { 0.28 };
        stroke_ring(dc, gfx, cx, cy, r, (r * 0.17).max(1.5), palette.ink(alpha));
        stroke_ring(dc, gfx, cx, cy, r * 0.60, 1.2, palette.ink(alpha * 0.4));
        fill_circle(dc, cx, cy, r * 0.17, palette.ink(alpha));
    }
    stroke_round(dc, x, y, w, h, radius, 1.0, palette.ink(0.10));
}

fn paint_equalizer(dc: &ID2D1DeviceContext, x: f32, y: f32, palette: Palette, playing: bool) {
    // Five bars matching Bloom's compact media player visualizer silhouette.
    let heights = [6.0, 12.0, 8.0, 16.0, 9.5];
    let alpha = if playing { 0.82 } else { 0.26 };
    for (index, height) in heights.into_iter().enumerate() {
        let bx = x + index as f32 * 6.5;
        fill_round(
            dc,
            bx,
            y + (16.0 - height),
            3.0,
            height,
            1.5,
            palette.ink(alpha),
        );
    }
}

/// SF Symbols `backward.fill` / `forward.fill`: two rounded triangles side by side.
fn paint_skip_icon(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    width: f32,
    direction: f32,
    palette: Palette,
) {
    let color = palette.ink(0.92);
    let h = width * 0.52;
    let x = cx - width / 2.0;
    let half = width / 2.0;
    let (top, bottom) = (cy - h / 2.0, cy + h / 2.0);
    if direction < 0.0 {
        let tri = |x0: f32| {
            [
                Vector2 { X: x0, Y: cy },
                Vector2 {
                    X: x0 + half,
                    Y: top,
                },
                Vector2 {
                    X: x0 + half,
                    Y: bottom,
                },
            ]
        };
        fill_rounded_polygon(dc, gfx, &tri(x), color, 1.3);
        fill_rounded_polygon(dc, gfx, &tri(x + half), color, 1.3);
    } else {
        let tri = |x0: f32| {
            [
                Vector2 { X: x0, Y: top },
                Vector2 { X: x0, Y: bottom },
                Vector2 {
                    X: x0 + half,
                    Y: cy,
                },
            ]
        };
        fill_rounded_polygon(dc, gfx, &tri(x), color, 1.3);
        fill_rounded_polygon(dc, gfx, &tri(x + half), color, 1.3);
    }
}

/// SF Symbols `play.fill`: rounded right-pointing triangle.
fn paint_play_icon(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    height: f32,
    palette: Palette,
) {
    let color = palette.ink(0.96);
    let w = height * 0.98;
    let left = cx - w * 0.44;
    let pts = [
        Vector2 {
            X: left,
            Y: cy - height * 0.47,
        },
        Vector2 {
            X: left,
            Y: cy + height * 0.47,
        },
        Vector2 {
            X: left + w * 0.92,
            Y: cy,
        },
    ];
    fill_rounded_polygon(dc, gfx, &pts, color, height * 0.075);
}

/// SF Symbols `pause.fill`: two rounded vertical bars.
fn paint_pause_icon(dc: &ID2D1DeviceContext, cx: f32, cy: f32, height: f32, palette: Palette) {
    let color = palette.ink(0.96);
    let bar_w = height * 0.29;
    let gap = height * 0.16;
    let total = bar_w * 2.0 + gap;
    let x = cx - total / 2.0;
    let radius = (height * 0.08).max(1.2);
    fill_round(
        dc,
        x,
        cy - height * 0.48,
        bar_w,
        height * 0.96,
        radius,
        color,
    );
    fill_round(
        dc,
        x + bar_w + gap,
        cy - height * 0.48,
        bar_w,
        height * 0.96,
        radius,
        color,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn paint_media(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    size: WidgetSize,
    settings: &WidgetSettings,
    media: &MediaData,
    image: Option<&ImageFrame>,
    image_cover: bool,
) {
    let palette = Palette::from_settings(settings);
    let l = layout_for(size);
    let title = media.title_label();
    let artist = media.artist_label();
    let image = image.map(|frame| (frame, image_cover));

    if !media.has_media {
        paint_album_box(
            dc,
            gfx,
            l.art.0,
            l.art.1,
            l.art.2,
            l.art.3,
            l.art_radius,
            None,
            palette,
            false,
        );
        if l.empty_centered {
            text(
                dc,
                dw,
                title,
                16.0,
                98.0,
                168.0,
                28.0,
                12.5,
                600,
                palette.ink(0.72),
                Align::Center,
            );
            text(
                dc,
                dw,
                artist,
                14.0,
                122.0,
                172.0,
                20.0,
                10.5,
                400,
                palette.muted(),
                Align::Center,
            );
        } else {
            text(
                dc,
                dw,
                "Now Playing",
                l.title.0,
                l.art.1 + 2.0,
                l.title.2,
                18.0,
                11.0,
                500,
                palette.muted(),
                Align::Left,
            );
            text(
                dc,
                dw,
                title,
                l.title.0 - 2.0,
                l.art.1 + 22.0,
                l.title.2 + 40.0,
                36.0,
                l.title_size,
                600,
                palette.ink(0.72),
                Align::Left,
            );
            text(
                dc,
                dw,
                artist,
                l.artist.0,
                l.art.1 + 60.0,
                l.artist.2 + 40.0,
                22.0,
                l.artist_size,
                400,
                palette.muted(),
                Align::Left,
            );
        }
        return;
    }

    paint_album_box(
        dc,
        gfx,
        l.art.0,
        l.art.1,
        l.art.2,
        l.art.3,
        l.art_radius,
        image,
        palette,
        true,
    );
    text(
        dc,
        dw,
        title,
        l.title.0,
        l.title.1,
        l.title.2,
        l.title.3,
        l.title_size,
        600,
        palette.ink(0.96),
        Align::Left,
    );
    if !artist.is_empty() {
        text(
            dc,
            dw,
            artist,
            l.artist.0,
            l.artist.1,
            l.artist.2,
            l.artist.3,
            l.artist_size,
            400,
            palette.muted(),
            Align::Left,
        );
    }
    if let Some((eq_x, eq_y)) = l.eq {
        paint_equalizer(dc, eq_x, eq_y, palette, media.playing);
    }
    paint_skip_icon(dc, gfx, l.prev_cx, l.controls_y, l.skip_w, -1.0, palette);
    if media.playing {
        paint_pause_icon(dc, l.play_cx, l.controls_y, l.play_h, palette);
    } else {
        paint_play_icon(dc, gfx, l.play_cx, l.controls_y, l.play_h, palette);
    }
    paint_skip_icon(dc, gfx, l.next_cx, l.controls_y, l.skip_w, 1.0, palette);

    if let (Some((bar_x, bar_y, bar_w)), Some(progress)) = (l.progress, media.progress()) {
        fill_round(dc, bar_x, bar_y, bar_w, 4.0, 2.0, palette.ink(0.14));
        let filled = (bar_w * progress).max(if progress > 0.0 { 4.0 } else { 0.0 });
        if filled > 0.0 {
            fill_round(dc, bar_x, bar_y, filled, 4.0, 2.0, palette.ink(0.88));
        }
        let elapsed = format_time_ms(media.position_ms);
        let remaining = format_time_ms((media.duration_ms - media.position_ms).max(0));
        let time_w = if l.empty_centered { 52.0 } else { 70.0 };
        let (left_x, right_x) = if l.empty_centered {
            (16.0, 184.0 - time_w)
        } else {
            (152.0, 386.0 - time_w)
        };
        text(
            dc,
            dw,
            &elapsed,
            left_x,
            l.time_y,
            time_w,
            16.0,
            l.time_size,
            500,
            palette.muted(),
            Align::Left,
        );
        text(
            dc,
            dw,
            &format!("-{remaining}"),
            right_x,
            l.time_y,
            time_w,
            16.0,
            l.time_size,
            500,
            palette.muted(),
            Align::Right,
        );
    }
}
