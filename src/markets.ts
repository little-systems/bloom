// Market data shared by the markets panel and status widget. Quotes and the
// calendar come from the backend (src-tauri/src/markets.rs); session times are
// computed here from each exchange's own time zone, so DST is handled by Intl.

export interface Quote {
	symbol: string;
	/** Market ticker (XAUUSD, NAS100, BTC): an identifier, not translatable. */
	label: string;
	price: number;
	change_pct: number;
	spark: number[];
}

export interface EconEvent {
	title: string;
	/** Currency code the event moves (USD, EUR...). */
	country: string;
	/** RFC 3339 with offset. */
	date: string;
}

export type SessionId = "london" | "newYork";

interface SessionDef {
	id: SessionId;
	timeZone: string;
	/** Minutes after local midnight, Monday to Friday. */
	open: number;
	close: number;
}

// London: forex session hours. New York: Nasdaq cash session, the hours that
// move NAS100.
export const SESSIONS: SessionDef[] = [
	{ id: "london", timeZone: "Europe/London", open: 8 * 60, close: 16 * 60 + 30 },
	{ id: "newYork", timeZone: "America/New_York", open: 9 * 60 + 30, close: 16 * 60 }
];

const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const WEEK = 7 * 24 * 60;

/** Minutes since Monday 00:00 in `timeZone` at `now`. */
export function minuteOfWeek(now: Date, timeZone: string): number {
	const parts = new Intl.DateTimeFormat("en-US", {
		timeZone,
		weekday: "short",
		hour: "2-digit",
		minute: "2-digit",
		hourCycle: "h23"
	}).formatToParts(now);
	const get = (type: string) => parts.find((p) => p.type === type)?.value ?? "";
	const day = WEEKDAYS.indexOf(get("weekday"));
	return day * 24 * 60 + Number(get("hour")) * 60 + Number(get("minute"));
}

export interface SessionState {
	id: SessionId;
	open: boolean;
	/** Minutes until it closes (when open) or next opens (when closed). */
	minutesToChange: number;
}

export function sessionState(session: SessionDef, now: Date): SessionState {
	const minute = minuteOfWeek(now, session.timeZone);
	for (let day = 0; day < 5; day++) {
		const open = day * 24 * 60 + session.open;
		const close = day * 24 * 60 + session.close;
		if (minute >= open && minute < close) {
			return { id: session.id, open: true, minutesToChange: close - minute };
		}
	}
	// Next opening: the first weekday open after now, wrapping to Monday.
	const next = [0, 1, 2, 3, 4]
		.map((day) => day * 24 * 60 + session.open)
		.find((open) => open > minute);
	const minutesToChange = next !== undefined ? next - minute : WEEK - minute + session.open;
	return { id: session.id, open: false, minutesToChange };
}

/** High-impact events still ahead (or started within the last `graceMin`). */
export function upcomingEvents(events: EconEvent[], now: Date, graceMin = 5): EconEvent[] {
	const from = now.getTime() - graceMin * 60_000;
	return events
		.filter((event) => {
			const at = Date.parse(event.date);
			return Number.isFinite(at) && at >= from;
		})
		.sort((a, b) => Date.parse(a.date) - Date.parse(b.date));
}

/** The event to warn about: the first one starting within `leadMin` minutes. */
export function imminentEvent(events: EconEvent[], now: Date, leadMin = 15): EconEvent | null {
	const t = now.getTime();
	return (
		upcomingEvents(events, now, 0).find((event) => {
			const at = Date.parse(event.date);
			return at > t && at - t <= leadMin * 60_000;
		}) ?? null
	);
}

/** Price with sensible precision for each market's magnitude. */
export function formatPrice(price: number, locale?: string): string {
	const digits = price >= 1000 ? 0 : price >= 10 ? 2 : 4;
	return price.toLocaleString(locale, {
		minimumFractionDigits: digits,
		maximumFractionDigits: digits
	});
}

/** Compact price for the status pill: 59.6k, 27.5k, 3,622. */
export function formatCompactPrice(price: number, locale?: string): string {
	if (price >= 10_000) {
		return `${(price / 1000).toLocaleString(locale, { maximumFractionDigits: 1 })}k`;
	}
	return formatPrice(price, locale);
}

export function formatChange(changePct: number, locale?: string): string {
	const sign = changePct > 0 ? "+" : changePct < 0 ? "−" : "";
	return `${sign}${Math.abs(changePct).toLocaleString(locale, {
		minimumFractionDigits: 2,
		maximumFractionDigits: 2
	})}%`;
}

/** SVG polyline points for a sparkline in a `width` x `height` box. */
export function sparkPoints(values: number[], width: number, height: number): string {
	if (values.length < 2) return "";
	const min = Math.min(...values);
	const max = Math.max(...values);
	const range = max - min || 1;
	return values
		.map((v, i) => {
			const x = (i / (values.length - 1)) * width;
			const y = height - ((v - min) / range) * height;
			return `${x.toFixed(1)},${y.toFixed(1)}`;
		})
		.join(" ");
}
