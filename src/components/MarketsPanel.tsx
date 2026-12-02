import { getLocale, t, useTranslation } from "../i18n";
import { useEffect, useMemo, useState } from "react";
import { ChevronLeft, LoaderCircle } from "lucide-react";
import { useMarketData } from "../hooks/useMarketData";
import {
	SESSIONS,
	formatChange,
	formatPrice,
	sessionState,
	sparkPoints,
	upcomingEvents
} from "../markets";
import "./QuickPanel.css";

interface MarketsPanelProps {
	onBack: () => void;
}

const SPARK_W = 64;
const SPARK_H = 18;

export function formatDuration(minutes: number): string {
	const m = Math.max(0, Math.round(minutes));
	if (m < 60) return t("ui.marketsPanel.durationMinutes", { minutes: m });
	const hours = Math.floor(m / 60);
	if (hours < 24) {
		return t("ui.marketsPanel.durationHoursMinutes", { hours, minutes: m % 60 });
	}
	return t("ui.marketsPanel.durationDaysHours", {
		days: Math.floor(hours / 24),
		hours: hours % 24
	});
}

/**
 * Gold, Nasdaq 100 and Bitcoin with today's intraday line, the London and New
 * York sessions, and this week's upcoming high-impact news.
 */
export function MarketsPanel({ onBack }: MarketsPanelProps) {
	useTranslation();
	const locale = getLocale();
	const { quotes, quotesError, events } = useMarketData({ quotes: true, calendar: true });

	// Session countdowns move by the minute.
	const [now, setNow] = useState(() => new Date());
	useEffect(() => {
		const timer = setInterval(() => setNow(new Date()), 30_000);
		return () => clearInterval(timer);
	}, []);

	const eventTime = useMemo(
		() => new Intl.DateTimeFormat(locale, { weekday: "short", hour: "2-digit", minute: "2-digit" }),
		[locale]
	);
	const nextEvents = events ? upcomingEvents(events, now).slice(0, 3) : null;

	const renderQuotes = () => {
		if (quotes === null) {
			return quotesError ? (
				<div className="qp-note">{t("ui.marketsPanel.quotesUnavailable")}</div>
			) : (
				<div className="qp-empty mk-loading">
					<LoaderCircle className="qp-spin" />
				</div>
			);
		}
		return (
			<ul className="qp-list mk-quotes">
				{quotes.map((q) => {
					const trend = q.change_pct > 0 ? "up" : q.change_pct < 0 ? "down" : "flat";
					return (
						<li key={q.symbol} className="mk-quote">
							<span className="mk-ticker">{q.label}</span>
							<svg
								className={`mk-spark ${trend}`}
								width={SPARK_W}
								height={SPARK_H}
								viewBox={`0 0 ${SPARK_W} ${SPARK_H}`}
								aria-hidden="true"
							>
								<polyline points={sparkPoints(q.spark, SPARK_W, SPARK_H)} />
							</svg>
							<span className="mk-price">{formatPrice(q.price, locale)}</span>
							<span className={`mk-change ${trend}`}>{formatChange(q.change_pct, locale)}</span>
						</li>
					);
				})}
			</ul>
		);
	};

	return (
		<div className="qp" onClick={(e) => e.stopPropagation()}>
			<div className="qp-header">
				<button
					className="qp-icon-btn"
					onClick={onBack}
					aria-label={t("ui.marketsPanel.backToControls")}
				>
					<ChevronLeft />
				</button>
				<span className="qp-title">{t("ui.marketsPanel.title")}</span>
			</div>
			<div className="qp-body mk-body">
				{renderQuotes()}

				<div className="mk-sessions">
					{SESSIONS.map((session) => {
						const state = sessionState(session, now);
						return (
							<div key={session.id} className={`mk-session ${state.open ? "open" : ""}`}>
								<span className="mk-session-dot" />
								<span className="mk-session-name">{t(`ui.marketsPanel.${session.id}`)}</span>
								<span className="mk-session-state">
									{state.open
										? t("ui.marketsPanel.closesIn", { time: formatDuration(state.minutesToChange) })
										: t("ui.marketsPanel.opensIn", { time: formatDuration(state.minutesToChange) })}
								</span>
							</div>
						);
					})}
				</div>

				<div className="mk-section-label">{t("ui.marketsPanel.highImpactNews")}</div>
				{nextEvents === null ? null : nextEvents.length === 0 ? (
					<div className="qp-note">{t("ui.marketsPanel.noNews")}</div>
				) : (
					<ul className="mk-events">
						{nextEvents.map((event) => {
							const at = new Date(event.date);
							const minutes = (at.getTime() - now.getTime()) / 60_000;
							return (
								<li key={`${event.date}-${event.title}`} className="mk-event">
									<span className="mk-event-currency">{event.country}</span>
									<span className="mk-event-title" title={event.title}>
										{event.title}
									</span>
									<span className="mk-event-when">
										{minutes > 0 && minutes < 24 * 60
											? t("ui.marketsPanel.inTime", { time: formatDuration(minutes) })
											: eventTime.format(at)}
									</span>
								</li>
							);
						})}
					</ul>
				)}
			</div>
		</div>
	);
}
