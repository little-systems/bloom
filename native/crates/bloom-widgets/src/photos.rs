//! Photos slideshow state and playlist discovery. Pure logic, no Windows dependencies, so the
//! host and unit tests share the same clamping, deduplication and shuffle rules.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

pub const DEFAULT_INTERVAL_SECS: u32 = 30;
pub const MIN_INTERVAL_SECS: u32 = 5;
pub const MAX_INTERVAL_SECS: u32 = 3600;
pub const MAX_FOLDERS: usize = 32;
pub const MAX_IMAGES: usize = 500;
const MAX_SCAN_DEPTH: usize = 4;
const IMAGE_EXTENSIONS: [&str; 8] = ["jpg", "jpeg", "png", "bmp", "gif", "tif", "tiff", "webp"];

/// Per-Photos-widget slideshow configuration persisted inside `WidgetInstance.state.slideshow`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideshowState {
    pub enabled: bool,
    pub folders: Vec<String>,
    pub interval_secs: u32,
    pub shuffle: bool,
    pub fade: bool,
    pub paused: bool,
}

impl Default for SlideshowState {
    fn default() -> Self {
        Self {
            enabled: false,
            folders: Vec::new(),
            interval_secs: DEFAULT_INTERVAL_SECS,
            shuffle: false,
            fade: true,
            paused: false,
        }
    }
}

impl SlideshowState {
    /// Parses a slideshow object (the value stored under `state.slideshow`), tolerating wrong
    /// types and clamping interval/folder limits.
    pub fn from_value(value: &Value) -> Self {
        let Some(obj) = value.as_object() else {
            return Self::default();
        };
        let enabled = obj.get("enabled").and_then(Value::as_bool).unwrap_or(false);
        let mut folders: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        if let Some(items) = obj.get("folders").and_then(Value::as_array) {
            for item in items {
                let Some(folder) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let key = folder.to_ascii_lowercase();
                if seen.insert(key) {
                    folders.push(folder.to_string());
                    if folders.len() >= MAX_FOLDERS {
                        break;
                    }
                }
            }
        }
        let interval_secs = obj
            .get("intervalSecs")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
            .map(|value| value.round() as i64)
            .map(|value| value.clamp(MIN_INTERVAL_SECS as i64, MAX_INTERVAL_SECS as i64) as u32)
            .unwrap_or(DEFAULT_INTERVAL_SECS);
        let shuffle = obj.get("shuffle").and_then(Value::as_bool).unwrap_or(false);
        let fade = obj.get("fade").and_then(Value::as_bool).unwrap_or(true);
        let paused = obj.get("paused").and_then(Value::as_bool).unwrap_or(false);
        Self {
            enabled,
            folders,
            interval_secs,
            shuffle,
            fade,
            paused,
        }
    }

    /// Reads `state.slideshow` from a widget's persisted JSON state.
    pub fn from_widget_state(state: &Value) -> Self {
        state
            .get("slideshow")
            .map(Self::from_value)
            .unwrap_or_default()
    }

    pub fn to_value(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "folders": self.folders,
            "intervalSecs": self.interval_secs,
            "shuffle": self.shuffle,
            "fade": self.fade,
            "paused": self.paused,
        })
    }

    /// Writes this configuration under `state.slideshow`, preserving any other per-widget state.
    pub fn write_into_state(&self, state: &mut Value) {
        if !state.is_object() {
            *state = Value::Object(serde_json::Map::new());
        }
        if let Some(obj) = state.as_object_mut() {
            obj.insert("slideshow".to_string(), self.to_value());
        }
    }

    pub fn interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(
            self.interval_secs
                .clamp(MIN_INTERVAL_SECS, MAX_INTERVAL_SECS) as u64,
        )
    }

    pub fn configured(&self) -> bool {
        self.enabled && !self.folders.is_empty()
    }
}

fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .is_some_and(|ext| IMAGE_EXTENSIONS.contains(&ext.as_str()))
}

fn collect_dir(dir: &Path, depth: usize, seen: &mut HashSet<String>, out: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_IMAGES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    children.sort_by(|a, b| {
        a.to_string_lossy()
            .to_ascii_lowercase()
            .cmp(&b.to_string_lossy().to_ascii_lowercase())
    });
    for path in children {
        if out.len() >= MAX_IMAGES {
            return;
        }
        if path.is_dir() {
            collect_dir(&path, depth + 1, seen, out);
        } else if path.is_file() && is_image_path(&path) {
            let key = path.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                out.push(path);
            }
        }
    }
}

/// Deterministically enumerates supported images under the chosen folders (recursively up to four
/// levels), sorted case-insensitively and capped at [`MAX_IMAGES`]. Missing/unreadable folders are
/// skipped.
pub fn discover_images(folders: &[String], max_images: usize) -> Vec<PathBuf> {
    let cap = max_images.min(MAX_IMAGES);
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<PathBuf> = Vec::new();
    for folder in folders {
        if out.len() >= cap {
            break;
        }
        let path = Path::new(folder);
        if !path.is_dir() {
            continue;
        }
        let mut found = Vec::new();
        collect_dir(path, 0, &mut seen, &mut found);
        out.extend(found);
        if out.len() > cap {
            out.truncate(cap);
        }
    }
    out.sort_by(|a, b| {
        a.to_string_lossy()
            .to_ascii_lowercase()
            .cmp(&b.to_string_lossy().to_ascii_lowercase())
    });
    out.truncate(cap);
    out
}

/// Adds folders (trimmed, case-insensitively deduplicated) and returns how many were new.
pub fn add_folders(
    existing: &mut Vec<String>,
    incoming: impl IntoIterator<Item = String>,
) -> usize {
    let mut keys: HashSet<String> = existing
        .iter()
        .map(|folder| folder.trim().to_ascii_lowercase())
        .collect();
    let mut added = 0;
    for folder in incoming {
        let trimmed = folder.trim();
        if trimmed.is_empty() || existing.len() >= MAX_FOLDERS {
            continue;
        }
        let key = trimmed.to_ascii_lowercase();
        if keys.insert(key) {
            existing.push(trimmed.to_string());
            added += 1;
        }
    }
    added
}

fn next_random(rng: &mut u64) -> u64 {
    let mut x = *rng;
    if x == 0 {
        x = 0x9e37_79b9_7f4a_7c15;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *rng = x;
    x
}

/// Chooses the next playlist index: sequential (wrapping) or a shuffled jump that never repeats
/// the current slide when more than one image exists.
pub fn next_slide_index(current: usize, len: usize, shuffle: bool, rng: &mut u64) -> usize {
    if len <= 1 {
        return 0;
    }
    let current = current % len;
    if !shuffle {
        return (current + 1) % len;
    }
    let span = (len - 1) as u64;
    let step = 1 + next_random(rng) % span;
    (current + step as usize) % len
}

/// Random starting index for shuffle mode.
pub fn random_start(len: usize, rng: &mut u64) -> usize {
    if len <= 1 {
        0
    } else {
        (next_random(rng) % len as u64) as usize
    }
}

pub fn seed_rng(id: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in id.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15);
    (hash ^ nanos).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bloom-photos-test-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_clamps_and_deduplicates_slideshow_state() {
        let value = json!({
            "enabled": true,
            "folders": [" C:\\Pictures ", "c:\\pictures", "", 42, "D:\\Photos"],
            "intervalSecs": 1,
            "shuffle": 1,
            "paused": true
        });
        let state = SlideshowState::from_value(&value);
        assert!(state.enabled);
        assert_eq!(state.folders, vec!["C:\\Pictures", "D:\\Photos"]);
        assert_eq!(state.interval_secs, MIN_INTERVAL_SECS);
        assert!(!state.shuffle);
        assert!(state.fade, "fade defaults on");
        assert!(state.paused);

        let slow = SlideshowState::from_value(&json!({ "intervalSecs": 99999, "fade": false }));
        assert_eq!(slow.interval_secs, MAX_INTERVAL_SECS);
        assert!(!slow.fade);
        assert_eq!(
            SlideshowState::from_value(&Value::Null),
            SlideshowState::default()
        );
        assert_eq!(
            SlideshowState::from_widget_state(&json!({ "text": "keep" })),
            SlideshowState::default()
        );
    }

    #[test]
    fn writing_slideshow_state_preserves_other_widget_keys() {
        let mut state = json!({ "custom": 7 });
        let slideshow = SlideshowState {
            enabled: true,
            folders: vec!["C:\\Pictures".into()],
            interval_secs: 60,
            shuffle: true,
            fade: false,
            paused: true,
        };
        slideshow.write_into_state(&mut state);
        assert_eq!(state["custom"], 7);
        assert_eq!(SlideshowState::from_widget_state(&state), slideshow);
        let mut null = Value::Null;
        slideshow.write_into_state(&mut null);
        assert_eq!(SlideshowState::from_widget_state(&null), slideshow);
    }

    #[test]
    fn adds_folders_without_duplicates_and_respects_the_cap() {
        let mut folders = vec!["C:\\Pictures".to_string()];
        let added = add_folders(
            &mut folders,
            vec![
                "c:\\pictures".into(),
                " ".into(),
                "D:\\Photos".into(),
                "d:\\photos".into(),
            ],
        );
        assert_eq!(added, 1);
        assert_eq!(folders, vec!["C:\\Pictures", "D:\\Photos"]);
        let incoming = (0..MAX_FOLDERS + 5).map(|i| format!("C:\\F{i}"));
        add_folders(&mut folders, incoming);
        assert_eq!(folders.len(), MAX_FOLDERS);
    }

    #[test]
    fn discovers_supported_images_recursively_sorted_and_capped() {
        let root = temp_test_dir("discover");
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(root.join("b.JPG"), b"x").unwrap();
        std::fs::write(root.join("a.png"), b"x").unwrap();
        std::fs::write(root.join("notes.txt"), b"x").unwrap();
        std::fs::write(nested.join("c.webp"), b"x").unwrap();
        let folders = vec![
            root.to_string_lossy().to_string(),
            root.to_string_lossy().to_string(),
        ];
        let found = discover_images(&folders, 50);
        let names: Vec<String> = found
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["a.png", "b.JPG", "c.webp"]);
        let capped = discover_images(&folders, 2);
        assert_eq!(capped.len(), 2);
        let missing = discover_images(&["Z:\\does-not-exist-bloom".into()], 10);
        assert!(missing.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn next_slide_index_cycles_or_shuffles_without_repeating() {
        let mut rng = 42u64;
        assert_eq!(next_slide_index(0, 3, false, &mut rng), 1);
        assert_eq!(next_slide_index(2, 3, false, &mut rng), 0);
        assert_eq!(next_slide_index(0, 1, true, &mut rng), 0);
        let mut current = 0;
        for _ in 0..20 {
            let next = next_slide_index(current, 4, true, &mut rng);
            assert_ne!(next, current);
            assert!(next < 4);
            current = next;
        }
        assert!(random_start(5, &mut rng) < 5);
    }
}
