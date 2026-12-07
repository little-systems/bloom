import { expect, test } from "bun:test";
import { dockOverlapSpan, menuInputRect, popupInputRect } from "../src/dockGeometry";

test("smart overlap follows natural content, independently of pill and preview animation", () => {
	// At 150% Bloom scale the same small window still intersects the expanded
	// bar while the live hit area shrinks to a 34px pill. Preview padding is
	// never an input to the overlap measurement.
	const expanded = dockOverlapSpan(1920, 624, 16, 1.5);
	expect(expanded).toEqual({ x: 480, width: 960 });
	const reaches = (x: number, width: number) => x < 620 && x + width > 12;
	expect(reaches(expanded.x, expanded.width)).toBe(true);
	expect(reaches(935, 50)).toBe(false);
	// Pin changes and scale/display changes update the footprint even hidden.
	expect(dockOverlapSpan(1920, 800, 16, 1.5)).toEqual({ x: 348, width: 1224 });
	expect(dockOverlapSpan(2560, 624, 16, 1)).toEqual({ x: 960, width: 640 });
});

test("Add App popup uses the untransformed anchor while it is collapsed", () => {
	// scaleY: 0 makes the popup's own box zero-height. The anchor keeps the
	// open 440 CSS px height, so typing and scrolling work from the first frame.
	const collapsed = { x: 780, y: 800, width: 360, height: 0 };
	const anchor = { x: 0, y: 360, width: 1920, height: 440 };
	expect(popupInputRect(collapsed, anchor)).toEqual({
		x: 780,
		y: 360,
		width: 360,
		height: 440
	});
});

test("Add App popup follows Bloom zoom and high-resolution layouts", () => {
	// 150% Bloom scale: 540x660 CSS px, anchored above the 150% dock.
	expect(
		popupInputRect(
			{ x: 540, y: 600, width: 540, height: 0 },
			{ x: 0, y: 60, width: 2560, height: 660 }
		)
	).toEqual({ x: 540, y: 60, width: 540, height: 660 });

	// 4K viewport with a centred 360 CSS px popup. The backend applies the
	// webview DPR, so this geometry is unchanged by resolution or text size.
	expect(
		popupInputRect(
			{ x: 1740, y: 2000, width: 360, height: 0 },
			{ x: 0, y: 1560, width: 3840, height: 440 }
		)
	).toEqual({ x: 1740, y: 1560, width: 360, height: 440 });

	// Fractional CSS pixels round the same way as the existing dock geometry.
	expect(
		popupInputRect(
			{ x: 10.4, y: 20.6, width: 360.2, height: 0.4 },
			{ x: 0, y: 100.6, width: 1920, height: 440.4 }
		)
	).toEqual({ x: 10, y: 101, width: 360, height: 440 });
});

test("context menu input covers the open submenu", () => {
	// An unpinned app's menu is short: the submenu grows upward from the
	// Bloom Options row, so its top item reaches above the menu's own box.
	const menu = { x: 1000, y: 600, width: 180, height: 192 };
	expect(menuInputRect(menu, { x: 1173, y: 566, width: 154, height: 151 })).toEqual({
		x: 1000,
		y: 566,
		width: 327,
		height: 226
	});

	// At 150% Bloom zoom the submenu reaches past a fixed 160 CSS px allowance.
	expect(
		menuInputRect(
			{ x: 900, y: 500, width: 270, height: 288 },
			{ x: 1159.5, y: 449.75, width: 231, height: 226.5 }
		)
	).toEqual({ x: 900, y: 450, width: 491, height: 338 });

	// A closed or hidden submenu leaves the menu's own box.
	expect(menuInputRect(menu, null)).toEqual(menu);
	expect(menuInputRect(menu, { x: 0, y: 0, width: 0, height: 0 })).toEqual(menu);
});
