//! Versioned widget layout, persisted as one JSON string under `bloom-widgets`.
//!
//! Parsing is deliberately forgiving: unknown widget kinds or malformed entries are dropped,
//! positions are clamped, and duplicate ids are renamed so a hand-edited settings file can never
//! take down the desktop host.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const LAYOUT_VERSION: u32 = 1;
pub const MAX_WIDGETS: usize = 24;
pub const DEFAULT_DISPLAY: &str = "primary";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WidgetKind {
    Clock,
    Calendar,
}

impl WidgetKind {
    pub const ALL: [WidgetKind; 2] = [WidgetKind::Clock, WidgetKind::Calendar];

    pub fn as_str(self) -> &'static str {
        match self {
            WidgetKind::Clock => "clock",
            WidgetKind::Calendar => "calendar",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "clock" => Some(WidgetKind::Clock),
            "calendar" => Some(WidgetKind::Calendar),
            _ => None,
        }
    }
}

/// Two widget footprints: a wide tile and a square. Both are 200 DIPs tall and their widths are
/// multiples of the 20-DIP layout grid.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    pub fn as_str(self) -> &'static str {
        match self {
            Edge::Top => "top",
            Edge::Bottom => "bottom",
            Edge::Left => "left",
            Edge::Right => "right",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "top" => Some(Edge::Top),
            "bottom" => Some(Edge::Bottom),
            "left" => Some(Edge::Left),
            "right" => Some(Edge::Right),
            _ => None,
        }
    }
}

/// Where a widget sits on its display.
///
/// Floating coordinates and edge offsets are normalized `0.0..=1.0` over the display's usable work
/// area, measured over the free travel range so `1.0` means flush against the far edge. The host
/// converts to physical pixels at the display's own WebView-free DPI scale.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum Placement {
    Floating { x: f32, y: f32 },
    Edge { edge: Edge, offset: f32 },
}

impl Placement {
    pub fn floating(x: f32, y: f32) -> Self {
        Placement::Floating { x, y }.normalized()
    }

    pub fn edge(edge: Edge, offset: f32) -> Self {
        Placement::Edge { edge, offset }.normalized()
    }

    /// Clamps both coordinates, replacing non-finite values with a safe center.
    pub fn normalized(self) -> Self {
        let norm = |v: f32, fallback: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                fallback
            }
        };
        match self {
            Placement::Floating { x, y } => Placement::Floating {
                x: norm(x, 0.5),
                y: norm(y, 0.5),
            },
            Placement::Edge { edge, offset } => Placement::Edge {
                edge,
                offset: norm(offset, 0.5),
            },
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
    /// The host quantizes both placements onto the display's 20-DIP grid on startup.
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
            layout.widgets.push(WidgetInstance {
                id,
                kind,
                size,
                display,
                placement: placement.normalized(),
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

    pub fn set_placement(&mut self, id: &str, placement: Placement) -> bool {
        if let Some(widget) = self.widgets.iter_mut().find(|widget| widget.id == id) {
            widget.placement = placement.normalized();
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
                {"id": "b", "kind": "weather", "placement": {"mode": "floating", "x": 0.2, "y": 0.3}},
                {"id": "c", "kind": "calendar", "placement": {"mode": "edge", "edge": "left", "offset": 0.5}},
                "nonsense",
                {"id": "a", "kind": "calendar", "size": "giant", "placement": {"mode": "floating", "x": 4.0, "y": -2.0}}
            ]
        }"#;
        let layout = WidgetLayout::parse(Some(raw));
        assert_eq!(layout.widgets.len(), 3);
        assert_eq!(layout.widgets[0].id, "a");
        assert_eq!(layout.widgets[0].size, WidgetSize::Square);
        // Missing or unknown sizes fall back to the wide tile for old/external layouts.
        assert_eq!(layout.widgets[1].id, "c");
        assert_eq!(layout.widgets[1].size, WidgetSize::Tile);
        assert_eq!(
            layout.widgets[1].placement,
            Placement::edge(Edge::Left, 0.5)
        );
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
            Placement::edge(Edge::Right, f32::INFINITY),
            Placement::Edge {
                edge: Edge::Right,
                offset: 0.5
            }
        );
    }
}
