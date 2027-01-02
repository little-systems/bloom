//! Native desktop widgets for Bloom.
//!
//! This crate is independent of Tauri and of Bloom's React frontend:
//! - [`layout`], [`geometry`], [`calendar`] and [`settings`] are pure, unit-tested logic.
//! - [`service::WidgetsHandle`] is the stable embedding API: mpsc [`Command`]s in,
//!   [`WidgetEvent`]s out, plus a pull-style [`WidgetsStatus`] snapshot.
//! - The native DirectComposition/Direct2D window host lives in private modules and has no
//!   persistence of its own. The embedding shell saves `WidgetEvent::LayoutChanged` through its
//!   existing settings path (`bloom-widgets`) and feeds settings back as `Command::SetSettings`.
//!
//! Today Tauri owns the settings file and exposes thin command wrappers; the future all-Rust shell
//! links this crate directly and wires its own settings store and native settings page.

pub mod calendar;
pub mod devices;
pub mod geometry;
pub mod layout;
pub mod media;
pub mod photos;
pub mod registry;
pub mod service;
pub mod settings;
pub mod text_edit;

#[cfg(windows)]
mod backdrop;
#[cfg(windows)]
mod battery_view;
#[cfg(windows)]
mod calendar_view;
#[cfg(windows)]
mod clock_view;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod fonts;
#[cfg(windows)]
mod gallery_view;
#[cfg(windows)]
mod gfx;
#[cfg(windows)]
mod glass;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod media_view;
#[cfg(windows)]
mod motion;
#[cfg(windows)]
mod notes_view;
#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod photo;
#[cfg(windows)]
mod photo_view;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod todo_view;
#[cfg(windows)]
mod weather_view;

pub use devices::{BudsLevels, DeviceBattery};
pub use layout::{Placement, WidgetInstance, WidgetKind, WidgetLayout, WidgetSize};
pub use media::{MediaAction, MediaData};
pub use service::{Command, StartConfig, WidgetEvent, WidgetsHandle, WidgetsStatus};
pub use settings::{
    ClockStyle, ThemeMode, WeatherCondition, WeatherData, WidgetSettings, WidgetUiStrings,
};
pub use settings::{ENABLED_KEY, LAYOUT_KEY};
