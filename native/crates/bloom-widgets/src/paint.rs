//! Tiny Direct2D vocabulary: colours, rounded boxes, lines and text. All coordinates are DIPs.

use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows_numerics::Vector2;

use crate::gfx::Gfx;

#[derive(Clone, Copy, Debug)]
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

pub const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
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

fn make_format(
    dw: &IDWriteFactory,
    size: f32,
    weight: u16,
    align: Align,
) -> Result<IDWriteTextFormat> {
    unsafe {
        let f = dw.CreateTextFormat(
            &HSTRING::from("Inter"),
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
        });
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        Ok(f)
    }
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
    if s.is_empty() || c.a <= 0.0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let Some(b) = brush(dc, c) else {
        return;
    };
    unsafe {
        let Ok(fmt) = make_format(dw, size, weight, align) else {
            return;
        };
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

/// A small close "x" icon centred at `(cx, cy)`.
#[allow(clippy::too_many_arguments)]
pub fn close_icon(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    size: f32,
    width: f32,
    c: Color,
) {
    let h = size * 0.5;
    line(dc, gfx, cx - h, cy - h, cx + h, cy + h, width, c);
    line(dc, gfx, cx + h, cy - h, cx - h, cy + h, width, c);
}

/// A small two-ring calendar glyph; used on gallery cards.
#[allow(clippy::too_many_arguments)]
pub fn calendar_icon(dc: &ID2D1DeviceContext, gfx: &Gfx, x: f32, y: f32, w: f32, h: f32, c: Color) {
    stroke_round(dc, x, y, w, h, 4.0, 1.8, c);
    line(dc, gfx, x, y + h * 0.32, x + w, y + h * 0.32, 1.6, c);
    line(
        dc,
        gfx,
        x + w * 0.30,
        y - 3.0,
        x + w * 0.30,
        y + 4.0,
        1.8,
        c,
    );
    line(
        dc,
        gfx,
        x + w * 0.70,
        y - 3.0,
        x + w * 0.70,
        y + 4.0,
        1.8,
        c,
    );
    for row in 0..2 {
        for col in 0..3 {
            fill_circle(
                dc,
                x + w * (0.28 + col as f32 * 0.22),
                y + h * (0.56 + row as f32 * 0.22),
                1.25,
                c.fade(0.9),
            );
        }
    }
}
