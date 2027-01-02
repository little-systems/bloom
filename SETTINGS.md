# Bloom Settings Reference

## Agent notifications

`bloom-agent-alerts-enabled` is a string boolean, default `"true"`, controlling
Claude Code, Codex and OpenCode live activities and notch notifications. Each agent must also be
connected in Settings → Integrations. Hooks/plugins live in the agent's own user
configuration; bridge details live under `agents/` in Bloom's app config directory.
See [agent integration details](integrations/README.md).

All settings are stored in `settings.json` in the app config directory (`%APPDATA%/bloom/`). The file is a flat JSON object with `bloom-` prefixed keys. Bloom watches this file for external changes and applies them in real-time.

## Quick Start

Edit `settings.json` with any text editor while Bloom is running. Changes are applied immediately — no restart required.

```json
{
	"bloom-dock-enabled": "true",
	"bloom-dock-mode": "smart",
	"bloom-theme-mode": "dark",
	"bloom-scale": "1.0"
}
```

## Language

`bloom-language` is a string: `"system"` (default), `"en"`, `"ru"`, `"fr"`, `"es"`, `"pt-BR"`, or `"pt-PT"`. Set it in Settings → General → Language. Changes apply live across the webviews and native tray. Removing the key restores System default. Unsupported languages use English. Exact regional matches are preferred; Brazilian and European Portuguese are distinct. Missing or invalid translated messages use English individually, and no network connection is needed. Starter language catalogs may be empty until contributors translate them.

## Settings Keys

### Dock

`bloom-dock-show-hidden-icons` (`"true"` / `"false"`, default `"false"`) adds an upward-arrow button at the right end of the dock. Its attached popup shows tray icons not already represented in the dock. Left-click activates an icon; right-click opens its native tray menu. It reuses the existing tray refresh and Windows 11 tray discovery, including its exclusion of Explorer-hosted system icons. When enabled, unpinned apps that only run in the background move to this popup instead of staying in the dock; pin an app to keep it in the dock.

| Key                                | Type                             | Default       | Description                                                                                                                                                                      |
| ---------------------------------- | -------------------------------- | ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bloom-dock-show-hidden-icons`     | `"true"` / `"false"`             | `"false"`     | Add the hidden-tray button. Unpinned background apps move into its popup.                                                                                                        |
| `bloom-dock-hidden-background-paths` | JSON array                     | `"[]"`        | Lowercase app paths kept out of the dock while they have no open window. Set from an unpinned app's context menu; clear with Bloom Options → Show Hidden Background Apps.        |
| `bloom-dock-enabled`               | `"true"` / `"false"`             | `"true"`      | Show or hide the Bloom Dock (taskbar replacement).                                                                                                                               |
| `bloom-dock-mode`                  | `"fixed"` / `"smart"` / `"peek"` | `"smart"`     | Dock visibility behavior. **fixed** = always visible as AppBar. **smart** = auto-hide when overlapped by fullscreen apps. **peek** = hidden until cursor approaches bottom edge. |
| `bloom-dock-edge-delay`            | milliseconds `"0"`–`"2000"`      | `"200"`       | In smart/peek mode, how long the cursor must rest against the bottom screen edge before the dock appears. `"0"` reveals instantly.                                               |
| `bloom-dock-preview-enabled`       | `"true"` / `"false"`             | `"true"`      | Show window thumbnail previews when hovering dock icons.                                                                                                                         |
| `bloom-dock-show-background-apps`  | `"true"` / `"false"`             | `"true"`      | Keep apps in the dock after they close to the system tray. When disabled, unpinned tray-only apps disappear and pinned apps lose their gray dot.                                 |
| `bloom-dock-icon-only`             | `"true"` / `"false"`             | `"false"`     | Minimal icon-only style (no background/padding around icons).                                                                                                                    |
| `bloom-dock-separator-enabled`     | `"true"` / `"false"`             | `"true"`      | Show a divider between pinned and unpinned dock apps when unpinned apps are present. Unpinned apps remain on the right when disabled.                                            |
| `bloom-start-icon`                 | icon key / `custom:<data URI>`   | `"default"`   | Start button icon: `default`, `bloom-colorful`, `bloom-golden`, `bloom-biscuit`, `windows`, or `custom:` followed by an uploaded image's data URI.                               |
| `bloom-dock-task-view`             | `"true"` / `"false"`             | `"false"`     | Show a Task View button beside Start that opens Task View, like the taskbar's. Right-click it to hide it again.                                                                  |
| `bloom-dock-adaptive`              | `"true"` / `"false"`             | `"false"`     | Fixed dock only. Stretch the dock to full width like a traditional taskbar while a window is maximized, and contract back when it's restored.                                    |
| `bloom-dock-win-number-enabled`    | `"true"` / `"false"`             | `"true"`      | When the taskbar is replaced, Win+1 through Win+9 activate the matching pinned dock item (focus/minimize if running, launch otherwise, or open a folder) instead of the native taskbar slots. |
| `bloom-dock-folders`               | JSON string                      | `""`          | Dock folder layout managed by the dock: `{"version":1,"folders":[{"id","name","items","createdAt"}],"top":[...]}`. Pinned apps stay in `pinned_apps.json`; folder membership references their dock identities. |
| `bloom-dock-extras-position`       | `"off"` / `"left"` / `"right"`   | `"off"`       | Show a dock extras section with drives, folders and the Recycle Bin beside the app icons, on the left or right side of the dock.                                                 |
| `bloom-dock-extras-drives`         | `"true"` / `"false"`             | `"true"`      | Show fixed, removable (with media) and connected mapped network drives in the dock extras. Empty card readers and unloaded discs are hidden.                                     |
| `bloom-dock-extras-hidden-drives`  | comma-separated letters          | `""`          | Drives left out of the dock extras, e.g. `"D,E"`. Drives not listed appear, including newly connected ones. Right-clicking a drive and choosing Remove from Dock adds it here. |
| `bloom-dock-extras-recycle-bin`    | `"true"` / `"false"`             | `"true"`      | Show the Recycle Bin in the dock extras. The icon reflects whether the bin holds anything.                                                                                       |
| `bloom-dock-extras-folders`        | comma-separated ids              | `"downloads"` | Known folders in the dock extras: any of `desktop`, `downloads`, `documents`, `pictures`, `music`, `videos`, or `"none"` for no folders.                                         |
| `bloom-dock-extras-custom-folders` | JSON array                       | `"[]"`        | User-added folders, e.g. `[{"name":"Projects","path":"D:\\Projects"}]`. Folders that no longer exist are skipped until they return.                                              |

### Notch

| Key                      | Type                             | Default   | Description                                                                                                                    |
| ------------------------ | -------------------------------- | --------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `bloom-notch-mode`       | `"fixed"` / `"smart"` / `"peek"` | `"fixed"` | Notch (top bar) visibility behavior. Same modes as dock. **peek** shows the notch briefly on media events and notifications.   |
| `bloom-notch-edge-delay` | milliseconds `"0"`–`"2000"`      | `"200"`   | In smart/peek mode, how long the cursor must rest against the top screen edge before the notch peeks. `"0"` reveals instantly. |

### Displays

Bloom keeps a separate notch window per selected display, a dock window per selected display and an overlay window for each connected display. Displays are identified by their Windows device name (`\\.\DISPLAY1`, `\\.\DISPLAY2`, …), so selections survive restarts and display-id numbering changes. A selected display that is disconnected is kept in the setting and falls back to the primary display until it returns. When `Selected Displays` has no connected selection, Bloom uses the primary display and Settings shows that fallback explicitly. Each notch, dock and overlay targets its own display's origin, resolution, DPI and WebView scaling; `bloom-scale`, Windows display scaling and Windows text scaling apply per window.

| Key                             | Type                                | Default | Description                                                                                                      |
| ------------------------------- | ----------------------------------- | ------- | ---------------------------------------------------------------------------------------------------------------- |
| `bloom-notch-monitors`          | `"all"` / `"primary"` / `"selected"` | `"all"` | Displays that show the notch.                                                                                    |
| `bloom-notch-monitor-ids`       | JSON array of display ids           | `"[]"`  | Displays used when `bloom-notch-monitors` is `"selected"`.                                                       |
| `bloom-dock-monitors`           | `"all"` / `"primary"` / `"selected"` | `"all"` | Displays that show the dock while the dock is enabled.                                                           |
| `bloom-dock-monitor-ids`        | JSON array of display ids           | `"[]"`  | Displays used when `bloom-dock-monitors` is `"selected"`.                                                        |
| `bloom-dock-per-monitor-apps`   | `"true"` / `"false"`                | `"true"` | Limit unpinned running apps and window dots to windows on that dock's display. Pinned apps stay on every dock; background/tray-only apps stay on the primary dock. When `"false"`, every dock shows every running app. |
| `bloom-notch-monitor-modes`     | JSON object of display id → `"fixed"` / `"smart"` / `"peek"` | `"{}"` | Per-display notch behavior overrides. Displays without an entry use `bloom-notch-mode`. Disconnected display ids are preserved. |
| `bloom-dock-monitor-modes`      | JSON object of display id → `"fixed"` / `"smart"` / `"peek"`  | `"{}"` | Per-display dock behavior overrides. Displays without an entry use `bloom-dock-mode`. Disconnected display ids are preserved. |
| `bloom-notch-media-all-displays` | `"true"` / `"false"`               | `"true"` | Show the media widget and media peeks on every notch. When `"false"`, only the primary display's notch shows media and media peeks. |

A fixed notch reserves a 40px top AppBar strip on each display showing it; a fixed dock reserves the bottom AppBar strip on each display showing a dock. Smart/peek notches and non-fixed docks do not reserve work area. Explorer's native taskbar is hidden only on displays where Bloom's dock is active and restored on displays without a dock. Volume and brightness HUDs open on the display under the pointer; splash, updater and onboarding always use the primary display's overlay.

### Weather

| Key                              | Type                         | Default     | Description                                                                        |
| -------------------------------- | ---------------------------- | ----------- | ---------------------------------------------------------------------------------- |
| `bloom-weather-enabled`          | `"true"` / `"false"`         | `"true"`    | Show weather widget in the notch status bar.                                       |
| `bloom-weather-city`             | string                       | `""`        | Manually set city name for weather. Empty string = auto-detect via IP geolocation. |
| `bloom-weather-lat`              | number string                | (auto)      | Latitude coordinate for weather. Set automatically when a city is selected.        |
| `bloom-weather-lon`              | number string                | (auto)      | Longitude coordinate for weather. Set automatically when a city is selected.       |
| `bloom-weather-cached-temp`      | number string                | (none)      | Cached temperature value shown before next API fetch.                              |
| `bloom-weather-cached-condition` | string                       | (none)      | Cached weather condition text (e.g. "Partly Cloudy").                              |
| `bloom-temp-unit`                | `"celsius"` / `"fahrenheit"` | `"celsius"` | Temperature display unit.                                                          |

### Modules

| Key                         | Type                              | Default  | Description                                                                                              |
| --------------------------- | --------------------------------- | -------- | -------------------------------------------------------------------------------------------------------- |
| `bloom-calendar-enabled`    | `"true"` / `"false"`              | `"true"` | Enable calendar/timer mode in the notch.                                                                 |
| `bloom-calendar-monday-first` | `"true"` / `"false"` | `"false"` | Start calendar weeks on Monday; Sunday remains the default. Grid padding and notch height follow this setting. |
| `bloom-notch-command-center-enabled` | `"true"` / `"false"` | `"true"` | Show the Command Center panel in the notch. |
| `bloom-command-center-layout` | JSON string | `{"tiles":["wifi","dock-mode","bluetooth","notch-mode"],"buttons":["do-not-disturb","energy-saver","system-tray","notification-center","bloom-settings","restart-bloom"],"sliders":["volume","brightness"]}` | Command Center layout: which tiles, buttons and sliders appear, in order. Available tile ids: `wifi`, `bluetooth`, `sound`, `power`, `dock-mode`, `notch-mode` (up to 6; always the same two-column tile size). Button ids: `do-not-disturb`, `energy-saver`, `system-tray`, `notification-center`, `bloom-settings`, `restart-bloom`, `night-light`, `dark-mode`, `mic-mute`, `keep-awake`, `lock-pc` (up to 6). Slider ids: `volume`, `brightness` (up to 2). An empty array hides that section. |
| `bloom-notch-devices-enabled` | `"true"` / `"false"` | `"false"` | Show the Connected devices panel in the notch. Settings keeps at least one of the panels (calendar, Command Center, System, Connected devices) on; if all are off, the notch shows Command Center. |
| `bloom-notch-system-enabled` | `"true"` / `"false"` | `"false"` | Show the System panel (live CPU, memory, storage, network, and GPU). CPU, memory, storage and network status widgets open it. |
| `bloom-music-mode-enabled`  | `"true"` / `"false"`              | `"true"` | Enable interactive music media widget.                                                                   |
| `bloom-music-compact-notch` | `"true"` / `"false"`              | `"true"` | Show compact music display (visualizer + artwork) in collapsed notch.                                    |
| `bloom-notch-remember-panel` | `"true"` / `"false"` | `"true"` | Click opens the last-used panel when on; when off, click opens `bloom-notch-default-panel`. |
| `bloom-notch-default-panel` | `"calendar"` / `"command-center"` / `"devices"` / `"system"` | `"calendar"` | Fixed panel opened on click when panel memory is off. If that panel is turned off, the first panel that's on opens instead. |
| `bloom-notch-last-panel`    | `"calendar"` / `"command-center"` / `"devices"` / `"system"` | (unset)  | Last panel the notch was left on, saved by Bloom while panel memory is on. |
| `bloom-notch-click-to-open` | `"true"` / `"false"` | (legacy) | Old setting read only when `bloom-notch-remember-panel` is absent; `"false"` now selects fixed-panel behavior. |
| `bloom-device-looks` | JSON object, device name → `"headphones"` / `"round-buds"` / `"stem-buds"` / `"neckband"` / `"speaker"` for Bluetooth audio; `"headphones-wired"` / `"earbuds-usbc"` / `"earbuds-jack"` / `"speaker"` / `"microphone"` for wired and USB audio | (unset) | The drawing an audio device's connection popup uses, picked under "Looks like" in the notch's Connected devices panel (or, for Bluetooth, its Bluetooth view). Devices without a pick are guessed from their name and class. |

### Shelf

| Key                   | Type                 | Default   | Description                                                                                                    |
| --------------------- | -------------------- | --------- | -------------------------------------------------------------------------------------------------------------- |
| `bloom-shelf-persist` | `"true"` / `"false"` | `"false"` | Keep notch shelf items across restarts. Turning it on keeps the items already on the shelf; off = items are cleared when Bloom closes. Max 10 items, newest first. |

### Music Appearance

| Key                                | Type                      | Default     | Description                                                                                     |
| ---------------------------------- | ------------------------- | ----------- | ----------------------------------------------------------------------------------------------- |
| `bloom-media-layout`               | `"classic"` / `"compact"` | `"classic"` | Expanded player style. **classic** = large album art. **compact** = small thumbnail + controls. |
| `bloom-media-ambience-enabled`     | `"true"` / `"false"`      | `"true"`    | Colored ambient glow behind expanded album art.                                                 |
| `bloom-media-compact-glow-enabled` | `"true"` / `"false"`      | `"true"`    | Glow effect around the collapsed compact thumbnail.                                             |
| `bloom-media-visualizer-enabled`   | `"true"` / `"false"`      | `"true"`    | Audio visualizer bars in music mode. Also accepts `bloom-visualizer-enabled` (legacy alias).    |
| `bloom-media-album-art-enabled`    | `"true"` / `"false"`      | `"true"`    | Show album artwork in the notch music display.                                                  |

### Overlays

| Key                                 | Type                 | Default   | Description                                                                       |
| ----------------------------------- | -------------------- | --------- | --------------------------------------------------------------------------------- |
| `bloom-volume-overlay-enabled`      | `"true"` / `"false"` | `"true"`  | Show Bloom volume HUD when volume changes (replaces native Windows OSD).          |
| `bloom-volume-overlay-position`     | `"left"` / `"right"` | `"left"`  | Screen edge the vertical volume HUD sits on. Any other value means `"left"`.      |
| `bloom-volume-edge-enabled`         | `"true"` / `"false"` | `"true"`  | Trigger volume HUD by hovering the screen edge it sits on.                        |
| `bloom-brightness-overlay-enabled`  | `"true"` / `"false"` | `"true"`  | Show Bloom brightness HUD when brightness changes.                                |
| `bloom-brightness-overlay-position` | `"left"` / `"right"` | `"right"` | Screen edge the vertical brightness HUD sits on. Any other value means `"right"`. |
| `bloom-brightness-edge-enabled`     | `"true"` / `"false"` | `"true"`  | Trigger brightness HUD by hovering the screen edge it sits on.                    |

Both HUDs stay vertical; the position only chooses the screen edge, and both can share one. Change them with **Overlays → Position**; they apply immediately. A HUD can be opened from its edge only while both its overlay and its edge hover are on, and an opened HUD stays while the pointer is on its card. When both HUDs sit on the same edge, they stack as a centred pair, volume above brightness, and hovering that edge opens every HUD that can be opened from it. If the pair doesn't fit the screen's height at the current scale, both stay centred and only one shows at a time: hovering the edge opens the volume HUD, or the brightness HUD while the volume HUD can't be opened from it, and either HUD's keys replace the other. The other edge then opens neither. Edge hover is evaluated per display: an edge counts only at the edge of the monitor whose overlay owns that HUD, and each display uses its own DPI and scale.

### Desktop Widgets

Desktop widgets are drawn by Bloom's native Rust host (no WebView) on the desktop layer above the wallpaper
and icons, below normal app windows. Cards use Bloom's flat theme surface (`bloom-theme-opacity` fill, no
backdrop blur or shadow), text/muted/border tokens and neutral today highlight; custom/adaptive themes derive
the background from `bloom-theme-color`, `bloom-theme-saturation` and `bloom-theme-brightness`.

| Key                            | Type                 | Default   | Description                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------------------------ | -------------------- | --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `bloom-widgets-enabled`        | `"true"` / `"false"` | `"false"` | Show desktop widgets. Enabling with no saved layout seeds the starter Calendar tile + Clock square layout; disabling destroys the native host and frees its windows.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `bloom-widgets-blur`           | `"true"` / `"false"` | `"false"` | Frosted host-backdrop blur behind widget cards. Off uses Bloom's flat theme surface.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `bloom-widgets-scale`          | number as string     | `"1"`     | Custom widget scale multiplier (clamped to `0.5`–`2.0` in the native host; Settings exposes `80%`–`130%` in `10%` steps). Scales widget footprints, gaps, margins, grid steps and corner radii proportionally. Ignored for sizing while `bloom-widgets-scale-match` is on.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `bloom-widgets-scale-match`    | `"true"` / `"false"` | `"false"` | When on, desktop widgets follow the global `bloom-scale` instead of `bloom-widgets-scale`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `bloom-widgets`                | JSON string          | (unset)   | Widget layout, saved by Bloom on drag/drop, resize, add and settings sync. Version 2 schema: `{"version":2,"widgets":[{"id":"calendar-1","kind":"calendar","size":"tile","display":"primary","placement":{"mode":"floating","x":0.92,"y":0.06}}]}`. `size` is `"tile"` (344×164 DIPs, exactly two squares plus the gap) or `"square"` (164×164 DIPs); missing sizes default to `"tile"`. `display` is `"primary"` or a Windows monitor device id such as `\\.\DISPLAY2`; widgets on a disconnected monitor are re-homed to the primary display. Placement is always floating (`x`, `y` normalized over the free travel range of the inset placement area); layouts are resolved independently per display on a 4-DIP grid inside a 16-DIP margin, keeping a 16-DIP gap and staying clear of desktop icons and every display's notch pill. Legacy v1 layouts (200/412-DIP footprints, 12-DIP gaps) are migrated on load. Known kinds: `clock`, `calendar`, `battery`, `weather`, `now-playing`, `photos`, `todo`, `notes`; unknown kinds and legacy edge placements are ignored on load. Per-widget optional fields include `photo`, `photoFocus` (`[x, y]`), `photoZoom`, and `state` (To-Do items, note text, `clockStyle` for Clock widgets — `"signature"` (default), `"ticks"`, `"analog"`, `"editorial"` or `"split"` — and `photos` slideshow config: `{"slideshow":{"enabled":true,"folders":["C:\\Pictures"],"intervalSecs":30,"shuffle":false,"fade":true,"paused":false}}`). |

Desktop widgets are managed from **Settings → Widgets** (enable, Widget Library, Widget Blur, Widget Scale, Match Interface
Scale, plus per-widget size, Clock style and Photos slideshow controls) and from **Add Widgets…** in the dock context menu.
**Add Widgets…** turns widgets on when needed, shows the desktop in edit mode (ordinary app windows are minimized) and
opens a native bottom library drawer above the dock on the active display with Clock, Calendar, Battery, Weather, Now
Playing, Photos, To-Do and Notes cards; existing widgets stay visible and can be moved while it is open, including across
monitors. Drag a card onto any display or click it to add it; hover a widget in edit mode for its top-right **×** remove badge and
bottom-right resize badge (click to morph between square and tile), then click **Done** (or click empty desktop) to leave
edit mode and restore the minimized windows. The dock and notch cannot steal clicks while edit mode is open. Clock widgets
offer five per-widget styles — Signature (the default digital square and digital+analog tile), Ticks (minimal digital
time framed by 60 minute ticks), Analog, Editorial (serif magazine typography) and Split (clean split-flap panels with
animated digit flips) — while library previews stay neutral with the default Signature style. Clock squares/tiles adapt
each style's layout to the footprint, Calendar tiles use the full card width for the month grid, Battery uses a
neutral radial charge ring, Photos can show one image or rotate folders as a slideshow with interval, shuffle and
crossfade, and every widget paints during a single host window spanning all displays so each monitor keeps its own DPI.
Resize/remove badges, Photos crop pan/zoom and slideshow pausing (with a hover pause badge) are only available while the
library/edit mode is open. Desktop widgets can be dragged between grid slots at any time in normal desktop mode, like
macOS: click and drag a card, or press and hold to arm the move cursor (which also lets you drag from interactive widgets
such as To-Do/Notes without triggering their controls). For Photos, normal-mode drag moves the card; dragging the card
body in edit mode pans the photo crop (use the top-left move badge to move the card in edit mode). Click-added widgets
avoid spawning behind the open library drawer, and normal-mode drags snap to the same per-display grid. In normal desktop
mode the Photos slideshow advances on a timer only while active, and no idle polling occurs when paused or empty.

Widgets also read `bloom-time-format-24h`, `bloom-calendar-monday-first`, `bloom-language`, `bloom-theme-mode`,
`bloom-theme-color`, `bloom-theme-opacity`, `bloom-theme-saturation` and `bloom-theme-brightness` live. Native widget
labels and copy come from the same `src/i18n/locales/*.json` catalogs as the React UI (partial locales fall back to
English). The Battery widget reads Windows system power status on the host's once-a-minute wake. Changes apply without
restarting Bloom.

### Appearance

`bloom-edge-shine-enabled` (`"true"` / `"false"`, default `"true"`) controls the reflective hairline around both the dock and notch. Change it with **Appearance → Display → Edge shine**; it applies immediately to both windows.

| Key                      | Type                                             | Default     | Description                                                                                                                                                 |
| ------------------------ | ------------------------------------------------ | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bloom-theme-mode`       | `"dark"` / `"light"` / `"custom"` / `"adaptive"` | `"dark"`    | Theme mode. **dark** = dark translucent. **light** = light translucent. **custom** = user-picked color. **adaptive** = follows Windows system accent color. |
| `bloom-theme-color`      | hex string                                       | `"#007aff"` | Custom theme color (used in `custom` and `adaptive` modes).                                                                                                 |
| `bloom-theme-opacity`    | float string                                     | `"0.80"`    | Background opacity (0.1 to 1.0).                                                                                                                            |
| `bloom-theme-saturation` | float string                                     | `"0.50"`    | Color saturation for custom/adaptive themes (0.0 to 1.0).                                                                                                   |
| `bloom-theme-brightness` | float string                                     | `"0.15"`    | Background brightness for custom/adaptive themes (0.0 to 1.0).                                                                                              |
| `bloom-corners-enabled`  | `"true"` / `"false"`                             | `"false"`   | Render rounded screen corner overlays on top edges.                                                                                                         |

### Status Widgets

| Key                    | Type        | Default                                    | Description                                                                                                 |
| ---------------------- | ----------- | ------------------------------------------ | ----------------------------------------------------------------------------------------------------------- |
| `bloom-status-widgets` | JSON string | `{"left":["weather"],"right":["battery"]}` | Widget layout in collapsed notch. Available: `"weather"`, `"battery"`, `"cpu"`, `"ram"`, `"disk"`, `"net"`. |

Example:

```json
{
	"bloom-status-widgets": "{\"left\":[\"cpu\",\"ram\"],\"right\":[\"battery\",\"net\"]}"
}
```

### System

| Key                            | Type                 | Default   | Description                                                                                          |
| ------------------------------ | -------------------- | --------- | ---------------------------------------------------------------------------------------------------- |
| `bloom-scale`                  | float string         | `"1.0"`   | UI scale factor (0.8 to 1.3). Changing this re-registers AppBars to resize the reserved screen area. |
| `bloom-low-battery-threshold`  | integer string       | `"20"`    | Battery percentage that triggers the low-battery alert pulse (5 to 50, step 5).                      |
| `bloom-auto-update`            | `"true"` / `"false"` | `"false"` | Check for and download updates automatically on startup.                                             |
| `bloom-show-update-indicator`  | `"true"` / `"false"` | `"true"`  | Show a green dot on the notch when an update is available.                                           |
| `bloom-announcement-dismissed` | announcement id      | `""`      | ID of the last dismissed in-app announcement (published via `windows/public/announcements.json` in bloom-web).    |
| `bloom-time-format-24h`        | `"true"` / `"false"` | `"false"` | Use 24-hour clock format in the notch. When `"false"`, displays 12-hour format with AM/PM.           |

### Internal (Do Not Edit Manually)

| Key                 | Type     | Description                                                                           |
| ------------------- | -------- | ------------------------------------------------------------------------------------- |
| `bloom-first-run`   | sentinel | Set to `"done"` after first launch. Triggers splash screen if absent.                 |
| `bloom-app-version` | string   | Last known app version. If it differs from current, splash screen is shown on update. |

## Event System

Bloom uses two Tauri events for settings synchronization:

### `settings-changed`

- **Emitted by:** `save_setting` command (frontend or backend)
- **Payload:** `{ "key": "bloom-...", "value": ... }`
- **Purpose:** Broadcasts changes made through the Bloom UI to all windows
- **Key format:** Bloom-prefixed keys as-is (e.g. `"bloom-dock-mode"`)

### `settings-external-changed`

- **Emitted by:** File watcher (detects external edits to `settings.json`)
- **Payload:** `{ "key": "bloom-...", "value": ... }` or `{ "key": "bloom-...", "value": null }` for removed keys
- **Purpose:** Broadcasts changes made by external editors (VS Code, notepad, scripts)
- **Key format:** Bloom-prefixed keys as-is
- **Behavior:** Also syncs values to `localStorage` for instant frontend reads

### Flow

```
External editor saves settings.json
    ↓
File watcher detects change (ReadDirectoryChangesW)
    ↓
Diffs against SETTINGS_CACHE
    ↓
Emits settings-external-changed for each changed/removed key
    ↓
useSettingsSync hook updates React state + localStorage
    ↓
useSettingsSync hook updates React state
    ↓
UI re-renders with new values
```

## Example: Changing Dock Mode via Script

```powershell
# PowerShell: switch dock to smart mode
$json = Get-Content "$env:APPDATA\bloom\settings.json" | ConvertFrom-Json
$json.'bloom-dock-mode' = 'smart'
$json | ConvertTo-Json | Set-Content "$env:APPDATA\bloom\settings.json"
```

```python
# Python: disable dock
import json, os
path = os.path.join(os.environ['APPDATA'], 'bloom', 'settings.json')
with open(path) as f: settings = json.load(f)
settings['bloom-dock-enabled'] = 'false'
with open(path, 'w') as f: json.dump(settings, f)
```

## Notes

- All boolean values are strings (`"true"` / `"false"`) for consistency with `localStorage`.
- The `useSettingsSync` hook auto-converts `"true"` / `"false"` strings to booleans.
- `auto-hide` mode values in `bloom-dock-mode` and `bloom-notch-mode` are legacy aliases for `smart` — they are mapped automatically.
- Changing `bloom-scale` triggers AppBar re-registration to adjust reserved screen space.
- Settings → General → Reset to Defaults removes every `bloom-` key from `settings.json` and `localStorage` (except the `bloom-first-run` / `bloom-app-version` lifecycle sentinels), then restarts Bloom. Pinned apps (`pinned_apps.json`) and uploaded icons (`custom_icons/`) are preserved.
- Theme changes (`bloom-theme-*`) are applied by reading all theme values from `localStorage` and calling `applyTheme()` — the theme system depends on all five theme keys being in sync.
