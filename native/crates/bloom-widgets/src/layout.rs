//! Versioned widget layout, persisted as one JSON string under `bloom-widgets`.
//!
//! Parsing is deliberately forgiving: unknown widget kinds or malformed entries are dropped,
//! positions are clamped, and duplicate ids are renamed so a hand-edited settings file can never
//! take down the desktop host.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const LAYOUT_VERSION: u32 = 2;
/// Version 1 layouts used the 200/412 DIP footprints with 12-DIP gaps and are migrated on load.
pub const LEGACY_LAYOUT_VERSION: u32 = 1;
pub const MAX_WIDGETS: usize = 24;
pub const DEFAULT_DISPLAY: &str = "primary";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WidgetKind {
    Clock,
    Calendar,
    Battery,
    Weather,
    NowPlaying,
    Photos,
    Todo,
    Notes,
}

impl WidgetKind {
    /// Registry order: gallery cards, settings, and iteration follow this list.
    pub const ALL: [WidgetKind; 8] = [
        WidgetKind::Clock,
        WidgetKind::Calendar,
        WidgetKind::Battery,
        WidgetKind::Weather,
        WidgetKind::NowPlaying,
        WidgetKind::Photos,
        WidgetKind::Todo,
        WidgetKind::Notes,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            WidgetKind::Clock => "clock",
            WidgetKind::Calendar => "calendar",
            WidgetKind::Battery => "battery",
            WidgetKind::Weather => "weather",
            WidgetKind::NowPlaying => "now-playing",
            WidgetKind::Photos => "photos",
            WidgetKind::Todo => "todo",
            WidgetKind::Notes => "notes",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "clock" => Some(WidgetKind::Clock),
            "calendar" => Some(WidgetKind::Calendar),
            "battery" => Some(WidgetKind::Battery),
            "weather" => Some(WidgetKind::Weather),
            "now-playing" | "nowplaying" | "media" | "music" => Some(WidgetKind::NowPlaying),
            "photos" | "photo" => Some(WidgetKind::Photos),
            "todo" | "to-do" | "todos" | "task" | "tasks" | "checklist" => Some(WidgetKind::Todo),
            "notes" | "note" | "quick-note" | "sticky-note" | "sticky" => Some(WidgetKind::Notes),
            _ => None,
        }
    }
}

/// Two widget footprints: a wide tile and a square. Both are 200 DIPs tall; a tile is exactly two
/// squares plus the 12-DIP gap so two adjacent squares line up flush beneath one tile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WidgetSize {
    #[default]
    Tile,
    Square,
}

impl WidgetSize {
    pub const ALL: [WidgetSize; 2] = [WidgetSize::Tile, WidgetSize::Square];

    pub fn as_str(self) -> &'static str {
        match self {
            WidgetSize::Tile => "tile",
            WidgetSize::Square => "square",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "tile" | "wide" | "long" => Some(WidgetSize::Tile),
            "square" => Some(WidgetSize::Square),
            _ => None,
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            WidgetSize::Tile => WidgetSize::Square,
            WidgetSize::Square => WidgetSize::Tile,
        }
    }
}

/// Where a widget sits on its display: a grid-slot position stored as normalized `0.0..=1.0`
/// coordinates over the display's usable work area and free travel range (so `1.0` is flush against
/// the far edge). The host quantizes this to a grid slot and rejects overlaps with a consistent
/// gap; normalized storage keeps layouts valid across DPI and resolution changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum Placement {
    Floating { x: f32, y: f32 },
}

impl Placement {
    pub fn floating(x: f32, y: f32) -> Self {
        Placement::Floating { x, y }.normalized()
    }

    /// Clamps coordinates, replacing non-finite values with a safe center.
    pub fn normalized(self) -> Self {
        let norm = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.5
            }
        };
        let Placement::Floating { x, y } = self;
        Placement::Floating {
            x: norm(x),
            y: norm(y),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetInstance {
    pub id: String,
    pub kind: WidgetKind,
    pub size: WidgetSize,
    pub display: String,
    pub placement: Placement,
    /// Custom image path for Photos widgets (`None` = empty placeholder until the user picks one).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
    /// Visible crop centre for Photos widgets in `0.0..=1.0` (0 = left/top, 0.5 = centre).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_focus: Option<[f32; 2]>,
    /// Crop zoom for Photos widgets (`1.0` = fill the card, up to `4.0` = zoomed into a section).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_zoom: Option<f32>,
    /// Per-widget JSON state (To-Do items, note text, future plugin data). Widgets own their
    /// schema; the host persists it verbatim inside the layout.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub state: Value,
}

impl WidgetInstance {
    pub fn new(
        id: impl Into<String>,
        kind: WidgetKind,
        size: WidgetSize,
        placement: Placement,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            size,
            display: DEFAULT_DISPLAY.to_string(),
            placement: placement.normalized(),
            photo: None,
            photo_focus: None,
            photo_zoom: None,
            state: Value::Null,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetLayout {
    pub version: u32,
    pub widgets: Vec<WidgetInstance>,
}

impl Default for WidgetLayout {
    fn default() -> Self {
        Self::empty()
    }
}

impl WidgetLayout {
    pub fn empty() -> Self {
        Self {
            version: LAYOUT_VERSION,
            widgets: Vec::new(),
        }
    }

    /// First-run layout: Calendar tile above a Clock square in the right-hand grid column.
    /// The host quantizes both placements onto the display's slot grid on startup.
    pub fn starter() -> Self {
        Self {
            version: LAYOUT_VERSION,
            widgets: vec![
                WidgetInstance::new(
                    "calendar-1",
                    WidgetKind::Calendar,
                    WidgetSize::Tile,
                    Placement::floating(0.92, 0.06),
                ),
                WidgetInstance::new(
                    "clock-1",
                    WidgetKind::Clock,
                    WidgetSize::Square,
                    Placement::floating(0.928, 0.42),
                ),
            ],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.widgets.is_empty()
    }

    pub fn is_legacy(&self) -> bool {
        self.version < LAYOUT_VERSION
    }

    pub fn set_current_version(&mut self) {
        self.version = LAYOUT_VERSION;
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{\"version\":1,\"widgets\":[]}".to_string())
    }

    /// Parses persisted JSON. Anything missing or malformed yields an empty layout.
    pub fn parse(raw: Option<&str>) -> Self {
        let Some(raw) = raw.filter(|text| !text.trim().is_empty()) else {
            return Self::empty();
        };
        let Ok(Value::Object(root)) = serde_json::from_str::<Value>(raw) else {
            return Self::empty();
        };
        let Some(items) = root.get("widgets").and_then(Value::as_array) else {
            return Self::empty();
        };
        let mut layout = Self::empty();
        // Preserve the stored version so the host can migrate legacy v1 placements once display
        // metrics are known. Missing versions are treated as v1.
        let stored_version = root
            .get("version")
            .and_then(Value::as_u64)
            .map(|version| version.min(LAYOUT_VERSION as u64) as u32)
            .unwrap_or(LEGACY_LAYOUT_VERSION);
        layout.version = stored_version.clamp(LEGACY_LAYOUT_VERSION, LAYOUT_VERSION);
        for (index, item) in items.iter().enumerate() {
            if layout.widgets.len() >= MAX_WIDGETS {
                break;
            }
            let Some(obj) = item.as_object() else {
                continue;
            };
            let Some(kind) = obj
                .get("kind")
                .and_then(Value::as_str)
                .and_then(WidgetKind::parse)
            else {
                continue;
            };
            let size = obj
                .get("size")
                .and_then(Value::as_str)
                .and_then(WidgetSize::parse)
                .unwrap_or_default();
            let Some(placement) = obj
                .get("placement")
                .cloned()
                .and_then(|value| serde_json::from_value::<Placement>(value).ok())
            else {
                continue;
            };
            let base_id = obj
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}-{}", kind.as_str(), index + 1));
            let mut id = base_id.clone();
            let mut suffix = 2;
            while layout.widgets.iter().any(|widget| widget.id == id) {
                id = format!("{base_id}-{suffix}");
                suffix += 1;
            }
            let display = obj
                .get("display")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|display| !display.is_empty())
                .unwrap_or(DEFAULT_DISPLAY)
                .to_string();
            let photo = obj
                .get("photo")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(str::to_string);
            let photo_focus = obj
                .get("photoFocus")
                .and_then(Value::as_array)
                .and_then(|pair| {
                    let x = pair.first()?.as_f64()? as f32;
                    let y = pair.get(1)?.as_f64()? as f32;
                    (x.is_finite() && y.is_finite())
                        .then_some([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)])
                });
            let photo_zoom = obj
                .get("photoZoom")
                .and_then(Value::as_f64)
                .map(|zoom| zoom as f32)
                .filter(|zoom| zoom.is_finite())
                .map(|zoom| zoom.clamp(1.0, 4.0));
            let state = obj
                .get("state")
                .filter(|value| value.is_object())
                .cloned()
                .unwrap_or(Value::Null);
            layout.widgets.push(WidgetInstance {
                id,
                kind,
                size,
                display,
                placement: placement.normalized(),
                photo,
                photo_focus,
                photo_zoom,
                state,
            });
        }
        layout
    }

    /// Appends a widget with a fresh `kind-N` id and returns that id.
    pub fn add(&mut self, kind: WidgetKind, size: WidgetSize, placement: Placement) -> String {
        let mut n = self.widgets.len() + 1;
        loop {
            let candidate = format!("{}-{n}", kind.as_str());
            if !self.widgets.iter().any(|widget| widget.id == candidate) {
                self.widgets.push(WidgetInstance::new(
                    candidate.clone(),
                    kind,
                    size,
                    placement,
                ));
                return candidate;
            }
            n += 1;
        }
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.widgets.len();
        self.widgets.retain(|widget| widget.id != id);
        self.widgets.len() != before
    }

    pub fn get(&self, id: &str) -> Option<&WidgetInstance> {
        self.widgets.iter().find(|widget| widget.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut WidgetInstance> {
        self.widgets.iter_mut().find(|widget| widget.id == id)
    }

    /// Replaces a widget's JSON state; an empty object clears it back to `null`.
    pub fn set_state(&mut self, id: &str, state: Value) -> bool {
        if let Some(widget) = self.widgets.iter_mut().find(|widget| widget.id == id) {
            widget.state =
                if state.is_null() || state.as_object().is_some_and(|object| object.is_empty()) {
                    Value::Null
                } else {
                    state
                };
            true
        } else {
            false
        }
    }

    pub fn set_placement(&mut self, id: &str, placement: Placement) -> bool {
        if let Some(widget) = self.widgets.iter_mut().find(|widget| widget.id == id) {
            widget.placement = placement.normalized();
            true
        } else {
            false
        }
    }

    /// Sets which display (`"primary"` or a monitor device id) a widget belongs to.
    pub fn set_display(&mut self, id: &str, display: &str) -> bool {
        let display = display.trim();
        if display.is_empty() {
            return false;
        }
        if let Some(widget) = self.widgets.iter_mut().find(|widget| widget.id == id) {
            widget.display = display.to_string();
            true
        } else {
            false
        }
    }

    pub fn set_size(&mut self, id: &str, size: WidgetSize, placement: Placement) -> bool {
        if let Some(widget) = self.widgets.iter_mut().find(|widget| widget.id == id) {
            widget.size = size;
            widget.placement = placement.normalized();
            true
        } else {
            false
        }
    }

    /// Sets (or clears, with `None`) the custom photo path and re-centres the crop.
    pub fn set_photo(&mut self, id: &str, photo: Option<String>) -> bool {
        if let Some(widget) = self.widgets.iter_mut().find(|widget| widget.id == id) {
            widget.photo = photo;
            widget.photo_focus = None;
            widget.photo_zoom = None;
            true
        } else {
            false
        }
    }

    /// Stores the visible crop centre (`0.0..=1.0` on both axes; 0.5 is centre).
    pub fn set_photo_focus(&mut self, id: &str, focus: [f32; 2]) -> bool {
        if let Some(widget) = self.widgets.iter_mut().find(|widget| widget.id == id) {
            let clamp = |value: f32| {
                if value.is_finite() {
                    value.clamp(0.0, 1.0)
                } else {
                    0.5
                }
            };
            widget.photo_focus = Some([clamp(focus[0]), clamp(focus[1])]);
            true
        } else {
            false
        }
    }

    /// Stores the crop zoom (`1.0` cover .. `4.0` zoomed in).
    pub fn set_photo_zoom(&mut self, id: &str, zoom: f32) -> bool {
        if let Some(widget) = self.widgets.iter_mut().find(|widget| widget.id == id) {
            widget.photo_zoom = Some(if zoom.is_finite() {
                zoom.clamp(1.0, 4.0)
            } else {
                1.0
            });
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_layout_round_trips_with_both_sizes() {
        let starter = WidgetLayout::starter();
        let parsed = WidgetLayout::parse(Some(&starter.to_json()));
        assert_eq!(parsed, starter);
        assert_eq!(parsed.widgets.len(), 2);
        assert_eq!(parsed.widgets[0].kind, WidgetKind::Calendar);
        assert_eq!(parsed.widgets[0].size, WidgetSize::Tile);
        assert_eq!(parsed.widgets[1].kind, WidgetKind::Clock);
        assert_eq!(parsed.widgets[1].size, WidgetSize::Square);
    }

    #[test]
    fn parsing_drops_unknown_and_bad_widgets() {
        let raw = r#"{
            "version": 1,
            "widgets": [
                {"id": "a", "kind": "clock", "size": "square", "display": "primary", "placement": {"mode": "floating", "x": 0.2, "y": 0.3}},
                {"id": "b", "kind": "stocks", "placement": {"mode": "floating", "x": 0.2, "y": 0.3}},
                {"id": "c", "kind": "calendar", "placement": {"mode": "edge", "edge": "left", "offset": 0.5}},
                {"id": "d", "kind": "battery", "placement": {"mode": "floating", "x": 0.4, "y": 0.5}},
                "nonsense",
                {"id": "a", "kind": "calendar", "size": "giant", "placement": {"mode": "floating", "x": 4.0, "y": -2.0}}
            ]
        }"#;
        let layout = WidgetLayout::parse(Some(raw));
        assert_eq!(layout.widgets.len(), 3);
        assert_eq!(layout.widgets[0].id, "a");
        assert_eq!(layout.widgets[0].size, WidgetSize::Square);
        // Missing or unknown sizes fall back to the wide tile; edge placements from old builds are
        // dropped and re-homed by the user on the slot grid.
        assert_eq!(layout.widgets[1].id, "d");
        assert_eq!(layout.widgets[1].kind, WidgetKind::Battery);
        assert_eq!(layout.widgets[1].size, WidgetSize::Tile);
        assert_eq!(layout.widgets[1].placement, Placement::floating(0.4, 0.5));
        assert_eq!(layout.widgets[2].id, "a-2");
        assert_eq!(layout.widgets[2].size, WidgetSize::Tile);
        assert_eq!(
            layout.widgets[2].placement,
            Placement::Floating { x: 1.0, y: 0.0 }
        );
    }

    #[test]
    fn size_aliases_and_toggling() {
        assert_eq!(WidgetSize::parse("tile"), Some(WidgetSize::Tile));
        assert_eq!(WidgetSize::parse("wide"), Some(WidgetSize::Tile));
        assert_eq!(WidgetSize::parse("long"), Some(WidgetSize::Tile));
        assert_eq!(WidgetSize::parse(" SQUARE "), Some(WidgetSize::Square));
        assert_eq!(WidgetSize::parse("huge"), None);
        assert_eq!(WidgetSize::Tile.toggled(), WidgetSize::Square);
        assert_eq!(WidgetSize::Square.toggled(), WidgetSize::Tile);
    }

    #[test]
    fn widget_kinds_round_trip_through_their_stable_ids() {
        for kind in WidgetKind::ALL {
            assert_eq!(WidgetKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(WidgetKind::parse("media"), Some(WidgetKind::NowPlaying));
        assert_eq!(WidgetKind::parse("photo"), Some(WidgetKind::Photos));
        assert_eq!(WidgetKind::parse("to-do"), Some(WidgetKind::Todo));
        assert_eq!(WidgetKind::parse("sticky-note"), Some(WidgetKind::Notes));
        assert_eq!(WidgetKind::parse("stocks"), None);
    }

    #[test]
    fn widget_state_round_trips_and_drops_non_objects() {
        let mut layout = WidgetLayout::empty();
        let id = layout.add(
            WidgetKind::Notes,
            WidgetSize::Square,
            Placement::floating(0.2, 0.2),
        );
        assert!(layout.set_state(&id, serde_json::json!({"text": "hello"})));
        let parsed = WidgetLayout::parse(Some(&layout.to_json()));
        assert_eq!(
            parsed.widgets[0].state,
            serde_json::json!({"text": "hello"})
        );
        assert!(layout.set_state(&id, serde_json::json!({})));
        assert!(layout.widgets[0].state.is_null());
        let raw = r#"{"version":2,"widgets":[{"id":"n","kind":"notes","size":"square","placement":{"mode":"floating","x":0.1,"y":0.1},"state":"bad"}]}"#;
        assert!(WidgetLayout::parse(Some(raw)).widgets[0].state.is_null());
    }

    #[test]
    fn photo_path_and_focus_round_trip_through_layout_json() {
        let mut layout = WidgetLayout::empty();
        let id = layout.add(
            WidgetKind::Photos,
            WidgetSize::Square,
            Placement::floating(0.2, 0.2),
        );
        assert!(layout.set_photo(&id, Some("C:\\Pictures\\holiday.jpg".into())));
        assert!(layout.set_photo_focus(&id, [0.25, 0.75]));
        assert!(layout.set_photo_zoom(&id, 2.5));
        let parsed = WidgetLayout::parse(Some(&layout.to_json()));
        assert_eq!(parsed, layout);
        let widget = &parsed.widgets[0];
        assert_eq!(widget.photo.as_deref(), Some("C:\\Pictures\\holiday.jpg"));
        assert_eq!(widget.photo_focus, Some([0.25, 0.75]));
        assert_eq!(widget.photo_zoom, Some(2.5));
        // Clearing the photo returns to the empty placeholder and re-centres the crop.
        let mut cleared = layout.clone();
        assert!(cleared.set_photo(&id, None));
        assert_eq!(cleared.widgets[0].photo, None);
        assert_eq!(cleared.widgets[0].photo_focus, None);
        assert_eq!(cleared.widgets[0].photo_zoom, None);
    }

    #[test]
    fn photo_zoom_is_clamped_when_parsed() {
        let raw = r#"{"version":1,"widgets":[{"id":"p","kind":"photos","size":"square","placement":{"mode":"floating","x":0.1,"y":0.2},"photoZoom":9.0}]}"#;
        let parsed = WidgetLayout::parse(Some(raw));
        assert_eq!(parsed.widgets[0].photo_zoom, Some(4.0));
        let raw = r#"{"version":1,"widgets":[{"id":"p","kind":"photos","size":"square","placement":{"mode":"floating","x":0.1,"y":0.2},"photoZoom":0.2}]}"#;
        assert_eq!(
            WidgetLayout::parse(Some(raw)).widgets[0].photo_zoom,
            Some(1.0)
        );
    }

    #[test]
    fn legacy_layout_version_is_preserved_for_migration() {
        let raw = r#"{"version":1,"widgets":[{"id":"a","kind":"clock","size":"square","placement":{"mode":"floating","x":0.0,"y":0.0}}]}"#;
        let mut layout = WidgetLayout::parse(Some(raw));
        assert_eq!(layout.version, LEGACY_LAYOUT_VERSION);
        assert!(layout.is_legacy());
        layout.set_current_version();
        assert!(!layout.is_legacy());
        let migratable = WidgetLayout::parse(Some(raw));
        assert!(migratable.is_legacy());
        let current = WidgetLayout::parse(Some(&WidgetLayout::starter().to_json()));
        assert!(!current.is_legacy());
    }

    #[test]
    fn malformed_json_is_empty_not_a_panic() {
        assert!(WidgetLayout::parse(None).is_empty());
        assert!(WidgetLayout::parse(Some("{")).is_empty());
        assert!(WidgetLayout::parse(Some("[]")).is_empty());
        assert!(WidgetLayout::parse(Some(r#"{"widgets":"no"}"#)).is_empty());
    }

    #[test]
    fn add_uses_unique_ids_and_remove_reports_changes() {
        let mut layout = WidgetLayout::empty();
        let first = layout.add(
            WidgetKind::Clock,
            WidgetSize::Square,
            Placement::floating(0.1, 0.1),
        );
        let second = layout.add(
            WidgetKind::Clock,
            WidgetSize::Tile,
            Placement::floating(0.2, 0.2),
        );
        assert_ne!(first, second);
        assert!(layout.remove(&first));
        assert!(!layout.remove(&first));
        assert_eq!(layout.widgets.len(), 1);
        assert_eq!(layout.widgets[0].size, WidgetSize::Tile);
    }

    #[test]
    fn placements_normalize_non_finite_values() {
        assert_eq!(
            Placement::floating(f32::NAN, 9.0),
            Placement::Floating { x: 0.5, y: 1.0 }
        );
        assert_eq!(
            Placement::floating(-2.0, f32::INFINITY),
            Placement::Floating { x: 0.0, y: 0.5 }
        );
    }

    #[test]
    fn display_assignment_round_trips_and_rejects_blank_ids() {
        let mut layout = WidgetLayout::empty();
        let id = layout.add(
            WidgetKind::Clock,
            WidgetSize::Square,
            Placement::floating(0.2, 0.2),
        );
        assert_eq!(layout.widgets[0].display, DEFAULT_DISPLAY);
        assert!(layout.set_display(&id, "\\\\.\\DISPLAY2"));
        assert!(!layout.set_display(&id, " "));
        assert_eq!(layout.widgets[0].display, "\\\\.\\DISPLAY2");
        assert!(!layout.set_display("missing", "\\\\.\\DISPLAY3"));
        let parsed = WidgetLayout::parse(Some(&layout.to_json()));
        assert_eq!(parsed.widgets[0].display, "\\\\.\\DISPLAY2");
    }
}
