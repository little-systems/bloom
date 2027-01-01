//! Settings the widget host reads from Bloom's existing flat `settings.json` model.
//! The crate never writes settings; the Tauri backend (or future native shell) owns persistence.

use serde::{Deserialize, Serialize};

pub const ENABLED_KEY: &str = "bloom-widgets-enabled";
pub const LAYOUT_KEY: &str = "bloom-widgets";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeMode {
    Dark,
    Light,
    Custom,
    Adaptive,
}

impl ThemeMode {
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("light") => ThemeMode::Light,
            Some("custom") => ThemeMode::Custom,
            Some("adaptive") => ThemeMode::Adaptive,
            _ => ThemeMode::Dark,
        }
    }
}

/// Glass treatment behind widget cards (`bloom-widgets-blur`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlurStyle {
    #[default]
    Off,
    /// Soft frosted backdrop with a moderate theme tint.
    Frosted,
    /// Clearer, color-boosted backdrop with a diagonal specular sheen and brighter rim.
    Liquid,
}

impl BlurStyle {
    pub fn from_setting(value: Option<&str>) -> Self {
        match value
            .map(|text| text.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("liquid" | "liquid-glass" | "liquidglass") => BlurStyle::Liquid,
            Some("true" | "on" | "frosted" | "blur") => BlurStyle::Frosted,
            _ => BlurStyle::Off,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeatherData {
    /// Cached temperature in the user's chosen unit (`bloom-weather-cached-temp`).
    pub temperature: Option<f32>,
    /// True when `bloom-temp-unit` is `"fahrenheit"`.
    pub unit_fahrenheit: bool,
    /// Weather condition key (`weather.conditions.partlyCloudy`) or legacy English label.
    pub condition: String,
    /// City name selected/detected by Bloom (`bloom-weather-city`).
    pub city: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetSettings {
    pub time24h: bool,
    pub monday_first: bool,
    pub theme_mode: ThemeMode,
    /// Accent colour from `bloom-theme-color` (or the system accent for adaptive mode, supplied
    /// by the embedding shell).
    pub accent: [u8; 3],
    /// `bloom-theme-opacity` (0.1..=1.0, default 0.8): the flat surface alpha used by Bloom.
    pub opacity: f32,
    /// `bloom-theme-saturation` (0.0..=1.0, default 0.5) for custom/adaptive themes.
    pub saturation: f32,
    /// `bloom-theme-brightness` (0.0..=1.0, default 0.15) for custom/adaptive themes.
    pub brightness: f32,
    /// Cached weather data written by Bloom's weather hook.
    pub weather: WeatherData,
    /// `bloom-widgets-blur` (default off): host-backdrop glass treatment behind widget cards.
    pub blur_style: BlurStyle,
}

impl Default for WidgetSettings {
    fn default() -> Self {
        Self {
            time24h: false,
            monday_first: false,
            theme_mode: ThemeMode::Dark,
            accent: [0, 122, 255],
            opacity: 0.8,
            saturation: 0.5,
            brightness: 0.15,
            weather: WeatherData::default(),
            blur_style: BlurStyle::Off,
        }
    }
}

fn parse_unit(value: Option<String>, fallback: f32) -> f32 {
    value
        .and_then(|text| text.parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0.0, 1.0))
        .unwrap_or(fallback)
}

impl WidgetSettings {
    /// Builds settings from any flat key -> string lookup (the Tauri settings cache, a parsed
    /// `settings.json`, or a test map).
    pub fn from_getter(get: impl Fn(&str) -> Option<String>) -> Self {
        let default = Self::default();
        let accent = get("bloom-theme-color")
            .and_then(|value| parse_hex_color(&value))
            .unwrap_or(default.accent);
        let opacity = get("bloom-theme-opacity")
            .and_then(|value| value.parse::<f32>().ok())
            .filter(|value| value.is_finite())
            .map(|value| value.clamp(0.1, 1.0))
            .unwrap_or(default.opacity);
        let weather = WeatherData {
            temperature: get("bloom-weather-cached-temp")
                .and_then(|value| value.trim().parse::<f32>().ok())
                .filter(|value| value.is_finite()),
            unit_fahrenheit: get("bloom-temp-unit").as_deref() == Some("fahrenheit"),
            condition: get("bloom-weather-cached-condition").unwrap_or_default(),
            city: get("bloom-weather-city")
                .map(|value| value.trim().to_string())
                .unwrap_or_default(),
        };
        Self {
            time24h: get("bloom-time-format-24h").as_deref() == Some("true"),
            monday_first: get("bloom-calendar-monday-first").as_deref() == Some("true"),
            theme_mode: ThemeMode::from_setting(get("bloom-theme-mode").as_deref()),
            accent,
            opacity,
            saturation: parse_unit(get("bloom-theme-saturation"), default.saturation),
            brightness: parse_unit(get("bloom-theme-brightness"), default.brightness),
            weather,
            blur_style: BlurStyle::from_setting(get("bloom-widgets-blur").as_deref()),
        }
    }
}

/// Parses `#rgb` or `#rrggbb`; returns `None` for invalid colours.
pub fn parse_hex_color(value: &str) -> Option<[u8; 3]> {
    let hex = value.trim().strip_prefix('#')?;
    match hex.len() {
        3 => {
            let mut out = [0u8; 3];
            for (i, ch) in hex.chars().enumerate() {
                let digit = ch.to_digit(16)? as u8;
                out[i] = digit * 17;
            }
            Some(out)
        }
        6 => {
            let mut out = [0u8; 3];
            for i in 0..3 {
                out[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
            }
            Some(out)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn settings_from_pairs(pairs: &[(&str, &str)]) -> WidgetSettings {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        WidgetSettings::from_getter(|key| map.get(key).cloned())
    }

    #[test]
    fn missing_keys_use_bloom_defaults() {
        let settings = settings_from_pairs(&[]);
        assert_eq!(settings, WidgetSettings::default());
        assert!(!settings.time24h);
        assert!(!settings.monday_first);
        assert!((settings.opacity - 0.8).abs() < 0.001);
        assert!((settings.saturation - 0.5).abs() < 0.001);
        assert!((settings.brightness - 0.15).abs() < 0.001);
        assert_eq!(settings.blur_style, BlurStyle::Off);
    }

    #[test]
    fn reads_widget_glass_setting() {
        let frosted = settings_from_pairs(&[("bloom-widgets-blur", "true")]);
        assert_eq!(frosted.blur_style, BlurStyle::Frosted);
        let named = settings_from_pairs(&[("bloom-widgets-blur", "frosted")]);
        assert_eq!(named.blur_style, BlurStyle::Frosted);
        let liquid = settings_from_pairs(&[("bloom-widgets-blur", "liquid")]);
        assert_eq!(liquid.blur_style, BlurStyle::Liquid);
        let off = settings_from_pairs(&[("bloom-widgets-blur", "false")]);
        assert_eq!(off.blur_style, BlurStyle::Off);
    }

    #[test]
    fn reads_weather_cache_and_unit() {
        let settings = settings_from_pairs(&[
            ("bloom-weather-cached-temp", "18.4"),
            (
                "bloom-weather-cached-condition",
                "weather.conditions.partlyCloudy",
            ),
            ("bloom-weather-city", " Toronto "),
            ("bloom-temp-unit", "fahrenheit"),
        ]);
        assert_eq!(settings.weather.temperature, Some(18.4));
        assert!(settings.weather.unit_fahrenheit);
        assert_eq!(
            settings.weather.condition,
            "weather.conditions.partlyCloudy"
        );
        assert_eq!(settings.weather.city, "Toronto");
        let missing = settings_from_pairs(&[("bloom-weather-cached-temp", "nan")]);
        assert_eq!(missing.weather.temperature, None);
    }

    #[test]
    fn reads_time_calendar_and_theme_values() {
        let settings = settings_from_pairs(&[
            ("bloom-time-format-24h", "true"),
            ("bloom-calendar-monday-first", "true"),
            ("bloom-theme-mode", "light"),
            ("bloom-theme-color", "#ff9f0a"),
            ("bloom-theme-opacity", "0.65"),
            ("bloom-theme-saturation", "0.9"),
            ("bloom-theme-brightness", "0.35"),
        ]);
        assert!(settings.time24h);
        assert!(settings.monday_first);
        assert_eq!(settings.theme_mode, ThemeMode::Light);
        assert_eq!(settings.accent, [255, 159, 10]);
        assert!((settings.opacity - 0.65).abs() < 0.001);
        assert!((settings.saturation - 0.9).abs() < 0.001);
        assert!((settings.brightness - 0.35).abs() < 0.001);
    }

    #[test]
    fn invalid_values_fall_back_and_ranges_clamp() {
        let settings = settings_from_pairs(&[
            ("bloom-theme-color", "not-a-colour"),
            ("bloom-theme-opacity", "9"),
            ("bloom-theme-saturation", "-2"),
            ("bloom-theme-brightness", "4"),
            ("bloom-theme-mode", "weird"),
        ]);
        assert_eq!(settings.accent, WidgetSettings::default().accent);
        assert_eq!(settings.opacity, 1.0);
        assert_eq!(settings.saturation, 0.0);
        assert_eq!(settings.brightness, 1.0);
        assert_eq!(settings.theme_mode, ThemeMode::Dark);
        assert_eq!(parse_hex_color("#0af"), Some([0, 170, 255]));
        assert_eq!(parse_hex_color("007AFF"), None);
        assert_eq!(parse_hex_color("#12"), None);
    }
}
