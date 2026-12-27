//! Clock widget painter. All coordinates are DIPs in a 280 x 112 card.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::calendar::{format_clock, format_date, LocalTime};
use crate::gfx::Gfx;
use crate::paint::{fill_circle, text, Align};
use crate::settings::WidgetSettings;
use crate::theme::Palette;

pub const WIDTH: f32 = crate::geometry::CLOCK_WIDTH_DIP;

pub fn paint_clock(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    _gfx: &Gfx,
    now: &LocalTime,
    settings: &WidgetSettings,
) {
    let palette = Palette::from_settings(settings);
    let time = format_clock(now.hour, now.minute, settings.time24h);
    text(
        dc,
        dw,
        &time,
        24.0,
        14.0,
        212.0,
        62.0,
        50.0,
        600,
        palette.ink(0.98),
        Align::Left,
    );
    text(
        dc,
        dw,
        &format_date(now),
        24.0,
        76.0,
        226.0,
        22.0,
        12.5,
        500,
        palette.ink(0.62),
        Align::Left,
    );
    // Small Bloom accent dot, level with the top of the time.
    fill_circle(dc, WIDTH - 25.0, 28.0, 3.5, palette.accent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_card_size_is_stable() {
        assert_eq!((WIDTH, crate::geometry::CLOCK_HEIGHT_DIP), (280.0, 112.0));
    }
}
