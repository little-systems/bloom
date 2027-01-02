//! Now Playing widget painter: Bloom's classic expanded media player — album art at left, track
//! title/artist with a live five-bar visualizer, transport controls and the system-volume row.

use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_END_CLOSED, D2D1_FILL_MODE_WINDING, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1DeviceContext, ID2D1Geometry, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::{Matrix3x2, Vector2};

use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::media::MediaData;
use crate::paint::{
    fill_round, fill_rounded_polygon, line, stroke_round, text, text_fade, text_width, Align,
};
use crate::photo::ImageFrame;
use crate::settings::WidgetSettings;
use crate::theme::Palette;

struct VolumeRow {
    low: (f32, f32, f32),
    high: (f32, f32, f32),
    track: (f32, f32, f32, f32),
}

struct EmptyText {
    art: (f32, f32, f32, f32),
    art_radius: f32,
    title: (f32, f32, f32, f32),
    title_size: f32,
    artist: (f32, f32, f32, f32),
    artist_size: f32,
    centered: bool,
}

struct Layout {
    art: (f32, f32, f32, f32),
    art_radius: f32,
    title: (f32, f32, f32, f32),
    title_size: f32,
    title_fade: f32,
    artist: (f32, f32, f32, f32),
    artist_size: f32,
    /// `(x, cy, height, bar scale)` for the five-bar visualizer (tile only; the square keeps the
    /// compact classic layout clean without it).
    eq: Option<(f32, f32, f32, f32)>,
    controls_y: f32,
    prev_cx: f32,
    play_cx: f32,
    next_cx: f32,
    skip_w: f32,
    play_h: f32,
    volume: VolumeRow,
    hit_radius: f32,
    empty: EmptyText,
}

fn layout_for(size: WidgetSize) -> Layout {
    match size {
        WidgetSize::Tile => {
            // Faceted classic expanded player: the right-column stack (title, transport, volume) is
            // centered against the album art with golden-ratio vertical rhythm — gap(volume) =
            // gap(transport) / φ. Fills the taller 344×164 card without leaving empty bands.
            Layout {
                art: (14.0, 14.0, 172.0, 172.0),
                art_radius: 21.0,
                // Apple Music-like type scale: semibold title · 1.33× the 15-DIP secondary line.
                title: (202.0, 32.0, 155.0, 28.0),
                title_size: 20.0,
                title_fade: 12.0,
                artist: (202.0, 60.0, 155.0, 20.0),
                artist_size: 15.0,
                eq: Some((366.75, 46.0, 24.0, 1.25)),
                // Keep the larger skip glyphs; play/pause is two DIPs taller than before so the
                // middle control reads as the primary button instead of looking smaller.
                controls_y: 118.0,
                prev_cx: 234.0,
                play_cx: 300.0,
                next_cx: 366.0,
                skip_w: 42.0,
                play_h: 30.0,
                volume: VolumeRow {
                    // Both speaker glyphs share one optical size; wave count alone encodes level.
                    low: (212.0, 157.3, 21.0),
                    high: (383.0, 157.3, 21.0),
                    track: (226.0, 154.05, 140.0, 6.5),
                },
                hit_radius: 24.0,
                empty: EmptyText {
                    art: (14.0, 14.0, 172.0, 172.0),
                    art_radius: 21.0,
                    title: (202.0, 72.0, 196.0, 32.0),
                    title_size: 20.0,
                    artist: (202.0, 108.0, 196.0, 24.0),
                    artist_size: 15.5,
                    centered: false,
                },
            }
        }
        WidgetSize::Square => Layout {
            // iPhone Music small-widget layout: album art top, title/artist full width below it,
            // then a transport row at the bottom. No visualizer and no volume slider at this size.
            // Button centre spacing follows the golden ratio (play height × φ) for clear gaps.
            art: (20.0, 16.0, 90.0, 90.0),
            art_radius: 14.0,
            title: (20.0, 112.0, 160.0, 24.0),
            title_size: 16.0,
            title_fade: 12.0,
            artist: (20.0, 137.0, 160.0, 18.0),
            artist_size: 12.0,
            eq: None,
            controls_y: 172.0,
            prev_cx: 60.0,
            play_cx: 100.0,
            next_cx: 140.0,
            skip_w: 31.0,
            play_h: 23.0,
            // Unused on the square: the volume row is omitted from painting and hit testing.
            volume: VolumeRow {
                low: (0.0, 0.0, 0.0),
                high: (0.0, 0.0, 0.0),
                track: (0.0, 0.0, 0.0, 0.0),
            },
            hit_radius: 18.0,
            empty: EmptyText {
                art: (20.0, 16.0, 90.0, 90.0),
                art_radius: 14.0,
                title: (20.0, 112.0, 160.0, 24.0),
                title_size: 16.0,
                artist: (20.0, 137.0, 160.0, 18.0),
                artist_size: 12.0,
                centered: false,
            },
        },
    }
}

/// Interactive regions of the classic player, used for hover animations, press feedback and
/// click/drag routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaPart {
    Previous,
    PlayPause,
    Next,
    Art,
    Track,
    Volume,
}

/// Per-frame interaction state for the classic player: hover/press spring scales for the
/// transport buttons and album art, title underline amount and volume-track hover amount.
#[derive(Clone, Copy, Debug)]
pub struct MediaInteraction {
    pub prev_scale: f32,
    pub play_scale: f32,
    pub next_scale: f32,
    pub art_scale: f32,
    pub title_hover: f32,
    pub volume_hover: f32,
}

impl Default for MediaInteraction {
    fn default() -> Self {
        Self {
            prev_scale: 1.0,
            play_scale: 1.0,
            next_scale: 1.0,
            art_scale: 1.0,
            title_hover: 0.0,
            volume_hover: 0.0,
        }
    }
}

/// Hit test in widget-local DIPs for transport buttons, album art, track text and volume track.
pub fn hit_media_part(size: WidgetSize, x: f32, y: f32) -> Option<MediaPart> {
    let l = layout_for(size);
    let r2 = l.hit_radius * l.hit_radius;
    let hit = |cx: f32| {
        let dx = x - cx;
        let dy = y - l.controls_y;
        dx * dx + dy * dy <= r2
    };
    if hit(l.play_cx) {
        return Some(MediaPart::PlayPause);
    }
    if hit(l.prev_cx) {
        return Some(MediaPart::Previous);
    }
    if hit(l.next_cx) {
        return Some(MediaPart::Next);
    }
    let inside = |rect: (f32, f32, f32, f32)| {
        x >= rect.0 && x <= rect.0 + rect.2 && y >= rect.1 && y <= rect.1 + rect.3
    };
    if inside(l.art) {
        return Some(MediaPart::Art);
    }
    // The square has no volume slider; only the tile exposes the volume drag target.
    if size == WidgetSize::Tile {
        let (tx, ty, tw, th) = l.volume.track;
        if x >= tx - 6.0 && x <= tx + tw + 6.0 && y >= ty - 9.0 && y <= ty + th + 9.0 {
            return Some(MediaPart::Volume);
        }
    }
    let track_left = l.title.0.min(l.artist.0);
    let track_right = (l.title.0 + l.title.2).max(l.artist.0 + l.artist.2);
    let track_top = l.title.1.min(l.artist.1);
    let track_bottom = (l.title.1 + l.title.3).max(l.artist.1 + l.artist.3);
    if x >= track_left && x <= track_right && y >= track_top && y <= track_bottom {
        return Some(MediaPart::Track);
    }
    None
}

/// Maps a local cursor x coordinate to the volume fraction on the volume track.
pub fn volume_from_x(size: WidgetSize, x: f32) -> f32 {
    let l = layout_for(size);
    let (tx, _, tw, _) = l.volume.track;
    if tw <= 0.0 {
        return 0.5;
    }
    ((x - tx) / tw).clamp(0.0, 1.0)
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

/// SF Symbols `music.note` used by Bloom's classic album-art placeholder and widget previews.
/// Traces the same outline as `src/icons/sf/music.note.svg` (viewBox 15.3711 × 25.5762) so the
/// placeholder matches Bloom's music-note icon instead of an approximation.
fn paint_music_note(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    size: f32,
    color: crate::paint::Color,
) {
    const VIEW_W: f32 = 15.3711;
    const VIEW_H: f32 = 25.5762;
    if color.a <= 0.0 || size <= 0.0 {
        return;
    }
    let scale = size / VIEW_H;
    let origin_x = cx - VIEW_W * scale / 2.0;
    let origin_y = cy - VIEW_H * scale / 2.0;
    let point = |x: f32, y: f32| Vector2 {
        X: origin_x + x * scale,
        Y: origin_y + y * scale,
    };
    let cubic = |x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32| D2D1_BEZIER_SEGMENT {
        point1: point(x1, y1),
        point2: point(x2, y2),
        point3: point(x, y),
    };
    unsafe {
        let Ok(factory) = dc.GetFactory() else {
            return;
        };
        let Ok(geometry) = factory.CreatePathGeometry() else {
            return;
        };
        let Ok(sink) = geometry.Open() else {
            return;
        };
        let Ok(brush) = dc.CreateSolidColorBrush(
            &D2D1_COLOR_F {
                r: color.r,
                g: color.g,
                b: color.b,
                a: color.a,
            },
            None,
        ) else {
            return;
        };
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        sink.BeginFigure(point(15.0098, 6.2207), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(point(15.0098, 1.5625));
        sink.AddBezier(&cubic(
            15.0098, 0.9375, 14.5117, 0.527344, 13.8965, 0.654297,
        ));
        sink.AddLine(point(7.58789, 2.03125));
        sink.AddBezier(&cubic(6.8457, 2.1875, 6.44531, 2.59766, 6.44531, 3.25195));
        sink.AddLine(point(6.47461, 17.1387));
        sink.AddBezier(&cubic(6.5332, 17.793, 6.21094, 18.2324, 5.63477, 18.3496));
        sink.AddLine(point(3.63281, 18.7695));
        sink.AddBezier(&cubic(1.16211, 19.2773, 0.0, 20.5176, 0.0, 22.3926));
        sink.AddBezier(&cubic(0.0, 24.2676, 1.43555, 25.5762, 3.48633, 25.5762));
        sink.AddBezier(&cubic(5.3125, 25.5762, 8.00781, 24.248, 8.00781, 20.6445));
        sink.AddLine(point(8.00781, 9.23828));
        sink.AddBezier(&cubic(8.00781, 8.53516, 8.1543, 8.36914, 8.79883, 8.22266));
        sink.AddLine(point(14.375, 7.00195));
        sink.AddBezier(&cubic(14.7656, 6.91406, 15.0098, 6.62109, 15.0098, 6.2207));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        if sink.Close().is_ok() {
            dc.FillGeometry(&geometry, &brush, None::<&ID2D1Brush>);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_album_box(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    image: Option<(&ImageFrame, bool)>,
    palette: Palette,
    active: bool,
) {
    fill_round(dc, x, y, w, h, radius, palette.ink(0.06));
    if let Some((frame, cover)) = image {
        let iw = frame.width as f32;
        let ih = frame.height as f32;
        if cover {
            let (sx, sy, sw, sh) = crate::photo_view::cover_crop(frame, w, h, [0.5, 0.5], 1.0);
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
        let alpha = if active { 0.55 } else { 0.34 };
        paint_music_note(
            dc,
            x + w / 2.0,
            y + h / 2.0,
            w.min(h) * 0.34,
            palette.ink(alpha),
        );
    }
    stroke_round(dc, x, y, w, h, radius, 1.0, palette.ink(0.10));
}

/// Bloom's `Visualizer`: five vertical bars (3×20 base, 2.5 gap) centre-aligned. While playing the
/// shell forwards live `audio-visualization` band energies; paused bars collapse like Bloom's.
fn paint_equalizer(
    dc: &ID2D1DeviceContext,
    eq: (f32, f32, f32, f32),
    palette: Palette,
    playing: bool,
    bands: &[f32; 5],
) {
    let (x, cy, height, scale) = eq;
    let bar_w = 3.0 * scale;
    let gap = 2.5 * scale;
    let values = if playing {
        bands.map(|value| value.clamp(0.12, 1.15))
    } else {
        [0.10; 5]
    };
    let alpha = if playing { 0.95 } else { 0.5 };
    for (index, value) in values.into_iter().enumerate() {
        let h = (height * value).clamp(2.0 * scale, height * 1.15);
        let bx = x + index as f32 * (bar_w + gap);
        fill_round(
            dc,
            bx,
            cy - h / 2.0,
            bar_w,
            h,
            bar_w / 2.0,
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
    color: crate::paint::Color,
) {
    let h = width * 0.52;
    let x = cx - width / 2.0;
    let half = width / 2.0;
    let (top, bottom) = (cy - h / 2.0, cy + h / 2.0);
    let round = (width * 0.045).max(1.0);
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
        fill_rounded_polygon(dc, gfx, &tri(x), color, round);
        fill_rounded_polygon(dc, gfx, &tri(x + half), color, round);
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
        fill_rounded_polygon(dc, gfx, &tri(x), color, round);
        fill_rounded_polygon(dc, gfx, &tri(x + half), color, round);
    }
}

/// SF Symbols `play.fill`: rounded right-pointing triangle.
fn paint_play_icon(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    height: f32,
    color: crate::paint::Color,
) {
    let w = height * 0.99;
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
fn paint_pause_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    height: f32,
    color: crate::paint::Color,
) {
    let bar_w = height * 0.29;
    let gap = height * 0.16;
    let total = bar_w * 2.0 + gap;
    let x = cx - total / 2.0;
    let radius = (height * 0.08).max(1.4);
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

/// SF Symbols `speaker.wave.1.fill` / `speaker.wave.3.fill`: speaker cone plus sound-wave arcs.
#[allow(clippy::too_many_arguments)]
fn paint_volume_icon(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    size: f32,
    waves: u8,
    ink: crate::paint::Color,
) {
    let s = size;
    fill_round(
        dc,
        cx - s * 0.46,
        cy - s * 0.14,
        s * 0.22,
        s * 0.28,
        1.0,
        ink,
    );
    let cone = [
        Vector2 {
            X: cx - s * 0.26,
            Y: cy - s * 0.14,
        },
        Vector2 {
            X: cx - s * 0.02,
            Y: cy - s * 0.38,
        },
        Vector2 {
            X: cx - s * 0.02,
            Y: cy + s * 0.38,
        },
        Vector2 {
            X: cx - s * 0.26,
            Y: cy + s * 0.14,
        },
    ];
    fill_rounded_polygon(dc, gfx, &cone, ink, s * 0.04);
    for index in 0..waves {
        let r = s * (0.28 + 0.14 * index as f32);
        crate::paint::stroke_arc(
            dc,
            gfx,
            cx - s * 0.02,
            cy,
            r,
            -46.0,
            92.0,
            (s * 0.095).max(1.2),
            ink,
        );
    }
}

fn paint_volume_row(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    l: &Layout,
    palette: Palette,
    volume: f32,
    hover: f32,
) {
    let hover = hover.clamp(0.0, 1.0);
    let (lx, ly, ls) = l.volume.low;
    let (hx, hy, hs) = l.volume.high;
    let (tx, ty, tw, th) = l.volume.track;
    let icon_color = palette.ink(0.5 + 0.25 * hover);
    paint_volume_icon(dc, gfx, lx, ly, ls, 1, icon_color);
    // Bloom's volume track thickens and brightens on hover (5px → 6px).
    let h = th + 1.2 * hover;
    let y = ty - (h - th) / 2.0;
    fill_round(dc, tx, y, tw, h, h / 2.0, palette.ink(0.15 + 0.06 * hover));
    let filled = tw * volume.clamp(0.0, 1.0);
    if filled > 0.0 {
        fill_round(dc, tx, y, filled, h, h / 2.0, palette.ink(0.94));
    }
    paint_volume_icon(dc, gfx, hx, hy, hs, 3, icon_color);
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
    bands: &[f32; 5],
    volume: f32,
    interaction: &MediaInteraction,
) {
    let palette = Palette::from_settings(settings);
    let l = layout_for(size);
    let title = if media.has_media {
        media.title_label()
    } else {
        settings.strings.media_empty_title.as_str()
    };
    let artist = if media.has_media {
        media.artist_label()
    } else {
        settings.strings.media_empty_artist.as_str()
    };
    let image = image.map(|frame| (frame, image_cover));

    if !media.has_media {
        let e = &l.empty;
        paint_album_box(
            dc,
            e.art.0,
            e.art.1,
            e.art.2,
            e.art.3,
            e.art_radius,
            None,
            palette,
            false,
        );
        let align = if e.centered {
            Align::Center
        } else {
            Align::Left
        };
        text(
            dc,
            dw,
            title,
            e.title.0,
            e.title.1,
            e.title.2,
            e.title.3,
            e.title_size,
            600,
            palette.ink(0.72),
            align,
        );
        text(
            dc,
            dw,
            artist,
            e.artist.0,
            e.artist.1,
            e.artist.2,
            e.artist.3,
            e.artist_size,
            400,
            palette.muted(),
            align,
        );
        return;
    }

    let art_scale = interaction.art_scale.clamp(0.8, 1.2);
    let (ax, ay, aw, ah) = l.art;
    let art_cx = ax + aw / 2.0;
    let art_cy = ay + ah / 2.0;
    let (aw, ah) = (aw * art_scale, ah * art_scale);
    paint_album_box(
        dc,
        art_cx - aw / 2.0,
        art_cy - ah / 2.0,
        aw,
        ah,
        l.art_radius * art_scale,
        image,
        palette,
        true,
    );
    text_fade(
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
        l.title_fade,
    );
    let title_hover = interaction.title_hover.clamp(0.0, 1.0);
    if title_hover > 0.01 {
        // Classic expanded player underlines the track title when its hover target is active.
        let measured = text_width(dw, title, l.title_size, 600);
        let width = measured.min(l.title.2);
        if width > 2.0 {
            let y = l.title.1 + l.title.3 - 4.0;
            line(
                dc,
                gfx,
                l.title.0,
                y,
                l.title.0 + width,
                y,
                (l.title_size * 0.075).max(1.0),
                palette.ink(0.92 * title_hover),
            );
        }
    }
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
    if let Some(eq) = l.eq {
        paint_equalizer(dc, eq, palette, media.playing, bands);
    }

    // Classic transport row: skip back / play-pause / skip forward, centred in the right column.
    // Bloom's classic player scales each button up on hover and down while pressed.
    let prev_hover = (interaction.prev_scale - 1.0).max(0.0);
    let next_hover = (interaction.next_scale - 1.0).max(0.0);
    let prev_scale = interaction.prev_scale.clamp(0.7, 1.4);
    let play_scale = interaction.play_scale.clamp(0.7, 1.4);
    let next_scale = interaction.next_scale.clamp(0.7, 1.4);
    let prev_color = palette.ink((0.90 + prev_hover * 0.5).min(1.0));
    let next_color = palette.ink((0.90 + next_hover * 0.5).min(1.0));
    paint_skip_icon(
        dc,
        gfx,
        l.prev_cx,
        l.controls_y,
        l.skip_w * prev_scale,
        -1.0,
        prev_color,
    );
    if media.playing {
        paint_pause_icon(
            dc,
            l.play_cx,
            l.controls_y,
            l.play_h * play_scale,
            palette.ink(0.98),
        );
    } else {
        paint_play_icon(
            dc,
            gfx,
            l.play_cx,
            l.controls_y,
            l.play_h * play_scale,
            palette.ink(0.98),
        );
    }
    paint_skip_icon(
        dc,
        gfx,
        l.next_cx,
        l.controls_y,
        l.skip_w * next_scale,
        1.0,
        next_color,
    );

    if size == WidgetSize::Tile {
        paint_volume_row(dc, gfx, &l, palette, volume, interaction.volume_hover);
    }
}

/// Standard registry entry point.
pub fn paint(ctx: &crate::registry::WidgetPaintCtx) {
    paint_media(
        ctx.dc,
        ctx.dw,
        ctx.gfx,
        ctx.size,
        ctx.settings,
        ctx.media,
        ctx.media_image,
        ctx.media_image_cover,
        ctx.visualizer,
        ctx.volume,
        ctx.media_interaction,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_buttons_keep_large_skips_with_taller_play_pause() {
        for size in [WidgetSize::Tile, WidgetSize::Square] {
            let l = layout_for(size);
            // Restore the earlier large skip glyphs and keep play/pause slightly taller.
            assert!(l.play_h > l.skip_w * 0.52);
            // Equal centre spacing keeps play/pause visually centred between the skip buttons.
            let left = l.play_cx - l.prev_cx;
            let right = l.next_cx - l.play_cx;
            assert!((left - right).abs() < 0.001);
        }
        let tile = layout_for(WidgetSize::Tile);
        assert_eq!(tile.skip_w, 42.0);
        assert_eq!(tile.play_h, 30.0);
        let square = layout_for(WidgetSize::Square);
        assert_eq!(square.skip_w, 31.0);
        assert_eq!(square.play_h, 23.0);
    }
}
