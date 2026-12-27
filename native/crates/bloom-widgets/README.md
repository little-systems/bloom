# bloom-widgets

Native desktop widgets for Bloom, implemented once in pure Rust so today's Tauri + React app and the
future all-Rust Bloom shell share the same implementation. **No Tauri dependency** and **no WebView**
surface.

## What works in this first slice

- **Desktop-layer host:** one full-monitor DirectComposition/Direct2D surface on the primary display
  (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) plus a click-through input
  window clipped to widget bounds. It sits directly above the desktop shell (`Progman` / the
  `WorkerW` that owns `SHELLDLL_DefView`) and below every normal app window. A foreground WinEvent
  hook re-anchors it after Win+D / Show Desktop, with two short settle passes.
- **Glass without WebView:** per-card host-backdrop blur (`CreateHostBackdropBrush`), theme tint,
  ink fade, rim and nine-grid shadow clipped to rounded composition geometry. `bloom-widgets-blur`
  switches to the solid fallback live; the host also falls back automatically when DWM rejects host
  backdrop. No screen capture or shader pipeline runs.
- **Clock widget** — 12/24-hour from `bloom-time-format-24h`, local date line, Bloom accent dot.
- **Calendar widget** — month grid, locale-neutral month/week, Monday-first from
  `bloom-calendar-monday-first`, today highlight, prev/next browsing and Today. Card height follows
  the month's row count.
- **Desktop interaction:** drag floating widgets, magnetic snapping to the four work-area edges
  (24 DIP), snap animation on compositor springs, hit-testing clipped to the visible cards.
- **Native widget gallery:** opened through the runtime API; the host rises above normal windows
  with a dim scrim. Drag a card onto the desktop (snaps/drops at the pointer) or click it to add at
  the next default slot. Click outside, the close button, or Close Gallery dismisses it.
- **Persistence through the embedding shell:** `bloom-widgets` is a versioned JSON string under the
  flat settings key `bloom-widgets`; `bloom-widgets-enabled` and `bloom-widgets-blur` are string
  booleans. The crate never writes files or the registry, and never registers itself to autostart.
- **Zero idle polling:** the host wakes on input, commands, foreground changes, and once at the
  next minute boundary. No animation frame loop runs while idle; drag/snap motion runs in the
  compositor after a widget is painted.

## Run the demo

From `native/`:

```sh
cargo run --release -p bloom-widgets -- --no-blur --duration 10
cargo run --release -p bloom-widgets -- --gallery --duration 10
cargo run --release -p bloom-widgets -- --settings "C:\path\to\settings.json" --duration 10
```

`--solid` forces solid surfaces, `--no-blur` ignores `bloom-widgets-blur`, `--gallery` starts with
the gallery raised, `--duration SECS` quits automatically. The demo prints runtime events as JSON.

Measured on this machine (Windows 11 1920×1080 @ 125%, release build, two blurred widgets visible):
~18 MB private / ~29 MB working set, **0 ms CPU over a 4-second idle window** between the
once-a-minute clock wake, and no WebView renderer process. The demo leaves fonts registered for its
process lifetime only.

## Crate layout

```text
src/
  lib.rs            public re-exports
  service.rs        WidgetsHandle, Command, WidgetEvent, WidgetsStatus, StartConfig
  layout.rs         WidgetKind, Placement, WidgetInstance, WidgetLayout, forgiving JSON parser
  geometry.rs       DIP<->pixel placement, edge snapping, drag clamping, pure helpers
  calendar.rs       LocalTime, month/weekday arithmetic, clock/date formatting, minute delay
  settings.rs       WidgetSettings parsed from Bloom's flat settings + theme/opacity/accent
  host.rs           native host loop: message pump, input, drag/snap, gallery, view sync
  desktop.rs        monitor metrics, desktop-shell anchor, z-order, input regions, window class
  glass.rs          rounded glass card: backdrop/tint/ink/rim/shadow + compositor springs
  motion.rs         spring solver and interruptible Animated value (Smooth-derived)
  gfx.rs            WARP D3D11 -> Direct2D -> CompositionGraphicsDevice content layers
  paint.rs          D2D primitives, Inter text, vector glyphs
  clock_view.rs     Clock card painter
  calendar_view.rs  Calendar card painter + hit geometry
  gallery_view.rs   Native gallery drawer/ghost painter + hit geometry
  theme.rs          Bloom theme palette (dark/light + accent + contrast text)
  fonts.rs          embedded Inter registration (OFL, assets/fonts)
  bin/demo.rs       standalone demo host
assets/fonts/       Inter Regular/Medium/SemiBold + OFL licence
```

Patterns are adapted from Smooth's `crates/motion` and `crates/compose` (MIT OR Apache-2.0) via
Bloom's native notch spike (`native-shell-spike` branch): analytic spring model mirrored into the
compositor, WARP Direct2D content surfaces, and a property-driven glass card. `glass.rs` currently
implements host-backdrop blur + ink-fade glass; true refraction (rf-glass / HyperGlass capture +
shader) is deliberately deferred because it keeps capture/GPU active while visible.

## Embedding API (stable for both shells)

```rust
use bloom_widgets::{Command, StartConfig, WidgetEvent, WidgetKind, WidgetLayout, WidgetSettings, WidgetsHandle};

let config = StartConfig::new(WidgetLayout::starter(), WidgetSettings::default());
let handle = WidgetsHandle::start(config, |event| {
    // WidgetEvent::LayoutChanged { layout } => persist layout.to_json() under "bloom-widgets"
    // WidgetEvent::GalleryChanged { open } => update any settings UI
    // WidgetEvent::Started/Stopped/Error => diagnostics + status refresh
})?;

handle.send(Command::OpenGallery)?;
handle.send(Command::AddWidget { kind: WidgetKind::Clock })?;
handle.send(Command::RemoveWidget { id: "clock-1".into() })?;
handle.send(Command::SetSettings(settings))?;
handle.send(Command::SetLayout(WidgetLayout::parse(Some(raw))))?;
let status = handle.status(); // running, layout, gallery_open, blur_active
handle.shutdown();
```

- **Commands:** `SetLayout`, `SetSettings`, `OpenGallery`, `CloseGallery`, `AddWidget`,
  `RemoveWidget`, `ResetLayout`, `Shutdown`.
- **Events:** `Started { layout, blur_active }`, `LayoutChanged { layout }`, `GalleryChanged { open }`,
  `Stopped`, `Error { message }`. Events come from the host thread; `LayoutChanged` is only emitted
  for user-originated changes (drag/snap/add/remove/reset), never as an echo of `SetLayout`.
- **Threading:** `WidgetsHandle::start` spawns the `bloom-widgets` UI thread, initializes COM/WinRT
  and a DispatcherQueueController, creates the windows and compositor, and returns once ready.
  `send` is non-blocking (mpsc + `PostThreadMessageW`). Dropping the handle signals shutdown; use
  `shutdown()` to also join the host thread.
- The crate is Windows-only (DirectComposition/Direct2D + Win32); pure modules (`layout`,
  `geometry`, `calendar`, `settings`) compile and test anywhere.

## Wiring the Tauri app (today)

`src-tauri/src/widgets.rs` is the only glue:

1. `widgets::init` listens for `settings-changed` / `settings-external-changed` for relevant keys
   (`bloom-widgets-enabled`, `bloom-widgets`, `bloom-widgets-blur`, time format, Monday-first and
   theme keys) and starts/stops/updates the host.
2. `bloom-widgets-enabled = "true"` starts the host; an empty saved layout is seeded with
   `WidgetLayout::starter()` and persisted through `commands::save_setting`.
3. `LayoutChanged` is persisted through `commands::save_setting("bloom-widgets", json)`; its
   `settings-changed` echo sees the host already has that layout and does not echo `SetLayout` back.
4. Commands exposed to React: `widgets_status`, `widgets_open_gallery`, `widgets_close_gallery`,
   `widgets_add(kind)`, `widgets_remove(id)`, `widgets_reset_layout`. Events:
   `widgets-changed` (`WidgetsStatus`), `widgets-gallery` (`bool`).
5. Settings → Widgets tab in React only toggles settings and invokes those commands. It never draws
   widget content. The host is stopped in every tray/command/RunEvent exit path so its windows
   close before the process exits.

## Wiring the future all-Rust shell

Delete `src-tauri/src/widgets.rs` and instead:

1. Add `bloom-widgets` as a dependency of the native shell crate and call `WidgetsHandle::start`
   once at startup if `bloom-widgets-enabled` is `"true"`, using the same setting keys.
2. Feed `bloom-widgets` and theme/time/calendar keys from the shell's settings store as
   `Command::SetSettings` / `Command::SetLayout` on change, and persist `LayoutChanged` back.
3. Replace the Tauri `widgets_*` commands with the native settings page calling `WidgetsHandle::send`
   directly; gallery/placement is already native.
4. Keep the Win32 message thread owned by the crate; do not create a Tauri or webview window for it.
5. **Multi-display (next):** create one host per display that has widgets, keyed by Windows display
   id, using the multi-monitor registry's display geometry and DPI. `WidgetInstance::display`
   already carries the id (defaults to `"primary"`). `FOREGROUND_TARGET` and the visible-region
   single-host assumption in `host.rs` are the two places to generalize first.
6. **Data widgets (next):** Weather, Now Playing, Battery & Devices and Photos are not in this
   slice. Their platform data should arrive through new `Command`s / data events fed by the shell's
   existing workers (weather cache/Open-Meteo, GSMTC media worker, battery/buds/Bluetooth battery,
   photo folder paths), not by polling inside each widget.
7. **Localization (next):** the native painters currently use English month/weekday names and the
   "Today" label. Bundle the shared catalogs or pass localized month/weekday/strings through
   `WidgetSettings`, matching the native notch's `i18n.rs` approach.
8. **Focus-required widgets (notes/reminders) defer:** the host is `WS_EX_NOACTIVATE`; typing needs
   the same deliberate focus-borrow flow as the dock before notes or search fields are added.

## Known limits of this slice

- Primary display only; no per-display host registry/hotplug yet (the multi-monitor work is the
  prerequisite).
- Clock and Calendar only; Weather, Media, Battery & Devices, Photos, edge-collapse/flare tabs and
  entrance/exit spring choreography are follow-ups.
- Calendar month view resets to the current month when the host restarts (not persisted per
  instance).
- English month/weekday labels and "Today" text; no native tooltips, keyboard navigation, or
  screen-reader/UIA surface yet.
- Gallery is mouse-driven (cards click/drag; outside click/close button dismiss). Escape currently
  requires focusing the non-activating host, so it is not bound yet.
- The host backdrop blur uses DWM's pre-blurred host brush; true rf-glass/HyperGlass refraction is
  intentionally not wired.

## Tests

From `native/`:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Covered: calendar arithmetic/formatting, layout parsing/clamping/dedupe, placement <-> pixel math,
edge snapping and clamping, calendar/gallery hit geometry, spring solver, theme/settings parsing,
and motion retargeting.
