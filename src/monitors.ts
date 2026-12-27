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
export const NOTCH_MONITOR_MODES_KEY = "bloom-notch-monitor-modes";
export const DOCK_MONITOR_MODES_KEY = "bloom-dock-monitor-modes";
export const NOTCH_MEDIA_ALL_DISPLAYS_KEY = "bloom-notch-media-all-displays";

export type BehaviorMode = "fixed" | "smart" | "peek";
export type MonitorModeOverrides = Record<string, BehaviorMode>;

export function normalizeBehaviorMode(value: unknown, fallback: BehaviorMode = "fixed"): BehaviorMode {
	const raw = typeof value === "string" ? value.trim().toLowerCase() : "";
	if (raw === "fixed" || raw === "smart" || raw === "peek") return raw;
	if (raw === "auto-hide") return "smart";
	return fallback;
}

/** Parses the stored JSON object of display id -> behavior mode. */
export function parseMonitorModes(value: unknown): MonitorModeOverrides {
	let parsed: unknown = value;
	if (typeof value === "string") {
		const trimmed = value.trim();
		if (!trimmed) return {};
		try {
			parsed = JSON.parse(trimmed);
		} catch {
			return {};
		}
	}
	if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
	const result: MonitorModeOverrides = {};
	for (const [rawId, rawMode] of Object.entries(parsed as Record<string, unknown>)) {
		const id = rawId.trim();
		if (!id || typeof rawMode !== "string") continue;
		const normalized = rawMode.trim().toLowerCase();
		if (normalized !== "fixed" && normalized !== "smart" && normalized !== "peek" && normalized !== "auto-hide") {
			continue;
		}
		result[id] = normalized === "auto-hide" ? "smart" : normalized;
	}
	return result;
}

export function serializeMonitorModes(modes: MonitorModeOverrides): string {
	const clean: MonitorModeOverrides = {};
	for (const [id, mode] of Object.entries(modes)) {
		const trimmed = id.trim();
		if (trimmed) clean[trimmed] = normalizeBehaviorMode(mode);
	}
	return JSON.stringify(clean);
}

export function monitorModeOverride(
	modes: MonitorModeOverrides,
	monitorId: string | null | undefined
): BehaviorMode | undefined {
	if (!monitorId) return undefined;
	const direct = modes[monitorId];
	if (direct) return normalizeBehaviorMode(direct);
	const found = Object.keys(modes).find((id) => sameMonitorId(id, monitorId));
	return found ? normalizeBehaviorMode(modes[found]) : undefined;
}

export function resolveBehaviorMode(
	defaultMode: unknown,
	modes: MonitorModeOverrides,
	monitorId: string | null | undefined,
	fallback: BehaviorMode = "fixed"
): BehaviorMode {
	const override = monitorModeOverride(modes, monitorId);
	if (override) return override;
	return normalizeBehaviorMode(defaultMode, fallback);
}

/** Sets or removes (mode === null) one display's override, preserving others. */
export function setMonitorModeOverride(
	modes: MonitorModeOverrides,
	monitorId: string,
	mode: BehaviorMode | null
): MonitorModeOverrides {
	const next: MonitorModeOverrides = {};
	for (const [id, existing] of Object.entries(modes)) {
		if (!sameMonitorId(id, monitorId)) next[id] = existing;
	}
	if (mode) next[monitorId] = normalizeBehaviorMode(mode);
	return next;
}

/** True when the default or any saved override uses a non-fixed mode. */
export function hasNonFixedBehavior(
	defaultMode: unknown,
	modes: MonitorModeOverrides,
	fallback: BehaviorMode = "fixed"
): boolean {
	if (normalizeBehaviorMode(defaultMode, fallback) !== "fixed") return true;
	return Object.values(modes).some((mode) => normalizeBehaviorMode(mode) !== "fixed");
}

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
