import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { motion, useIsPresent, useReducedMotion } from "framer-motion";
import {
	agentActivityWidth,
	AGENT_NAMES,
	formatAgentElapsed,
	type Agent,
	type AgentAlert as Alert,
	type AgentSessionItem
} from "../agentAlerts";
import { t, tCount, useTranslation } from "../i18n";
import "./AgentAlert.css";

// Fixed asset paths: logo URLs are never built from an agent value, which can
// come from page input such as the Settings preview picker.
const AGENT_LOGOS: Record<Agent, { dark: string; light?: string }> = {
	claude: { dark: "/agents/claude.svg" },
	codex: { dark: "/agents/codex.svg", light: "/agents/codex-light.svg" },
	opencode: { dark: "/agents/opencode.svg", light: "/agents/opencode-light.svg" }
};

export function AgentLogo({ agent }: { agent: Agent }) {
	const logo = Object.prototype.hasOwnProperty.call(AGENT_LOGOS, agent) ? AGENT_LOGOS[agent] : null;
	if (!logo) return null;
	return (
		<span className={`agent-logo agent-${agent}`} aria-hidden="true">
			<img className="agent-logo-dark" src={logo.dark} alt="" draggable={false} />
			{logo.light && (
				<img className="agent-logo-light" src={logo.light} alt="" draggable={false} />
			)}
		</span>
	);
}

function statusLabel(session: Alert): string {
	if (session.kind === "working")
		return t(
			`agentActivity.${session.activity === "checking" ? "working" : (session.activity ?? "thinking")}`
		);
	return t(`agentActivity.${session.kind}`);
}

function Elapsed({ started, ended }: { started: number; ended?: number }) {
	const [now, setNow] = useState(Date.now);
	useEffect(() => {
		if (ended !== undefined) return;
		setNow(Date.now());
		const timer = setInterval(() => setNow(Date.now()), 1000);
		return () => clearInterval(timer);
	}, [started, ended]);
	return (
		<span className="agent-elapsed" aria-hidden="true">
			{formatAgentElapsed(started, ended ?? now)}
		</span>
	);
}

export function AgentAlert({
	alert,
	sessions,
	expanded = false,
	onToggle,
	onFocus,
	onWidthChange
}: {
	alert: Alert & { started?: number; received?: number };
	sessions?: AgentSessionItem[];
	expanded?: boolean;
	onToggle?: () => void;
	onFocus?: (session: AgentSessionItem) => void;
	onWidthChange?: (width: number) => void;
}) {
	useTranslation();
	const isPresent = useIsPresent();
	const containerRef = useRef<HTMLDivElement>(null);
	const sessionList = sessions ?? [
		{
			agent: alert.agent,
			session: alert.session,
			project: alert.project,
			kind: alert.kind,
			activity: alert.activity,
			started: alert.started ?? Date.now(),
			received: alert.received ?? Date.now(),
			unread: false
		}
	];
	const count = sessionList.length;
	useLayoutEffect(() => {
		const container = containerRef.current;
		if (!container || !onWidthChange) return;
		const control = container.querySelector<HTMLElement>(".agent-session-toggle");
		const status = container.querySelector<HTMLElement>(".agent-activity-status");
		const elapsed = container.querySelector<HTMLElement>(".agent-elapsed");
		if (!control || !status || !elapsed) return;
		const measure = () =>
			onWidthChange(
				agentActivityWidth(control.offsetWidth, status.scrollWidth, elapsed.offsetWidth)
			);
		const observer = new ResizeObserver(measure);
		for (const element of [control, status, elapsed]) observer.observe(element);
		measure();
		return () => observer.disconnect();
	}, [onWidthChange, alert.kind, alert.activity, count, expanded]);
	const reducedMotion = useReducedMotion();
	const [fallbackStart] = useState(Date.now);
	const working = alert.kind === "working";
	const label = statusLabel(alert);
	const description = t("agentActivity.description", {
		agent: AGENT_NAMES[alert.agent],
		project: alert.project,
		status: label
	});
	const toggleLabel = expanded
		? t("agentActivity.hideSessions")
		: tCount("agentActivity.showSessions", count);
	const control = (
		<>
			<span className={`agent-logo-wrap${working ? " is-working" : ""}`}>
				<AgentLogo agent={alert.agent} />
			</span>
			{count > 1 && !expanded && (
				<span className="agent-session-count" aria-hidden="true">
					{count}
				</span>
			)}
		</>
	);
	return (
		<motion.div
			ref={containerRef}
			className={`agent-alert kind-${alert.kind}`}
			data-activity={working ? (alert.activity ?? "thinking") : undefined}
			style={{ pointerEvents: isPresent ? "auto" : "none" }}
			initial={{ opacity: 0 }}
			animate={{ opacity: 1 }}
			exit={{ opacity: 0 }}
			transition={{ duration: reducedMotion ? 0 : 0.15 }}
		>
			<div className="agent-compact">
				<div className="agent-compact-left">
					{onToggle ? (
						<button
							type="button"
							className="agent-session-toggle"
							aria-expanded={expanded}
							aria-label={toggleLabel}
							title={toggleLabel}
							onClick={(event) => {
								event.stopPropagation();
								onToggle();
							}}
						>
							{control}
						</button>
					) : (
						<span className="agent-session-toggle is-static" aria-hidden="true">
							{control}
						</span>
					)}
					<span
						className="agent-activity-status"
						role="status"
						aria-live="polite"
						aria-label={description}
					>
						{label}
					</span>
				</div>
				<Elapsed
					started={alert.started ?? fallbackStart}
					ended={working ? undefined : (alert.received ?? fallbackStart)}
				/>
			</div>
			{expanded && count > 0 && (
				<div
					className="agent-sessions"
					role="group"
					aria-label={t("agentActivity.sessions")}
					onClick={(event) => event.stopPropagation()}
					onWheel={(event) => event.stopPropagation()}
				>
					<div className="agent-sessions-list">
						{sessionList.map((session) => {
							const focused =
								session.agent === alert.agent && session.session === alert.session;
							return (
								<button
									key={`${session.agent}:${session.session}`}
									type="button"
									aria-current={focused ? "true" : undefined}
									className={`agent-session-row kind-${session.kind}${session.unread ? " is-unread" : ""}${session.ended ? " is-ended" : ""}`}
									onClick={(event) => {
										event.stopPropagation();
										onFocus?.(session);
									}}
								>
									<span className="agent-session-logo">
										<AgentLogo agent={session.agent} />
									</span>
									<span className="agent-session-main">
										<span className="agent-session-project">{session.project}</span>
										<span className="agent-session-agent">
											{AGENT_NAMES[session.agent]}
										</span>
									</span>
									<span className={`agent-session-status kind-${session.kind}`}>
										{statusLabel(session)}
									</span>
									<Elapsed
										started={session.started}
										ended={session.kind === "working" ? undefined : session.received}
									/>
								</button>
							);
						})}
					</div>
				</div>
			)}
		</motion.div>
	);
}
