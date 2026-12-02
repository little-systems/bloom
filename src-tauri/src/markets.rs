//! Market quotes and the high-impact economic calendar for the notch.
//!
//! Quotes come from Yahoo Finance's public `spark` endpoint (no key, one
//! request for every symbol plus an intraday series). Gold uses the COMEX
//! front-month future (`GC=F`) because Yahoo no longer lists spot XAU/USD, and
//! the Nasdaq 100 uses its E-mini future (`NQ=F`), which trades nearly around
//! the clock instead of only during the cash session.
//!
//! The calendar is Forex Factory's weekly JSON export, filtered to high-impact
//! events. Both sources reject browser (CORS) requests, so they are fetched
//! here, and both are cached so several open windows share one request.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

/// (Yahoo symbol, ticker shown in the notch). Tickers are market identifiers,
/// not translatable text.
const SYMBOLS: [(&str, &str); 3] = [("GC=F", "XAUUSD"), ("NQ=F", "NAS100"), ("BTC-USD", "BTC")];
const QUOTES_URL: &str = "https://query1.finance.yahoo.com/v8/finance/spark?symbols=GC%3DF,NQ%3DF,BTC-USD&range=1d&interval=15m";
const CALENDAR_URL: &str = "https://nfs.faireconomy.media/ff_calendar_thisweek.json";
const QUOTES_TTL: Duration = Duration::from_secs(20);
const CALENDAR_TTL: Duration = Duration::from_secs(60 * 60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const SPARK_POINTS: usize = 48;

#[derive(Clone, Serialize, Debug, PartialEq)]
pub struct Quote {
    pub symbol: String,
    pub label: String,
    pub price: f64,
    pub change_pct: f64,
    pub spark: Vec<f64>,
}

#[derive(Clone, Serialize, Debug, PartialEq)]
pub struct EconEvent {
    pub title: String,
    pub country: String,
    /// RFC 3339 with offset, as published.
    pub date: String,
}

type Cache<T> = Mutex<Option<(Instant, T)>>;
static QUOTES: Cache<Vec<Quote>> = Mutex::new(None);
static CALENDAR: Cache<Vec<EconEvent>> = Mutex::new(None);

fn cached<T: Clone>(
    cache: &Cache<T>,
    ttl: Duration,
    fetch: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if let Ok(guard) = cache.lock() {
        if let Some((at, value)) = guard.as_ref() {
            if at.elapsed() < ttl {
                return Ok(value.clone());
            }
        }
    }
    match fetch() {
        Ok(value) => {
            if let Ok(mut guard) = cache.lock() {
                *guard = Some((Instant::now(), value.clone()));
            }
            Ok(value)
        }
        // A failed refresh keeps serving the last good data rather than
        // blanking the widget during a network hiccup.
        Err(error) => cache
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|(_, value)| value.clone()))
            .ok_or(error),
    }
}

/// Evenly thins `values` to at most `max` points, keeping the last one.
fn downsample(values: &[f64], max: usize) -> Vec<f64> {
    if values.len() <= max || max < 2 {
        return values.to_vec();
    }
    let step = (values.len() - 1) as f64 / (max - 1) as f64;
    (0..max)
        .map(|i| values[((i as f64 * step).round() as usize).min(values.len() - 1)])
        .collect()
}

fn parse_quotes(body: &str) -> Result<Vec<Quote>, String> {
    let root: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let quotes: Vec<Quote> = SYMBOLS
        .iter()
        .filter_map(|(symbol, label)| {
            let entry = root.get(*symbol)?;
            let closes: Vec<f64> = entry
                .get("close")?
                .as_array()?
                .iter()
                .filter_map(Value::as_f64)
                .collect();
            let price = closes.last().copied()?;
            let previous = entry
                .get("chartPreviousClose")
                .or_else(|| entry.get("previousClose"))
                .and_then(Value::as_f64)
                .filter(|p| *p > 0.0)?;
            Some(Quote {
                symbol: (*symbol).to_string(),
                label: (*label).to_string(),
                price,
                change_pct: (price - previous) / previous * 100.0,
                spark: downsample(&closes, SPARK_POINTS),
            })
        })
        .collect();
    if quotes.is_empty() {
        Err("no quotes in response".into())
    } else {
        Ok(quotes)
    }
}

fn parse_calendar(body: &str) -> Result<Vec<EconEvent>, String> {
    let events: Vec<Value> = serde_json::from_str(body).map_err(|e| e.to_string())?;
    Ok(events
        .iter()
        .filter(|event| event.get("impact").and_then(Value::as_str) == Some("High"))
        .filter_map(|event| {
            Some(EconEvent {
                title: event.get("title")?.as_str()?.to_string(),
                country: event.get("country")?.as_str()?.to_string(),
                date: event.get("date")?.as_str()?.to_string(),
            })
        })
        .collect())
}

#[tauri::command]
pub async fn get_market_quotes() -> Result<Vec<Quote>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        cached(&QUOTES, QUOTES_TTL, || {
            parse_quotes(&crate::web::get_text(QUOTES_URL, REQUEST_TIMEOUT)?)
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_economic_calendar() -> Result<Vec<EconEvent>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        cached(&CALENDAR, CALENDAR_TTL, || {
            parse_calendar(&crate::web::get_text(CALENDAR_URL, REQUEST_TIMEOUT)?)
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_spark_quotes_skipping_gaps_and_missing_symbols() {
        let body = r#"{
            "BTC-USD": {"close": [100.0, null, 110.0], "chartPreviousClose": 100.0},
            "GC=F": {"close": [2000.0, 1990.0], "previousClose": 2000.0},
            "NQ=F": {"close": [], "chartPreviousClose": 1.0}
        }"#;
        let quotes = parse_quotes(body).unwrap();
        assert_eq!(quotes.len(), 2);
        assert_eq!(quotes[0].label, "XAUUSD");
        assert!((quotes[0].change_pct + 0.5).abs() < 1e-9);
        assert_eq!(quotes[1].label, "BTC");
        assert_eq!(quotes[1].price, 110.0);
        assert_eq!(quotes[1].spark, vec![100.0, 110.0]);
        assert!((quotes[1].change_pct - 10.0).abs() < 1e-9);
    }

    #[test]
    fn empty_or_invalid_quote_responses_are_errors() {
        assert!(parse_quotes("{}").is_err());
        assert!(parse_quotes("<html>").is_err());
    }

    #[test]
    fn calendar_keeps_only_high_impact_events() {
        let body = r#"[
            {"title":"CPI m/m","country":"USD","date":"2026-12-10T08:30:00-05:00","impact":"High"},
            {"title":"Retail Sales","country":"GBP","date":"2026-12-10T02:00:00-05:00","impact":"Medium"},
            {"title":"Bank Holiday","country":"JPY","date":"2026-12-11T00:00:00-05:00","impact":"Holiday"}
        ]"#;
        let events = parse_calendar(body).unwrap();
        assert_eq!(
            events,
            vec![EconEvent {
                title: "CPI m/m".into(),
                country: "USD".into(),
                date: "2026-12-10T08:30:00-05:00".into()
            }]
        );
    }

    #[test]
    fn downsample_keeps_bounds_and_size() {
        let values: Vec<f64> = (0..100).map(f64::from).collect();
        let thin = downsample(&values, 10);
        assert_eq!(thin.len(), 10);
        assert_eq!(thin.first(), Some(&0.0));
        assert_eq!(thin.last(), Some(&99.0));
        assert_eq!(downsample(&[1.0, 2.0], 10), vec![1.0, 2.0]);
    }

    #[test]
    fn cache_serves_last_good_value_when_refresh_fails() {
        let cache: Cache<u32> = Mutex::new(None);
        assert_eq!(cached(&cache, Duration::ZERO, || Ok(7)), Ok(7));
        assert_eq!(
            cached(&cache, Duration::ZERO, || Err("offline".into())),
            Ok(7)
        );
        let empty: Cache<u32> = Mutex::new(None);
        assert!(cached(&empty, Duration::ZERO, || Err("offline".into())).is_err());
    }
}

/// Network smoke tests: `cargo test -- --ignored live_` (not run in CI).
#[cfg(test)]
mod live_tests {
    use super::*;

    #[test]
    #[ignore]
    fn live_quotes_and_calendar() {
        let quotes =
            parse_quotes(&crate::web::get_text(QUOTES_URL, REQUEST_TIMEOUT).unwrap()).unwrap();
        println!("{quotes:?}");
        assert_eq!(quotes.len(), 3);
        let events =
            parse_calendar(&crate::web::get_text(CALENDAR_URL, REQUEST_TIMEOUT).unwrap()).unwrap();
        println!(
            "{} high-impact events, first: {:?}",
            events.len(),
            events.first()
        );
    }
}
