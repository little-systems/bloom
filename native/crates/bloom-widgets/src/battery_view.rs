//! Battery widget painter for the square (200×200) and tile (412×200) footprints, modelled on
//! macOS's Batteries widget: circular gauges with a device glyph in the centre (2×2 on the square,
//! a row of four on the tile), green rings (red when low) and quiet empty slots.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::devices::DeviceBattery;
use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{fill_circle, fill_round, line, stroke_arc, stroke_ring, stroke_round, Color};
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
            stroke_round(dc, cx - s * 0.50, cy - s * 0.42, s, s * 0.66, 2.4, 1.9, ink);
            line(
                dc,
                gfx,
                cx - s * 0.66,
                cy + s * 0.42,
                cx + s * 0.66,
                cy + s * 0.42,
                2.0,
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
            stroke_ring(dc, gfx, cx, cy, s * 0.34, 2.0, ink);
            fill_circle(dc, cx, cy, s * 0.10, ink);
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
            let centers = [(62.0, 62.0), (138.0, 62.0), (62.0, 138.0), (138.0, 138.0)];
            for (index, (cx, cy)) in centers.into_iter().enumerate() {
                paint_slot(dc, gfx, slots.get(index), cx, cy, 29.0, 6.5, 22.0, palette);
            }
        }
        WidgetSize::Tile => {
            let centers = [
                (72.0, 100.0),
                (161.0, 100.0),
                (250.0, 100.0),
                (339.0, 100.0),
            ];
            for (index, (cx, cy)) in centers.into_iter().enumerate() {
                paint_slot(dc, gfx, slots.get(index), cx, cy, 34.0, 7.5, 26.0, palette);
            }
        }
    }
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
