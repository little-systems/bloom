import { getLocale, t, useTranslation } from "../i18n";
import { useMemo } from "react";
import { Droplet, Minus, Plus } from "lucide-react";
import { dayKey, formatLiters, lastDays, type WaterLog } from "../wellness";
import type { WaterSettings } from "../hooks/useWellness";
import "./QuickPanel.css";

const RING = 62;
const STROKE = 7;
const RADIUS = (RING - STROKE) / 2;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;
// Height of the tallest bar in the week chart, in px.
const CHART_HEIGHT = 34;

interface WaterPanelProps {
	log: WaterLog;
	todayMl: number;
	settings: WaterSettings;
	onAdd: (ml: number) => void;
}

/** Today's water against the goal, a one-tap glass button and the last week. */
export function WaterPanel({ log, todayMl, settings, onAdd }: WaterPanelProps) {
	useTranslation();
	const locale = getLocale();
	const { glassMl, goalMl } = settings;
	const progress = Math.min(1, todayMl / goalMl);
	const reached = todayMl >= goalMl;
	const percent = Math.round(progress * 100);
	const todayKey = dayKey(new Date());

	const week = useMemo(() => {
		const days = lastDays(log, new Date(), 7);
		const top = Math.max(goalMl, ...days.map((d) => d.ml));
		const weekday = new Intl.DateTimeFormat(locale, { weekday: "short" });
		return {
			// Where the goal sits on the chart, as a share of its height.
			goalLine: (goalMl / top) * CHART_HEIGHT,
			days: days.map((d) => ({
				...d,
				height: d.ml === 0 ? 2 : Math.max(4, Math.round((d.ml / top) * CHART_HEIGHT)),
				label: weekday.format(d.date).replace(".", "").slice(0, 3),
				met: d.ml >= goalMl,
				today: d.key === todayKey
			}))
		};
	}, [log, goalMl, locale, todayKey]);

	return (
		<div className="qp wt" onClick={(e) => e.stopPropagation()}>
			<div className="qp-header">
				<span className="qp-row-icon bh-title-icon wt-title-icon">
					<Droplet />
				</span>
				<span className="qp-title">{t("ui.waterPanel.title")}</span>
				<span className={`wt-chip ${reached ? "reached" : ""}`}>{percent}%</span>
			</div>
			<div className="qp-body wt-body">
				<div className="wt-hero">
					<div
						className="wt-ring"
						role="img"
						aria-label={t("ui.waterPanel.progress", {
							drunk: formatLiters(todayMl, locale),
							goal: formatLiters(goalMl, locale)
						})}
					>
						<svg className="wt-ring-svg" width={RING} height={RING} viewBox={`0 0 ${RING} ${RING}`}>
							<defs>
								<linearGradient id="wt-grad" x1="0" y1="0" x2="1" y2="1">
									<stop offset="0%" stopColor="#64d2ff" />
									<stop offset="100%" stopColor="#0a84ff" />
								</linearGradient>
								<linearGradient id="wt-grad-done" x1="0" y1="0" x2="1" y2="1">
									<stop offset="0%" stopColor="#63e68a" />
									<stop offset="100%" stopColor="#30d158" />
								</linearGradient>
							</defs>
							<circle className="wt-ring-track" cx={RING / 2} cy={RING / 2} r={RADIUS} />
							<circle
								className="wt-ring-fill"
								cx={RING / 2}
								cy={RING / 2}
								r={RADIUS}
								stroke={reached ? "url(#wt-grad-done)" : "url(#wt-grad)"}
								strokeDasharray={CIRCUMFERENCE}
								strokeDashoffset={CIRCUMFERENCE * (1 - progress)}
							/>
						</svg>
						<Droplet className={`wt-ring-icon ${reached ? "reached" : ""}`} />
					</div>

					<div className="wt-amounts">
						<span className="wt-drunk">{formatLiters(todayMl, locale)}</span>
						<span className={`wt-goal ${reached ? "reached" : ""}`}>
							{reached
								? t("ui.waterPanel.goalReached")
								: t("ui.waterPanel.remaining", {
										amount: formatLiters(goalMl - todayMl, locale),
										goal: formatLiters(goalMl, locale)
									})}
						</span>
					</div>

					<button
						className="wt-undo"
						title={t("ui.waterPanel.undo", { ml: glassMl })}
						aria-label={t("ui.waterPanel.undo", { ml: glassMl })}
						disabled={todayMl <= 0}
						onClick={() => onAdd(-glassMl)}
					>
						<Minus />
					</button>
				</div>

				<button className="wt-add" onClick={() => onAdd(glassMl)}>
					<span className="wt-add-icon">
						<Plus />
					</span>
					{t("ui.waterPanel.addGlass", { ml: glassMl })}
				</button>

				<div className="wt-week" role="img" aria-label={t("ui.waterPanel.lastDays")}>
					<span className="wt-goal-line" style={{ bottom: 14 + week.goalLine }} />
					{week.days.map((day) => (
						<div
							key={day.key}
							className={`wt-day ${day.today ? "today" : ""}`}
							title={`${day.key}: ${formatLiters(day.ml, locale)}`}
						>
							<span className="wt-bar-slot">
								<span className={`wt-bar ${day.met ? "met" : ""}`} style={{ height: day.height }} />
							</span>
							<span className="wt-day-label">{day.label}</span>
						</div>
					))}
				</div>
			</div>
		</div>
	);
}
