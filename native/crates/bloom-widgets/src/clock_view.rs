//! Clock widget painter for the square (200×200) and tile (412×200) footprints. Minimal: time and
//! date only, on Bloom's flat surface colour.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::calendar::{format_clock, format_date, LocalTime};
use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{text, Align};
use crate::settings::WidgetSettings;
use crate::theme::Palette;

pub fn paint_clock(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    _gfx: &Gfx,
    now: &LocalTime,
    size: WidgetSize,
    settings: &WidgetSettings,
) {
    let palette = Palette::from_settings(settings);
    let time = format_clock(now.hour, now.minute, settings.time24h);
    let date = format_date(now);
    match size {
        WidgetSize::Square => {
            text(
                dc,
                dw,
                &time,
                10.0,
                58.0,
                180.0,
                54.0,
                36.0,
                600,
                palette.ink(0.95),
                Align::Center,
            );
            text(
                dc,
                dw,
                &date,
                8.0,
                114.0,
                184.0,
                20.0,
                10.5,
                500,
                palette.muted(),
                Align::Center,
            );
        }
        WidgetSize::Tile => {
            text(
                dc,
                dw,
                &time,
                28.0,
                42.0,
                304.0,
                70.0,
                52.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
            text(
                dc,
                dw,
                &date,
                30.0,
                114.0,
                300.0,
                22.0,
                12.5,
                500,
                palette.muted(),
                Align::Left,
            );
        }
    }
}
