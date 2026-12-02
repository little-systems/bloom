import { describe, expect, test } from "bun:test";
import {
	SESSIONS,
	formatChange,
	formatCompactPrice,
	imminentEvent,
	minuteOfWeek,
	sessionState,
	sparkPoints,
	upcomingEvents,
	type EconEvent
} from "../src/markets";

const london = SESSIONS.find((s) => s.id === "london")!;
const newYork = SESSIONS.find((s) => s.id === "newYork")!;

describe("sessions", () => {
	test("minute of week follows the exchange time zone", () => {
		// Wednesday 2026-12-02 14:30 UTC = 14:30 London, 09:30 New York.
		const now = new Date("2026-12-02T14:30:00Z");
		expect(minuteOfWeek(now, "Europe/London")).toBe(2 * 1440 + 14 * 60 + 30);
		expect(minuteOfWeek(now, "America/New_York")).toBe(2 * 1440 + 9 * 60 + 30);
	});

	test("open session counts down to its close", () => {
		const now = new Date("2026-12-02T14:30:00Z");
		expect(sessionState(london, now)).toEqual({ id: "london", open: true, minutesToChange: 120 });
		expect(sessionState(newYork, now)).toEqual({ id: "newYork", open: true, minutesToChange: 390 });
	});

	test("closed session counts down to the next weekday open", () => {
		// Wednesday 21:00 UTC: London closed, reopens Thursday 08:00.
		expect(sessionState(london, new Date("2026-12-02T21:00:00Z"))).toEqual({
			id: "london",
			open: false,
			minutesToChange: 11 * 60
		});
		// Friday 22:00 UTC (17:00 NY): reopens Monday 09:30 NY.
		const friday = sessionState(newYork, new Date("2026-12-04T22:00:00Z"));
		expect(friday.open).toBe(false);
		expect(friday.minutesToChange).toBe(2 * 1440 + 16 * 60 + 30);
	});

	test("summer time shifts New York's open by an hour in UTC", () => {
		// 13:30 UTC in July is 09:30 EDT: the open.
		expect(sessionState(newYork, new Date("2026-07-01T13:30:00Z")).open).toBe(true);
		expect(sessionState(newYork, new Date("2026-07-01T13:29:00Z")).open).toBe(false);
	});
});

describe("economic events", () => {
	const events: EconEvent[] = [
		{ title: "NFP", country: "USD", date: "2026-12-04T08:30:00-05:00" },
		{ title: "CPI", country: "USD", date: "2026-12-02T08:30:00-05:00" },
		{ title: "Old", country: "EUR", date: "2026-11-30T05:00:00-05:00" },
		{ title: "Bad", country: "EUR", date: "not a date" }
	];

	test("upcoming events are future ones, sorted", () => {
		const now = new Date("2026-12-02T13:00:00Z");
		expect(upcomingEvents(events, now).map((e) => e.title)).toEqual(["CPI", "NFP"]);
	});

	test("an event within the lead time is imminent", () => {
		expect(imminentEvent(events, new Date("2026-12-02T13:20:00Z"))?.title).toBe("CPI");
		expect(imminentEvent(events, new Date("2026-12-02T13:00:00Z"))).toBeNull();
		expect(imminentEvent(events, new Date("2026-12-02T13:31:00Z"))).toBeNull();
	});
});

describe("formatting", () => {
	test("prices and changes", () => {
		expect(formatCompactPrice(59602.62, "en-US")).toBe("59.6k");
		expect(formatCompactPrice(3622.5, "en-US")).toBe("3,623");
		expect(formatChange(0.358, "en-US")).toBe("+0.36%");
		expect(formatChange(-0.14, "en-US")).toBe("−0.14%");
		expect(formatChange(0, "en-US")).toBe("0.00%");
	});

	test("sparkline spans the box", () => {
		expect(sparkPoints([1, 3, 2], 10, 4)).toBe("0.0,4.0 5.0,0.0 10.0,2.0");
		expect(sparkPoints([5], 10, 4)).toBe("");
		expect(sparkPoints([2, 2], 10, 4)).toBe("0.0,4.0 10.0,4.0");
	});
});
