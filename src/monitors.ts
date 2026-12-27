export interface MonitorInfo {
	id: string;
	display_number: number;
	x: number;
	y: number;
	width: number;
	height: number;
	work_x: number;
	work_y: number;
	work_width: number;
	work_height: number;
	scale_factor: number;
	is_primary: boolean;
}

export interface WindowMonitorContext {
	label: string;
	role: string;
	monitor: MonitorInfo;
	is_primary: boolean;
	multi_monitor: boolean;
	per_monitor_apps: boolean;
}

export type MonitorSelectionMode = "all" | "primary" | "selected";

export const NOTCH_MONITORS_KEY = "bloom-notch-monitors";
export const NOTCH_MONITOR_IDS_KEY = "bloom-notch-monitor-ids";
export const DOCK_MONITORS_KEY = "bloom-dock-monitors";
export const DOCK_MONITOR_IDS_KEY = "bloom-dock-monitor-ids";
export const DOCK_PER_MONITOR_APPS_KEY = "bloom-dock-per-monitor-apps";
export const NOTCH_MEDIA_ALL_DISPLAYS_KEY = "bloom-notch-media-all-displays";

export function asMonitorSelectionMode(value: unknown): MonitorSelectionMode {
	return value === "primary" || value === "selected" ? value : "all";
}

/** Parses the stored JSON array of display ids (falls back to comma-separated). */
export function parseMonitorIds(value: unknown): string[] {
	let parsed: unknown = value;
	if (typeof value === "string") {
		const trimmed = value.trim();
		if (!trimmed) return [];
		try {
			parsed = JSON.parse(trimmed);
		} catch {
			parsed = trimmed.split(",").map((part) => part.trim());
		}
	}
	if (!Array.isArray(parsed)) return [];
	const seen = new Set<string>();
	const result: string[] = [];
	for (const item of parsed) {
		if (typeof item !== "string") continue;
		const id = item.trim();
		if (!id || seen.has(id.toLowerCase())) continue;
		seen.add(id.toLowerCase());
		result.push(id);
	}
	return result;
}

export function serializeMonitorIds(ids: string[]): string {
	return JSON.stringify([...new Set(ids.filter(Boolean))]);
}

export function sameMonitorId(a: string, b: string): boolean {
	return a.toLowerCase() === b.toLowerCase();
}

/** Windows display number parsed from a monitor id such as `\.\DISPLAY2`. */
export function monitorDisplayNumberFromId(id: string): number | null {
	const match = /(\d+)$/.exec(id.trim());
	return match ? Number(match[1]) : null;
}

/** Human-friendly display label, using the Windows display number. */
export function displayLabel(monitor: MonitorInfo, t: (key: string, opts?: any) => string): string {
	return t("settings.displays.displayName", { number: monitor.display_number });
}

export function displayMeta(monitor: MonitorInfo): string {
	const percent = Math.round(monitor.scale_factor * 100);
	return `${monitor.width} × ${monitor.height} · ${percent}%`;
}
