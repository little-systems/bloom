//! Settings the widget host reads from Bloom's existing flat `settings.json` model.
//! The crate never writes settings; the Tauri backend (or future native shell) owns persistence.

use serde::{Deserialize, Serialize};

use crate::layout::WidgetKind;

pub const ENABLED_KEY: &str = "bloom-widgets-enabled";
pub const LAYOUT_KEY: &str = "bloom-widgets";
pub const SCALE_KEY: &str = "bloom-widgets-scale";
pub const SCALE_MATCH_KEY: &str = "bloom-widgets-scale-match";

/// Visual styles available for Clock widgets, persisted in `WidgetInstance.state.clockStyle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockStyle {
    /// Current Bloom style: calm digital clock square, digital + analog dial tile.
    #[default]
    Signature,
    /// Minimal large digital time framed by 60 minute-tick marks around the card perimeter.
    Ticks,
    /// Analog watch face on both footprints.
    Analog,
    /// Magazine-style serif time with editorial date typography.
    Editorial,
    /// Clean split-flap display with animated digit flips.
    Split,
}

impl ClockStyle {
    pub const ALL: [ClockStyle; 5] = [
        ClockStyle::Signature,
        ClockStyle::Ticks,
        ClockStyle::Analog,
        ClockStyle::Editorial,
        ClockStyle::Split,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ClockStyle::Signature => "signature",
            ClockStyle::Ticks => "ticks",
            ClockStyle::Analog => "analog",
            ClockStyle::Editorial => "editorial",
            ClockStyle::Split => "split",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "signature" | "default" | "classic" => Some(ClockStyle::Signature),
            "ticks" | "tick" | "minimal" | "rim" | "outline" => Some(ClockStyle::Ticks),
            "analog" | "analogue" => Some(ClockStyle::Analog),
            "editorial" => Some(ClockStyle::Editorial),
            "split" | "mono" | "monospace" | "splitmono" => Some(ClockStyle::Split),
            _ => None,
        }
    }

    pub fn from_widget_state(state: &serde_json::Value) -> Self {
        state
            .get("clockStyle")
            .and_then(serde_json::Value::as_str)
            .and_then(Self::parse)
            .unwrap_or_default()
    }

    /// Writes `clockStyle` into widget state, preserving any other per-widget state.
    pub fn write_into_state(self, state: &mut serde_json::Value) {
        if !state.is_object() {
            *state = serde_json::Value::Object(serde_json::Map::new());
        }
        if let Some(obj) = state.as_object_mut() {
            obj.insert(
                "clockStyle".to_string(),
                serde_json::Value::String(self.as_str().to_string()),
            );
        }
    }
}

/// Weather condition categories used by the native Weather widget; mapped to the same
/// `weather.conditions.*` catalog keys as the React UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherCondition {
    Clear,
    MostlyClear,
    PartlyCloudy,
    Overcast,
    Fog,
    Drizzle,
    Rain,
    Showers,
    Snow,
    Thunderstorm,
    Unknown,
}

/// Localized strings painted by the native widget host (library panel, previews, widget labels and
/// empty states). The embedding shell fills these from its bundled catalogs; defaults are English
/// for standalone host usage and tests.
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetUiStrings {
    pub gallery_title: String,
    pub gallery_hint: String,
    pub done: String,
    pub name_clock: String,
    pub name_calendar: String,
    pub name_battery: String,
    pub name_weather: String,
    pub name_now_playing: String,
    pub name_photos: String,
    pub name_todo: String,
    pub name_notes: String,
    pub photos_empty_hint: String,
    pub photos_pick_title: String,
    pub photos_choose_folders: String,
    pub photos_filter_images: String,
    pub photos_filter_all_files: String,
    pub media_empty_title: String,
    pub media_empty_artist: String,
    pub notes_placeholder: String,
    pub todo_empty_title: String,
    pub todo_empty_square_hint: String,
    pub todo_empty_tile_hint: String,
    pub todo_new_task_placeholder: String,
    pub calendar_today: String,
    pub time_am: String,
    pub time_pm: String,
    pub weather_clear: String,
    pub weather_mostly_clear: String,
    pub weather_partly_cloudy: String,
    pub weather_overcast: String,
    pub weather_fog: String,
    pub weather_drizzle: String,
    pub weather_rain: String,
    pub weather_showers: String,
    pub weather_snow: String,
    pub weather_thunderstorm: String,
    pub weather_unknown: String,
    /// Standard `{{name}}` placeholder pattern for the Clock date line, e.g.
    /// `"{{weekday}}, {{month}} {{day}}"`.
    pub date_format: String,
    /// Standard `{{name}}` placeholder pattern for Calendar headings.
    pub month_year_format: String,
    pub months: [String; 12],
    pub months_short: [String; 12],
    pub weekdays_short: [String; 7],
    pub weekdays_long: [String; 7],
    pub sample_track_title: String,
    pub sample_todo_1: String,
    pub sample_todo_2: String,
    pub sample_todo_3: String,
    pub sample_note: String,
}

impl Default for WidgetUiStrings {
    fn default() -> Self {
        Self {
            gallery_title: "Widgets".into(),
            gallery_hint: "Drag out or click to add · hover a widget to resize or remove".into(),
            done: "Done".into(),
            name_clock: "Clock".into(),
            name_calendar: "Calendar".into(),
            name_battery: "Battery".into(),
            name_weather: "Weather".into(),
            name_now_playing: "Now Playing".into(),
            name_photos: "Photos".into(),
            name_todo: "To-Do".into(),
            name_notes: "Notes".into(),
            photos_empty_hint: "Pick a photo in Widget Library".into(),
            photos_pick_title: "Choose a photo".into(),
            photos_choose_folders: "Choose photo folders".into(),
            photos_filter_images: "Images".into(),
            photos_filter_all_files: "All files".into(),
            media_empty_title: "Nothing playing".into(),
            media_empty_artist: "Play something to see it here".into(),
            notes_placeholder: "Write a note…".into(),
            todo_empty_title: "No tasks yet".into(),
            todo_empty_square_hint: "Click + to add a task".into(),
            todo_empty_tile_hint: "Click + to add your first task".into(),
            todo_new_task_placeholder: "New task…".into(),
            calendar_today: "Today".into(),
            time_am: "AM".into(),
            time_pm: "PM".into(),
            weather_clear: "Clear".into(),
            weather_mostly_clear: "Mostly Clear".into(),
            weather_partly_cloudy: "Partly Cloudy".into(),
            weather_overcast: "Overcast".into(),
            weather_fog: "Foggy".into(),
            weather_drizzle: "Drizzle".into(),
            weather_rain: "Rainy".into(),
            weather_showers: "Rain Showers".into(),
            weather_snow: "Snowy".into(),
            weather_thunderstorm: "Stormy".into(),
            weather_unknown: "Weather".into(),
            date_format: "{{weekday}}, {{month}} {{day}}".into(),
            month_year_format: "{{month}} {{year}}".into(),
            months: crate::calendar::MONTHS.map(str::to_string),
            months_short: crate::calendar::MONTHS_SHORT.map(str::to_string),
            weekdays_short: crate::calendar::WEEKDAYS_SHORT_SUN0.map(str::to_string),
            weekdays_long: crate::calendar::WEEKDAYS_LONG_SUN0.map(str::to_string),
            sample_track_title: "Morning Light".into(),
            sample_todo_1: "Plan the week".into(),
            sample_todo_2: "Buy groceries".into(),
            sample_todo_3: "Call Alex".into(),
            sample_note: "Ideas for this week…".into(),
        }
    }
}

fn non_empty<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.trim().is_empty() {
        fallback
    } else {
        value
    }
}

fn fill_pattern(pattern: &str, replacements: &[(&str, &str)]) -> String {
    let mut out = pattern.to_string();
    for (name, value) in replacements {
        out = out.replace(&format!("{{{{{name}}}}}"), value);
    }
    out
}

impl WidgetUiStrings {
    pub fn widget_name<'a>(&'a self, kind: WidgetKind, fallback: &'a str) -> &'a str {
        let label = match kind {
            WidgetKind::Clock => &self.name_clock,
            WidgetKind::Calendar => &self.name_calendar,
            WidgetKind::Battery => &self.name_battery,
            WidgetKind::Weather => &self.name_weather,
            WidgetKind::NowPlaying => &self.name_now_playing,
            WidgetKind::Photos => &self.name_photos,
            WidgetKind::Todo => &self.name_todo,
            WidgetKind::Notes => &self.name_notes,
        };
        if label.trim().is_empty() {
            fallback
        } else {
            label
        }
    }

    pub fn weather_label(&self, condition: WeatherCondition) -> &str {
        let (label, fallback) = match condition {
            WeatherCondition::Clear => (&self.weather_clear, "Clear"),
            WeatherCondition::MostlyClear => (&self.weather_mostly_clear, "Mostly Clear"),
            WeatherCondition::PartlyCloudy => (&self.weather_partly_cloudy, "Partly Cloudy"),
            WeatherCondition::Overcast => (&self.weather_overcast, "Overcast"),
            WeatherCondition::Fog => (&self.weather_fog, "Foggy"),
            WeatherCondition::Drizzle => (&self.weather_drizzle, "Drizzle"),
            WeatherCondition::Rain => (&self.weather_rain, "Rainy"),
            WeatherCondition::Showers => (&self.weather_showers, "Rain Showers"),
            WeatherCondition::Snow => (&self.weather_snow, "Snowy"),
            WeatherCondition::Thunderstorm => (&self.weather_thunderstorm, "Stormy"),
            WeatherCondition::Unknown => (&self.weather_unknown, "Weather"),
        };
        non_empty(label, fallback)
    }

    pub fn month_name(&self, month: u32, short: bool) -> &str {
        let index = month.clamp(1, 12) as usize - 1;
        if short {
            let fallback = crate::calendar::MONTHS_SHORT[index];
            self.months_short
                .get(index)
                .map(String::as_str)
                .map(|name| non_empty(name, fallback))
                .unwrap_or(fallback)
        } else {
            let fallback = crate::calendar::MONTHS[index];
            self.months
                .get(index)
                .map(String::as_str)
                .map(|name| non_empty(name, fallback))
                .unwrap_or(fallback)
        }
    }

    pub fn weekday_short(&self, weekday: usize) -> &str {
        let index = weekday % 7;
        let fallback = crate::calendar::WEEKDAYS_SHORT_SUN0[index];
        self.weekdays_short
            .get(index)
            .map(String::as_str)
            .map(|name| non_empty(name, fallback))
            .unwrap_or(fallback)
    }

    pub fn weekday_long(&self, weekday: usize) -> &str {
        let index = weekday % 7;
        let fallback = crate::calendar::WEEKDAYS_LONG_SUN0[index];
        self.weekdays_long
            .get(index)
            .map(String::as_str)
            .map(|name| non_empty(name, fallback))
            .unwrap_or(fallback)
    }

    pub fn format_clock(&self, hour: u32, minute: u32, time24h: bool) -> String {
        if time24h {
            format!("{:02}:{minute:02}", hour % 24)
        } else {
            let (h12, suffix) = match hour % 24 {
                0 => (12, self.time_am.as_str()),
                1..=11 => (hour % 24, self.time_am.as_str()),
                12 => (12, self.time_pm.as_str()),
                h => (h - 12, self.time_pm.as_str()),
            };
            format!("{h12}:{minute:02} {suffix}")
        }
    }

    pub fn format_date(&self, now: &crate::calendar::LocalTime) -> String {
        let weekday = self.weekday_long(now.weekday as usize);
        let month = self.month_name(now.month, false);
        let day = now.day.to_string();
        let pattern = non_empty(&self.date_format, "{{weekday}}, {{month}} {{day}}");
        fill_pattern(
            pattern,
            &[("weekday", weekday), ("month", month), ("day", &day)],
        )
    }

    pub fn format_month_year(&self, year: i32, month: u32) -> String {
        self.format_month_year_styled(year, month, false)
    }

    pub fn format_month_year_short(&self, year: i32, month: u32) -> String {
        self.format_month_year_styled(year, month, true)
    }

    fn format_month_year_styled(&self, year: i32, month: u32, short: bool) -> String {
        let month = self.month_name(month, short);
        let year = year.to_string();
        let pattern = non_empty(&self.month_year_format, "{{month}} {{year}}");
        fill_pattern(pattern, &[("month", month), ("year", &year)])
    }
}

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
    /// `bloom-widgets-blur` (default off): frosted host-backdrop blur behind widget cards.
    pub blur: bool,
    /// Effective widget scale multiplier (from `bloom-widgets-scale`, or `bloom-scale` when the
    /// setting is `"match"`). Default 1.0 keeps the macOS footprint sizes.
    pub widget_scale: f32,
    /// Localized native-host labels (boxed to keep `WidgetSettings`/`Command` small).
    pub strings: Box<WidgetUiStrings>,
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
            blur: false,
            widget_scale: 1.0,
            strings: Box::new(WidgetUiStrings::default()),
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
        let parse_scale = |value: &str| {
            value
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|scale| scale.is_finite())
                .map(|scale| scale.clamp(0.5, 2.0))
        };
        let raw_scale = get(SCALE_KEY)
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty());
        let match_interface = get(SCALE_MATCH_KEY).as_deref() == Some("true")
            || matches!(
                raw_scale.as_deref(),
                Some("match" | "interface" | "auto" | "follow")
            );
        let widget_scale = if match_interface {
            get("bloom-scale")
                .and_then(|value| parse_scale(&value))
                .unwrap_or(1.0)
        } else {
            raw_scale.as_deref().and_then(parse_scale).unwrap_or(1.0)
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
            blur: matches!(
                get("bloom-widgets-blur")
                    .map(|text| text.trim().to_ascii_lowercase())
                    .as_deref(),
                Some("true" | "on" | "frosted" | "blur")
            ),
            widget_scale,
            strings: default.strings,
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
        assert!(!settings.blur);
    }

    #[test]
    fn reads_widget_blur_setting() {
        assert!(settings_from_pairs(&[("bloom-widgets-blur", "true")]).blur);
        assert!(settings_from_pairs(&[("bloom-widgets-blur", "frosted")]).blur);
        assert!(settings_from_pairs(&[("bloom-widgets-blur", "on")]).blur);
        assert!(!settings_from_pairs(&[("bloom-widgets-blur", "false")]).blur);
        // Legacy liquid-glass values are treated as off now that the option is removed.
        assert!(!settings_from_pairs(&[("bloom-widgets-blur", "liquid")]).blur);
    }

    #[test]
    fn reads_widget_scale_independent_or_matched_to_interface_scale() {
        assert_eq!(settings_from_pairs(&[]).widget_scale, 1.0);
        assert_eq!(
            settings_from_pairs(&[("bloom-widgets-scale", "1.15")]).widget_scale,
            1.15
        );
        assert_eq!(
            settings_from_pairs(&[
                ("bloom-widgets-scale", "1.2"),
                ("bloom-widgets-scale-match", "true"),
                ("bloom-scale", "0.9"),
            ])
            .widget_scale,
            0.9
        );
        assert_eq!(
            settings_from_pairs(&[("bloom-widgets-scale", "match"), ("bloom-scale", "0.9"),])
                .widget_scale,
            0.9
        );
        assert_eq!(
            settings_from_pairs(&[("bloom-widgets-scale", "0.1")]).widget_scale,
            0.5
        );
        assert_eq!(
            settings_from_pairs(&[("bloom-widgets-scale", "bogus")]).widget_scale,
            1.0
        );
    }

    #[test]
    fn clock_style_parses_aliases_and_round_trips_through_widget_state() {
        assert_eq!(ClockStyle::default(), ClockStyle::Signature);
        for style in ClockStyle::ALL {
            assert_eq!(ClockStyle::parse(style.as_str()), Some(style));
        }
        assert_eq!(ClockStyle::parse(" MONO "), Some(ClockStyle::Split));
        assert_eq!(ClockStyle::parse("monospace"), Some(ClockStyle::Split));
        assert_eq!(ClockStyle::parse("minimal"), Some(ClockStyle::Ticks));
        assert_eq!(ClockStyle::parse("default"), Some(ClockStyle::Signature));
        assert_eq!(ClockStyle::parse("unknown"), None);
        assert_eq!(
            ClockStyle::from_widget_state(&serde_json::json!({ "clockStyle": "nope" })),
            ClockStyle::Signature
        );
        let mut state = serde_json::json!({ "note": 1 });
        ClockStyle::Editorial.write_into_state(&mut state);
        assert_eq!(state["note"], 1);
        assert_eq!(state["clockStyle"], "editorial");
        assert_eq!(ClockStyle::from_widget_state(&state), ClockStyle::Editorial);
        let mut empty = serde_json::Value::Null;
        ClockStyle::Analog.write_into_state(&mut empty);
        assert_eq!(ClockStyle::from_widget_state(&empty), ClockStyle::Analog);
    }

    #[test]
    fn localized_strings_use_custom_patterns_names_and_fallbacks() {
        let mut strings = WidgetUiStrings::default();
        let now = crate::calendar::LocalTime::from_ymd_hms(2026, 12, 27, 9, 30, 0);
        assert_eq!(strings.format_date(&now), "Sunday, December 27");
        assert_eq!(strings.format_clock(13, 7, false), "1:07 PM");
        strings.time_pm = "p.m.".into();
        assert_eq!(strings.format_clock(0, 5, false), "12:05 AM");
        assert_eq!(strings.format_clock(13, 7, false), "1:07 p.m.");
        assert_eq!(strings.format_clock(13, 7, true), "13:07");
        assert_eq!(strings.format_month_year(2026, 12), "December 2026");
        assert_eq!(strings.format_month_year_short(2026, 12), "Dec 2026");
        strings.date_format = "{{weekday}} {{day}} {{month}}".into();
        strings.month_year_format = "{{year}} {{month}}".into();
        strings.months[11] = "Décembre".into();
        strings.months_short[11] = "Déc".into();
        strings.weekdays_long[0] = "Dimanche".into();
        strings.weekdays_short[2] = "Mar".into();
        assert_eq!(strings.format_date(&now), "Dimanche 27 Décembre");
        assert_eq!(strings.format_month_year(2026, 12), "2026 Décembre");
        assert_eq!(strings.format_month_year_short(2026, 12), "2026 Déc");
        assert_eq!(strings.weekday_short(2), "Mar");
        // Empty translated names/patterns fall back to English defaults.
        strings.months[0].clear();
        strings.weekdays_long[0].clear();
        strings.date_format.clear();
        assert_eq!(strings.month_name(1, false), "January");
        let now_jan = crate::calendar::LocalTime::from_ymd_hms(2026, 1, 4, 0, 0, 0);
        assert_eq!(strings.format_date(&now_jan), "Sunday, January 4");
        strings.weather_partly_cloudy = "Partiellement nuageux".into();
        assert_eq!(
            strings.weather_label(WeatherCondition::PartlyCloudy),
            "Partiellement nuageux"
        );
        strings.weather_fog.clear();
        assert_eq!(strings.weather_label(WeatherCondition::Fog), "Foggy");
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
