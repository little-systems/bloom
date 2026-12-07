# Hidden Tray Testing

## Automated checks

- `bun test scripts/dockApps.test.ts` covers hidden-tray filtering, per-icon
  labels, click/right-click target order, and hidden-background settings.
- `cargo test --locked` covers tray discovery helpers, GUID/UID identity,
  overflow label matching, and rejection of zero-area registry entries.
- `cargo test --locked live_tray_icons_resolve_and_support_click -- --ignored --nocapture`
  is a read-only live check against the current Windows desktop. It opens the
  overflow, resolves every live app icon, and asserts each icon exposes the
  click pattern. It does not activate apps or open native menus.

Native context menus are owned by each tray app. Opening every menu
automatically can trigger app actions and cannot run reliably in CI, so the
interaction matrix below is manual.

## Interaction matrix

Test each icon kind that is present on the machine:

| Icon kind | Example | Expected |
| --- | --- | --- |
| Classic app, UID identity | Windhawk | Left-click activates; right-click opens its menu |
| Classic app, GUID identity | Discord, Vanguard | Left-click activates; right-click opens its menu |
| Packaged/UWP app | WhatsApp, AMD Software | Left-click activates; right-click opens its menu |
| Multiple icons for one app | NVIDIA Settings + GPU status | Each tile has its own tooltip and opens its own icon |
| Promoted icon | Any icon shown outside the overflow | Same behavior as an overflow icon |
| Tray-only app | Windhawk while closed | Moves to the hidden tray when the setting is on |
| Stale registry entry | Old NVIDIA/uninstalled entries | Must not appear in the popup |

For every icon:

- [ ] Single click activates the icon and closes the popup.
- [ ] Double click closes the popup after the first click and does not trigger
      a second activation. Bloom sends one native activation per tile click; it
      does not synthesize a separate double-click event.
- [ ] Right-click opens the app's native menu at the icon, and choosing an item
      works.
- [ ] Escape closes the popup and returns focus to the app that was focused
      before opening it.
- [ ] Clicking anywhere outside the popup closes it and does not leave the
      popup intercepting clicks.

## Popup behavior

- [ ] The popup is visually tucked behind the dock, not floating above it.
- [ ] Its bottom corners stay inside the dock on short docks.
- [ ] It stays on-screen at non-100% Bloom scale and in light, dark, custom, and
      adaptive themes.
- [ ] The empty state appears and the arrow still toggles when there are no
      hidden icons.

## Background and dock behavior

- [ ] With hidden tray icons enabled, closing an unpinned app's last window
      removes it from the dock and shows it in the hidden tray.
- [ ] Pinning that app keeps it in the dock.
- [ ] With hidden tray icons disabled, right-clicking an unpinned running app
      shows Hide from Dock when in Background / Show in Dock when in
      Background.
- [ ] Bloom Options -> Show Hidden Background Apps restores manually hidden
      apps.
