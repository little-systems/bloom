//! Which media session Bloom displays, controls and opens.
//!
//! The Windows transport-controls manager lists sessions in no meaningful
//! order, exposes no session id and no "playing since" time. All it offers per
//! session is the source AppUserModelID, so selection is built on that: a
//! session is keyed by its AUMID (plus an ordinal when one app owns several),
//! and the choice sticks until the selected session stops playing.

use std::collections::HashMap;

/// One session that could be displayed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionCandidate {
    /// Identity from [`session_keys`].
    pub key: String,
    pub playing: bool,
    /// Windows' own "current session" (`GetCurrentSession`), used only to break
    /// ties between sessions that are all playing.
    pub system_current: bool,
}

/// Identity for each session, in the order given. Windows offers no session id,
/// so a session is its source AUMID; the n-th session of an app that owns
/// several gets `#n` appended. Only apps that own several sessions depend on
/// the order Windows returned them in.
pub fn session_keys(aumids: &[String]) -> Vec<String> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    aumids
        .iter()
        .map(|aumid| {
            let count = seen.entry(aumid.as_str()).or_insert(0);
            let key = if *count == 0 {
                aumid.clone()
            } else {
                format!("{aumid}#{count}")
            };
            *count += 1;
            key
        })
        .collect()
}

/// Deterministic order that never depends on how Windows ordered the list:
/// Windows' current session first, then by key.
fn best<'a>(
    candidates: impl Iterator<Item = &'a SessionCandidate>,
) -> Option<&'a SessionCandidate> {
    candidates.min_by(|a, b| {
        b.system_current
            .cmp(&a.system_current)
            .then_with(|| a.key.cmp(&b.key))
    })
}

/// Picks the session to display.
///
/// 1. A selected session that is still playing is kept, whatever else starts.
/// 2. Otherwise a playing session replaces it (deterministically).
/// 3. With nothing playing, a still-present selected session is kept (paused).
/// 4. With no usable selection, the best remaining session is chosen, playing
///    ones first.
pub fn select_session(previous: Option<&str>, candidates: &[SessionCandidate]) -> Option<String> {
    let kept = previous.and_then(|key| candidates.iter().find(|c| c.key == key));
    if let Some(kept) = kept {
        if kept.playing {
            return Some(kept.key.clone());
        }
    }
    if let Some(playing) = best(candidates.iter().filter(|c| c.playing)) {
        return Some(playing.key.clone());
    }
    if let Some(kept) = kept {
        return Some(kept.key.clone());
    }
    best(candidates.iter()).map(|c| c.key.clone())
}

/// Whether two AppUserModelIDs name the same app. AUMIDs are case-insensitive.
pub fn aumid_matches(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

/// Executable name (no extension, lowercase) an unpackaged app's AUMID stands
/// for: `Spotify.exe` and `Chrome` give `spotify` and `chrome`. Packaged apps
/// (`Family!App`) have no such name and are matched by AUMID instead.
pub fn process_stem_for_aumid(aumid: &str) -> Option<String> {
    let aumid = aumid.trim();
    if aumid.is_empty() || aumid.contains('!') {
        return None;
    }
    let stem = aumid.split('.').next().unwrap_or(aumid).to_lowercase();
    Some(stem).filter(|s| !s.is_empty())
}

#[cfg(windows)]
pub use win::{read_media_info, session_for_controls};

#[cfg(windows)]
mod win {
    use super::session_keys;
    use crate::types::MediaInfo;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionMediaProperties,
    };

    /// The session with `key`, resolved afresh so a session that has since
    /// disappeared is never used. Falls back to Windows' current session only
    /// when nothing is selected or the selection is gone.
    pub fn session_for_controls(
        manager: &GlobalSystemMediaTransportControlsSessionManager,
        key: Option<&str>,
    ) -> Option<GlobalSystemMediaTransportControlsSession> {
        if let (Some(key), Ok(sessions)) = (key, manager.GetSessions()) {
            let mut list = Vec::new();
            let mut aumids = Vec::new();
            for i in 0..sessions.Size().unwrap_or(0) {
                if let Ok(session) = sessions.GetAt(i) {
                    aumids.push(
                        session
                            .SourceAppUserModelId()
                            .map(|id| id.to_string())
                            .unwrap_or_default(),
                    );
                    list.push(session);
                }
            }
            let index = session_keys(&aumids).iter().position(|k| k == key);
            if let Some(session) = index.and_then(|i| list.into_iter().nth(i)) {
                return Some(session);
            }
        }
        manager.GetCurrentSession().ok()
    }

    /// Title, artwork and timeline of one session. `cached_art` is the artwork
    /// already read for the same track, which avoids re-reading the thumbnail.
    pub fn read_media_info(
        session: &GlobalSystemMediaTransportControlsSession,
        props: &GlobalSystemMediaTransportControlsSessionMediaProperties,
        title: String,
        is_playing: bool,
        cached_art: Option<Option<String>>,
    ) -> MediaInfo {
        use base64::{engine::general_purpose, Engine as _};
        use windows::Storage::Streams::DataReader;

        let artist = props.Artist().unwrap_or_default().to_string();
        let artwork = match cached_art {
            Some(art) => art.map(|art| vec![art]),
            None => (|| -> Option<Vec<String>> {
                let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
                let content_type = stream
                    .ContentType()
                    .ok()?
                    .to_string()
                    .split(',')
                    .next()
                    .unwrap_or("image/jpeg")
                    .trim()
                    .to_string();
                let reader = DataReader::CreateDataReader(&stream).ok()?;
                let mut all_bytes = Vec::new();
                let chunk_size = 65536u32;
                loop {
                    let loaded = reader.LoadAsync(chunk_size).ok()?.join().ok()?;
                    if loaded == 0 {
                        break;
                    }
                    let mut chunk = vec![0u8; loaded as usize];
                    reader.ReadBytes(&mut chunk).ok()?;
                    all_bytes.extend_from_slice(&chunk);
                }
                if all_bytes.is_empty() {
                    return None;
                }
                Some(vec![format!(
                    "data:{};base64,{}",
                    content_type,
                    general_purpose::STANDARD.encode(all_bytes)
                )])
            })(),
        };

        let (position_ms, duration_ms, seek_enabled) = {
            let defaults = (0i64, 0i64, false);
            match session.GetTimelineProperties() {
                Ok(timeline) => {
                    let start = timeline
                        .StartTime()
                        .map(|t| t.Duration / 10_000)
                        .unwrap_or(0);
                    let end = timeline.EndTime().map(|t| t.Duration / 10_000).unwrap_or(0);
                    let pos = timeline
                        .Position()
                        .map(|t| t.Duration / 10_000)
                        .unwrap_or(0);
                    let dur = (end - start).max(0);
                    // If duration is 0 but position > 0, some players don't report start/end
                    // but still track position — use position as fallback duration indicator
                    let effective_dur = if dur > 0 { dur } else { 0 };
                    // Check if seeking is supported
                    let seek = session
                        .GetPlaybackInfo()
                        .ok()
                        .and_then(|pi| pi.Controls().ok())
                        .map(|c| c.IsPlaybackPositionEnabled().unwrap_or(false))
                        .unwrap_or(false);
                    (pos, effective_dur, seek)
                }
                Err(_) => defaults,
            }
        };

        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        MediaInfo {
            title,
            artist,
            is_playing,
            has_media: true,
            artwork,
            position_ms,
            duration_ms,
            seek_enabled,
            position_updated_at: now_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(key: &str, playing: bool) -> SessionCandidate {
        SessionCandidate {
            key: key.into(),
            playing,
            system_current: false,
        }
    }

    fn pick(prev: Option<&str>, c: &[SessionCandidate]) -> Option<String> {
        select_session(prev, c)
    }

    #[test]
    fn playing_selection_survives_another_player_starting() {
        let c = [s("Spotify.exe", true), s("Chrome", true)];
        assert_eq!(
            pick(Some("Spotify.exe"), &c).as_deref(),
            Some("Spotify.exe")
        );
        // Even if Windows now calls the newcomer its current session.
        let mut c = c;
        c[1].system_current = true;
        assert_eq!(
            pick(Some("Spotify.exe"), &c).as_deref(),
            Some("Spotify.exe")
        );
    }

    #[test]
    fn paused_selection_yields_to_a_playing_session() {
        let c = [s("Spotify.exe", false), s("Chrome", true)];
        assert_eq!(pick(Some("Spotify.exe"), &c).as_deref(), Some("Chrome"));
    }

    #[test]
    fn paused_selection_is_kept_when_nothing_else_plays() {
        let c = [s("Chrome", false), s("Spotify.exe", false)];
        assert_eq!(
            pick(Some("Spotify.exe"), &c).as_deref(),
            Some("Spotify.exe")
        );
    }

    #[test]
    fn vanished_selection_is_replaced_by_a_playing_session() {
        let c = [s("Chrome", false), s("VLC", true)];
        assert_eq!(pick(Some("Spotify.exe"), &c).as_deref(), Some("VLC"));
        // With nothing playing the best remaining session is still chosen.
        let c = [s("Chrome", false)];
        assert_eq!(pick(Some("Spotify.exe"), &c).as_deref(), Some("Chrome"));
    }

    #[test]
    fn initial_choice_is_deterministic_whatever_the_order() {
        let a = [s("VLC", true), s("Chrome", true), s("Spotify.exe", true)];
        let b = [s("Spotify.exe", true), s("VLC", true), s("Chrome", true)];
        assert_eq!(pick(None, &a), pick(None, &b));
        assert_eq!(pick(None, &a).as_deref(), Some("Chrome"));
        // Windows' current session wins the tie between playing sessions.
        let mut c = a.clone();
        c[2].system_current = true;
        assert_eq!(pick(None, &c).as_deref(), Some("Spotify.exe"));
        // A playing session beats a paused system-current one.
        let mut c = [s("Chrome", false), s("VLC", true)];
        c[0].system_current = true;
        assert_eq!(pick(None, &c).as_deref(), Some("VLC"));
    }

    #[test]
    fn newcomers_do_not_cause_switching() {
        let mut selected = pick(None, &[s("Spotify.exe", true)]);
        let mut c = vec![s("Spotify.exe", true)];
        for n in 0..5 {
            c.push(s(&format!("App{n}"), n % 2 == 0));
            selected = pick(selected.as_deref(), &c);
            assert_eq!(selected.as_deref(), Some("Spotify.exe"));
        }
        // A paused selection is likewise not displaced by paused newcomers.
        let mut c = vec![s("Spotify.exe", false)];
        let mut selected = pick(None, &c);
        for n in 0..5 {
            c.insert(0, s(&format!("A{n}"), false));
            selected = pick(selected.as_deref(), &c);
            assert_eq!(selected.as_deref(), Some("Spotify.exe"));
        }
    }

    #[test]
    fn two_sessions_of_one_app_keep_distinct_identities() {
        let ids = ["Spotify.exe", "Chrome", "Spotify.exe"].map(String::from);
        let keys = session_keys(&ids);
        assert_eq!(keys, ["Spotify.exe", "Chrome", "Spotify.exe#1"]);
        let c = [s(&keys[0], false), s(&keys[1], false), s(&keys[2], true)];
        // The second Spotify session plays; once selected it is not swapped
        // for the first one, nor for the other app, when the first starts too.
        let selected = pick(Some(&keys[0]), &c);
        assert_eq!(selected.as_deref(), Some("Spotify.exe#1"));
        let c = [s(&keys[0], true), s(&keys[1], false), s(&keys[2], true)];
        assert_eq!(
            pick(selected.as_deref(), &c).as_deref(),
            Some("Spotify.exe#1")
        );
    }

    #[test]
    fn no_sessions_is_an_empty_state() {
        assert_eq!(pick(None, &[]), None);
        assert_eq!(pick(Some("Spotify.exe"), &[]), None);
    }

    #[test]
    fn aumid_comparison() {
        assert!(aumid_matches(
            "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify",
            "spotifyab.spotifymusic_zpdnekdrzrea0!SPOTIFY "
        ));
        assert!(!aumid_matches("Spotify.exe", "Chrome"));
        assert!(!aumid_matches("", ""));
    }

    #[test]
    fn process_stem_from_aumid() {
        assert_eq!(
            process_stem_for_aumid("Spotify.exe").as_deref(),
            Some("spotify")
        );
        assert_eq!(
            process_stem_for_aumid(" Chrome ").as_deref(),
            Some("chrome")
        );
        assert_eq!(process_stem_for_aumid("MSEdge").as_deref(), Some("msedge"));
        // Packaged apps are matched by AUMID, never by a made-up exe name.
        assert_eq!(
            process_stem_for_aumid("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"),
            None
        );
        assert_eq!(process_stem_for_aumid(""), None);
        assert_eq!(process_stem_for_aumid(".exe"), None);
    }
}
