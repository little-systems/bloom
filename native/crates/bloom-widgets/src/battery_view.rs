//! Battery widget painter for the square (200×200) and tile (412×200) footprints. Apple-style
//! radial charge ring around the percentage with a calm status label, in neutral theme ink only.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{stroke_arc, stroke_ring, text, Align};
use crate::settings::WidgetSettings;
use crate::theme::Palette;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatteryInfo {
    /// `None` on desktops without a battery (or when Windows reports an unknown percentage).
    pub percent: Option<u8>,
    pub charging: bool,
    pub plugged_in: bool,
}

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
    stroke_ring(dc, gfx, cx, cy, r, stroke, palette.ink(0.14));
    if let Some(fraction) = fraction {
        let fraction = fraction.clamp(0.0, 1.0);
        if fraction > 0.0 {
            // Start at 12 o'clock and sweep clockwise; a tiny minimum keeps 1-2% visible.
            let sweep = (360.0 * fraction).max(4.0);
            stroke_arc(dc, gfx, cx, cy, r, -90.0, sweep, stroke, palette.ink(0.92));
        }
    }
}

pub fn paint_battery(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    size: WidgetSize,
    settings: &WidgetSettings,
    battery: BatteryInfo,
) {
    let palette = Palette::from_settings(settings);
    let percent = battery.percent_label();
    let status = battery.status_label();
    let fraction = battery.fraction();
    match size {
        WidgetSize::Square => {
            let (cx, cy, r, stroke) = (100.0, 96.0, 54.0, 9.5);
            paint_ring(dc, gfx, cx, cy, r, stroke, fraction, palette);
            text(
                dc,
                dw,
                &percent,
                22.0,
                68.0,
                156.0,
                56.0,
                30.0,
                600,
                palette.ink(0.95),
                Align::Center,
            );
            text(
                dc,
                dw,
                status,
                12.0,
                160.0,
                176.0,
                20.0,
                11.0,
                500,
                palette.muted(),
                Align::Center,
            );
        }
        WidgetSize::Tile => {
            let (cx, cy, r, stroke) = (96.0, 100.0, 58.0, 10.5);
            paint_ring(dc, gfx, cx, cy, r, stroke, fraction, palette);
            text(
                dc,
                dw,
                &percent,
                38.0,
                74.0,
                116.0,
                52.0,
                28.0,
                600,
                palette.ink(0.95),
                Align::Center,
            );
            text(
                dc,
                dw,
                "Battery",
                184.0,
                66.0,
                204.0,
                18.0,
                11.0,
                500,
                palette.muted(),
                Align::Left,
            );
            text(
                dc,
                dw,
                status,
                184.0,
                88.0,
                204.0,
                40.0,
                25.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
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
}
