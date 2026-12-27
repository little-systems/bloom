import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

// Resolved icons by AppUserModelID (`null` = none available). Module-level so
// every surface showing the same player shares one lookup, and a track change
// within the same app shows its logo immediately.
const resolved = new Map<string, string | null>();
const pending = new Map<string, Promise<string | null>>();

function resolveSourceIcon(sourceApp: string): Promise<string | null> {
	const existing = pending.get(sourceApp);
	if (existing) return existing;
	const request = invoke<string | null>("get_media_source_icon", { aumid: sourceApp })
		.then((icon) => {
			resolved.set(sourceApp, icon ?? null);
			return icon ?? null;
		})
		.catch(() => {
			resolved.set(sourceApp, null);
			return null;
		})
		.finally(() => {
			pending.delete(sourceApp);
		});
	pending.set(sourceApp, request);
	return request;
}

/**
 * The icon of the app playing media, for the album-art placeholder. Resolve as
 * soon as the session's source app is known so the logo is already cached when
 * a track without artwork starts. `null` while loading or when the shell has no
 * icon for the app.
 */
export function useMediaSourceIcon(sourceApp: string | null | undefined): string | null {
	const id = sourceApp?.trim() || null;
	const [state, setState] = useState<{ id: string; icon: string | null } | null>(() =>
		id && resolved.has(id) ? { id, icon: resolved.get(id) ?? null } : null
	);

	useEffect(() => {
		if (!id) return;
		if (resolved.has(id)) {
			setState({ id, icon: resolved.get(id) ?? null });
			return;
		}
		let cancelled = false;
		setState(null);
		resolveSourceIcon(id).then((icon) => {
			if (!cancelled) setState({ id, icon });
		});
		return () => {
			cancelled = true;
		};
	}, [id]);

	if (!id || state?.id !== id) return null;
	return state.icon;
}
