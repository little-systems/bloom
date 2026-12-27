import {
	listen as tauriListen,
	type EventCallback,
	type EventName,
	type Options,
	type UnlistenFn
} from "@tauri-apps/api/event";

/** Label of this window from Tauri's injected metadata. */
function currentWindowLabel(): string | null {
	const internals = (globalThis as unknown as {
		__TAURI_INTERNALS__?: {
			metadata?: {
				currentWebviewWindow?: { label?: string };
				currentWebview?: { label?: string };
			};
		};
	}).__TAURI_INTERNALS__;
	return (
		internals?.metadata?.currentWebviewWindow?.label ??
		internals?.metadata?.currentWebview?.label ??
		null
	);
}

/**
 * Listen for an event on this window only by default.
 *
 * Tauri's `listen` defaults to `EventTarget::Any`, which also receives events
 * emitted with `emit_to(otherLabel, ...)`. With several notch, dock and overlay
 * windows open, that leaks another window's targeted events into every window.
 * Events emitted globally with `app.emit` are still delivered here.
 */
export function listen<T>(
	event: EventName,
	handler: EventCallback<T>,
	options?: Options
): Promise<UnlistenFn> {
	const label = currentWindowLabel();
	const target = options?.target ?? (label ? { kind: "AnyLabel" as const, label } : undefined);
	return tauriListen<T>(event, handler, target ? { ...options, target } : options);
}
