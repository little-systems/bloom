//! Native tray messages use the same bundled catalogs as the webviews.
use serde_json::Value;

use std::sync::{Mutex, OnceLock};

use tauri::{menu::MenuItem, AppHandle, Manager, Wry};

pub struct TrayMessages {
    pub settings: MenuItem<Wry>,
    pub restart: MenuItem<Wry>,
    pub quit: MenuItem<Wry>,
}

static CURRENT_LOCALE: OnceLock<Mutex<String>> = OnceLock::new();
static ENGLISH_CATALOG: OnceLock<Value> = OnceLock::new();

fn catalog(locale: &str) -> Value {
    let source = match locale {
        "it" => include_str!("../../src/i18n/locales/it.json"),
        "ru" => include_str!("../../src/i18n/locales/ru.json"),
        "fr" => include_str!("../../src/i18n/locales/fr.json"),
        "es" => include_str!("../../src/i18n/locales/es.json"),
        "pt-BR" => include_str!("../../src/i18n/locales/pt-BR.json"),
        "pt-PT" => include_str!("../../src/i18n/locales/pt-PT.json"),
        _ => "{}",
    };
    serde_json::from_str(source).unwrap_or(Value::Null)
}

fn english_catalog() -> &'static Value {
    ENGLISH_CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../../src/i18n/locales/en.json")).unwrap_or(Value::Null)
    })
}

/// Locale last resolved by the frontend (`setLocale` -> `set_tray_language`).
pub fn current_locale() -> String {
    CURRENT_LOCALE
        .get_or_init(|| Mutex::new("en".to_string()))
        .lock()
        .map(|locale| locale.clone())
        .unwrap_or_else(|e| e.into_inner().clone())
}

/// Localized message for native rendering, with English fallback for partial/invalid catalogs.
pub fn text(locale: &str, key: &str) -> String {
    let translated = catalog(locale);
    message(english_catalog(), &translated, key).to_string()
}

fn message<'a>(english: &'a Value, translated: &'a Value, key: &str) -> &'a str {
    translated
        .pointer(key)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty() && !text.contains(['{', '}']))
        .or_else(|| english.pointer(key).and_then(Value::as_str))
        .unwrap_or("Bloom")
}

fn raw_message<'a>(english: &'a Value, translated: &'a Value, key: &str) -> &'a str {
    translated
        .pointer(key)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .or_else(|| english.pointer(key).and_then(Value::as_str))
        .unwrap_or("")
}

/// Localized message that may contain standard `{{name}}` placeholders (date/heading patterns meant
/// to be filled by the native host). Falls back to English for partial catalogs.
pub fn text_pattern(locale: &str, key: &str) -> String {
    let translated = catalog(locale);
    raw_message(english_catalog(), &translated, key).to_string()
}

#[tauri::command]
pub fn set_tray_language(app: AppHandle, locale: String) -> Result<(), String> {
    if let Ok(mut current) = CURRENT_LOCALE
        .get_or_init(|| Mutex::new("en".to_string()))
        .lock()
    {
        *current = locale.clone();
    }
    // Native widget host strings follow the same catalog.
    crate::widgets::refresh_language(&app);
    let Some(menu) = app.try_state::<TrayMessages>() else {
        return Ok(()); // Webviews can initialize before setup finishes.
    };
    let english = english_catalog();
    let translated = catalog(&locale);
    for (item, key) in [
        (&menu.settings, "/dock/options/openSettings"),
        (&menu.restart, "/dock/options/restart"),
        (&menu.quit, "/dock/options/quit"),
    ] {
        item.set_text(message(english, &translated, key))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn partial_native_catalogs_use_english() {
        let english = json!({"title": "Settings"});
        for invalid in [
            Value::Null,
            json!(""),
            json!("  "),
            json!(12),
            json!("{unknown}"),
        ] {
            assert_eq!(
                message(&english, &json!({"title": invalid}), "/title"),
                "Settings"
            );
        }
        assert_eq!(message(&english, &json!({}), "/title"), "Settings");
        assert_eq!(
            message(&english, &json!({"title": "Paramètres"}), "/title"),
            "Paramètres"
        );
    }

    #[test]
    fn native_catalogs_share_the_frontend_messages() {
        let english: Value =
            serde_json::from_str(include_str!("../../src/i18n/locales/en.json")).unwrap();
        for locale in ["en", "it", "fr", "es", "pt-BR", "pt-PT", "ru", "unknown"] {
            let translated = catalog(locale);
            for key in [
                "/dock/options/openSettings",
                "/dock/options/restart",
                "/dock/options/quit",
            ] {
                let text = message(&english, &translated, key);
                assert!(!text.is_empty());
                assert_ne!(text, "Bloom");
            }
        }
    }
}
