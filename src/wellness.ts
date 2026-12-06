/**
 * Water tracking and daily to-dos for the notch. Pure functions: the notch owns
 * the state and persists it as JSON strings in settings.json.
 */

// ── Dates ────────────────────────────────────────────────────────────────

/** Local calendar day as `YYYY-MM-DD`. Counters and lists reset at local midnight. */
export function dayKey(date: Date): string {
	const month = String(date.getMonth() + 1).padStart(2, "0");
	const day = String(date.getDate()).padStart(2, "0");
	return `${date.getFullYear()}-${month}-${day}`;
}

/** Minutes since midnight for `HH:MM`, or `null` when it isn't a valid time. */
export function parseClock(value: string | null | undefined): number | null {
	const match = /^(\d{1,2}):(\d{2})$/.exec((value ?? "").trim());
	if (!match) return null;
	const hours = Number(match[1]);
	const minutes = Number(match[2]);
	if (hours > 23 || minutes > 59) return null;
	return hours * 60 + minutes;
}

const minuteOfDay = (date: Date) => date.getHours() * 60 + date.getMinutes();

// ── Water ────────────────────────────────────────────────────────────────

export const WATER_DEFAULTS = {
	glassMl: 250,
	goalMl: 2500,
	remind: true,
	intervalMin: 60,
	start: "08:00",
	end: "22:00"
} as const;

export const MIN_REMINDER_INTERVAL_MIN = 15;
export const MAX_REMINDER_INTERVAL_MIN = 720;
export const MIN_GLASS_ML = 50;
export const MAX_GLASS_ML = 1500;
export const MIN_GOAL_ML = 500;
export const MAX_GOAL_ML = 6000;

/** Millilitres drunk per local day. */
export type WaterLog = Record<string, number>;

const KEEP_DAYS = 30;

export const clamp = (value: number, min: number, max: number) =>
	Math.min(max, Math.max(min, value));

/** Reads a stored setting number, falling back when it is missing or invalid. */
export function readNumber(
	raw: string | null | undefined,
	fallback: number,
	min: number,
	max: number
): number {
	const value = Number(raw);
	if (raw == null || raw.trim() === "" || !Number.isFinite(value)) return fallback;
	return clamp(Math.round(value), min, max);
}

/** Parses the stored log; anything malformed is dropped rather than failing. */
export function parseWaterLog(raw: string | null | undefined): WaterLog {
	if (!raw) return {};
	try {
		const parsed: unknown = JSON.parse(raw);
		if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return {};
		const log: WaterLog = {};
		for (const [key, value] of Object.entries(parsed)) {
			if (/^\d{4}-\d{2}-\d{2}$/.test(key) && typeof value === "number" && value >= 0) {
				log[key] = Math.round(value);
			}
		}
		return log;
	} catch {
		return {};
	}
}

/** Adds (or, when negative, removes) water for `key`, never going below zero. */
export function addWater(log: WaterLog, key: string, ml: number): WaterLog {
	const next: WaterLog = { ...log, [key]: Math.max(0, Math.round((log[key] ?? 0) + ml)) };
	// Keep the newest days only so the setting can't grow without bound.
	const keys = Object.keys(next).sort();
	for (const old of keys.slice(0, Math.max(0, keys.length - KEEP_DAYS))) delete next[old];
	return next;
}

/** The last `count` days ending today, oldest first; days without data are 0. */
export function lastDays(
	log: WaterLog,
	today: Date,
	count: number
): { key: string; ml: number; date: Date }[] {
	const days = [];
	for (let back = count - 1; back >= 0; back--) {
		const date = new Date(today.getFullYear(), today.getMonth(), today.getDate() - back);
		const key = dayKey(date);
		days.push({ key, ml: log[key] ?? 0, date });
	}
	return days;
}

/** Whether `now` falls inside the reminder window; a window may cross midnight. */
export function withinHours(now: Date, start: string, end: string): boolean {
	const from = parseClock(start) ?? parseClock(WATER_DEFAULTS.start)!;
	const to = parseClock(end) ?? parseClock(WATER_DEFAULTS.end)!;
	const minute = minuteOfDay(now);
	if (from === to) return true;
	return from < to ? minute >= from && minute < to : minute >= from || minute < to;
}

/**
 * How much you should have drunk by `now` if the goal is spread evenly across
 * the reminder window. Zero before the window opens, the full goal after it.
 */
export function paceMl(now: Date, goalMl: number, start: string, end: string): number {
	const from = parseClock(start) ?? parseClock(WATER_DEFAULTS.start)!;
	const to = parseClock(end) ?? parseClock(WATER_DEFAULTS.end)!;
	if (from === to || from > to) return 0;
	const minute = minuteOfDay(now);
	if (minute <= from) return 0;
	if (minute >= to) return goalMl;
	return Math.round((goalMl * (minute - from)) / (to - from));
}

export interface ReminderInput {
	now: Date;
	todayMl: number;
	goalMl: number;
	intervalMin: number;
	start: string;
	end: string;
	/** Epoch ms of the last glass logged or reminder shown; 0 when none. */
	lastTouchMs: number;
}

/**
 * A reminder is due when you are inside the window, still short of the goal
 * and behind the even pace, and nothing was logged or shown for `intervalMin`.
 */
export function reminderDue(input: ReminderInput): boolean {
	const { now, todayMl, goalMl, start, end, lastTouchMs } = input;
	const interval = Math.max(MIN_REMINDER_INTERVAL_MIN, input.intervalMin);
	if (todayMl >= goalMl) return false;
	if (!withinHours(now, start, end)) return false;
	if (todayMl >= paceMl(now, goalMl, start, end)) return false;
	return now.getTime() - lastTouchMs >= interval * 60_000;
}

export function formatLiters(ml: number, locale: string): string {
	const liters = ml / 1000;
	return `${new Intl.NumberFormat(locale, {
		maximumFractionDigits: liters < 10 ? 2 : 1
	}).format(liters)} L`;
}

// ── To-dos ───────────────────────────────────────────────────────────────

export interface Todo {
	id: string;
	text: string;
	done: boolean;
	/** Left over from an earlier day. */
	carried?: boolean;
}

export interface TodoState {
	/** The day this list belongs to. */
	date: string;
	items: Todo[];
}

export const MAX_TODOS = 50;
export const MAX_TODO_LENGTH = 120;

export function emptyTodos(date: string): TodoState {
	return { date, items: [] };
}

export function parseTodos(raw: string | null | undefined, today: string): TodoState {
	if (!raw) return emptyTodos(today);
	try {
		const parsed: unknown = JSON.parse(raw);
		if (typeof parsed !== "object" || parsed === null) return emptyTodos(today);
		const { date, items } = parsed as { date?: unknown; items?: unknown };
		if (typeof date !== "string" || !Array.isArray(items)) return emptyTodos(today);
		const valid: Todo[] = [];
		for (const item of items) {
			if (typeof item?.id !== "string" || typeof item?.text !== "string") continue;
			valid.push({
				id: item.id,
				text: item.text.slice(0, MAX_TODO_LENGTH),
				done: item.done === true,
				...(item.carried === true ? { carried: true } : {})
			});
		}
		return { date, items: valid.slice(0, MAX_TODOS) };
	} catch {
		return emptyTodos(today);
	}
}

/**
 * New day: finished items are cleared and the unfinished ones carry over,
 * marked as carried. The same day is returned untouched.
 */
export function rolloverTodos(state: TodoState, today: string): TodoState {
	if (state.date === today) return state;
	return {
		date: today,
		items: state.items.filter((item) => !item.done).map((item) => ({ ...item, carried: true }))
	};
}

export function addTodo(state: TodoState, id: string, text: string): TodoState {
	const clean = text.trim().slice(0, MAX_TODO_LENGTH);
	if (!clean || state.items.length >= MAX_TODOS) return state;
	return { ...state, items: [...state.items, { id, text: clean, done: false }] };
}

export function toggleTodo(state: TodoState, id: string): TodoState {
	return {
		...state,
		items: state.items.map((item) => (item.id === id ? { ...item, done: !item.done } : item))
	};
}

export function removeTodo(state: TodoState, id: string): TodoState {
	return { ...state, items: state.items.filter((item) => item.id !== id) };
}

export function clearDoneTodos(state: TodoState): TodoState {
	return { ...state, items: state.items.filter((item) => !item.done) };
}

/** Pending items first (in the order added), finished ones after. */
export function sortedTodos(items: Todo[]): Todo[] {
	return [...items.filter((i) => !i.done), ...items.filter((i) => i.done)];
}

export function todoProgress(state: TodoState): { done: number; total: number } {
	return {
		done: state.items.filter((item) => item.done).length,
		total: state.items.length
	};
}
