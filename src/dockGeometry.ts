import type { RegionRect } from "./windowRegion";

// The expanded content stays mounted while the animated bar shrinks to its
// hidden pill. Use its natural width, not the live hit area or preview padding.
export function dockOverlapSpan(
	viewportWidth: number,
	contentWidth: number,
	horizontalPadding: number,
	scale: number
) {
	const width = Math.round((contentWidth + horizontalPadding) * scale);
	return { x: Math.round((viewportWidth - width) / 2), width };
}

/**
 * The Add App popup's input rectangle in window CSS pixels.
 *
 * The popup enters with `scaleY: 0`, and `getBoundingClientRect()` reports that
 * transformed height, so measuring the popup directly produces a zero-height
 * hit box. The untransformed anchor keeps the open layout height. Width comes
 * from the popup, which is centred inside the full-width anchor. The backend
 * scales this rectangle with the webview DPR, so it is independent of display
 * scaling, Windows text size and resolution.
 */
export function popupInputRect(popup: RegionRect, anchor: RegionRect): RegionRect {
	return {
		x: Math.round(popup.x),
		y: Math.round(anchor.y),
		width: Math.round(popup.width),
		height: Math.round(anchor.height)
	};
}

/**
 * The context menu's input rectangle in window CSS pixels: the menu and its
 * open submenu. The submenu opens beside the menu and grows upward from its
 * row, so on a short menu it reaches above the menu's own box, and its width
 * follows the labels and Bloom zoom. A hidden submenu (`display: none`)
 * measures as an empty box at the origin and adds nothing.
 */
export function menuInputRect(menu: RegionRect, submenu: RegionRect | null): RegionRect {
	const shown = submenu && submenu.width > 0 && submenu.height > 0 ? submenu : menu;
	const left = Math.min(menu.x, shown.x);
	const top = Math.min(menu.y, shown.y);
	const right = Math.max(menu.x + menu.width, shown.x + shown.width);
	const bottom = Math.max(menu.y + menu.height, shown.y + shown.height);
	return {
		x: Math.round(left),
		y: Math.round(top),
		width: Math.round(right - left),
		height: Math.round(bottom - top)
	};
}
