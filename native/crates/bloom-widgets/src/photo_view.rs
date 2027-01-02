//! Photos widget painter: fills the flat Bloom card with the selected photo (cover crop, clipped by
//! the card's rounded shape) or a calm placeholder when the Pictures folder has no images.

use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1,
    D2D1_INTERPOLATION_MODE_LINEAR,
};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{fill_circle, line, stroke_round, text, Align};
use crate::photo::ImageFrame;
use crate::settings::WidgetSettings;
use crate::theme::Palette;

/// Source crop rectangle `(x, y, w, h)` in image pixels for a cover-fit at `focus` (0..=1) and
/// `zoom` (1 = cover the card, higher values crop a smaller section around the focus).
pub fn cover_crop(
    frame: &ImageFrame,
    w: f32,
    h: f32,
    focus: [f32; 2],
    zoom: f32,
) -> (f32, f32, f32, f32) {
    let iw = frame.width as f32;
    let ih = frame.height as f32;
    let dest_aspect = w / h;
    let src_aspect = iw / ih;
    let (sw, sh) = if src_aspect > dest_aspect {
        (ih * dest_aspect, ih)
    } else {
        (iw, iw / dest_aspect)
    };
    let zoom = zoom.clamp(1.0, 4.0);
    let sw = (sw / zoom).max(1.0);
    let sh = (sh / zoom).max(1.0);
    let x_range = (iw - sw).max(0.0);
    let y_range = (ih - sh).max(0.0);
    let sx = focus[0].clamp(0.0, 1.0) * x_range;
    let sy = focus[1].clamp(0.0, 1.0) * y_range;
    (sx, sy, sw, sh)
}

fn paint_placeholder(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    size: WidgetSize,
    settings: &WidgetSettings,
    palette: Palette,
) {
    let (icon_cx, icon_cy, icon_size, label_y, hint_y, label_size) = match size {
        WidgetSize::Square => (100.0, 76.0, 54.0, 114.0, 138.0, 13.0),
        WidgetSize::Tile => (206.0, 74.0, 60.0, 114.0, 140.0, 15.0),
    };
    let x = icon_cx - icon_size / 2.0;
    let y = icon_cy - icon_size * 0.40;
    let w = icon_size;
    let h = icon_size * 0.80;
    stroke_round(dc, x, y, w, h, 8.0, 1.8, palette.ink(0.34));
    fill_circle(dc, x + w * 0.70, y + h * 0.30, 3.6, palette.ink(0.44));
    line(
        dc,
        gfx,
        x + w * 0.16,
        y + h * 0.80,
        x + w * 0.40,
        y + h * 0.50,
        1.8,
        palette.ink(0.40),
    );
    line(
        dc,
        gfx,
        x + w * 0.40,
        y + h * 0.50,
        x + w * 0.58,
        y + h * 0.68,
        1.8,
        palette.ink(0.40),
    );
    line(
        dc,
        gfx,
        x + w * 0.58,
        y + h * 0.68,
        x + w * 0.72,
        y + h * 0.56,
        1.8,
        palette.ink(0.40),
    );
    line(
        dc,
        gfx,
        x + w * 0.72,
        y + h * 0.56,
        x + w * 0.86,
        y + h * 0.78,
        1.8,
        palette.ink(0.40),
    );
    let box_w = match size {
        WidgetSize::Square => 160.0,
        WidgetSize::Tile => 372.0,
    };
    text(
        dc,
        dw,
        settings
            .strings
            .widget_name(crate::layout::WidgetKind::Photos, "Photos"),
        20.0,
        label_y,
        box_w,
        24.0,
        label_size,
        600,
        palette.ink(0.80),
        Align::Center,
    );
    text(
        dc,
        dw,
        &settings.strings.photos_empty_hint,
        20.0,
        hint_y,
        box_w,
        20.0,
        9.5,
        400,
        palette.muted(),
        Align::Center,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn paint_photos(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    size: WidgetSize,
    settings: &WidgetSettings,
    photo: Option<&ImageFrame>,
    focus: [f32; 2],
    zoom: f32,
) {
    let palette = Palette::from_settings(settings);
    let (w, h) = match size {
        WidgetSize::Square => (200.0, 200.0),
        WidgetSize::Tile => (412.0, 200.0),
    };
    let Some(photo) = photo else {
        paint_placeholder(dc, dw, gfx, size, settings, palette);
        return;
    };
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
    unsafe {
        let Ok(bitmap) = dc.CreateBitmap(
            D2D_SIZE_U {
                width: photo.width,
                height: photo.height,
            },
            Some(photo.pixels.as_ptr() as *const core::ffi::c_void),
            photo.width * 4,
            &props,
        ) else {
            paint_placeholder(dc, dw, gfx, size, settings, palette);
            return;
        };
        let (sx, sy, sw, sh) = cover_crop(photo, w, h, focus, zoom);
        let dest = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: w,
            bottom: h,
        };
        let src = D2D_RECT_F {
            left: sx,
            top: sy,
            right: sx + sw,
            bottom: sy + sh,
        };
        dc.DrawBitmap(
            &bitmap,
            Some(&dest),
            1.0,
            D2D1_INTERPOLATION_MODE_LINEAR,
            Some(&src),
            None,
        );
    }
}

/// Standard registry entry point.
pub fn paint(ctx: &crate::registry::WidgetPaintCtx) {
    paint_photos(
        ctx.dc,
        ctx.dw,
        ctx.gfx,
        ctx.size,
        ctx.settings,
        ctx.photo,
        ctx.photo_focus,
        ctx.photo_zoom,
    );
}
