//! Battery widget painter for the square (200×200) and tile (412×200) footprints, modelled on
//! macOS's Batteries widget: circular gauges with a device glyph in the centre (2×2 on the square,
//! a row of four on the tile), green rings (red when low) and quiet empty slots.

use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1,
    D2D1_INTERPOLATION_MODE_LINEAR,
};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use crate::devices::DeviceBattery;
use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{fill_circle, fill_round, line, stroke_arc, stroke_ring, stroke_round, Color};
use crate::photo::{self, ImageFrame};
use crate::settings::WidgetSettings;
use crate::theme::Palette;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatteryInfo {
    /// `None` on desktops without a battery (or when Windows reports an unknown percentage).
    pub percent: Option<u8>,
    pub charging: bool,
    pub plugged_in: bool,
}

#[cfg(test)]
impl BatteryInfo {
    pub fn status_label(self) -> &'static str {
        match (self.percent, self.charging, self.plugged_in) {
            (None, _, _) => "No battery",
            (Some(_), true, _) => "Charging",
            (Some(_), false, true) => "Plugged in",
            (Some(_), false, false) => "On battery",
        }
    }

    pub fn percent_label(self) -> String {
        match self.percent {
            Some(percent) => format!("{}%", percent.min(100)),
            None => "—".to_string(),
        }
    }

    pub fn fraction(self) -> Option<f32> {
        self.percent.map(|p| p.min(100) as f32 / 100.0)
    }
}

/// Draws a radial charge ring (track + progress arc) in the given colour.
#[allow(clippy::too_many_arguments)]
pub fn paint_colored_ring(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    r: f32,
    stroke: f32,
    fraction: Option<f32>,
    track: Color,
    fill: Color,
) {
    stroke_ring(dc, gfx, cx, cy, r, stroke, track);
    if let Some(fraction) = fraction {
        let fraction = fraction.clamp(0.0, 1.0);
        if fraction > 0.0 {
            let sweep = (360.0 * fraction).max(4.0);
            stroke_arc(dc, gfx, cx, cy, r, -90.0, sweep, stroke, fill);
        }
    }
}

/// Neutral ring helper still used by the gallery preview.
#[allow(clippy::too_many_arguments)]
pub fn paint_ring(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    cx: f32,
    cy: f32,
    r: f32,
    stroke: f32,
    fraction: Option<f32>,
    palette: Palette,
) {
    paint_colored_ring(
        dc,
        gfx,
        cx,
        cy,
        r,
        stroke,
        fraction,
        palette.ink(0.14),
        palette.ink(0.92),
    );
}

fn ring_color(level: u8, charging: bool) -> Color {
    if level <= 20 && !charging {
        Color::rgb(1.0, 0.27, 0.23)
    } else {
        Color::rgb(0.19, 0.82, 0.35)
    }
}

fn paint_device_glyph(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    kind: &str,
    cx: f32,
    cy: f32,
    size: f32,
    palette: Palette,
) {
    let ink = palette.ink(0.92);
    let s = size;
    match kind {
        "pc" => {
            // Laptop: screen + base.
            let stroke = (s * 0.085).max(1.5);
            stroke_round(
                dc,
                cx - s * 0.50,
                cy - s * 0.40,
                s,
                s * 0.64,
                s * 0.11,
                stroke,
                ink,
            );
            line(
                dc,
                gfx,
                cx - s * 0.66,
                cy + s * 0.42,
                cx + s * 0.66,
                cy + s * 0.42,
                stroke,
                ink,
            );
        }
        "earbuds" => {
            for side in [-1.0_f32, 1.0_f32] {
                let bx = cx + side * s * 0.26;
                fill_circle(dc, bx, cy - s * 0.16, s * 0.15, ink);
                line(
                    dc,
                    gfx,
                    bx + side * s * 0.06,
                    cy - s * 0.04,
                    bx + side * s * 0.06,
                    cy + s * 0.34,
                    s * 0.13,
                    ink,
                );
            }
        }
        "headphones" => {
            stroke_arc(dc, gfx, cx, cy + s * 0.04, s * 0.40, 180.0, 180.0, 2.2, ink);
            fill_round(
                dc,
                cx - s * 0.52,
                cy + s * 0.04,
                s * 0.24,
                s * 0.42,
                2.4,
                ink,
            );
            fill_round(
                dc,
                cx + s * 0.28,
                cy + s * 0.04,
                s * 0.24,
                s * 0.42,
                2.4,
                ink,
            );
        }
        "speaker" => {
            fill_round(
                dc,
                cx - s * 0.28,
                cy - s * 0.42,
                s * 0.56,
                s * 0.84,
                3.5,
                ink,
            );
            fill_circle(dc, cx, cy + s * 0.16, s * 0.13, palette.bg);
            fill_circle(dc, cx, cy - s * 0.20, s * 0.07, palette.bg);
        }
        "mouse" => {
            stroke_round(
                dc,
                cx - s * 0.30,
                cy - s * 0.44,
                s * 0.60,
                s * 0.88,
                s * 0.30,
                2.0,
                ink,
            );
            line(dc, gfx, cx, cy - s * 0.40, cx, cy - s * 0.08, 1.8, ink);
        }
        "keyboard" => {
            stroke_round(
                dc,
                cx - s * 0.52,
                cy - s * 0.30,
                s * 1.04,
                s * 0.60,
                3.0,
                1.9,
                ink,
            );
            for row in 0..2 {
                for col in 0..3 {
                    fill_circle(
                        dc,
                        cx + (col as f32 - 1.0) * s * 0.26,
                        cy + (row as f32 - 0.5) * s * 0.22,
                        s * 0.065,
                        ink,
                    );
                }
            }
        }
        "gamepad" => {
            fill_round(
                dc,
                cx - s * 0.52,
                cy - s * 0.26,
                s * 1.04,
                s * 0.52,
                s * 0.22,
                ink,
            );
            fill_circle(dc, cx - s * 0.24, cy, s * 0.07, palette.bg);
            fill_circle(dc, cx + s * 0.28, cy - s * 0.06, s * 0.06, palette.bg);
            fill_circle(dc, cx + s * 0.40, cy + s * 0.08, s * 0.06, palette.bg);
        }
        "phone" => {
            stroke_round(
                dc,
                cx - s * 0.26,
                cy - s * 0.44,
                s * 0.52,
                s * 0.88,
                3.2,
                2.0,
                ink,
            );
            fill_circle(dc, cx, cy + s * 0.30, s * 0.055, ink);
        }
        "watch" | "wearable" => {
            stroke_round(
                dc,
                cx - s * 0.30,
                cy - s * 0.30,
                s * 0.60,
                s * 0.60,
                3.8,
                2.0,
                ink,
            );
            line(
                dc,
                gfx,
                cx - s * 0.14,
                cy - s * 0.30,
                cx - s * 0.14,
                cy - s * 0.48,
                2.0,
                ink,
            );
            line(
                dc,
                gfx,
                cx + s * 0.14,
                cy - s * 0.30,
                cx + s * 0.14,
                cy - s * 0.48,
                2.0,
                ink,
            );
            line(
                dc,
                gfx,
                cx - s * 0.14,
                cy + s * 0.30,
                cx - s * 0.14,
                cy + s * 0.48,
                2.0,
                ink,
            );
            line(
                dc,
                gfx,
                cx + s * 0.14,
                cy + s * 0.30,
                cx + s * 0.14,
                cy + s * 0.48,
                2.0,
                ink,
            );
        }
        _ => {
            stroke_ring(dc, gfx, cx, cy, s * 0.46, 2.0, ink);
            fill_circle(dc, cx, cy, s * 0.14, ink);
        }
    }
}

struct Slot {
    kind: String,
    level: u8,
    charging: bool,
}

fn slot_from_device(device: &DeviceBattery) -> Option<Slot> {
    let level = device.gauge_level()?;
    Some(Slot {
        kind: device.kind.clone(),
        level,
        charging: device.charging,
    })
}

/// Draws one of Bloom's embedded device-art renders centred in a `box` square.
fn paint_device_art(
    dc: &ID2D1DeviceContext,
    frame: &ImageFrame,
    cx: f32,
    cy: f32,
    box_size: f32,
) -> bool {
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
                width: frame.width,
                height: frame.height,
            },
            Some(frame.pixels.as_ptr() as *const core::ffi::c_void),
            frame.width * 4,
            &props,
        ) else {
            return false;
        };
        let half = box_size / 2.0;
        let dest = D2D_RECT_F {
            left: cx - half,
            top: cy - half,
            right: cx + half,
            bottom: cy + half,
        };
        let src = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: frame.width as f32,
            bottom: frame.height as f32,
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
    true
}

#[allow(clippy::too_many_arguments)]
fn paint_slot(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    slot: Option<&Slot>,
    cx: f32,
    cy: f32,
    r: f32,
    stroke: f32,
    glyph_size: f32,
    palette: Palette,
) {
    let track = palette.ink(0.10);
    match slot {
        Some(slot) => {
            paint_colored_ring(
                dc,
                gfx,
                cx,
                cy,
                r,
                stroke,
                Some(slot.level as f32 / 100.0),
                track,
                ring_color(slot.level, slot.charging),
            );
            let inner_diameter = (r - stroke / 2.0) * 2.0;
            let outer_diameter = inner_diameter + stroke * 2.0;
            if slot.kind != "pc" && slot.kind != "device" {
                if let Some(frame) = photo::device_art(&slot.kind) {
                    // Bloom's connected-device art has different built-in bounds per device; a
                    // box just over half the ring keeps every visual at a similar weight inside
                    // the circle instead of filling it or looking tiny.
                    if paint_device_art(dc, frame, cx, cy, outer_diameter * 0.55) {
                        return;
                    }
                }
            }
            paint_device_glyph(dc, gfx, &slot.kind, cx, cy, glyph_size, palette);
        }
        None => {
            // Empty slot: just the quiet ring, like macOS's Batteries widget.
            stroke_ring(dc, gfx, cx, cy, r, stroke, palette.ink(0.09));
        }
    }
}

pub fn paint_battery(
    dc: &ID2D1DeviceContext,
    _dw: &IDWriteFactory,
    gfx: &Gfx,
    size: WidgetSize,
    settings: &WidgetSettings,
    battery: BatteryInfo,
    devices: &[DeviceBattery],
) {
    let palette = Palette::from_settings(settings);
    let mut slots: Vec<Slot> = Vec::new();
    if let Some(percent) = battery.percent {
        slots.push(Slot {
            kind: "pc".to_string(),
            level: percent.min(100),
            charging: battery.charging,
        });
    }
    for device in devices {
        if let Some(slot) = slot_from_device(device) {
            slots.push(slot);
        }
    }
    match size {
        WidgetSize::Square => {
            // 2×2 macOS-style ring grid: ~31% of the card per ring, with matching ring strokes.
            let centers = [(59.0, 59.0), (141.0, 59.0), (59.0, 141.0), (141.0, 141.0)];
            let (r, stroke) = (28.0, 6.0);
            let glyph = (2.0 * r + stroke) * 0.33;
            for (index, (cx, cy)) in centers.into_iter().enumerate() {
                paint_slot(dc, gfx, slots.get(index), cx, cy, r, stroke, glyph, palette);
            }
        }
        WidgetSize::Tile => {
            // Four evenly spaced rings across the 412×200 tile (~34% of card height each).
            let centers = [
                (62.0, 100.0),
                (158.0, 100.0),
                (254.0, 100.0),
                (350.0, 100.0),
            ];
            let (r, stroke) = (31.0, 6.5);
            let glyph = (2.0 * r + stroke) * 0.33;
            for (index, (cx, cy)) in centers.into_iter().enumerate() {
                paint_slot(dc, gfx, slots.get(index), cx, cy, r, stroke, glyph, palette);
            }
        }
    }
}

/// Standard registry entry point.
pub fn paint(ctx: &crate::registry::WidgetPaintCtx) {
    paint_battery(
        ctx.dc,
        ctx.dw,
        ctx.gfx,
        ctx.size,
        ctx.settings,
        ctx.battery,
        ctx.battery_devices,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_cover_battery_states() {
        let none = BatteryInfo::default();
        assert_eq!(none.percent_label(), "—");
        assert_eq!(none.status_label(), "No battery");
        assert_eq!(none.fraction(), None);
        let discharging = BatteryInfo {
            percent: Some(64),
            charging: false,
            plugged_in: false,
        };
        assert_eq!(discharging.percent_label(), "64%");
        assert_eq!(discharging.status_label(), "On battery");
        assert_eq!(discharging.fraction(), Some(0.64));
        let charging = BatteryInfo {
            percent: Some(100),
            charging: true,
            plugged_in: true,
        };
        assert_eq!(charging.status_label(), "Charging");
        let plugged = BatteryInfo {
            percent: Some(99),
            charging: false,
            plugged_in: true,
        };
        assert_eq!(plugged.status_label(), "Plugged in");
    }

    #[test]
    fn low_battery_rings_turn_red_except_when_charging() {
        assert_eq!(ring_color(15, false), Color::rgb(1.0, 0.27, 0.23));
        assert_eq!(ring_color(15, true), Color::rgb(0.19, 0.82, 0.35));
        assert_eq!(ring_color(80, false), Color::rgb(0.19, 0.82, 0.35));
    }
}
