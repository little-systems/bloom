import { Monitor, X } from "lucide-react";
import { t, useTranslation } from "../i18n";
import { useMonitors } from "../hooks/useMonitors";
import {
	displayLabel,
	displayMeta,
	monitorDisplayNumberFromId,
	monitorModeOverride,
	normalizeBehaviorMode,
	sameMonitorId,
	type BehaviorMode,
	type MonitorModeOverrides
} from "../monitors";
import { SettingRow } from "./SettingRow";
import { SettingsSelect } from "./SettingsSelect";

interface PerMonitorBehaviorProps {
	kind: "notch" | "dock";
	defaultMode: string;
	overrides: MonitorModeOverrides;
	onChange: (monitorId: string, mode: BehaviorMode | null) => void;
	onReset: () => void;
}

export function behaviorModeLabel(mode: BehaviorMode): string {
	switch (mode) {
		case "fixed":
			return t("common.behavior.fixed");
		case "smart":
			return t("common.behavior.smart");
		case "peek":
			return t("common.behavior.peek");
	}
}

/** Per-display behavior overrides shared by the notch and dock tabs. */
export function PerMonitorBehavior({
	kind,
	defaultMode,
	overrides,
	onChange,
	onReset
}: PerMonitorBehaviorProps) {
	useTranslation();
	const monitors = useMonitors();
	const fallback: BehaviorMode = kind === "dock" ? "smart" : "fixed";
	const normalizedDefault = normalizeBehaviorMode(defaultMode, fallback);
	const overrideEntries = Object.entries(overrides);
	const hasOverrides = overrideEntries.length > 0;
	const disconnected = overrideEntries.filter(
		([id]) => !monitors.some((monitor) => sameMonitorId(monitor.id, id))
	);

	if (monitors.length <= 1 && !hasOverrides) return null;

	return (
		<>
			<SettingRow
				previewId={`${kind}-per-display-behavior`}
				icon={Monitor}
				label={t("settings.behavior.perDisplayTitle")}
				desc={
					kind === "dock"
						? t("settings.behavior.dockPerDisplayDesc")
						: t("settings.behavior.notchPerDisplayDesc")
				}
				divider={false}
			>
				{hasOverrides && (
					<button
						type="button"
						className="settings-ghost-button"
						onClick={onReset}
					>
						{t("settings.behavior.reset")}
					</button>
				)}
			</SettingRow>
			<div className="display-selection-panel behavior-overrides-panel">
				{monitors.length > 0 && (
					<div className="behavior-override-list">
						{monitors.map((monitor) => {
							const label = displayLabel(monitor, t);
							const override = monitorModeOverride(overrides, monitor.id);
							const options = [
								{
									value: "default",
									label: t("settings.behavior.useDefault", {
										mode: behaviorModeLabel(normalizedDefault)
									})
								},
								{ value: "fixed", label: t("common.behavior.fixed") },
								{ value: "smart", label: t("common.behavior.smart") },
								{ value: "peek", label: t("common.behavior.peek") }
							];
							return (
								<div key={monitor.id} className="behavior-override-row">
									<span className="monitor-card-icon" aria-hidden="true">
										<Monitor size={17} strokeWidth={1.6} />
									</span>
									<span className="monitor-card-info">
										<span className="monitor-card-title">
											<span>{label}</span>
											{monitor.is_primary && (
												<span className="monitor-badge">
													{t("settings.displays.primaryBadge")}
												</span>
											)}
											{override && (
												<span className="monitor-badge">
													{t("settings.behavior.customBadge")}
												</span>
											)}
										</span>
										<span className="monitor-card-meta">{displayMeta(monitor)}</span>
									</span>
									<SettingsSelect
										value={override ?? "default"}
										ariaLabel={t("settings.behavior.behaviorFor", { display: label })}
										options={options}
										onChange={(value) =>
											onChange(
												monitor.id,
												value === "default" ? null : (value as BehaviorMode)
											)
										}
									/>
								</div>
							);
						})}
					</div>
				)}

				{disconnected.length > 0 && (
					<div className="monitor-disconnected">
						<span className="monitor-disconnected-label">
							{t("settings.behavior.disconnected")}
						</span>
						<div className="monitor-disconnected-list">
							{disconnected.map(([id, mode]) => {
								const number = monitorDisplayNumberFromId(id);
								const label =
									number !== null
										? t("settings.displays.displayName", { number })
										: id;
								return (
									<button
										key={id}
										type="button"
										className="monitor-disconnected-chip"
										title={t("settings.behavior.removeOverride")}
										aria-label={t("settings.behavior.removeOverrideFor", {
											display: label
										})}
										onClick={() => onChange(id, null)}
									>
										<span>{label}</span>
										<span className="monitor-disconnected-state">
											{behaviorModeLabel(normalizeBehaviorMode(mode, fallback))}
										</span>
										<X size={11} strokeWidth={2.2} aria-hidden="true" />
									</button>
								);
							})}
						</div>
						<span className="setting-desc">
							{t("settings.behavior.disconnectedHint")}
						</span>
					</div>
				)}
			</div>
			<div className="setting-divider" />
		</>
	);
}
