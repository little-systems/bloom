import { invoke } from "@tauri-apps/api/core";

// Launch-at-login is a per-user Task Scheduler logon task managed by the
// backend (src-tauri/src/autostart.rs); see there for why it isn't a Run key.

export function isEnabled(): Promise<boolean> {
	return invoke<boolean>("autostart_is_enabled");
}

export function enable(): Promise<void> {
	return invoke("autostart_set", { enabled: true });
}

export function disable(): Promise<void> {
	return invoke("autostart_set", { enabled: false });
}
