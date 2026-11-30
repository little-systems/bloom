# Audio Output Switcher Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let the user pick the Windows default audio output (speakers, headphones, HDMI monitor, Bluetooth headset…) from the notch's Command Center.

**Architecture:** A new Rust module `audio_output.rs` lists active render endpoints (Core Audio `IMMDeviceEnumerator`), sets the default endpoint through the undocumented-but-stable `IPolicyConfig` COM interface (what the Sound control panel uses), and watches endpoint changes with an `IMMNotificationClient`, emitting `audio-outputs-changed`. The frontend adds an `AudioOutputPanel` that follows the Wi‑Fi/Bluetooth quick-panel pattern (`QuickPanel.css`, `qp-*` classes) and a new `BloomMode` `"audio-output"`, opened from a chevron on the Command Center volume slider (or right-click on that row).

**Tech Stack:** Rust + `windows` 0.62 (Win32 Core Audio), Tauri 2 commands/events, React 19 + framer-motion, lucide-react icons, i18next catalogs.

**Spec:** User request (2026-11-30): "integrar en la isla dinámica … cambiar entre los dispositivos de salida … acorde a todo el sistema".

## Global Constraints

- Follow `AGENTS.md`: every `#[tauri::command]` registered in `main.rs` `generate_handler!`; CI Rust gates `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`.
- Frontend typecheck `bun run build` must pass (`noUnusedLocals`).
- No hardcoded UI text: English keys in `src/i18n/locales/en.json`, then `bun run i18n:reference`; run `bun run i18n:check`, `bun run i18n:reference --check`, `bun run i18n:test`.
- Windows-supplied device names are not translated.
- Conventional commits (`feat:`).

---

### Task 1: Backend — `audio_output.rs`

**Files:**
- Create: `src-tauri/src/audio_output.rs`
- Modify: `src-tauri/src/main.rs` (`mod audio_output;`, handler list, `setup_audio_output_notifications` next to `jack::setup_jack_notifications`)

**Interfaces — Produces:**
- `#[tauri::command] async fn audio_output_list() -> Result<Vec<AudioOutput>, String>`; `AudioOutput { id: String, name: String, kind: &'static str, is_default: bool }`, `kind ∈ "speakers" | "headphones" | "headset" | "display" | "digital" | "other"`.
- `#[tauri::command] async fn audio_output_set_default(id: String) -> Result<(), String>` — sets console, multimedia and communications roles.
- Event `audio-outputs-changed` (no payload), debounced 300 ms, on add/remove/state/default-render change.

- [ ] Write unit tests for pure fns `kind_for(form_factor: u32) -> &'static str` and `sort_outputs(Vec<AudioOutput>) -> Vec<AudioOutput>` (default first, then by name, case-insensitive).
- [ ] Run `cargo test --locked audio_output` → FAIL (not defined).
- [ ] Implement module: pure fns, `IPolicyConfig` declaration (`#[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]`, CLSID `870af99c-171d-4f9e-af0d-e63df40c2bc9`, full vtable order up to `SetEndpointVisibility`), list/set commands on `spawn_blocking` with COM init, notification client thread mirroring `jack.rs`.
- [ ] Register in `main.rs`; `cargo test`, `cargo fmt`, `cargo clippy -- -D warnings` → PASS.
- [ ] Commit `feat(audio): list and switch default audio output`.

### Task 2: Frontend — `AudioOutputPanel`

**Files:**
- Create: `src/components/AudioOutputPanel.tsx`
- Modify: `src/i18n/locales/en.json` (`ui.audioOutputPanel.*`, `ui.app.audioOutputs`), `src/i18n/locales/es.json`

**Interfaces — Consumes:** Task 1 commands/event. **Produces:** `AudioOutputPanel({ onBack }: { onBack: () => void })`.

- [ ] Panel: header (back chevron + title), list rows (`qp-row`, `active` on default, kind icon, sub-text "In use"/"Click to switch", spinner while switching, `Check` badge on default), inline error row, footer opening `ms-settings:sound` via `open_app`. Refresh on mount and on `audio-outputs-changed` (300 ms debounce, like Bluetooth).

### Task 3: Wire into the notch

**Files:** Modify `src/App.tsx`, `src/App.css`

- [ ] Add `"audio-output"` to `BloomMode`; include it in the collapse-reset list, width (`COMMAND_CENTER_WIDTH`) and height (`300`) branches alongside `wifi`/`bluetooth`.
- [ ] Render `<AudioOutputPanel onBack={() => setBloomMode("command-center")} />` in an `AnimatePresence` block identical to the Wi‑Fi one.
- [ ] Volume slider row: trailing `cc-pill-more` chevron button (`aria-label`/`title` = `ui.app.audioOutputs`) + `onContextMenu` opening the panel; brightness row gets a matching 18 px spacer so both tracks stay aligned.
- [ ] `bun run build`, i18n gates, `bun run tauri dev` manual check: switch output, volume slider follows the new device.
- [ ] Commit `feat(notch): audio output picker in the command center`.
