import { describe, expect, test } from "bun:test";
import {
	addTodo,
	addWater,
	clearDoneTodos,
	dayKey,
	emptyTodos,
	lastDays,
	paceMl,
	parseClock,
	parseTodos,
	parseWaterLog,
	readNumber,
	reminderDue,
	rolloverTodos,
	sortedTodos,
	toggleTodo,
	todoProgress,
	withinHours,
	type ReminderInput
} from "../src/wellness";

// Local-time constructors keep these tests independent of the machine's zone.
const at = (hour: number, minute = 0, day = 6) => new Date(2026, 11, day, hour, minute);

describe("dates and clocks", () => {
	test("day key uses the local calendar day", () => {
		expect(dayKey(new Date(2026, 0, 5, 23, 59))).toBe("2026-01-05");
		expect(dayKey(new Date(2026, 11, 31, 0, 0))).toBe("2026-12-31");
	});

	test("parses HH:MM and rejects the rest", () => {
		expect(parseClock("08:30")).toBe(510);
		expect(parseClock("8:05")).toBe(485);
		expect(parseClock("24:00")).toBeNull();
		expect(parseClock("12:60")).toBeNull();
		expect(parseClock("noon")).toBeNull();
		expect(parseClock(null)).toBeNull();
	});

	test("reads numbers with fallback and clamping", () => {
		expect(readNumber("250", 100, 50, 1500)).toBe(250);
		expect(readNumber("5", 100, 50, 1500)).toBe(50);
		expect(readNumber("99999", 100, 50, 1500)).toBe(1500);
		expect(readNumber("abc", 100, 50, 1500)).toBe(100);
		expect(readNumber(null, 100, 50, 1500)).toBe(100);
		expect(readNumber("", 100, 50, 1500)).toBe(100);
	});
});

describe("water log", () => {
	test("adds and undoes glasses without going below zero", () => {
		let log = addWater({}, "2026-12-06", 250);
		log = addWater(log, "2026-12-06", 250);
		expect(log["2026-12-06"]).toBe(500);
		log = addWater(log, "2026-12-06", -250);
		expect(log["2026-12-06"]).toBe(250);
		log = addWater(log, "2026-12-06", -1000);
		expect(log["2026-12-06"]).toBe(0);
	});

	test("keeps only the newest 30 days", () => {
		let log = {};
		for (let day = 1; day <= 35; day++) {
			log = addWater(log, `2026-10-${String(day).padStart(2, "0")}`, 100);
		}
		expect(Object.keys(log)).toHaveLength(30);
		expect(log).not.toHaveProperty("2026-10-01");
		expect(log).toHaveProperty("2026-10-35");
	});

	test("parse drops malformed entries instead of failing", () => {
		expect(parseWaterLog(null)).toEqual({});
		expect(parseWaterLog("not json")).toEqual({});
		expect(parseWaterLog("[1,2]")).toEqual({});
		expect(parseWaterLog('{"2026-12-06":750,"bad":5,"2026-12-05":-3,"2026-12-04":"x"}')).toEqual({
			"2026-12-06": 750
		});
	});

	test("last days are oldest first and fill gaps with zero", () => {
		const days = lastDays({ "2026-12-06": 900, "2026-12-04": 400 }, at(12), 4);
		expect(days.map((d) => d.key)).toEqual([
			"2026-12-03",
			"2026-12-04",
			"2026-12-05",
			"2026-12-06"
		]);
		expect(days.map((d) => d.ml)).toEqual([0, 400, 0, 900]);
	});

	test("last days cross month and year boundaries", () => {
		const days = lastDays({}, new Date(2027, 0, 2, 9), 3);
		expect(days.map((d) => d.key)).toEqual(["2026-12-31", "2027-01-01", "2027-01-02"]);
	});
});

describe("reminder window and pace", () => {
	test("window is half open and may cross midnight", () => {
		expect(withinHours(at(8, 0), "08:00", "22:00")).toBe(true);
		expect(withinHours(at(7, 59), "08:00", "22:00")).toBe(false);
		expect(withinHours(at(22, 0), "08:00", "22:00")).toBe(false);
		expect(withinHours(at(23, 30), "22:00", "06:00")).toBe(true);
		expect(withinHours(at(3, 0), "22:00", "06:00")).toBe(true);
		expect(withinHours(at(12, 0), "22:00", "06:00")).toBe(false);
	});

	test("an invalid window falls back to the defaults", () => {
		expect(withinHours(at(12), "oops", "also bad")).toBe(true);
		expect(withinHours(at(3), "oops", "also bad")).toBe(false);
	});

	test("pace spreads the goal evenly over the window", () => {
		expect(paceMl(at(8, 0), 2800, "08:00", "22:00")).toBe(0);
		expect(paceMl(at(15, 0), 2800, "08:00", "22:00")).toBe(1400);
		expect(paceMl(at(22, 0), 2800, "08:00", "22:00")).toBe(2800);
		expect(paceMl(at(23, 0), 2800, "08:00", "22:00")).toBe(2800);
		expect(paceMl(at(3, 0), 2800, "22:00", "06:00")).toBe(0);
	});
});

describe("reminders", () => {
	const base: ReminderInput = {
		now: at(15, 0),
		todayMl: 500,
		goalMl: 2800,
		intervalMin: 60,
		start: "08:00",
		end: "22:00",
		lastTouchMs: at(13, 0).getTime()
	};

	test("fires when behind pace and the interval has passed", () => {
		expect(reminderDue(base)).toBe(true);
	});

	test("waits for the interval since the last glass or reminder", () => {
		expect(reminderDue({ ...base, lastTouchMs: at(14, 30).getTime() })).toBe(false);
		expect(reminderDue({ ...base, lastTouchMs: at(14, 0).getTime() })).toBe(true);
	});

	test("intervals below the minimum are raised to 15 minutes", () => {
		expect(reminderDue({ ...base, intervalMin: 1, lastTouchMs: at(14, 50).getTime() })).toBe(false);
		expect(reminderDue({ ...base, intervalMin: 1, lastTouchMs: at(14, 45).getTime() })).toBe(true);
	});

	test("stays quiet once ahead of pace or at the goal", () => {
		expect(reminderDue({ ...base, todayMl: 1400 })).toBe(false);
		expect(reminderDue({ ...base, todayMl: 2800 })).toBe(false);
		expect(reminderDue({ ...base, todayMl: 3000 })).toBe(false);
	});

	test("stays quiet outside the reminder hours", () => {
		expect(reminderDue({ ...base, now: at(23, 0), todayMl: 0 })).toBe(false);
		expect(reminderDue({ ...base, now: at(7, 0), todayMl: 0 })).toBe(false);
	});
});

describe("to-dos", () => {
	const today = "2026-12-06";

	test("adds trimmed items and ignores empty ones", () => {
		let state = addTodo(emptyTodos(today), "a", "  buy milk  ");
		state = addTodo(state, "b", "   ");
		expect(state.items).toEqual([{ id: "a", text: "buy milk", done: false }]);
	});

	test("caps the list size", () => {
		let state = emptyTodos(today);
		for (let i = 0; i < 60; i++) state = addTodo(state, `id${i}`, `task ${i}`);
		expect(state.items).toHaveLength(50);
	});

	test("pending items sort before finished ones, keeping order", () => {
		let state = emptyTodos(today);
		for (const id of ["a", "b", "c"]) state = addTodo(state, id, id);
		state = toggleTodo(state, "a");
		expect(sortedTodos(state.items).map((i) => i.id)).toEqual(["b", "c", "a"]);
		expect(todoProgress(state)).toEqual({ done: 1, total: 3 });
	});

	test("a new day clears finished items and carries the rest over", () => {
		let state = emptyTodos("2026-12-05");
		for (const id of ["a", "b", "c"]) state = addTodo(state, id, id);
		state = toggleTodo(state, "b");
		const next = rolloverTodos(state, today);
		expect(next.date).toBe(today);
		expect(next.items.map((i) => i.id)).toEqual(["a", "c"]);
		expect(next.items.every((i) => i.carried)).toBe(true);
	});

	test("the same day is left untouched", () => {
		const state = addTodo(emptyTodos(today), "a", "a");
		expect(rolloverTodos(state, today)).toBe(state);
	});

	test("clearing done items keeps pending ones", () => {
		let state = emptyTodos(today);
		for (const id of ["a", "b"]) state = addTodo(state, id, id);
		state = toggleTodo(state, "a");
		expect(clearDoneTodos(state).items.map((i) => i.id)).toEqual(["b"]);
	});

	test("parse survives corrupt data", () => {
		expect(parseTodos("nope", today)).toEqual(emptyTodos(today));
		expect(parseTodos('{"date":5}', today)).toEqual(emptyTodos(today));
		const parsed = parseTodos(
			'{"date":"2026-12-05","items":[{"id":"a","text":"x","done":true,"carried":true},{"id":1},null]}',
			today
		);
		expect(parsed.items).toEqual([{ id: "a", text: "x", done: true, carried: true }]);
	});
});
