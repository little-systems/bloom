//! Battery widget painter for the square (200×200) and tile (412×200) footprints. Minimal: a large
//! percentage, a status line and a slim level bar in the neutral theme ink (no accent colours).

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{fill_round, text, Align};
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
}

fn level_bar(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fraction: f32,
    palette: Palette,
) {
    fill_round(dc, x, y, w, h, h / 2.0, palette.ink(0.14));
    let filled = (w * fraction.clamp(0.0, 1.0)).max(h);
    fill_round(dc, x, y, filled, h, h / 2.0, palette.ink(0.86));
}

pub fn paint_battery(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    _gfx: &Gfx,
    size: WidgetSize,
    settings: &WidgetSettings,
    battery: BatteryInfo,
) {
    let palette = Palette::from_settings(settings);
    let percent = battery.percent_label();
    let status = battery.status_label();
    let fraction = battery.percent.unwrap_or(0) as f32 / 100.0;
    match size {
        WidgetSize::Square => {
            text(
                dc,
                dw,
                &percent,
                10.0,
                52.0,
                180.0,
                58.0,
                40.0,
                600,
                palette.ink(0.95),
                Align::Center,
            );
            text(
                dc,
                dw,
                status,
                10.0,
                112.0,
                180.0,
                20.0,
                10.5,
                500,
                palette.muted(),
                Align::Center,
            );
            if battery.percent.is_some() {
                level_bar(dc, 62.0, 150.0, 76.0, 5.0, fraction, palette);
            }
        }
        WidgetSize::Tile => {
            text(
                dc,
                dw,
                &percent,
                28.0,
                40.0,
                304.0,
                72.0,
                52.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
            text(
                dc,
                dw,
                status,
                30.0,
                114.0,
                300.0,
                22.0,
                12.5,
                500,
                palette.muted(),
                Align::Left,
            );
            if battery.percent.is_some() {
                level_bar(dc, 30.0, 150.0, 140.0, 5.0, fraction, palette);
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
        let discharging = BatteryInfo {
            percent: Some(64),
            charging: false,
            plugged_in: false,
        };
        assert_eq!(discharging.percent_label(), "64%");
        assert_eq!(discharging.status_label(), "On battery");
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
