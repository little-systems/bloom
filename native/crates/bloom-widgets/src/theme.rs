//! Flat widget palette matching Bloom's existing surfaces: `--bloom-bg` colour at
//! `bloom-theme-opacity`, `--bloom-text`, `--bloom-text-muted` and `--bloom-border`.
//!
//! No backdrop blur, gradients or shadows are applied to widget cards. Custom/adaptive themes
//! derive the background colour from accent colour + saturation + brightness exactly like
//! `src/theme.ts` does for the notch and dock.

use crate::paint::Color;
use crate::settings::{ThemeMode, WidgetSettings};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// True for dark themes (dark background, light text).
    pub dark: bool,
    /// Opaque theme background colour before applying `opacity`.
    pub bg: Color,
    /// Flat surface alpha (Bloom's `bloom-theme-opacity`).
    pub opacity: f32,
    pub text: Color,
    pub muted_alpha: f32,
    /// 1px card border, matching `--bloom-border`.
    pub border: Color,
    /// Today/day highlight fill and readable text on top of it.
    pub highlight: Color,
    pub on_highlight: Color,
}

impl Palette {
    pub fn from_settings(settings: &WidgetSettings) -> Self {
        let (bg_rgb, is_light) = theme_background(settings);
        let bg = Color::from_rgb8(bg_rgb);
        let text = if is_light {
            Color::rgb(0.110, 0.110, 0.118) // #1c1c1e
        } else {
            Color::rgb(1.0, 1.0, 1.0)
        };
        let border = if is_light {
            Color::rgb(0.0, 0.0, 0.0).fade(0.12)
        } else {
            Color::rgb(1.0, 1.0, 1.0).fade(0.10)
        };
        let highlight = text.fade(0.94);
        let on_highlight = if is_light {
            Color::rgb(1.0, 1.0, 1.0)
        } else {
            Color::rgb(0.0, 0.0, 0.0)
        };
        Self {
            dark: !is_light,
            bg,
            opacity: settings.opacity,
            text,
            muted_alpha: if is_light { 0.65 } else { 0.60 },
            border,
            highlight,
            on_highlight,
        }
    }

    /// Text at a given opacity (primary text, muted labels, hover fills).
    pub fn ink(self, alpha: f32) -> Color {
        self.text.fade(alpha)
    }

    pub fn muted(self) -> Color {
        self.text.fade(self.muted_alpha)
    }
}

fn theme_background(settings: &WidgetSettings) -> ([u8; 3], bool) {
    match settings.theme_mode {
        ThemeMode::Dark => ([0, 0, 0], false),
        ThemeMode::Light => ([255, 255, 255], true),
        ThemeMode::Custom | ThemeMode::Adaptive => {
            let hsl = rgb_to_hsl(settings.accent);
            let rgb = hsl_to_rgb(hsl[0], settings.saturation, settings.brightness);
            (rgb, settings.brightness > 0.55)
        }
    }
}

/// Hue in degrees `0..360`.
pub fn rgb_to_hsl(rgb: [u8; 3]) -> [f32; 3] {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f32::EPSILON {
        return [0.0, 0.0, l];
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0 * 360.0, s, l]
}

pub fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let h = hue.rem_euclid(360.0) / 360.0;
    let s = saturation.clamp(0.0, 1.0);
    let l = lightness.clamp(0.0, 1.0);
    let (r, g, b) = if s.abs() < f32::EPSILON {
        (l, l, l)
    } else {
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        let channel = |mut t: f32| {
            if t < 0.0 {
                t += 1.0;
            }
            if t > 1.0 {
                t -= 1.0;
            }
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        (channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0))
    };
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [to_u8(r), to_u8(g), to_u8(b)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(mode: ThemeMode) -> WidgetSettings {
        WidgetSettings {
            theme_mode: mode,
            ..WidgetSettings::default()
        }
    }

    #[test]
    fn dark_and_light_surfaces_match_bloom_tokens() {
        let dark = Palette::from_settings(&settings(ThemeMode::Dark));
        assert!(dark.dark);
        assert_eq!(
            (dark.bg.r, dark.bg.g, dark.bg.b, dark.bg.a),
            (0.0, 0.0, 0.0, 1.0)
        );
        assert!((dark.opacity - 0.8).abs() < 0.001);
        assert_eq!((dark.text.r, dark.text.g, dark.text.b), (1.0, 1.0, 1.0));
        assert!((dark.border.a - 0.10).abs() < 0.001);
        assert!((dark.muted_alpha - 0.60).abs() < 0.001);

        let mut light_settings = settings(ThemeMode::Light);
        light_settings.opacity = 0.65;
        let light = Palette::from_settings(&light_settings);
        assert!(!light.dark);
        assert_eq!((light.bg.r, light.bg.g, light.bg.b), (1.0, 1.0, 1.0));
        assert!((light.bg.a - 1.0).abs() < 0.001);
        assert!((light.opacity - 0.65).abs() < 0.001);
        assert!((light.text.r - 0.110).abs() < 0.001);
        assert!((light.border.a - 0.12).abs() < 0.001);
    }

    #[test]
    fn custom_theme_derives_background_from_accent_saturation_brightness() {
        let custom = WidgetSettings {
            theme_mode: ThemeMode::Custom,
            accent: [0, 122, 255],
            saturation: 0.5,
            brightness: 0.15,
            ..WidgetSettings::default()
        };
        let palette = Palette::from_settings(&custom);
        assert!(palette.dark);
        // Blue hue at 50% saturation / 15% lightness gives a dark blue-grey surface.
        assert!(palette.bg.b > palette.bg.r);
        assert!(palette.bg.b < 0.4);

        let light_custom = WidgetSettings {
            theme_mode: ThemeMode::Custom,
            accent: [255, 159, 10],
            saturation: 0.9,
            brightness: 0.85,
            ..WidgetSettings::default()
        };
        let light = Palette::from_settings(&light_custom);
        assert!(!light.dark);
        assert!(light.bg.r > light.bg.b);
    }

    #[test]
    fn hsl_round_trips_primary_colours() {
        assert_eq!(hsl_to_rgb(0.0, 1.0, 0.5), [255, 0, 0]);
        assert_eq!(hsl_to_rgb(120.0, 1.0, 0.5), [0, 255, 0]);
        assert_eq!(hsl_to_rgb(240.0, 1.0, 0.5), [0, 0, 255]);
        let hsl = rgb_to_hsl([0, 122, 255]);
        assert!((hsl[0] - 211.3).abs() < 0.2);
        assert_eq!(hsl_to_rgb(hsl[0], hsl[1], hsl[2]), [0, 122, 255]);
    }
}
