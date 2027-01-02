# bloom-widgets

Native desktop widgets for Bloom, implemented once in pure Rust so today's Tauri + React app and the
future all-Rust Bloom shell share the same implementation. **No Tauri dependency** and **no WebView**
surface.

## What works in this slice

- **Desktop-layer host:** one full-monitor DirectComposition/Direct2D surface on the primary display
  (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) plus a click-through input
  window clipped to widget bounds. It sits directly above the desktop shell (`Progman` / the
  `WorkerW` that owns `SHELLDLL_DefView`) and below every normal app window. A foreground WinEvent
  hook re-anchors it after Win+D / Show Desktop, with two short settle passes. During edit mode the
  host is raised above normal windows until Done. The widget and input windows use an explicit
  normal arrow cursor (`WM_SETCURSOR` + class cursor), so Windows never shows the busy/app-starting
  cursor over the desktop layer.
- **Flat Bloom surfaces, no blur:** cards use Bloom's exact flat theme tokens — background colour at
  `bloom-theme-opacity` (dark `rgba(0,0,0,opacity)`, light `rgba(255,255,255,opacity)`, custom /
  adaptive derived from accent + saturation + brightness), `--bloom-text`, muted text and a 1px
  `--bloom-border`. There is no host-backdrop blur, ink gradient or drop shadow, so widgets sit on
  the same visual material as the notch, dock and HUDs. The today highlight is neutral (white pill
  in dark themes, dark pill in light themes), matching the notch calendar.
- **Two footprints with a morph transition:** every widget has a wide **tile** (412×200 DIPs) and a
  **square** (200×200 DIPs). A tile is exactly two squares plus the 12-DIP gap, so two adjacent
  squares line up flush beneath one tile. Right-click a widget to toggle its size. The card footprint springs to
  the new shape through the compositor while the old-size painted layer fades out and a fresh layer
  painted for the new size fades in; the old layer is detached by a one-shot cleanup timer.
- **Three widgets** — all adapting their painter to either footprint:
  - **Clock** — 12/24-hour time from `bloom-time-format-24h`, local date line, minimal layout. The
    tile pairs the large digital time/date with an analog dial on the right; the square keeps a
    calm digital clock.
  - **Calendar** — month grid, Monday-first from `bloom-calendar-monday-first`, today highlight,
    prev/next browsing and Today. Tiles use the full card width for a roomier seven-column month
    grid; squares use short month names and compact cells so both fit six rows at 200 DIPs tall.
  - **Battery** — neutral radial charge ring around the percentage with a calm status label
    (`Charging` / `Plugged in` / `On battery` / `No battery`), read from Windows
    `GetSystemPowerStatus` and refreshed on the host's once-a-minute wake (no polling loop). The
    tile puts the ring beside the status; the square centres the ring above the status.
- **Free drag with slot snapping and a no-overlap gap:** while dragging, a widget follows the cursor
  continuously (clamped to the inset work area). On release it snaps to the nearest free slot on a
  **4-DIP grid** inside a **12-DIP margin** from every work-area edge. A slot is valid only when it
  keeps the same **12-DIP gap** from every other widget, so widgets never touch the screen edges or
  each other. If no free slot fits, the widget returns to its previous slot instead of overlapping;
  growing a tile past a neighbour picks the nearest free slot around it (or leaves the size
  unchanged when the desktop is full). Saved or externally synced layouts are resolved to
  non-overlapping slots in layout order on startup and sync.
- **Desktop edit mode + native library:** opened from **Settings → Widgets** (`Add Widgets…`) or the
  dock context menu (`Add Widgets…`); both auto-enable widgets if they were off and send
  `Command::OpenGallery`. Entering edit mode minimizes ordinary visible app windows and remembers
  those exact HWNDs; existing widgets stay visible on the desktop. A bottom-center library drawer
  shows Clock, Calendar, Battery, Weather, Now Playing, Photos, To-Do and Notes cards plus a
  **Done** pill. Drag a card onto the desktop or click it to add it at the next free slot; the
  drawer stays open so several widgets can be added and existing widgets can still be dragged.
  Hovering an existing widget shows neutral top-right **×** (remove) and bottom-right resize
  badges; Photos also exposes a top-left move badge, change-photo badge and edit-mode slideshow
  pause badge. **Done** or clicking empty desktop leaves edit mode, returns the host to the desktop
  layer and restores the windows edit mode minimized. While edit mode is open the host is kept at
  the top of the topmost band (a short edit-mode-only timer re-raises it), so the always-on-top
  dock/notch windows can never steal clicks or open Settings by accident. Desktop widgets can also
  be dragged between grid slots at any time in normal desktop mode; click-added widgets avoid the
  open library drawer.
- **Persistence through the embedding shell:** `bloom-widgets` is a versioned JSON string under the
  flat settings key `bloom-widgets`; `bloom-widgets-enabled` is a string boolean. Placements are
  stored as normalized floating coordinates so layouts survive DPI and resolution changes. The
  crate never writes files or the registry, and never registers itself to autostart.
- **Zero idle polling:** the host wakes on input, commands, foreground changes, and once at the
  next minute boundary (clock, calendar day rollover and battery). No animation frame loop runs
  while idle; drag/size/snap/morph motion runs in the compositor after a widget is painted.

## Run the demo

From `native/`:

```sh
cargo run --release -p bloom-widgets -- --duration 10
cargo run --release -p bloom-widgets -- --gallery --duration 10
cargo run --release -p bloom-widgets -- --settings "C:\path\to\settings.json" --duration 10
```

`--gallery` starts in desktop edit mode with the library raised, `--duration SECS` quits
automatically, `--settings` loads widget settings/layout from a flat settings file. The demo prints
runtime events as JSON. Drag any widget at any time and release to snap to the nearest free slot;
hover it in edit mode to use its resize/remove badges.

Measured on this machine (Windows 11 1920×1080 @ 125%, release build, two visible widgets): ~14 MB
private / ~27 MB working set, **0 ms CPU over a 4-second idle window** between the once-a-minute
clock wake, and no WebView renderer process.

## Crate layout

```text
src/
  lib.rs            public re-exports
  service.rs        WidgetsHandle, Command, WidgetEvent, WidgetsStatus, StartConfig
  layout.rs         WidgetKind, WidgetSize, Placement, WidgetInstance, WidgetLayout, forgiving JSON
  geometry.rs       4-DIP slot grid, 12-DIP gap and edge-margin conflict checks, nearest free
                    slot search, free drag rect, tile/square footprints, normalized placement math
  calendar.rs       LocalTime, month/weekday arithmetic, clock/date formatting, minute delay
  settings.rs       WidgetSettings parsed from Bloom's flat settings + theme values
  host.rs           native host loop: message pump, input, free drag/drop snap, morph resize,
                    edit mode, library, sync
  desktop.rs        monitor metrics, desktop-shell anchor, z-order, edit-mode window
                    minimize/restore, input regions, window class/cursor
  glass.rs          flat rounded card: surface fill + 1px border, compositor shape springs
  motion.rs         spring solver and interruptible Animated value (Smooth-derived)
  gfx.rs            WARP D3D11 -> Direct2D -> CompositionGraphicsDevice content layers + fades
  paint.rs          D2D primitives, Inter text, vector glyphs
  clock_view.rs     Clock painter for square/tile
  calendar_view.rs  Calendar painter + hit geometry for square/tile
  battery_view.rs   Battery info + radial charge-ring painter for square/tile
  gallery_view.rs   Native library drawer/ghost painter + hit geometry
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
handle.send(Command::AddWidget { kind: WidgetKind::Battery })?;
handle.send(Command::SetWidgetSize { id: "clock-1".into(), size: WidgetSize::Tile })?;
handle.send(Command::RemoveWidget { id: "clock-1".into() })?;
handle.send(Command::SetSettings(settings))?;
handle.send(Command::SetLayout(WidgetLayout::parse(Some(raw))))?;
let status = handle.status(); // running, layout (with sizes), gallery_open
handle.shutdown();
```

- **Commands:** `SetLayout`, `SetSettings`, `OpenGallery`, `CloseGallery`, `AddWidget`,
  `RemoveWidget`, `SetWidgetSize`, `ResetLayout`, `Shutdown`. The native library uses drag/drop
  internally; the programmatic add/remove/size/reset commands remain available to other shells.
- **Events:** `Started { layout }`, `LayoutChanged { layout }`, `GalleryChanged { open }`,
  `Stopped`, `Error { message }`. Events come from the host thread; `LayoutChanged` is only emitted
  for user-originated changes (drag/drop, add, resize), never as an echo of `SetLayout`.
- **Threading:** `WidgetsHandle::start` spawns the `bloom-widgets` UI thread, initializes COM/WinRT
  and a DispatcherQueueController, creates the windows and compositor, and returns once ready.
  `send` is non-blocking (mpsc + `PostThreadMessageW`). Dropping the handle signals shutdown; use
  `shutdown()` to also join the host thread.
- The crate is Windows-only (DirectComposition/Direct2D + Win32); pure modules (`layout`,
  `geometry`, `calendar`, `settings`, battery label formatting) compile and test anywhere.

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
4. Commands exposed to React: `widgets_status`, `widgets_open_gallery`, `widgets_close_gallery`.
   `widgets_open_gallery(app)` enables widgets first when they were off, then opens the native
   library. Events: `widgets-changed` (`WidgetsStatus`), `widgets-gallery` (`bool`).
5. Settings → Widgets tab in React only has the enable toggle and **Add Widgets…** (which invokes
   `widgets_open_gallery`); the dock context menu has the same **Add Widgets…** entry. React never
   draws widget content or layout controls. The host is stopped in every tray/command/RunEvent exit
   path so its windows close before the process exits.

## Wiring the future all-Rust shell

Delete `src-tauri/src/widgets.rs` and instead:

1. Add `bloom-widgets` as a dependency of the native shell crate and call `WidgetsHandle::start`
   once at startup if `bloom-widgets-enabled` is `"true"`, using the same setting keys.
2. Feed `bloom-widgets` and theme/time/calendar keys from the shell's settings store as
   `Command::SetSettings` / `Command::SetLayout` on change, and persist `LayoutChanged` back on a
   background worker (keep the same non-blocking rule).
3. Replace the Tauri `widgets_*` commands with the native settings page calling `WidgetsHandle::send`
   directly; the library, drag/drop snapping and morph resize are already native.
4. Keep the Win32 message thread owned by the crate; do not create a Tauri or webview window for it.
5. **Multi-display (next):** create one host per display that has widgets, keyed by Windows display
   id, using the multi-monitor registry's display geometry and DPI. `WidgetInstance::display`
   already carries the id (defaults to `"primary"`). `FOREGROUND_TARGET` and the single-host region
   logic in `host.rs` are the two places to generalize first.
6. **Data widgets (next):** Weather, Now Playing and Photos are not in this slice. Their platform
   data should arrive through new `Command`s / data events fed by the shell's existing workers
   (weather cache/Open-Meteo, GSMTC media worker, photo folder paths), not by polling inside each
   widget — the same way Battery currently reads `GetSystemPowerStatus` on the minute wake and can
   later be fed by a shell worker.
7. **Localization (next):** the native painters currently use English month/weekday names, the
   "Today" label and English battery status labels. Bundle the shared catalogs or pass localized
   strings through `WidgetSettings`, matching the native notch's `i18n.rs` approach.
8. **Focus-required widgets (notes/reminders) defer:** the host is `WS_EX_NOACTIVATE`; typing needs
   the same deliberate focus-borrow flow as the dock before notes or search fields are added.

## Known limits of this slice

- Primary display only; no per-display host registry/hotplug yet (the multi-monitor work is the
  prerequisite).
- Clock, Calendar and Battery only; Weather, Media and Photos are follow-ups.
- Calendar month view resets to the current month when the host restarts (not persisted per
  instance). Battery status is sampled on the minute wake, not pushed by a power event.
- English month/weekday labels, "Today" and battery status text; no native tooltips, keyboard
  navigation, or screen-reader/UIA surface yet.
- Edit mode library is mouse-driven (cards click/drag; hovering a widget shows the remove badge;
  Done or outside click exits). Escape currently requires focusing the non-activating host, so it
  is not bound yet.
- Widgets intentionally use flat Bloom fills; no blur/refraction is applied.

## Tests

From `native/`:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Covered: calendar arithmetic/formatting, battery state labels/fraction, analog clock hand angles,
layout parsing/clamping/dedupe/size defaults, tile/square footprints (tile = two squares + gap),
4-DIP slot grid quantization with the 12-DIP edge margin and consistent 12-DIP gap (including
nearest-free-slot resolution and legacy overlap migration at multiple DPI scales),
square/tile calendar and gallery hit geometry, spring solver, flat theme/palette parsing
(dark/light/custom HSL), and motion retargeting.
