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
