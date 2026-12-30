//! Standard widget registry: the single source of truth for widget metadata, painting, gallery
//! previews, supported footprints and (through `WidgetInstance::state`) persisted state.
//!
//! Built-in widgets register here as `WidgetDescriptor` entries. The same contract is designed for
//! future community plugins: a widget supplies a stable string id, a manifest, a design-space
//! painter, preview painters and its own JSON state schema. The host, gallery and shell catalog all
//! iterate `WIDGETS` instead of switching on widget kinds, so adding a widget does not require
//! touching the host or gallery layout.
//!
//! Painters are authored in the fixed 200×200 (square) / 412×200 (tile) design canvas; the host
//! applies the macOS footprint transform before invoking [`WidgetDescriptor::paint`].

use serde::{Deserialize, Serialize};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::calendar::LocalTime;
use crate::calendar_view::CalAction;
use crate::devices::DeviceBattery;
use crate::geometry::Rect;
use crate::gfx::Gfx;
use crate::layout::{WidgetKind, WidgetSize};
use crate::media::MediaData;
use crate::media_view::MediaInteraction;
use crate::photo::ImageFrame;
use crate::settings::WidgetSettings;
use crate::text_edit::TextEdit;
use crate::theme::Palette;

/// Live data supplied to every widget painter, regardless of whether that widget uses it.
pub struct WidgetPaintCtx<'a> {
    pub dc: &'a ID2D1DeviceContext,
    pub dw: &'a IDWriteFactory,
    pub gfx: &'a Gfx,
    pub size: WidgetSize,
    pub settings: &'a WidgetSettings,
    pub now: &'a LocalTime,
    pub hover: Option<CalAction>,
    pub year: i32,
    pub month: u32,
    pub battery: crate::battery_view::BatteryInfo,
    pub battery_devices: &'a [DeviceBattery],
    pub media: &'a MediaData,
    pub media_image: Option<&'a ImageFrame>,
    pub media_image_cover: bool,
    pub visualizer: &'a [f32; 5],
    pub volume: f32,
    pub media_interaction: &'a MediaInteraction,
    pub photo: Option<&'a ImageFrame>,
    pub photo_focus: [f32; 2],
    pub photo_zoom: f32,
    pub state: &'a serde_json::Value,
    pub edit: Option<&'a TextEdit>,
}

/// Geometry and theme for a gallery card preview or drag ghost.
pub struct PreviewCtx<'a> {
    pub dc: &'a ID2D1DeviceContext,
    pub dw: &'a IDWriteFactory,
    pub gfx: &'a Gfx,
    /// Card rectangle in gallery DIPs; for ghosts this is `(0, 0, GHOST_W, GHOST_H)`.
    pub rect: Rect,
    /// True when painting the small drag ghost instead of a gallery card preview.
    pub is_ghost: bool,
    pub now: &'a LocalTime,
    pub settings: &'a WidgetSettings,
    pub palette: Palette,
}

/// Static description and implementation hooks for one widget kind.
pub struct WidgetDescriptor {
    pub kind: WidgetKind,
    pub name: &'static str,
    pub description: &'static str,
    pub default_size: WidgetSize,
    /// Footprints the widget can render. Future plugins may opt out of one of the two sizes.
    pub sizes: &'static [WidgetSize],
    pub paint: fn(&WidgetPaintCtx),
    pub preview: fn(&PreviewCtx),
    pub ghost: fn(&PreviewCtx),
}

const BOTH_SIZES: &[WidgetSize] = &[WidgetSize::Square, WidgetSize::Tile];

/// Registry order also defines gallery card order. Keep in sync with [`WidgetKind::ALL`].
pub static WIDGETS: &[WidgetDescriptor] = &[
    WidgetDescriptor {
        kind: WidgetKind::Clock,
        name: "Clock",
        description: "Digital time and date, with an analog dial on the tile.",
        default_size: WidgetSize::Square,
        sizes: BOTH_SIZES,
        paint: crate::clock_view::paint,
        preview: crate::gallery_view::preview_clock,
        ghost: crate::gallery_view::ghost_clock,
    },
    WidgetDescriptor {
        kind: WidgetKind::Calendar,
        name: "Calendar",
        description: "Month calendar with previous, next and today controls.",
        default_size: WidgetSize::Tile,
        sizes: BOTH_SIZES,
        paint: crate::calendar_view::paint,
        preview: crate::gallery_view::preview_calendar,
        ghost: crate::gallery_view::ghost_calendar,
    },
    WidgetDescriptor {
        kind: WidgetKind::Battery,
        name: "Battery",
        description: "Battery level and connected Bluetooth devices.",
        default_size: WidgetSize::Square,
        sizes: BOTH_SIZES,
        paint: crate::battery_view::paint,
        preview: crate::gallery_view::preview_battery,
        ghost: crate::gallery_view::ghost_battery,
    },
    WidgetDescriptor {
        kind: WidgetKind::Weather,
        name: "Weather",
        description: "Cached weather conditions for your city.",
        default_size: WidgetSize::Square,
        sizes: BOTH_SIZES,
        paint: crate::weather_view::paint,
        preview: crate::gallery_view::preview_weather,
        ghost: crate::gallery_view::ghost_weather,
    },
    WidgetDescriptor {
        kind: WidgetKind::NowPlaying,
        name: "Now Playing",
        description: "Media controls, track info and system volume.",
        default_size: WidgetSize::Tile,
        sizes: BOTH_SIZES,
        paint: crate::media_view::paint,
        preview: crate::gallery_view::preview_now_playing,
        ghost: crate::gallery_view::ghost_now_playing,
    },
    WidgetDescriptor {
        kind: WidgetKind::Photos,
        name: "Photos",
        description: "A photo from your PC with crop and zoom.",
        default_size: WidgetSize::Square,
        sizes: BOTH_SIZES,
        paint: crate::photo_view::paint,
        preview: crate::gallery_view::preview_photos,
        ghost: crate::gallery_view::ghost_photos,
    },
    WidgetDescriptor {
        kind: WidgetKind::Todo,
        name: "To-Do",
        description: "A quick checklist that lives on your desktop.",
        default_size: WidgetSize::Square,
        sizes: BOTH_SIZES,
        paint: crate::todo_view::paint,
        preview: crate::gallery_view::preview_todo,
        ghost: crate::gallery_view::ghost_todo,
    },
    WidgetDescriptor {
        kind: WidgetKind::Notes,
        name: "Notes",
        description: "A sticky note for quick thoughts.",
        default_size: WidgetSize::Square,
        sizes: BOTH_SIZES,
        paint: crate::notes_view::paint,
        preview: crate::gallery_view::preview_notes,
        ghost: crate::gallery_view::ghost_notes,
    },
];

pub fn all() -> &'static [WidgetDescriptor] {
    WIDGETS
}

pub fn manifest(kind: WidgetKind) -> &'static WidgetDescriptor {
    WIDGETS
        .iter()
        .find(|descriptor| descriptor.kind == kind)
        .unwrap_or(&WIDGETS[0])
}

pub fn supports_size(kind: WidgetKind, size: WidgetSize) -> bool {
    manifest(kind).sizes.contains(&size)
}

/// Serialized catalog entry for the settings frontend (also lets future plugin widgets appear in
/// settings without a frontend change).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetCatalogEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub default_size: WidgetSize,
    pub sizes: Vec<WidgetSize>,
}

pub fn catalog() -> Vec<WidgetCatalogEntry> {
    WIDGETS
        .iter()
        .map(|descriptor| WidgetCatalogEntry {
            id: descriptor.kind.as_str().to_string(),
            name: descriptor.name.to_string(),
            description: descriptor.description.to_string(),
            default_size: descriptor.default_size,
            sizes: descriptor.sizes.to_vec(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_covers_every_kind_in_layout_order() {
        assert_eq!(WIDGETS.len(), WidgetKind::ALL.len());
        for (descriptor, kind) in WIDGETS.iter().zip(WidgetKind::ALL) {
            assert_eq!(descriptor.kind, kind);
            assert_eq!(
                descriptor.kind.as_str(),
                WidgetKind::parse(descriptor.kind.as_str())
                    .unwrap()
                    .as_str()
            );
            assert!(descriptor.sizes.contains(&descriptor.default_size));
            assert!(!descriptor.name.is_empty());
        }
        assert_eq!(catalog().len(), WidgetKind::ALL.len());
    }
}
