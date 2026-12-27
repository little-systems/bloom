import { describe, expect, test } from "bun:test";
import {
	hasNonFixedBehavior,
	monitorModeOverride,
	normalizeBehaviorMode,
	parseMonitorModes,
	resolveBehaviorMode,
	serializeMonitorModes,
	setMonitorModeOverride
} from "../src/monitors";

describe("per-display behavior modes", () => {
	test("normalizes modes and falls back safely", () => {
		expect(normalizeBehaviorMode("fixed", "smart")).toBe("fixed");
		expect(normalizeBehaviorMode("auto-hide", "fixed")).toBe("smart");
		expect(normalizeBehaviorMode(" PEEK ", "fixed")).toBe("peek");
		expect(normalizeBehaviorMode("bogus", "smart")).toBe("smart");
		expect(normalizeBehaviorMode(undefined, "peek")).toBe("peek");
	});

	test("parses stored overrides and skips invalid entries", () => {
		const parsed = parseMonitorModes(
			JSON.stringify({
				"\\\\.\\DISPLAY1": "fixed",
				"\\\\.\\DISPLAY2": "auto-hide",
				"\\\\.\\DISPLAY3": "bogus",
				"\\\\.\\DISPLAY4": 4,
				"": "peek"
			})
		);
		expect(parsed).toEqual({
			"\\\\.\\DISPLAY1": "fixed",
			"\\\\.\\DISPLAY2": "smart"
		});
		expect(parseMonitorModes("not json")).toEqual({});
		expect(parseMonitorModes("")).toEqual({});
		expect(parseMonitorModes(null)).toEqual({});
	});

	test("resolves case-insensitive overrides over the global default", () => {
		const modes = { "\\\\.\\DISPLAY1": "fixed", "\\\\.\\DISPLAY2": "peek" } as const;
		expect(resolveBehaviorMode("smart", { ...modes }, "\\\\.\\displaysomething")).toBe("smart");
		expect(resolveBehaviorMode("smart", { ...modes }, "\\\\.\\display1")).toBe("fixed");
		expect(resolveBehaviorMode("smart", { ...modes }, "\\\\.\\DISPLAY2")).toBe("peek");
		expect(resolveBehaviorMode("smart", {}, null)).toBe("smart");
		expect(resolveBehaviorMode("smart", {}, null, "peek")).toBe("smart");
		expect(resolveBehaviorMode("bogus", {}, "\\\\.\\DISPLAY1", "fixed")).toBe("fixed");
	});

	test("sets and removes one display override without pruning others", () => {
		const initial = {
			"\\\\.\\DISPLAY1": "fixed",
			"\\\\.\\DISPLAY3": "peek"
		} as const;
		const updated = setMonitorModeOverride({ ...initial }, "\\\\.\\display1", "smart");
		expect(updated).toEqual({
			"\\\\.\\display1": "smart",
			"\\\\.\\DISPLAY3": "peek"
		});
		expect(monitorModeOverride(updated, "\\\\.\\DISPLAY1")).toBe("smart");
		const removed = setMonitorModeOverride(updated, "\\\\.\\DISPLAY1", null);
		expect(removed).toEqual({ "\\\\.\\DISPLAY3": "peek" });
		expect(parseMonitorModes(serializeMonitorModes(updated))).toEqual(updated);
	});

	test("detects whether peek delay is needed from the default or any override", () => {
		expect(hasNonFixedBehavior("fixed", {})).toBe(false);
		expect(hasNonFixedBehavior("fixed", { "\\\\.\\DISPLAY1": "fixed" })).toBe(false);
		expect(hasNonFixedBehavior("fixed", { "\\\\.\\DISPLAY2": "smart" })).toBe(true);
		expect(hasNonFixedBehavior("smart", {})).toBe(true);
		expect(hasNonFixedBehavior("auto-hide", {})).toBe(true);
		expect(hasNonFixedBehavior("fixed", { "\\\\.\\DISPLAY2": "peek" })).toBe(true);
	});
});
