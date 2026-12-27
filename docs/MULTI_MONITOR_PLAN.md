# Multi-monitor support (issue #55) — plan and design

Status: implementation in progress for the next major (v4) milestone.

## Goals

1. **Notch and dock on multiple displays** with independent per-display choices:
   - All displays (default), primary display only, or a specific set of displays.
   - Separate selection for the notch and for the dock.
   - Selections are stored by display device id (`\\.\DISPLAY1`, …), so they survive restarts.
   - If a selected display is disconnected, fall back to the primary display until it returns.
2. **Overlays on the active display**:
   - Volume and brightness HUDs appear on the display under the pointer.
   - Edge hover for a HUD works on every display that has an overlay window, using that display's own geometry and scale.
   - Splash, update splash and onboarding stay on the primary display only.
3. **Per-display dock app lists**:
   - `bloom-dock-per-monitor-apps` (default `"true"`): an unpinned running app appears only in the dock on the display where its window(s) are. Grouped apps show only the windows (and window dots/counts) on that display.
   - Pinned apps stay on every dock; their running indicator reflects windows on that dock's display.
   - When disabled, every dock shows every running app (both docks are identical), matching the single-monitor list.
   - Background/tray-only apps stay available on every dock unless per-display mode moves them to the primary dock.
4. **Per-display smart behavior**:
   - Fullscreen/maximized overlap, smart-dock hiding, notch overlap, peek dwell, edge click-through and adaptive dock state are evaluated per display using the foreground window on that display.
   - A fullscreen game on display 1 no longer hides Bloom on display 2.
5. **Scale correctness on mixed-DPI setups**:
   - Each window is positioned/sized in physical pixels from its own display's monitor rect.
   - CSS ↔ physical conversions use the window's own WebView `devicePixelRatio` (which includes Windows display scaling and text scaling), falling back to the display DPI before the webview reports.
   - `bloom-scale` is applied on top of that per window.
   - AppBar reservations, window heights, overlap hit-testing, HUD layout, and region clipping all use per-window ratios, never the primary display's DPI.
6. **Hotplug / display changes**:
   - Display add/remove, resolution/DPI changes, primary display changes, wake/resume and Explorer restart reconcile windows, AppBars, geometry and caches.
   - State is keyed by window label, so added/removed displays do not corrupt another display's rects or hover state.

## Settings

| Key                              | Type                                 | Default  | Notes                                                                                       |
| -------------------------------- | ------------------------------------ | -------- | ------------------------------------------------------------------------------------------- |
| `bloom-notch-monitors`           | `"all"` / `"primary"` / `"selected"` | `"all"`  | Displays that show the notch.                                                               |
| `bloom-notch-monitor-ids`        | JSON array of display ids            | `"[]"`   | Used when `bloom-notch-monitors` is `"selected"`.                                           |
| `bloom-dock-monitors`            | `"all"` / `"primary"` / `"selected"` | `"all"`  | Displays that show the dock (when the dock is enabled).                                     |
| `bloom-dock-monitor-ids`         | JSON array of display ids            | `"[]"`   | Used when `bloom-dock-monitors` is `"selected"`.                                            |
| `bloom-dock-per-monitor-apps`    | `"true"` / `"false"`                 | `"true"` | Limit unpinned running apps/window dots to windows on that dock's display.                  |
| `bloom-notch-monitor-modes`      | JSON object: display id → `"fixed"` / `"smart"` / `"peek"` | `"{}"`  | Per-display notch behavior override; missing displays use `bloom-notch-mode`.             |
| `bloom-dock-monitor-modes`       | JSON object: display id → `"fixed"` / `"smart"` / `"peek"`  | `"{}"`  | Per-display dock behavior override; missing displays use `bloom-dock-mode`.               |
| `bloom-notch-media-all-displays` | `"true"` / `"false"`                 | `"true"` | Keep media widget and media peeks on every notch; off keeps them on the primary notch only. |

Displays in settings are identified by their Windows device name (`\\.\DISPLAY1`). The UI shows
`Display N`, resolution, primary badge and scale. Unknown/disconnected ids are preserved in the
setting so a display gets its notch/dock back when reconnected.

## Backend architecture

- **`monitors.rs`** (new): monitor enumeration (`id`, geometry, work area, DPI, primary flag),
  selection parsing, monitor lookup by point/window, window binding registry
  (`label -> role + monitor id`), dynamic window creation/removal/rebinding, per-window physical
  geometry, and reconciliation.
- **Window labels**: base windows stay `main`, `dock`, `overlay`; additional displays get
  `main-2…`, `dock-2…`, `overlay-2…`. Frontend checks role by label/backend context, never exact
  `"main"`/`"dock"` strings.
- **Per-window state** (`state.rs`): rects, menu state, hover/expiry/dwell state, click-through
  cache, overlap/maximized/fullscreen state and reported WebView scale are keyed by window label.
- **Per-window AppBars**: notch and dock AppBar registrations are tracked per label and display;
  moving a window to another display re-registers it there. Destruction/shutdown unregisters every
  window.
- **System worker**: computes foreground-window monitor, per-display fullscreen/maximized/overlap
  and emits `dock-overlap`, `notch-overlap`, `dock-maximized` and `visibility-change` to the
  affected window labels only.
- **Mouse hook**: processes every notch/dock/overlay window every frame; only windows on the
  display under the cursor can be interactive or hovered, all others become click-through and end
  their hover state. HUD edge hover uses the overlay window for the pointer's display.
- **Per-monitor dock app list**: `get_active_windows` resolves the calling dock window's display
  and filters/regroups windows to that display when `bloom-dock-per-monitor-apps` is on.
- **Tray/shelf/onboarding**: tray menu anchor uses the dock under the pointer; shelf drop targets
  are registered on every notch window and events target that window; onboarding/splash target the
  primary overlay.

## Frontend changes

- Window-role helpers (`src/windowRole.ts`) for notch/dock/overlay checks.
- `App.tsx` (notch): all per-window commands report for the caller label; every notch window runs
  its own visibility/hover/region lifecycle; only base `main` runs the shared start-up/window-mode
  orchestration; optional media-on-primary-only mode; listens for monitor changes.
- `Dock.tsx`: fetches active windows through the caller-aware command; listens for
  `pinned-apps-changed` / `dock-apps-changed`; shows dock on its display; only primary dock shows
  background-only tray apps when per-display mode is on.
- `Overlay.tsx`: listens for `overlay-volume` / `overlay-brightness` events targeted to its window;
  only the primary overlay runs splash/update/onboarding; monitor height comes from its bound
  display via command.
- Settings: monitor pickers in Notch and Dock tabs; per-monitor apps toggle in Dock; media-all-displays
  toggle in Notch; live monitor list refresh on `monitors-changed`.

## Notch differentiation ideas

Implemented now:

- Independent notch display selection.
- `bloom-notch-media-all-displays` to keep music/media peeks on primary only.

Ideas for later (not implemented):

- Show notch only on the display with the focused window or pointer ("follow active display").
- Per-display notch mode (e.g. fixed on primary, peek on secondary).
- Per-display widget layout (clock/status on all, system panel only on primary).
- A command-center display mode switcher (duplicate/extend/first/second screen) — explicitly
  deferred by request.
- Different dock sizes/auto-hide modes per display.

## Testing checklist

Automated (no second monitor):

- Monitor selection parsing/fallback, monitor geometry, window height/scale and state keying unit tests.
- Rust `cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`.
- `bun run build`, `bun run i18n:check`, `bun run i18n:reference --check`, `bun run i18n:test`.
- Single-display smoke test: notch, dock, HUDs, splash, onboarding, settings, tray/shelf.

Implementation notes:

- The base windows stay `main`, `dock`, `overlay`; extra displays use `main-N`, `dock-N`,
  `overlay-N` and the capability globs cover them.
- Taskbar hiding is per display: Explorer's taskbar is hidden only on displays with an active
  Bloom dock; taskbars stay available on displays without a dock. When the primary dock is active
  the primary taskbar uses the existing auto-hide/offscreen handoff; secondary taskbars on displays
  without a dock stay visible/restored (subject to Windows' global auto-hide state).
- AppBars are registered per window HWND and per display: each notch/dock window keeps its own
  `ABM_NEW`/`ABM_QUERYPOS`/`ABM_SETPOS` rectangle in that display's physical coordinates, and the
  registrations are tracked as `label -> monitor id` in `MAIN_APPBAR_REGISTRATIONS` /
  `DOCK_APPBAR_REGISTRATIONS`. Rebinding a window to another display removes and re-adds its
  AppBar there; destroying a window removes its registration. Fixed notches reserve the top strip
  on each selected display; fixed docks reserve the bottom strip on each selected display. Smart/
  peek notches and non-fixed docks reserve nothing. Explorer restart (`TaskbarCreated`), display
  topology/DPI changes and wake/reconnect events re-register every active AppBar; shutdown,
  restart and crash paths release all of them.
- Targeted backend events (`emit_to(label, ...)`) are paired with window-scoped frontend
  listeners (`src/tauriEvent.ts`). Tauri's plain `listen()` defaults to `EventTarget::Any`
  and would otherwise receive every other window's targeted events too (for example, the two
  docks receiving each other's overlap events and flickering in smart mode, or every overlay
  reacting to another display's HUD event). Global `emit` events still reach every window.
- Scaling is per window: each window's physical rect comes from its bound display, and CSS pixels
  are converted with that webview's reported `devicePixelRatio` (which includes Windows display
  scaling, Windows text scaling and, for the dock, its WebView page zoom for `bloom-scale`).
  Notch and overlay apply `bloom-scale` with CSS zoom (their DPR excludes it); the dock applies it
  with WebView page zoom (its DPR includes it). Backend geometry, AppBar strip heights, overlap
  detection, regions and HUD hit-testing all use the matching per-window ratio, and the cached
  ratio is clamped high enough for 4K displays at large Windows/text scale factors.
- Single-monitor live smoke was not run in the implementation session because another Bloom
  instance was already running on the machine (single-instance enforcement).

Manual with two displays (next session):

- All/primary/selected combos for notch and dock independently.
- Mixed DPI (e.g. 4K 150% + 1080p 100%), Windows text scaling > 100%, Bloom scale 0.8–1.3.
- Drag windows between displays with per-monitor app mode on/off.
- Fullscreen game/video on one display leaves the other usable.
- Volume/brightness keys and edge hover on each display.
- Disconnect/reconnect, change primary display, resolution/DPI change, sleep/wake, Explorer restart.
- Dock fixed/auto-hide AppBar reservation on each display; taskbar restores on quit/crash.
