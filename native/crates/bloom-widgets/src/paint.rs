//! Tiny Direct2D vocabulary: colours, rounded boxes, lines and text. All coordinates are DIPs.

use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows_numerics::Vector2;

use crate::gfx::Gfx;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub fn from_rgb8(rgb: [u8; 3]) -> Self {
        Self::rgb(
            rgb[0] as f32 / 255.0,
            rgb[1] as f32 / 255.0,
            rgb[2] as f32 / 255.0,
        )
    }

    /// Scale the existing alpha.
    pub const fn fade(self, k: f32) -> Self {
        Self {
            a: self.a * k,
            ..self
        }
    }

    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

fn brush(dc: &ID2D1DeviceContext, c: Color) -> Option<ID2D1SolidColorBrush> {
    if c.a <= 0.0 {
        return None;
    }
    unsafe { dc.CreateSolidColorBrush(&c.d2d(), None).ok() }
}

pub fn fill_round(dc: &ID2D1DeviceContext, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(b) = brush(dc, c) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r.min(w / 2.0).min(h / 2.0),
            radiusY: r.min(w / 2.0).min(h / 2.0),
        };
        unsafe { dc.FillRoundedRectangle(&rr, &b) };
    }
}

#[allow(clippy::too_many_arguments)]
pub fn stroke_round(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    width: f32,
    c: Color,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(b) = brush(dc, c) {
        let i = width / 2.0;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x + i,
                top: y + i,
                right: x + w - i,
                bottom: y + h - i,
            },
            radiusX: (r - i).max(0.0),
            radiusY: (r - i).max(0.0),
        };
        unsafe { dc.DrawRoundedRectangle(&rr, &b, width, None) };
    }
}

pub fn fill_circle(dc: &ID2D1DeviceContext, cx: f32, cy: f32, r: f32, c: Color) {
    if let Some(b) = brush(dc, c) {
        let e = D2D1_ELLIPSE {
            point: Vector2 { X: cx, Y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe { dc.FillEllipse(&e, &b) };
    }
}

#[allow(clippy::too_many_arguments)]
pub fn line(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    width: f32,
    c: Color,
) {
    if let Some(b) = brush(dc, c) {
        unsafe {
            dc.DrawLine(
                Vector2 { X: x0, Y: y0 },
                Vector2 { X: x1, Y: y1 },
                &b,
                width,
                &gfx.round,
            );
        }
    }
}

fn make_format_with_family(
    dw: &IDWriteFactory,
    family: &str,
    size: f32,
    weight: u16,
    align: Align,
) -> Result<IDWriteTextFormat> {
    unsafe {
        let f = dw.CreateTextFormat(
            &HSTRING::from(family),
            None,
            DWRITE_FONT_WEIGHT(weight as i32),
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!(""),
        )?;
        let _ = f.SetTextAlignment(match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        });
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        Ok(f)
    }
}

fn make_format(
    dw: &IDWriteFactory,
    size: f32,
    weight: u16,
    align: Align,
) -> Result<IDWriteTextFormat> {
    make_format_with_family(dw, "Inter", size, weight, align)
}

/// One line, vertically centred in the `(x, y, w, h)` box.
#[allow(clippy::too_many_arguments)]
pub fn text(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    s: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    size: f32,
    weight: u16,
    c: Color,
    align: Align,
) {
    text_family(dc, dw, "Inter", s, x, y, w, h, size, weight, c, align);
}

/// Like [`text`], with an explicit DirectWrite font family (used for editorial serif numerals).
#[allow(clippy::too_many_arguments)]
pub fn text_family(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    family: &str,
    s: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    size: f32,
    weight: u16,
    c: Color,
    align: Align,
) {
    if s.is_empty() || c.a <= 0.0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let Some(b) = brush(dc, c) else {
        return;
    };
    unsafe {
        let Ok(fmt) = make_format_with_family(dw, family, size, weight, align) else {
            return;
        };
        // Character ellipsis for clipped titles/artist/device names instead of a hard cut.
        let _ellipsis = dw.CreateEllipsisTrimmingSign(&fmt).ok();
        if let Some(sign) = _ellipsis.as_ref() {
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let _ = fmt.SetTrimming(&trimming, sign);
        }
        let utf: Vec<u16> = s.encode_utf16().collect();
        let Ok(layout) = dw.CreateTextLayout(&utf, &fmt, w, h) else {
            return;
        };
        dc.DrawTextLayout(
            Vector2 { X: x, Y: y },
            &layout,
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
    }
}

/// One line with a soft fade-out at the right edge instead of an ellipsis (Bloom's classic
/// media-player title mask). Text past the box width is clipped, then masked to transparent over
/// the last `fade_width` DIPs.
#[allow(clippy::too_many_arguments)]
pub fn text_fade(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    s: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    size: f32,
    weight: u16,
    c: Color,
    fade_width: f32,
) {
    if s.is_empty() || c.a <= 0.0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    if fade_width <= 0.0 || fade_width >= w {
        text(dc, dw, s, x, y, w, h, size, weight, c, Align::Left);
        return;
    }
    unsafe {
        let Ok(fmt) = make_format(dw, size, weight, Align::Left) else {
            return;
        };
        let utf: Vec<u16> = s.encode_utf16().collect();
        let Ok(layout) = dw.CreateTextLayout(&utf, &fmt, w, h) else {
            return;
        };
        let transparent = Color { a: 0.0, ..c };
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: c.d2d(),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: transparent.d2d(),
            },
        ];
        let Ok(collection) = dc.CreateGradientStopCollection(
            &stops,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT,
        ) else {
            text(dc, dw, s, x, y, w, h, size, weight, c, Align::Left);
            return;
        };
        let start_x = x + w - fade_width;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: start_x, Y: y },
            endPoint: Vector2 { X: x + w, Y: y },
        };
        let Ok(brush) = dc.CreateLinearGradientBrush(&props, None, &collection) else {
            text(dc, dw, s, x, y, w, h, size, weight, c, Align::Left);
            return;
        };
        dc.DrawTextLayout(
            Vector2 { X: x, Y: y },
            &layout,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
    }
}

/// Measured advance width of a single text line at `size`/`weight` (unbounded).
pub fn text_width(dw: &IDWriteFactory, s: &str, size: f32, weight: u16) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    unsafe {
        let Ok(fmt) = make_format(dw, size, weight, Align::Left) else {
            return 0.0;
        };
        let utf: Vec<u16> = s.encode_utf16().collect();
        let Ok(layout) = dw.CreateTextLayout(&utf, &fmt, 10_000.0, 200.0) else {
            return 0.0;
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if layout.GetMetrics(&mut metrics).is_ok() {
            metrics.width
        } else {
            0.0
        }
    }
}

/// Fills a convex polygon with softened outer corners (SF-style media icons).
pub fn fill_rounded_polygon(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    points: &[Vector2],
    c: Color,
    round_width: f32,
) {
    if points.len() < 3 || c.a <= 0.0 {
        return;
    }
    let Some(b) = brush(dc, c) else { return };
    unsafe {
        let Ok(factory) = dc.GetFactory() else { return };
        let Ok(geo) = factory.CreatePathGeometry() else {
            return;
        };
        let Ok(sink) = geo.Open() else { return };
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_FILLED);
        for point in &points[1..] {
            sink.AddLine(*point);
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        if sink.Close().is_ok() {
            dc.FillGeometry(&geo, &b, None::<&ID2D1Brush>);
            if round_width > 0.0 {
                dc.DrawGeometry(&geo, &b, round_width, &gfx.round);
            }
        }
    }
}

/// Strokes a full ring centred at `(cx, cy)`.
pub fn stroke_ring(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    r: f32,
    width: f32,
    c: Color,
) {
    if let Some(b) = brush(dc, c) {
        let e = D2D1_ELLIPSE {
            point: Vector2 { X: cx, Y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            dc.DrawEllipse(&e, &b, width, &gfx.round);
        }
    }
}

/// Strokes an open circular arc; angles in degrees, 0 = 3 o'clock, positive sweeps clockwise.
#[allow(clippy::too_many_arguments)]
pub fn stroke_arc(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    r: f32,
    start_deg: f32,
    sweep_deg: f32,
    width: f32,
    c: Color,
) {
    if sweep_deg.abs() < 0.1 {
        return;
    }
    if sweep_deg.abs() >= 359.5 {
        stroke_ring(dc, gfx, cx, cy, r, width, c);
        return;
    }
    if c.a <= 0.0 {
        return;
    }
    let Some(b) = brush(dc, c) else { return };
    let point = |deg: f32| Vector2 {
        X: cx + r * deg.to_radians().cos(),
        Y: cy + r * deg.to_radians().sin(),
    };
    unsafe {
        let Ok(factory) = dc.GetFactory() else { return };
        let Ok(geo) = factory.CreatePathGeometry() else {
            return;
        };
        let Ok(sink) = geo.Open() else { return };
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        sink.BeginFigure(point(start_deg), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: point(start_deg + sweep_deg),
            size: D2D_SIZE_F {
                width: r,
                height: r,
            },
            rotationAngle: 0.0,
            sweepDirection: if sweep_deg >= 0.0 {
                D2D1_SWEEP_DIRECTION_CLOCKWISE
            } else {
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
            },
            arcSize: if sweep_deg.abs() > 180.0 {
                D2D1_ARC_SIZE_LARGE
            } else {
                D2D1_ARC_SIZE_SMALL
            },
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        if sink.Close().is_ok() {
            dc.DrawGeometry(&geo, &b, width, &gfx.round);
        }
    }
}

/// Neutral edit-mode "change photo" badge: a filled circle with a small photo glyph.
pub fn photo_badge(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    radius: f32,
    fill: Color,
    glyph: Color,
) {
    fill_circle(dc, cx, cy, radius, fill);
    let w = radius * 0.86;
    let h = radius * 0.68;
    let x = cx - w / 2.0;
    let y = cy - h / 2.0;
    stroke_round(dc, x, y, w, h, 1.8, 1.5, glyph);
    fill_circle(dc, x + w * 0.70, y + h * 0.30, 1.3, glyph);
    line(
        dc,
        gfx,
        x + w * 0.18,
        y + h * 0.80,
        x + w * 0.42,
        y + h * 0.50,
        1.2,
        glyph,
    );
    line(
        dc,
        gfx,
        x + w * 0.42,
        y + h * 0.50,
        x + w * 0.62,
        y + h * 0.70,
        1.2,
        glyph,
    );
    line(
        dc,
        gfx,
        x + w * 0.62,
        y + h * 0.70,
        x + w * 0.82,
        y + h * 0.46,
        1.2,
        glyph,
    );
}

/// Neutral move badge shown on Photos while edit mode is open: a filled circle with a four-way
/// arrow, so the card can still be repositioned while dragging the photo pans its crop.
pub fn move_badge(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    radius: f32,
    fill: Color,
    glyph: Color,
) {
    fill_circle(dc, cx, cy, radius, fill);
    let arm = radius * 0.40;
    let head = radius * 0.20;
    let stroke = (radius * 0.13).max(1.3);
    line(dc, gfx, cx - arm, cy, cx + arm, cy, stroke, glyph);
    line(dc, gfx, cx, cy - arm, cx, cy + arm, stroke, glyph);
    let tip = arm + head * 0.9;
    let back = arm - head * 0.15;
    let half = head * 0.78;
    let right = [
        Vector2 { X: cx + tip, Y: cy },
        Vector2 {
            X: cx + back,
            Y: cy - half,
        },
        Vector2 {
            X: cx + back,
            Y: cy + half,
        },
    ];
    let left = [
        Vector2 { X: cx - tip, Y: cy },
        Vector2 {
            X: cx - back,
            Y: cy - half,
        },
        Vector2 {
            X: cx - back,
            Y: cy + half,
        },
    ];
    let up = [
        Vector2 { X: cx, Y: cy - tip },
        Vector2 {
            X: cx - half,
            Y: cy - back,
        },
        Vector2 {
            X: cx + half,
            Y: cy - back,
        },
    ];
    let down = [
        Vector2 { X: cx, Y: cy + tip },
        Vector2 {
            X: cx - half,
            Y: cy + back,
        },
        Vector2 {
            X: cx + half,
            Y: cy + back,
        },
    ];
    let round = (radius * 0.06).max(0.6);
    for arrow in [right, left, up, down] {
        fill_rounded_polygon(dc, gfx, &arrow, glyph, round);
    }
}

/// Neutral remove badge shown on a widget while edit mode is open: a filled circle with an ×.
pub fn remove_badge(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    radius: f32,
    fill: Color,
    glyph: Color,
) {
    fill_circle(dc, cx, cy, radius, fill);
    let h = radius * 0.32;
    line(dc, gfx, cx - h, cy - h, cx + h, cy + h, 1.8, glyph);
    line(dc, gfx, cx + h, cy - h, cx - h, cy + h, 1.8, glyph);
}

/// Neutral resize badge shown on every widget while edit mode is open: a filled circle with a
/// diagonal double-headed arrow. Clicking it toggles the widget between square and tile.
pub fn resize_badge(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    radius: f32,
    fill: Color,
    glyph: Color,
) {
    fill_circle(dc, cx, cy, radius, fill);
    let arm = radius * 0.38;
    let head = radius * 0.24;
    let stroke = (radius * 0.12).max(1.3);
    line(
        dc,
        gfx,
        cx - arm,
        cy + arm,
        cx + arm,
        cy - arm,
        stroke,
        glyph,
    );
    // Arrowhead at the top-right end.
    line(
        dc,
        gfx,
        cx + arm,
        cy - arm,
        cx + arm - head,
        cy - arm,
        stroke,
        glyph,
    );
    line(
        dc,
        gfx,
        cx + arm,
        cy - arm,
        cx + arm,
        cy - arm + head,
        stroke,
        glyph,
    );
    // Arrowhead at the bottom-left end.
    line(
        dc,
        gfx,
        cx - arm,
        cy + arm,
        cx - arm + head,
        cy + arm,
        stroke,
        glyph,
    );
    line(
        dc,
        gfx,
        cx - arm,
        cy + arm,
        cx - arm,
        cy + arm - head,
        stroke,
        glyph,
    );
}

/// Neutral pause badge shown on a Photos slideshow card while edit mode temporarily suspends the
/// slideshow: a filled circle with two rounded bars.
pub fn pause_badge(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    radius: f32,
    fill: Color,
    glyph: Color,
) {
    fill_circle(dc, cx, cy, radius, fill);
    let bar_w = radius * 0.22;
    let bar_h = radius * 0.72;
    let gap = radius * 0.22;
    fill_round(
        dc,
        cx - gap / 2.0 - bar_w,
        cy - bar_h / 2.0,
        bar_w,
        bar_h,
        bar_w * 0.35,
        glyph,
    );
    fill_round(
        dc,
        cx + gap / 2.0,
        cy - bar_h / 2.0,
        bar_w,
        bar_h,
        bar_w * 0.35,
        glyph,
    );
}

/// A small chevron icon centred at `(cx, cy)`; `dir` is -1 for left and +1 for right.
#[allow(clippy::too_many_arguments)]
pub fn chevron(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    size: f32,
    dir: f32,
    width: f32,
    c: Color,
) {
    let half_w = size * 0.24;
    let half_h = size * 0.42;
    let tip = cx + dir * half_w;
    let tail = cx - dir * half_w;
    line(dc, gfx, tail, cy - half_h, tip, cy, width, c);
    line(dc, gfx, tip, cy, tail, cy + half_h, width, c);
}
