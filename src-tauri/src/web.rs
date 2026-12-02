//! Minimal HTTPS GET on Windows' own HTTP stack (`Windows.Web.Http`).
//!
//! Used by backend features whose sources don't allow browser (CORS) requests
//! from the webview. It reuses the OS TLS and proxy settings, so it needs no
//! extra HTTP crate. Blocking: call from a blocking thread.

use std::time::{Duration, Instant};

use windows::core::HSTRING;
use windows::Foundation::Uri;

// `AsyncStatus` values (the type lives in windows-future, not re-exported).
const ASYNC_STARTED: i32 = 0;
const ASYNC_COMPLETED: i32 = 1;
use windows::Web::Http::HttpClient;

/// Initializes COM (MTA) for the guard's lifetime; balanced on drop.
struct ComGuard {
    initialized: bool,
}

impl ComGuard {
    fn new() -> Self {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        Self {
            initialized: unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok(),
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

/// GETs `url` and returns the body as text, failing after `timeout`.
pub fn get_text(url: &str, timeout: Duration) -> Result<String, String> {
    let _com = ComGuard::new();
    let client = HttpClient::new().map_err(|e| e.to_string())?;
    // Identify as Bloom: some endpoints (ipapi.co) refuse browser-like agents
    // from non-browsers, and others refuse requests with no agent at all.
    let _ = client
        .DefaultRequestHeaders()
        .and_then(|headers| headers.UserAgent())
        .and_then(|agent| {
            agent.TryParseAdd(&HSTRING::from(concat!("Bloom/", env!("CARGO_PKG_VERSION"))))
        });
    let uri = Uri::CreateUri(&HSTRING::from(url)).map_err(|e| e.to_string())?;
    let operation = client.GetStringAsync(&uri).map_err(|e| e.to_string())?;

    let deadline = Instant::now() + timeout;
    loop {
        match operation.Status().map_err(|e| e.to_string())?.0 {
            ASYNC_STARTED => {
                if Instant::now() >= deadline {
                    let _ = operation.Cancel();
                    return Err(format!("request timed out: {url}"));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            ASYNC_COMPLETED => {
                return operation
                    .GetResults()
                    .map(|text| text.to_string())
                    .map_err(|e| e.to_string());
            }
            _ => {
                let code = operation.ErrorCode().map(|c| c.0).unwrap_or_default();
                return Err(format!("request failed (0x{code:08X}): {url}"));
            }
        }
    }
}
