import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useSettingsSync } from "./useSettingsSync";
import {
	MAX_GLASS_ML,
	MAX_GOAL_ML,
	MAX_REMINDER_INTERVAL_MIN,
	MIN_GLASS_ML,
	MIN_GOAL_ML,
	MIN_REMINDER_INTERVAL_MIN,
	WATER_DEFAULTS,
	addTodo,
	addWater,
	clearDoneTodos,
	dayKey,
	parseTodos,
	parseWaterLog,
	readNumber,
	removeTodo,
	rolloverTodos,
	toggleTodo,
	type TodoState,
	type WaterLog
} from "../wellness";

export const WATER_LOG_KEY = "bloom-water-log";
export const TODOS_KEY = "bloom-todos";

const read = (key: string) => {
	try {
		return localStorage.getItem(key);
	} catch {
		return null;
	}
};

/** Writes to the mirror first (instant on next launch), then to settings.json. */
function persist(key: string, value: string) {
	try {
		localStorage.setItem(key, value);
	} catch {
		/* the file below is the source of truth */
	}
	invoke("save_setting", { key, value }).catch((error) =>
		console.error(`[wellness] saving ${key} failed:`, error)
	);
}

/**
 * Our own saves come back as `settings-changed` events, possibly out of step
 * with quick taps; ignore those echoes for a moment so they can't roll the
 * state back to an older tap.
 */
const ECHO_WINDOW_MS = 1500;

/** Re-renders each minute, so a counter or list moves to the new day at midnight. */
function useToday() {
	const [today, setToday] = useState(() => dayKey(new Date()));
	useEffect(() => {
		const timer = setInterval(() => setToday(dayKey(new Date())), 30_000);
		return () => clearInterval(timer);
	}, []);
	return today;
}

export interface WaterSettings {
	glassMl: number;
	goalMl: number;
	remind: boolean;
	intervalMin: number;
	start: string;
	end: string;
}

function loadWaterSettings(): WaterSettings {
	return {
		glassMl: readNumber(
			read("bloom-water-glass-ml"),
			WATER_DEFAULTS.glassMl,
			MIN_GLASS_ML,
			MAX_GLASS_ML
		),
		goalMl: readNumber(
			read("bloom-water-goal-ml"),
			WATER_DEFAULTS.goalMl,
			MIN_GOAL_ML,
			MAX_GOAL_ML
		),
		remind: read("bloom-water-reminders") !== "false",
		intervalMin: readNumber(
			read("bloom-water-reminder-interval"),
			WATER_DEFAULTS.intervalMin,
			MIN_REMINDER_INTERVAL_MIN,
			MAX_REMINDER_INTERVAL_MIN
		),
		start: read("bloom-water-hours-start") ?? WATER_DEFAULTS.start,
		end: read("bloom-water-hours-end") ?? WATER_DEFAULTS.end
	};
}

/** Water drunk today, the glass size, the daily goal and the reminder rules. */
export function useWater() {
	const today = useToday();
	const [log, setLog] = useState<WaterLog>(() => parseWaterLog(read(WATER_LOG_KEY)));
	const [settings, setSettings] = useState<WaterSettings>(loadWaterSettings);
	const logRef = useRef(log);
	logRef.current = log;
	const wroteAtRef = useRef(0);

	useSettingsSync({
		[WATER_LOG_KEY]: (value: unknown) => {
			if (Date.now() - wroteAtRef.current < ECHO_WINDOW_MS) return;
			setLog(parseWaterLog(String(value)));
		},
		"bloom-water-glass-ml": (value: unknown) =>
			setSettings((prev) => ({
				...prev,
				glassMl: readNumber(String(value), WATER_DEFAULTS.glassMl, MIN_GLASS_ML, MAX_GLASS_ML)
			})),
		"bloom-water-goal-ml": (value: unknown) =>
			setSettings((prev) => ({
				...prev,
				goalMl: readNumber(String(value), WATER_DEFAULTS.goalMl, MIN_GOAL_ML, MAX_GOAL_ML)
			})),
		"bloom-water-reminders": (value: unknown) =>
			setSettings((prev) => ({ ...prev, remind: value !== false })),
		"bloom-water-reminder-interval": (value: unknown) =>
			setSettings((prev) => ({
				...prev,
				intervalMin: readNumber(
					String(value),
					WATER_DEFAULTS.intervalMin,
					MIN_REMINDER_INTERVAL_MIN,
					MAX_REMINDER_INTERVAL_MIN
				)
			})),
		"bloom-water-hours-start": (value: unknown) =>
			setSettings((prev) => ({ ...prev, start: String(value) })),
		"bloom-water-hours-end": (value: unknown) =>
			setSettings((prev) => ({ ...prev, end: String(value) }))
	});

	/** Adds `ml` (negative removes) to today, e.g. the glass size. */
	const add = useCallback((ml: number) => {
		const next = addWater(logRef.current, dayKey(new Date()), ml);
		logRef.current = next;
		wroteAtRef.current = Date.now();
		setLog(next);
		persist(WATER_LOG_KEY, JSON.stringify(next));
	}, []);

	return { log, todayMl: log[today] ?? 0, settings, add };
}

/** Today's to-do list. Unfinished items from an earlier day carry over. */
export function useTodos() {
	const today = useToday();
	const [state, setState] = useState<TodoState>(() =>
		rolloverTodos(parseTodos(read(TODOS_KEY), dayKey(new Date())), dayKey(new Date()))
	);
	const stateRef = useRef(state);
	stateRef.current = state;
	const wroteAtRef = useRef(0);

	useSettingsSync({
		[TODOS_KEY]: (value: unknown) => {
			if (Date.now() - wroteAtRef.current < ECHO_WINDOW_MS) return;
			setState(parseTodos(String(value), dayKey(new Date())));
		}
	});

	const commit = useCallback((next: TodoState) => {
		stateRef.current = next;
		wroteAtRef.current = Date.now();
		setState(next);
		persist(TODOS_KEY, JSON.stringify(next));
	}, []);

	// Midnight (or the first minute after waking): carry the list to the new day.
	useEffect(() => {
		const rolled = rolloverTodos(stateRef.current, today);
		if (rolled !== stateRef.current) commit(rolled);
	}, [today, commit]);

	const update = (change: (current: TodoState) => TodoState) => {
		const current = rolloverTodos(stateRef.current, dayKey(new Date()));
		commit(change(current));
	};

	return {
		state,
		add: (text: string) =>
			update((current) =>
				addTodo(current, `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`, text)
			),
		toggle: (id: string) => update((current) => toggleTodo(current, id)),
		remove: (id: string) => update((current) => removeTodo(current, id)),
		clearDone: () => update(clearDoneTodos)
	};
}
