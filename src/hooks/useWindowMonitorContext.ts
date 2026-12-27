import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { WindowMonitorContext } from "../monitors";

/**
 * The calling window's bound display context, refreshed whenever the backend
 * rebinds or moves it (monitor selection change, hotplug, primary change).
 */
export function useWindowMonitorContext() {
	const [context, setContext] = useState<WindowMonitorContext | null>(null);
	useEffect(() => {
		let disposed = false;
		const refresh = () => {
			invoke<WindowMonitorContext | null>("get_window_monitor")
				.then((next) => {
					if (!disposed) setContext(next);
				})
				.catch(() => {});
		};
		refresh();
		const unlistenChanged = listen<WindowMonitorContext>("monitor-changed", (event) => {
			if (!disposed) setContext(event.payload);
		});
		const unlistenMonitors = listen("monitors-changed", () => {
			refresh();
		});
		return () => {
			disposed = true;
			unlistenChanged.then((fn) => fn());
			unlistenMonitors.then((fn) => fn());
		};
	}, []);
	return context;
}
