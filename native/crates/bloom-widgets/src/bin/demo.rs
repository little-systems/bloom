//! Standalone demo host for manual visual checks.
//!
//! Examples (from `native/`):
//!   cargo run --release -p bloom-widgets -- --solid --duration 10
//!   cargo run --release -p bloom-widgets -- --gallery --duration 10
//!   cargo run --release -p bloom-widgets -- --settings "C:\path\to\settings.json"

use std::collections::HashMap;
use std::time::{Duration, Instant};

use bloom_widgets::layout::WidgetLayout;
use bloom_widgets::settings::WidgetSettings;
use bloom_widgets::{StartConfig, WidgetsHandle};

struct Args {
    duration: Option<Duration>,
    solid: bool,
    gallery: bool,
    no_blur: bool,
    settings_path: Option<std::path::PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        duration: None,
        solid: false,
        gallery: false,
        no_blur: false,
        settings_path: None,
    };
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--duration" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--duration needs seconds".to_string())?;
                let secs: f32 = value.parse().map_err(|_| "invalid duration".to_string())?;
                args.duration = Some(Duration::from_secs_f32(secs.max(0.2)));
            }
            "--solid" => args.solid = true,
            "--gallery" => args.gallery = true,
            "--no-blur" => args.no_blur = true,
            "--settings" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--settings needs a path".to_string())?;
                args.settings_path = Some(std::path::PathBuf::from(value));
            }
            "--help" | "-h" => {
                println!(
                    "bloom-widgets-demo [--duration SECS] [--solid] [--no-blur] [--gallery] [--settings PATH]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(args)
}

fn load_flat_settings(path: Option<std::path::PathBuf>) -> HashMap<String, serde_json::Value> {
    let path = path.or_else(|| {
        std::env::var_os("APPDATA").map(|base| {
            std::path::PathBuf::from(base)
                .join("bloom")
                .join("settings.json")
        })
    });
    let Some(path) = path else {
        return HashMap::new();
    };
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn main() {
    let args = match parse_args() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("bloom-widgets-demo: {error}");
            std::process::exit(2);
        }
    };
    let flat = load_flat_settings(args.settings_path.clone());
    let mut settings = WidgetSettings::from_getter(|key| {
        flat.get(key)
            .and_then(|value| value.as_str().map(str::to_owned))
    });
    if args.no_blur {
        settings.blur = false;
    }
    let saved = flat
        .get(bloom_widgets::LAYOUT_KEY)
        .and_then(|value| value.as_str());
    let mut layout = WidgetLayout::parse(saved);
    if layout.is_empty() {
        layout = WidgetLayout::starter();
        println!("layout: using starter Clock + Calendar");
    }
    let mut config = StartConfig::new(layout, settings);
    config.solid = args.solid;
    config.start_gallery = args.gallery;

    let handle = match WidgetsHandle::start(config, |event| match serde_json::to_string(&event) {
        Ok(json) => println!("event: {json}"),
        Err(_) => println!("event: {event:?}"),
    }) {
        Ok(handle) => handle,
        Err(error) => {
            eprintln!("bloom-widgets-demo: {error}");
            std::process::exit(1);
        }
    };
    let status = handle.status();
    println!(
        "ready: widgets={} gallery_open={} blur_active={}",
        status.layout.widgets.len(),
        status.gallery_open,
        status.blur_active
    );

    match args.duration {
        Some(duration) => {
            let started = Instant::now();
            while started.elapsed() < duration {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        None => loop {
            std::thread::sleep(Duration::from_secs(1));
        },
    }
    handle.shutdown();
    println!("stopped");
}
