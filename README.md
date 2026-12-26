<div align="center">

<img
  src="https://github.com/user-attachments/assets/962887ec-636b-4e0f-90eb-0862c0feefca"
  width="76"
/>

# Bloom

<br/>

<img width="1920" height="1080" alt="Bloom on a Windows desktop: the Island opened to Command Center at the top, and the Dock along the bottom" src="docs/screenshots/hero.jpg" />

</div>

---

Bloom makes your Windows desktop feel alive.

Every transition is a physics simulation. Every element responds to touch. Every pixel is in motion.

It is two ideas working as one: **the Island** — a notch at the top of your screen for music, quick controls, calendar, system stats and live activity — and **the Dock** — a taskbar that actually replaces your Windows taskbar instead of hiding inside it.

---

## The Island

<img width="860" alt="Hovering over the Island, opening Command Center, then moving through System, Connected Devices and Calendar" src="docs/screenshots/island.gif" />

A notch at the top of your screen that adapts to what you're doing. Hover for status widgets, click to open the last panel you used, and scroll or swipe to move between panels. Width, height, border radius and position all animate independently on springs.

- **Music** — album art, track info, playback controls and a five-band visualizer driven by system audio. Classic or compact layout, ambient glow, and a compact player that stays in the notch while you work.
- **Command Center** — Wi-Fi and Bluetooth tiles with full network and device views, dock and notch mode switches, quick actions for Do Not Disturb, energy saver, system tray, notifications and Settings, plus volume and brightness sliders. Click a slider icon to mute or dim and click again to restore.
- **Calendar & Timer** — a browsable month/year calendar (Monday-first optional) next to a flip-clock Pomodoro timer with presets and an optional finishing chime.
- **System** — live CPU, memory, storage, network and busiest GPU engine in one compact panel. It only samples while open, and the CPU, RAM, disk and network status widgets open it. Turn it on in **Settings → Notch → Panels → System**.
- **Connected Devices** — batteries and audio details for your connected gadgets, plus illustrated alerts when Bluetooth devices, USB drives, webcams or wired audio connect — even if the notch was hidden.
- **Live activities & AI agents** — music, a running timer, the shelf and your coding agents appear as bubbles beside the notch. Connect Claude Code, Codex or OpenCode to see working, attention and done states in the notch. Set it up in **Settings → Integrations**.

### The Shelf

<img width="860" alt="Dropping files and a text snippet onto the Island opens the Shelf, then collapses it to a bubble with the item count" src="docs/screenshots/shelf.gif" />

Drop files or selected text onto the notch to stash them. Images, PDFs, Office documents and files show previews, text snippets copy on click, and you can drag anything back out. The shelf holds up to 10 items and is session-scoped unless you turn on **Keep Items** in Settings.

### Volume & brightness HUDs

Bloom's volume and brightness overlays replace the native Windows OSD. They slide in from a screen edge, respond to hover on that edge, and the volume HUD opens a per-app mixer so you can turn one app down without touching the rest. Pick each HUD's edge in **Settings → Overlays**.

---

## The Dock

<img width="1090" alt="The Bloom Dock on a wallpaper of framed paintings, showing a window preview card for a Notepad window" src="docs/screenshots/dock.jpg" />

A taskbar that actually moves. Bloom registers as a Windows AppBar, so the Dock occupies the taskbar's place on your desktop and brings the native taskbar back when you quit.

- **Made to work like a taskbar** — Start button, pinned and running apps, hover window previews, right-click menus, middle-click for a new window, and **Win+1 … Win+9** shortcuts for pinned apps. A new install starts with your taskbar's pinned apps.
- **Yours, with room to move** — drag to reorder, drag apps in from Start, drop files onto an app to open them, and drag files over a running app to bring its window forward. Fixed, Smart and Peek modes control when it stays on screen; Adaptive mode stretches it across the display while a window is maximized.
- **Dock extras** — put drives, special folders, custom folders and the Recycle Bin beside your apps, on either side of the dock.
- **Hidden tray icons** — an optional dock button opens a Bloom-style popover for tray icons that aren't in the dock, with native right-click menus.
- **Web apps and PWAs** — web apps get their own icon and window identity instead of merging into the browser.
- **Make it yours** — icon-only mode, separator toggle, Task View button, custom app icons and a Start button picker with Bloom, Colorful, Golden, Orange, Windows or your own upload.

---

## Make It Yours

<img width="1100" alt="Bloom Settings opened to the Notch tab, with the live feature preview expanded over a gallery wallpaper" src="docs/screenshots/settings.jpg" />

- **Themes** — Dark, Light, Custom color and Adaptive Accent, with opacity, saturation, brightness, edge shine and rounded screen corners.
- **Screens & widgets** — choose which notch panels are enabled, the default panel, which status widgets sit beside the clock (weather, battery, CPU, RAM, disk, network), compact music options, shelf persistence, HUD positions and UI/font scale.
- **Guided first run** — setup walks you through the Island, Dock, overlays and preferences with a live preview of your desktop. Replay the tour from **Settings → General**.
- **Live settings file** — every option lives in a flat `settings.json` file; external edits apply immediately, and Settings can export or import a configuration. Keys are documented in [SETTINGS.md](SETTINGS.md).
- **Speaks your language** — English, Русский, Français, Español, Italiano, Português (Brasil) and Português (Portugal). Anything untranslated falls back to English. Help add more in [TRANSLATING.md](TRANSLATING.md).

---

## Under the hood

A Rust backend that speaks directly to Windows.

Global hooks intercept keys before Windows sees them. WASAPI captures system audio in real time. COM controls your media sessions. Native Windows APIs manage Wi-Fi, Bluetooth, USB, battery, audio devices and performance counters. The compositor runs on a single spring-driven timeline.

The whole thing sleeps when you don't need it. The audio visualizer pauses when nothing's playing. The System panel only samples while it's open. The cursor monitor hides when the dock is gone. Thumbnails refresh on focus.

It's fast because it has to be.

Native **x64** and **ARM64** builds are available, and built-in updates pick the right one for your PC.

---

## 🛡️ Microsoft Defender

Some users may see a Microsoft Defender warning when installing Bloom.

The executable was submitted directly to Microsoft for analysis. Microsoft reviewed the file and confirmed that it **does not meet their criteria for malware or potentially unwanted applications**, and **the detection has been removed**.

<p align="center">
  <img width="800" alt="Microsoft Security Intelligence" src="https://github.com/user-attachments/assets/67ddddde-9c68-4338-a0f2-c5645e416514" />
</p>

<details>
<summary>Still seeing the detection?</summary>

Your system may still have the previous Defender signature cached. Microsoft recommends updating your Defender security intelligence.

Open **Command Prompt as Administrator** and run:

```cmd
cd "C:\Program Files\Windows Defender"
MpCmdRun.exe -removedefinitions -dynamicsignatures
MpCmdRun.exe -SignatureUpdate
```

</details>

## Get it running

**Download** the latest build from [Releases](https://github.com/SehajveerSingh2005/bloom/releases/latest). Pick `x64` for most PCs, or `arm64` for Windows on ARM (Snapdragon and other ARM64 PCs).

This repository is the Windows home. Bloom also has native builds for [macOS](https://bloom-for-mac.vercel.app) and [Linux](https://bloom-for-linux.vercel.app).

Or build from source:

```bash
git clone https://github.com/SehajveerSingh2005/bloom.git
cd bloom
bun install
bun run tauri dev
```

You'll need [Rust](https://rustup.rs/) and [Bun](https://bun.sh/). That's it. On Windows on ARM, also install the Visual Studio C++ ARM64 build tools and the Clang component, and put Clang on `PATH` (the `ring` crate needs it).

---

## Contributing

Bloom is open source.

Found a bug? Open an issue.
Have an idea? Open a feature request first — we'll agree on the approach before you write code. See [CONTRIBUTING.md](CONTRIBUTING.md).
Want to just say it's cool? A star goes a long way.

## Translations

Help bring Bloom to your language — no coding needed. See [the translation guide](TRANSLATING.md). Partial translations are welcome; untranslated messages use English.

## Keep it blooming

Bloom runs on spring physics. I run on coffee.

[Buy me a coffee ↗](https://buymeacoffee.com/sehaz)

Licensed under [GPLv3](LICENSE).

---

<div align="center">

**Your desktop is waiting.**

</div>
