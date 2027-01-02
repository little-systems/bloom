//! Weather widget: pure label/glyph mapping from Bloom's cached weather settings + painter for the
//! square (200×200) and tile (412×200) footprints. Neutral theme ink only, no accent colours.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{fill_circle, fill_round, line, stroke_ring, text, Align};
use crate::settings::{WeatherCondition, WeatherData, WidgetSettings};
use crate::theme::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherGlyph {
    Sun,
    Cloud,
    Rain,
    Snow,
    Storm,
    Fog,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeatherPresentation {
    pub condition: WeatherCondition,
    /// English fallback label (also used by tests and neutral previews).
    pub label: &'static str,
    pub glyph: WeatherGlyph,
}

/// Maps Bloom's condition key (`weather.conditions.partlyCloudy`) or legacy English label
/// (`Partly Cloudy`) to a condition category, display label and vector glyph.
pub fn present_condition(condition: &str) -> WeatherPresentation {
    let trimmed = condition.trim();
    let trimmed = trimmed
        .strip_prefix("weather.conditions.")
        .unwrap_or(trimmed);
    let normalized: String = trimmed
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    let (condition, label, glyph) = match normalized.as_str() {
        "clear" | "sunny" => (WeatherCondition::Clear, "Clear", WeatherGlyph::Sun),
        "mostlyclear" => (
            WeatherCondition::MostlyClear,
            "Mostly Clear",
            WeatherGlyph::Sun,
        ),
        "partlycloudy" => (
            WeatherCondition::PartlyCloudy,
            "Partly Cloudy",
            WeatherGlyph::Cloud,
        ),
        "overcast" | "cloudy" => (WeatherCondition::Overcast, "Overcast", WeatherGlyph::Cloud),
        "fog" | "foggy" => (WeatherCondition::Fog, "Foggy", WeatherGlyph::Fog),
        "drizzle" | "freezingdrizzle" => (WeatherCondition::Drizzle, "Drizzle", WeatherGlyph::Rain),
        "rain" | "rainy" | "freezingrain" => (WeatherCondition::Rain, "Rainy", WeatherGlyph::Rain),
        "showers" | "rainshowers" => (
            WeatherCondition::Showers,
            "Rain Showers",
            WeatherGlyph::Rain,
        ),
        "snow" | "snowy" | "snowshowers" => (WeatherCondition::Snow, "Snowy", WeatherGlyph::Snow),
        "thunderstorm" | "stormy" => (
            WeatherCondition::Thunderstorm,
            "Stormy",
            WeatherGlyph::Storm,
        ),
        _ => (WeatherCondition::Unknown, "Weather", WeatherGlyph::Unknown),
    };
    WeatherPresentation {
        condition,
        label,
        glyph,
    }
}

pub fn temperature_label(weather: &WeatherData) -> String {
    match weather.temperature {
        Some(value) => format!("{}°", value.round() as i32),
        None => "—".to_string(),
    }
}

fn paint_glyph(
    dc: &ID2D1DeviceContext,
    gfx: &Gfx,
    glyph: WeatherGlyph,
    cx: f32,
    cy: f32,
    r: f32,
    palette: Palette,
) {
    let ink = |a: f32| palette.ink(a);
    let sun = |sx: f32, sy: f32, sr: f32| {
        fill_circle(dc, sx, sy, sr, ink(0.92));
        for ray in 0..8 {
            let angle = ray as f32 * 45.0_f32.to_radians();
            let (sin, cos) = angle.sin_cos();
            line(
                dc,
                gfx,
                sx + cos * (sr + r * 0.11),
                sy + sin * (sr + r * 0.11),
                sx + cos * (sr + r * 0.24),
                sy + sin * (sr + r * 0.24),
                (r * 0.07).max(2.0),
                ink(0.85),
            );
        }
    };
    let cloud = |ox: f32, oy: f32, s: f32| {
        fill_circle(dc, ox - s * 0.34, oy + s * 0.10, s * 0.34, ink(0.90));
        fill_circle(dc, ox - s * 0.02, oy - s * 0.08, s * 0.44, ink(0.92));
        fill_circle(dc, ox + s * 0.36, oy + s * 0.12, s * 0.30, ink(0.90));
        fill_round(
            dc,
            ox - s * 0.70,
            oy + s * 0.04,
            s * 1.40,
            s * 0.42,
            s * 0.21,
            ink(0.90),
        );
    };
    match glyph {
        WeatherGlyph::Sun => sun(cx, cy, r * 0.42),
        WeatherGlyph::Cloud => cloud(cx, cy + r * 0.12, r * 1.05),
        WeatherGlyph::Rain => {
            cloud(cx, cy - r * 0.22, r * 0.95);
            for i in -1..=1 {
                let x = cx + i as f32 * r * 0.38;
                line(
                    dc,
                    gfx,
                    x + r * 0.08,
                    cy + r * 0.38,
                    x - r * 0.08,
                    cy + r * 0.72,
                    (r * 0.08).max(2.2),
                    ink(0.72),
                );
            }
        }
        WeatherGlyph::Snow => {
            cloud(cx, cy - r * 0.22, r * 0.95);
            for i in -1..=1 {
                fill_circle(
                    dc,
                    cx + i as f32 * r * 0.40,
                    cy + r * 0.56,
                    (r * 0.075).max(2.0),
                    ink(0.80),
                );
            }
        }
        WeatherGlyph::Storm => {
            cloud(cx, cy - r * 0.22, r * 0.95);
            line(
                dc,
                gfx,
                cx + r * 0.10,
                cy + r * 0.28,
                cx - r * 0.14,
                cy + r * 0.56,
                (r * 0.09).max(2.4),
                ink(0.88),
            );
            line(
                dc,
                gfx,
                cx - r * 0.14,
                cy + r * 0.56,
                cx + r * 0.12,
                cy + r * 0.56,
                (r * 0.09).max(2.4),
                ink(0.88),
            );
            line(
                dc,
                gfx,
                cx + r * 0.12,
                cy + r * 0.56,
                cx - r * 0.06,
                cy + r * 0.82,
                (r * 0.09).max(2.4),
                ink(0.88),
            );
        }
        WeatherGlyph::Fog => {
            for i in 0..3 {
                let y = cy + (i as f32 - 1.0) * r * 0.34;
                let inset = if i == 1 { r * 0.18 } else { 0.0 };
                line(
                    dc,
                    gfx,
                    cx - r * 0.62 + inset,
                    y,
                    cx + r * 0.62 - inset,
                    y,
                    (r * 0.11).max(2.4),
                    ink(0.78),
                );
            }
        }
        WeatherGlyph::Unknown => {
            stroke_ring(dc, gfx, cx, cy, r * 0.52, (r * 0.08).max(2.0), ink(0.28));
            line(
                dc,
                gfx,
                cx - r * 0.20,
                cy,
                cx + r * 0.20,
                cy,
                (r * 0.09).max(2.2),
                ink(0.45),
            );
        }
    }
}

pub fn paint_weather(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    size: WidgetSize,
    settings: &WidgetSettings,
    weather: &WeatherData,
) {
    let palette = Palette::from_settings(settings);
    let temp = temperature_label(weather);
    let presentation = present_condition(&weather.condition);
    let condition_label = settings.strings.weather_label(presentation.condition);
    let city = if weather.city.trim().is_empty() {
        settings
            .strings
            .widget_name(crate::layout::WidgetKind::Weather, "Weather")
    } else {
        weather.city.trim()
    };
    match size {
        WidgetSize::Square => {
            text(
                dc,
                dw,
                city,
                20.0,
                16.0,
                160.0,
                18.0,
                11.5,
                500,
                palette.muted(),
                Align::Left,
            );
            text(
                dc,
                dw,
                &temp,
                18.0,
                48.0,
                124.0,
                76.0,
                46.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
            paint_glyph(dc, gfx, presentation.glyph, 152.0, 88.0, 32.0, palette);
            text(
                dc,
                dw,
                condition_label,
                20.0,
                134.0,
                160.0,
                22.0,
                12.5,
                500,
                palette.ink(0.82),
                Align::Left,
            );
        }
        WidgetSize::Tile => {
            text(
                dc,
                dw,
                city,
                28.0,
                22.0,
                220.0,
                20.0,
                12.5,
                500,
                palette.muted(),
                Align::Left,
            );
            text(
                dc,
                dw,
                &temp,
                24.0,
                46.0,
                200.0,
                94.0,
                64.0,
                600,
                palette.ink(0.95),
                Align::Left,
            );
            text(
                dc,
                dw,
                condition_label,
                30.0,
                136.0,
                220.0,
                26.0,
                14.5,
                500,
                palette.ink(0.84),
                Align::Left,
            );
            paint_glyph(dc, gfx, presentation.glyph, 326.0, 100.0, 56.0, palette);
        }
    }
}

/// Standard registry entry point.
pub fn paint(ctx: &crate::registry::WidgetPaintCtx) {
    paint_weather(
        ctx.dc,
        ctx.dw,
        ctx.gfx,
        ctx.size,
        ctx.settings,
        &ctx.settings.weather,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condition_keys_and_legacy_labels_map_to_labels_and_glyphs() {
        let key = present_condition("weather.conditions.partlyCloudy");
        assert_eq!(key.label, "Partly Cloudy");
        assert_eq!(key.glyph, WeatherGlyph::Cloud);
        let legacy = present_condition("Partly Cloudy");
        assert_eq!(legacy, key);
        assert_eq!(
            present_condition("weather.conditions.rain").glyph,
            WeatherGlyph::Rain
        );
        assert_eq!(
            present_condition("weather.conditions.thunderstorm").glyph,
            WeatherGlyph::Storm
        );
        assert_eq!(present_condition("").glyph, WeatherGlyph::Unknown);
        assert_eq!(present_condition("").label, "Weather");
    }

    #[test]
    fn temperature_label_rounds_and_handles_missing_data() {
        let mut weather = WeatherData::default();
        assert_eq!(temperature_label(&weather), "—");
        weather.temperature = Some(18.6);
        assert_eq!(temperature_label(&weather), "19°");
        weather.temperature = Some(-3.4);
        assert_eq!(temperature_label(&weather), "-3°");
    }
}
