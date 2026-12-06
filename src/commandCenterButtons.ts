/**
 * The round buttons in the notch's Command Center. Settings stores the ones the
 * user wants, in order, as comma-separated ids (`"none"` for no buttons).
 */
export const COMMAND_BUTTONS = [
	"do-not-disturb",
	"energy-saver",
	"system-tray",
	"notification-center",
	"bloom-settings",
	"restart-bloom",
	"night-light"
] as const;

export type CommandButtonId = (typeof COMMAND_BUTTONS)[number];

export const COMMAND_BUTTONS_KEY = "bloom-command-center-buttons";
/** As many as fit the row at the Command Center's width. */
export const MAX_COMMAND_BUTTONS = 8;
export const DEFAULT_COMMAND_BUTTONS: readonly CommandButtonId[] = [
	"do-not-disturb",
	"energy-saver",
	"system-tray",
	"notification-center",
	"bloom-settings",
	"restart-bloom"
];

export function parseCommandButtons(value: unknown): CommandButtonId[] {
	if (typeof value !== "string" || value.trim() === "") return [...DEFAULT_COMMAND_BUTTONS];
	const ids = value.split(",").map((id) => id.trim());
	const known = ids.filter((id): id is CommandButtonId =>
		(COMMAND_BUTTONS as readonly string[]).includes(id)
	);
	return [...new Set(known)].slice(0, MAX_COMMAND_BUTTONS);
}

export function serializeCommandButtons(ids: readonly CommandButtonId[]): string {
	return ids.length > 0 ? ids.join(",") : "none";
}

/** Buttons that switch a Windows state on and off in place. */
export const COMMAND_TOGGLES = {
	"night-light": { get: "get_night_light", set: "set_night_light" }
} as const satisfies Partial<Record<CommandButtonId, { get: string; set: string }>>;

export type CommandToggleId = keyof typeof COMMAND_TOGGLES;

export function isCommandToggle(id: CommandButtonId): id is CommandToggleId {
	return id in COMMAND_TOGGLES;
}
