//! Settings the widget host reads from Bloom's existing flat `settings.json` model.
//! The crate never writes settings; the Tauri backend (or future native shell) owns persistence.

use serde::{Deserialize, Serialize};

pub const ENABLED_KEY: &str = "bloom-widgets-enabled";
pub const LAYOUT_KEY: &str = "bloom-widgets";
pub const BLUR_KEY: &str = "bloom-widgets-blur";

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

    /// Light surfaces use dark ink; all other modes keep Bloom's dark glass base.
    pub fn is_light(self) -> bool {
        matches!(self, ThemeMode::Light)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetSettings {
    pub time24h: bool,
    pub monday_first: bool,
    pub theme_mode: ThemeMode,
    /// Accent colour from `bloom-theme-color` (or Bloom's default #007aff).
    pub accent: [u8; 3],
    /// `bloom-theme-opacity` (0.1..=1.0, default 0.8).
    pub opacity: f32,
    /// Live host-backdrop blur; the host falls back to solid fill if unsupported.
    pub blur: bool,
}

impl Default for WidgetSettings {
    fn default() -> Self {
        Self {
            time24h: false,
            monday_first: false,
            theme_mode: ThemeMode::Dark,
            accent: [0, 122, 255],
            opacity: 0.8,
            blur: true,
        }
    }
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
        Self {
            time24h: get("bloom-time-format-24h").as_deref() == Some("true"),
            monday_first: get("bloom-calendar-monday-first").as_deref() == Some("true"),
            theme_mode: ThemeMode::from_setting(get("bloom-theme-mode").as_deref()),
            accent,
            opacity,
            blur: get(BLUR_KEY).as_deref() != Some("false"),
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
        assert!(settings.blur);
        assert!(!settings.time24h);
        assert!(!settings.monday_first);
    }

    #[test]
    fn reads_time_calendar_theme_and_blur() {
        let settings = settings_from_pairs(&[
            ("bloom-time-format-24h", "true"),
            ("bloom-calendar-monday-first", "true"),
            ("bloom-theme-mode", "light"),
            ("bloom-theme-color", "#ff9f0a"),
            ("bloom-theme-opacity", "0.65"),
            ("bloom-widgets-blur", "false"),
        ]);
        assert!(settings.time24h);
        assert!(settings.monday_first);
        assert_eq!(settings.theme_mode, ThemeMode::Light);
        assert!(settings.theme_mode.is_light());
        assert_eq!(settings.accent, [255, 159, 10]);
        assert!((settings.opacity - 0.65).abs() < 0.001);
        assert!(!settings.blur);
    }

    #[test]
    fn invalid_values_fall_back_and_opacity_clamps() {
        let settings = settings_from_pairs(&[
            ("bloom-theme-color", "not-a-colour"),
            ("bloom-theme-opacity", "9"),
            ("bloom-theme-mode", "weird"),
        ]);
        assert_eq!(settings.accent, WidgetSettings::default().accent);
        assert_eq!(settings.opacity, 1.0);
        assert_eq!(settings.theme_mode, ThemeMode::Dark);
        assert_eq!(parse_hex_color("#0af"), Some([0, 170, 255]));
        assert_eq!(parse_hex_color("007AFF"), None);
        assert_eq!(parse_hex_color("#12"), None);
    }
}
