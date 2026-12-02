import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { EconEvent, Quote } from "../markets";

const QUOTES_INTERVAL_MS = 30_000;
// The calendar source asks clients not to poll often; the backend also caches
// it for an hour, so this mostly re-reads that cache.
const CALENDAR_INTERVAL_MS = 15 * 60_000;

interface Options {
	quotes: boolean;
	calendar: boolean;
}

/**
 * Quotes and the high-impact calendar, polled only while something needs
 * them. Every window and component shares the backend's cache, so several
 * consumers don't multiply requests.
 */
export function useMarketData({ quotes: wantQuotes, calendar: wantCalendar }: Options) {
	const [quotes, setQuotes] = useState<Quote[] | null>(null);
	const [quotesError, setQuotesError] = useState(false);
	const [events, setEvents] = useState<EconEvent[] | null>(null);

	useEffect(() => {
		if (!wantQuotes) return;
		let cancelled = false;
		const load = () =>
			invoke<Quote[]>("get_market_quotes")
				.then((data) => {
					if (cancelled) return;
					setQuotes(data);
					setQuotesError(false);
				})
				.catch((e) => {
					console.warn("[markets] quotes:", e);
					if (!cancelled) setQuotesError(true);
				});
		void load();
		const timer = setInterval(load, QUOTES_INTERVAL_MS);
		return () => {
			cancelled = true;
			clearInterval(timer);
		};
	}, [wantQuotes]);

	useEffect(() => {
		if (!wantCalendar) return;
		let cancelled = false;
		const load = () =>
			invoke<EconEvent[]>("get_economic_calendar")
				.then((data) => {
					if (!cancelled) setEvents(data);
				})
				.catch((e) => console.warn("[markets] calendar:", e));
		void load();
		const timer = setInterval(load, CALENDAR_INTERVAL_MS);
		return () => {
			cancelled = true;
			clearInterval(timer);
		};
	}, [wantCalendar]);

	return { quotes, quotesError, events };
}
