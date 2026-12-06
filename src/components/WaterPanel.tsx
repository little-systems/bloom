import { getLocale, t, useTranslation } from "../i18n";
import { useMemo } from "react";
import { Droplet, Minus, Plus } from "lucide-react";
import { dayKey, formatLiters, lastDays, type WaterLog } from "../wellness";
import type { WaterSettings } from "../hooks/useWellness";
import "./QuickPanel.css";

const RING = 44;
const STROKE = 6;
const RADIUS = (RING - STROKE) / 2;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;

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

	const week = useMemo(() => {
		const days = lastDays(log, new Date(), 7);
		const top = Math.max(goalMl, ...days.map((d) => d.ml));
		const weekday = new Intl.DateTimeFormat(locale, { weekday: "narrow" });
		return days.map((d) => ({
			...d,
			height: Math.max(3, Math.round((d.ml / top) * 26)),
			label: weekday.format(d.date),
			met: d.ml >= goalMl
		}));
		// `log` changes with every glass; the day itself is read fresh each render.
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [log, goalMl, locale, dayKey(new Date())]);

	return (
		<div className="qp" onClick={(e) => e.stopPropagation()}>
			<div className="qp-header">
				<span className="qp-row-icon bh-title-icon">
					<Droplet />
				</span>
				<span className="qp-title">{t("ui.waterPanel.title")}</span>
			</div>
			<div className="qp-body wt-body">
				<div className="wt-main">
					<div
						className="wt-ring"
						role="img"
						aria-label={t("ui.waterPanel.progress", {
							drunk: formatLiters(todayMl, locale),
							goal: formatLiters(goalMl, locale)
						})}
					>
						<svg width={RING} height={RING} viewBox={`0 0 ${RING} ${RING}`}>
							<circle className="wt-ring-track" cx={RING / 2} cy={RING / 2} r={RADIUS} />
							<circle
								className={`wt-ring-fill ${reached ? "reached" : ""}`}
								cx={RING / 2}
								cy={RING / 2}
								r={RADIUS}
								strokeDasharray={CIRCUMFERENCE}
								strokeDashoffset={CIRCUMFERENCE * (1 - progress)}
							/>
						</svg>
						<Droplet className="wt-ring-icon" />
					</div>
					<div className="wt-amounts">
						<span className="wt-drunk">{formatLiters(todayMl, locale)}</span>
						<span className="wt-goal">
							{reached
								? t("ui.waterPanel.goalReached")
								: t("ui.waterPanel.ofGoal", { goal: formatLiters(goalMl, locale) })}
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
					<Plus />
					{t("ui.waterPanel.addGlass", { ml: glassMl })}
				</button>

				<div className="wt-week" aria-label={t("ui.waterPanel.lastDays")}>
					{week.map((day) => (
						<div
							key={day.key}
							className="wt-day"
							title={`${day.key}: ${formatLiters(day.ml, locale)}`}
						>
							<span className={`wt-bar ${day.met ? "met" : ""}`} style={{ height: day.height }} />
							<span className="wt-day-label">{day.label}</span>
						</div>
					))}
				</div>
			</div>
		</div>
	);
}
