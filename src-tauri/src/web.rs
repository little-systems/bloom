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

/// Keeps the process-wide MTA alive for good. Initializing and tearing COM
/// down per request let `CoUninitialize` run while a cancelled request's
/// callbacks were still in flight on the thread pool; with the MTA pinned,
/// any thread without its own apartment uses it implicitly.
fn ensure_mta() {
    static MTA: std::sync::Once = std::sync::Once::new();
    MTA.call_once(|| unsafe {
        // The cookie is never released: the MTA should live as long as Bloom.
        let _ = windows::Win32::System::Com::CoIncrementMTAUsage();
    });
}

/// GETs `url` and returns the body as text, failing after `timeout`.
pub fn get_text(url: &str, timeout: Duration) -> Result<String, String> {
    ensure_mta();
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
