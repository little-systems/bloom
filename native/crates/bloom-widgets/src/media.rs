//! Now Playing snapshot fed by the embedding shell (GSMTC media worker in Bloom today).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MediaData {
    pub title: String,
    pub artist: String,
    /// True while the selected session is playing.
    pub playing: bool,
    /// False when no media session is active.
    pub has_media: bool,
    /// Album art data URL (`data:image/...;base64,...`) when the session exposes artwork.
    pub artwork: Option<String>,
    /// Source app icon data URL, shown as the album-art fallback when artwork is absent.
    pub source_icon: Option<String>,
    /// AppUserModelID of the playing session (for future actions/diagnostics).
    pub source_app: Option<String>,
    pub position_ms: i64,
    pub duration_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaAction {
    Previous,
    PlayPause,
    Next,
    /// Bring the app behind the selected media session to the front (album art / title click).
    OpenSource,
}

impl MediaData {
    pub fn title_label(&self) -> &str {
        if self.has_media && !self.title.trim().is_empty() {
            self.title.trim()
        } else {
            "Nothing playing"
        }
    }

    pub fn artist_label(&self) -> &str {
        if self.has_media {
            self.artist.trim()
        } else {
            "Play something to see it here"
        }
    }

    pub fn status_label(&self) -> &'static str {
        if !self.has_media {
            "No media"
        } else if self.playing {
            "Playing"
        } else {
            "Paused"
        }
    }

    /// The image data URL chosen by Bloom's rule: album art first, then source app icon.
    pub fn image_source(&self) -> Option<(&str, bool)> {
        if let Some(art) = self.artwork.as_deref().filter(|art| !art.is_empty()) {
            Some((art, true))
        } else {
            self.source_icon
                .as_deref()
                .filter(|icon| !icon.is_empty())
                .map(|icon| (icon, false))
        }
    }

    /// Progress fraction in `0.0..=1.0` when a duration is known.
    pub fn progress(&self) -> Option<f32> {
        if self.duration_ms <= 0 {
            return None;
        }
        Some((self.position_ms.max(0) as f32 / self.duration_ms as f32).clamp(0.0, 1.0))
    }
}

/// Formats milliseconds as `m:ss` (or `h:mm:ss` for long media).
pub fn format_time_ms(ms: i64) -> String {
    let total = (ms.max(0) as u64) / 1000;
    let seconds = total % 60;
    let minutes = (total / 60) % 60;
    let hours = total / 3600;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_cover_media_states() {
        let none = MediaData::default();
        assert_eq!(none.title_label(), "Nothing playing");
        assert_eq!(none.artist_label(), "Play something to see it here");
        assert_eq!(none.status_label(), "No media");
        assert_eq!(none.image_source(), None);
        assert_eq!(none.progress(), None);

        let playing = MediaData {
            title: "  Golden Hour ".into(),
            artist: "JVKE".into(),
            playing: true,
            has_media: true,
            ..Default::default()
        };
        assert_eq!(playing.title_label(), "Golden Hour");
        assert_eq!(playing.artist_label(), "JVKE");
        assert_eq!(playing.status_label(), "Playing");

        let paused = MediaData {
            title: "Track".into(),
            artist: "".into(),
            playing: false,
            has_media: true,
            ..Default::default()
        };
        assert_eq!(paused.artist_label(), "");
        assert_eq!(paused.status_label(), "Paused");
    }

    #[test]
    fn artwork_takes_priority_over_source_icon() {
        let mut media = MediaData {
            source_icon: Some("data:image/png;base64,icon".into()),
            ..Default::default()
        };
        assert_eq!(
            media.image_source(),
            Some(("data:image/png;base64,icon", false))
        );
        media.artwork = Some("data:image/jpeg;base64,art".into());
        assert_eq!(
            media.image_source(),
            Some(("data:image/jpeg;base64,art", true))
        );
    }

    #[test]
    fn progress_and_time_formatting() {
        let media = MediaData {
            position_ms: 83_000,
            duration_ms: 200_000,
            ..Default::default()
        };
        assert!((media.progress().unwrap() - 0.415).abs() < 0.001);
        assert_eq!(format_time_ms(83_000), "1:23");
        assert_eq!(format_time_ms(-5), "0:00");
        assert_eq!(format_time_ms(3_723_000), "1:02:03");
    }
}
