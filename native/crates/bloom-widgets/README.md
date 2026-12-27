# bloom-widgets

Native desktop widgets for Bloom, implemented once in pure Rust so today's Tauri + React app and the
future all-Rust Bloom shell share the same implementation. **No Tauri dependency** and **no WebView**
surface.

## What works in this slice

- **Desktop-layer host:** one full-monitor DirectComposition/Direct2D surface on the primary display
  (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) plus a click-through input
  window clipped to widget bounds. It sits directly above the desktop shell (`Progman` / the
  `WorkerW` that owns `SHELLDLL_DefView`) and below every normal app window. A foreground WinEvent
  hook re-anchors it after Win+D / Show Desktop, with two short settle passes.
- **Flat Bloom surfaces, no blur:** cards use Bloom's exact flat theme tokens — background colour at
  `bloom-theme-opacity` (dark `rgba(0,0,0,opacity)`, light `rgba(255,255,255,opacity)`, custom /
  adaptive derived from accent + saturation + brightness), `--bloom-text`, muted text and a 1px
  `--bloom-border`. There is no host-backdrop blur, ink gradient or drop shadow, so widgets sit on
  the same visual material as the notch, dock and HUDs. The today highlight is neutral (white pill
  in dark themes, dark pill in light themes), matching the notch calendar.
- **Two footprints for every widget:** a wide **tile** (360×200 DIPs) and a **square** (200×200
  DIPs). Clock and Calendar both adapt their painter to either footprint. Right-click a widget on
  the desktop to toggle size in place, or use the Square/Tile control in Settings → Widgets.
- **Clock widget** — 12/24-hour time from `bloom-time-format-24h`, local date line, minimal layout.
- **Calendar widget** — month grid, Monday-first from `bloom-calendar-monday-first`, today
  highlight, prev/next browsing and Today. Tiles use full month names; squares use short month names
  and compact cells so both fit six rows at 200 DIPs tall.
- **Grid + edge snapping:** widget top-left positions are quantized to a **20-DIP grid** anchored to
  the work area (scaled by monitor DPI). Dragging previews cell-by-cell on the grid; releasing or
  dropping adds a screen-edge snap within 24 DIPs. Widths (360/200) and heights (200) are exact grid
  multiples, so adjacent widgets line up. Resizing keeps the old top-left grid position.
- **Native widget gallery:** opened through the runtime API; the host rises above normal windows
  with a dim scrim. Drag a card onto the desktop (drops snapped to the grid/edges) or click it to
  add at the next default slot. Click outside, the close button, or Close Gallery dismisses it.
- **Persistence through the embedding shell:** `bloom-widgets` is a versioned JSON string under the
  flat settings key `bloom-widgets`; `bloom-widgets-enabled` is a string boolean. The crate never
  writes files or the registry, and never registers itself to autostart.
- **Zero idle polling:** the host wakes on input, commands, foreground changes, and once at the
  next minute boundary. No animation frame loop runs while idle; drag/size/snap motion runs in the
  compositor after a widget is painted.

## Run the demo

From `native/`:

```sh
cargo run --release -p bloom-widgets -- --duration 10
cargo run --release -p bloom-widgets -- --gallery --duration 10
cargo run --release -p bloom-widgets -- --settings "C:\path\to\settings.json" --duration 10
```

`--gallery` starts with the gallery raised, `--duration SECS` quits automatically, `--settings`
loads widget settings/layout from a flat settings file. The demo prints runtime events as JSON.
Right-click any widget to toggle square/tile; drag it to move on the grid.

Measured on this machine (Windows 11 1920×1080 @ 125%, release build, two visible widgets): ~14 MB
private / ~27 MB working set, **0 ms CPU over a 4-second idle window** between the once-a-minute
clock wake, and no WebView renderer process.

## Crate layout

```text
src/
  lib.rs            public re-exports
  service.rs        WidgetsHandle, Command, WidgetEvent, WidgetsStatus, StartConfig
  layout.rs         WidgetKind, WidgetSize, Placement, WidgetInstance, WidgetLayout, forgiving JSON
  geometry.rs       DIP<->pixel placement, 20-DIP grid, edge snapping, tile/square footprints
  calendar.rs       LocalTime, month/weekday arithmetic, clock/date formatting, minute delay
  settings.rs       WidgetSettings parsed from Bloom's flat settings + theme values
  host.rs           native host loop: message pump, input, grid drag/snap, resize, gallery, sync
  desktop.rs        monitor metrics, desktop-shell anchor, z-order, input regions, window class
  glass.rs          flat rounded card: surface fill + 1px border, compositor shape springs
  motion.rs         spring solver and interruptible Animated value (Smooth-derived)
  gfx.rs            WARP D3D11 -> Direct2D -> CompositionGraphicsDevice content layers
  paint.rs          D2D primitives, Inter text, vector glyphs
  clock_view.rs     Clock painter for square/tile
  calendar_view.rs  Calendar painter + hit geometry for square/tile
  gallery_view.rs   Native gallery drawer/ghost painter + hit geometry
  theme.rs          Flat Bloom palette: theme bg/opacity/text/border + HSL custom themes
  fonts.rs          embedded Inter registration (OFL, assets/fonts)
  bin/demo.rs       standalone demo host
assets/fonts/       Inter Regular/Medium/SemiBold + OFL licence
```

Patterns are adapted from Smooth's `crates/motion` and `crates/compose` (MIT OR Apache-2.0) via
Bloom's native notch spike: an analytic spring model mirrored into the compositor, WARP Direct2D
content surfaces, and a property-driven card. The host-backdrop blur experiment was removed because
the rest of the Tauri app's surfaces are flat translucent fills and the widgets looked inconsistent
beside them. True refraction (rf-glass / HyperGlass) remains out of scope.

## Embedding API (stable for both shells)

```rust
use bloom_widgets::{
    Command, StartConfig, WidgetEvent, WidgetKind, WidgetLayout, WidgetSettings, WidgetSize,
    WidgetsHandle,
};

let config = StartConfig::new(WidgetLayout::starter(), WidgetSettings::default());
let handle = WidgetsHandle::start(config, |event| {
    // WidgetEvent::LayoutChanged { layout } => persist layout.to_json() under "bloom-widgets"
    // WidgetEvent::GalleryChanged { open } => update any settings UI
    // WidgetEvent::Started/Stopped/Error => diagnostics + status refresh
})?;

handle.send(Command::OpenGallery)?;
handle.send(Command::AddWidget { kind: WidgetKind::Clock })?;
handle.send(Command::SetWidgetSize { id: "clock-1".into(), size: WidgetSize::Tile })?;
handle.send(Command::RemoveWidget { id: "clock-1".into() })?;
handle.send(Command::SetSettings(settings))?;
handle.send(Command::SetLayout(WidgetLayout::parse(Some(raw))))?;
let status = handle.status(); // running, layout (with sizes), gallery_open
handle.shutdown();
```

- **Commands:** `SetLayout`, `SetSettings`, `OpenGallery`, `CloseGallery`, `AddWidget`,
  `RemoveWidget`, `SetWidgetSize`, `ResetLayout`, `Shutdown`.
- **Events:** `Started { layout }`, `LayoutChanged { layout }`, `GalleryChanged { open }`,
  `Stopped`, `Error { message }`. Events come from the host thread; `LayoutChanged` is only emitted
  for user-originated changes (drag/snap/add/remove/resize/reset), never as an echo of `SetLayout`.
- **Threading:** `WidgetsHandle::start` spawns the `bloom-widgets` UI thread, initializes COM/WinRT
  and a DispatcherQueueController, creates the windows and compositor, and returns once ready.
  `send` is non-blocking (mpsc + `PostThreadMessageW`). Dropping the handle signals shutdown; use
  `shutdown()` to also join the host thread.
- The crate is Windows-only (DirectComposition/Direct2D + Win32); pure modules (`layout`,
  `geometry`, `calendar`, `settings`) compile and test anywhere.

## Wiring the Tauri app (today)

`src-tauri/src/widgets.rs` is the only glue:

1. `widgets::init` starts one background persistence worker, listens for `settings-changed` /
   `settings-external-changed` for relevant keys (`bloom-widgets-enabled`, `bloom-widgets`, time
   format, Monday-first and theme keys) and starts/stops/updates the host.
2. `bloom-widgets-enabled = "true"` starts the host; an empty saved layout is seeded with
   `WidgetLayout::starter()` (Calendar tile + Clock square) and queued to the persistence worker.
3. `LayoutChanged` is queued to the **persistence worker** (`bloom-widgets-save` thread), which calls
   `commands::save_setting("bloom-widgets", json)` and emits `widgets-changed`. Persistence must
   never run on the host thread and never inside a `settings-changed` listener: `save_setting` holds
   a non-reentrant command lock while emitting `settings-changed`, so saving from either place
   deadlocks (the host froze on the first drag in the initial slice).
4. Commands exposed to React: `widgets_status`, `widgets_open_gallery`, `widgets_close_gallery`,
   `widgets_add(kind)`, `widgets_remove(id)`, `widgets_set_size(id, size)`,
   `widgets_reset_layout`. Events: `widgets-changed` (`WidgetsStatus`), `widgets-gallery` (`bool`).
5. Settings → Widgets tab in React only toggles settings, switches widget size, and invokes those
   commands. It never draws widget content. The host is stopped in every tray/command/RunEvent exit
   path so its windows close before the process exits.

## Wiring the future all-Rust shell

Delete `src-tauri/src/widgets.rs` and instead:

1. Add `bloom-widgets` as a dependency of the native shell crate and call `WidgetsHandle::start`
   once at startup if `bloom-widgets-enabled` is `"true"`, using the same setting keys.
2. Feed `bloom-widgets` and theme/time/calendar keys from the shell's settings store as
   `Command::SetSettings` / `Command::SetLayout` on change, and persist `LayoutChanged` back on a
   background worker (keep the same non-blocking rule).
3. Replace the Tauri `widgets_*` commands with the native settings page calling `WidgetsHandle::send`
   directly; gallery/placement/resizing are already native.
4. Keep the Win32 message thread owned by the crate; do not create a Tauri or webview window for it.
5. **Multi-display (next):** create one host per display that has widgets, keyed by Windows display
   id, using the multi-monitor registry's display geometry and DPI. `WidgetInstance::display`
   already carries the id (defaults to `"primary"`). `FOREGROUND_TARGET` and the single-host region
   logic in `host.rs` are the two places to generalize first.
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
- Widgets intentionally use flat Bloom fills; no blur/refraction is applied.

## Tests

From `native/`:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Covered: calendar arithmetic/formatting, layout parsing/clamping/dedupe/size defaults, tile/square
footprints, 20-DIP grid quantization and edge snapping at multiple DPI scales, square/tile calendar
and gallery hit geometry, spring solver, flat theme/palette parsing (dark/light/custom HSL), and
motion retargeting.
