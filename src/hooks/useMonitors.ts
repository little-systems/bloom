import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { MonitorInfo } from "../monitors";

/** Live list of connected displays, refreshed on monitor topology changes. */
export function useMonitors() {
	const [monitors, setMonitors] = useState<MonitorInfo[]>([]);
	useEffect(() => {
		let disposed = false;
		const load = () => {
			invoke<MonitorInfo[]>("get_monitors")
				.then((next) => {
					if (!disposed) setMonitors(next);
				})
				.catch((error) => console.error("Failed to list displays:", error));
		};
		load();
		const unlisten = listen("monitors-changed", () => load());
		return () => {
			disposed = true;
			unlisten.then((fn) => fn());
		};
	}, []);
	return monitors;
}
