//! Bundled Inter registration for DirectWrite.
//!
//! Static Inter instances (OFL, see `assets/fonts/Inter-OFL.txt`) are embedded in the binary,
//! written once to `%LOCALAPPDATA%/bloom/fonts`, and added to the process-wide session font table.
//! Fonts stay registered for the lifetime of the process so destroying and recreating the widget
//! host (toggling desktop widgets off/on) never loses the family.

use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::OnceLock;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::AddFontResourceExW;

const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");

static INSTALLED: OnceLock<bool> = OnceLock::new();

fn fonts_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("bloom").join("fonts")
}

fn wide(path: &std::path::Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Registers Inter with the session font table. Idempotent; returns whether at least one face was
/// written (registration itself is process-wide and lasts until the process exits).
pub fn install() -> bool {
    *INSTALLED.get_or_init(|| {
        let dir = fonts_dir();
        if std::fs::create_dir_all(&dir).is_err() {
            return false;
        }
        let files: [(&str, &[u8]); 3] = [
            ("Inter-Regular.ttf", INTER_REGULAR),
            ("Inter-Medium.ttf", INTER_MEDIUM),
            ("Inter-SemiBold.ttf", INTER_SEMIBOLD),
        ];
        let mut any = false;
        for (name, bytes) in files {
            let path = dir.join(name);
            if std::fs::write(&path, bytes).is_err() {
                continue;
            }
            let wide = wide(&path);
            unsafe {
                let _ = AddFontResourceExW(PCWSTR(wide.as_ptr()), Default::default(), None);
            }
            any = true;
        }
        any
    })
}
