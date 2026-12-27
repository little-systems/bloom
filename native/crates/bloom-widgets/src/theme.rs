//! Widget palette derived from Bloom's existing theme settings.

use crate::paint::Color;
use crate::settings::WidgetSettings;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub text: Color,
    pub accent: Color,
    pub on_accent: Color,
}

impl Palette {
    pub fn from_settings(settings: &WidgetSettings) -> Self {
        let dark = !settings.theme_mode.is_light();
        let text = if dark {
            Color::rgb(1.0, 1.0, 1.0)
        } else {
            Color::rgb(0.065, 0.075, 0.105)
        };
        let accent = Color::from_rgb8(settings.accent);
        // Readable foreground on the accent pill.
        let luminance = 0.2126 * accent.r + 0.7152 * accent.g + 0.0722 * accent.b;
        let on_accent = if luminance > 0.62 {
            Color::rgb(0.055, 0.06, 0.08)
        } else {
            Color::rgb(1.0, 1.0, 1.0)
        };
        Self {
            dark,
            text,
            accent,
            on_accent,
        }
    }

    /// Primary text at a given opacity.
    pub fn ink(self, alpha: f32) -> Color {
        self.text.fade(alpha)
    }
}
