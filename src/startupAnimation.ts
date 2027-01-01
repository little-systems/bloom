import { invoke } from "@tauri-apps/api/core";
import { listen } from "./tauriEvent";

/**
 * Shared startup choreography for the notch and dock.
 *
 * Both surfaces receive `startup-reveal` from the backend at the same moment once the
 * shell is settled and both webviews are listening. Their dots travel from the initial
 * pose to the screen edge over the same duration, then expand together at
 * `STARTUP_TOUCH_MS`; `STARTUP_SETTLE_MS` ends the startup guard state.
 */
export const STARTUP_REVEAL_EVENT = "startup-reveal";
export const STARTUP_TOUCH_MS = 380;
export const STARTUP_SETTLE_MS = 1500;
export const STARTUP_TRAVEL_SECONDS = 0.36;
export const STARTUP_EASE: [number, number, number, number] = [0.22, 0.8, 0.26, 1];

/**
 * Registers for the shared reveal before telling the backend this window is ready. The
 * returned cleanup stops listening and cancels any pending reveal. When the reveal already
 * happened (late-mounted window or a fallback without this role), `onReveal` runs at once.
 */
export function bindStartupReveal(role: "notch" | "dock", onReveal: () => void): () => void {
	let cancelled = false;
	let started = false;
	let stop: (() => void) | null = null;
	const start = () => {
		if (cancelled || started) return;
		started = true;
		onReveal();
	};
	void (async () => {
		try {
			const unlisten = await listen(STARTUP_REVEAL_EVENT, start);
			if (cancelled) {
				unlisten();
				return;
			}
			stop = unlisten;
			const revealed = await invoke<boolean>("startup_window_ready", { role });
			if (revealed) start();
		} catch {
			// Without the shell handshake the surface stays hidden rather than flashing into place.
		}
	})();
	return () => {
		cancelled = true;
		stop?.();
		stop = null;
	};
}
