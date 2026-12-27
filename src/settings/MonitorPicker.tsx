import { Check, Info, Monitor, X } from "lucide-react";
import { t, useTranslation } from "../i18n";
import { useMonitors } from "../hooks/useMonitors";
import {
	asMonitorSelectionMode,
	displayLabel,
	displayMeta,
	monitorDisplayNumberFromId,
	sameMonitorId,
	type MonitorSelectionMode
} from "../monitors";
import { SettingRow } from "./SettingRow";
import { SettingsSelect } from "./SettingsSelect";

interface MonitorPickerProps {
	mode: MonitorSelectionMode;
	selectedIds: string[];
	description: string;
	onModeChange: (mode: MonitorSelectionMode) => void;
	onToggleId: (id: string) => void;
}

/** Shared display selection control used by the Notch and Dock tabs. */
export function MonitorPicker({
	mode,
	selectedIds,
	description,
	onModeChange,
	onToggleId
}: MonitorPickerProps) {
	useTranslation();
	const monitors = useMonitors();
	const primary = monitors.find((monitor) => monitor.is_primary) ?? monitors[0];
	const connectedSelected = monitors.filter((monitor) =>
		selectedIds.some((id) => sameMonitorId(id, monitor.id))
	);
	// The backend falls back to the primary display when "Selected Displays"
	// has no connected selection. Surface that effective fallback in the UI.
	const fallbackToPrimary = mode === "selected" && connectedSelected.length === 0;
	const disconnectedIds = selectedIds.filter(
		(id) => !monitors.some((monitor) => sameMonitorId(monitor.id, id))
	);

	const modeOptions = [
		{ value: "all", label: t("settings.displays.allDisplays") },
		{ value: "primary", label: t("settings.displays.primaryDisplay") },
		{ value: "selected", label: t("settings.displays.selectedDisplays") }
	];

	return (
		<>
			<SettingRow
				previewId="display-selection"
				icon={Monitor}
				label={t("settings.displays.showOn")}
				desc={description}
				divider={mode !== "selected"}
			>
				<SettingsSelect
					value={mode}
					options={modeOptions}
					onChange={(value) => onModeChange(asMonitorSelectionMode(value))}
					ariaLabel={t("settings.displays.showOn")}
				/>
			</SettingRow>
			{mode === "selected" && (
				<>
					<div data-preview-id="display-selection" className="display-selection-panel">
						<div className="display-selection-heading">
							<span className="display-selection-title">
								{t("settings.displays.selectedDisplays")}
							</span>
							<span className="setting-desc">{t("settings.displays.selectedHint")}</span>
						</div>

						{monitors.length === 0 ? (
							<div className="monitor-empty">{t("settings.displays.noDisplays")}</div>
						) : (
							<div className="monitor-picker-grid">
								{monitors.map((monitor) => {
									const selected = selectedIds.some((id) =>
										sameMonitorId(id, monitor.id)
									);
									const isFallback = fallbackToPrimary && monitor.is_primary;
									return (
										<button
											key={monitor.id}
											type="button"
											className={`monitor-card${selected ? " selected" : ""}${
												isFallback ? " fallback" : ""
											}`}
											aria-pressed={selected}
											onClick={() => onToggleId(monitor.id)}
										>
											<span className="monitor-card-icon" aria-hidden="true">
												<Monitor size={17} strokeWidth={1.6} />
											</span>
											<span className="monitor-card-info">
												<span className="monitor-card-title">
													<span>{displayLabel(monitor, t)}</span>
													{monitor.is_primary && (
														<span className="monitor-badge">
															{t("settings.displays.primaryBadge")}
														</span>
													)}
													{isFallback && (
														<span className="monitor-badge fallback">
															{t("settings.displays.fallbackBadge")}
														</span>
													)}
												</span>
												<span className="monitor-card-meta">
													{displayMeta(monitor)}
												</span>
											</span>
											<span
												className={`monitor-check${selected ? " checked" : ""}`}
												aria-hidden="true"
											>
												{selected && (
													<Check size={12} strokeWidth={2.8} />
												)}
											</span>
										</button>
									);
								})}
							</div>
						)}

						{fallbackToPrimary && primary && (
							<div className="monitor-fallback-note" role="status">
								<Info size={14} strokeWidth={1.8} aria-hidden="true" />
								<span>
									{t("settings.displays.fallbackNotice", {
										display: displayLabel(primary, t)
									})}
								</span>
							</div>
						)}

						{disconnectedIds.length > 0 && (
							<div className="monitor-disconnected">
								<span className="monitor-disconnected-label">
									{t("settings.displays.disconnectedSaved")}
								</span>
								<div className="monitor-disconnected-list">
									{disconnectedIds.map((id) => {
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
												title={t("settings.displays.removeDisconnected")}
												onClick={() => onToggleId(id)}
											>
												<span>{label}</span>
												<span className="monitor-disconnected-state">
													{t("settings.displays.disconnected")}
												</span>
												<X size={11} strokeWidth={2.2} aria-hidden="true" />
											</button>
										);
									})}
								</div>
								<span className="setting-desc">
									{t("settings.displays.disconnectedHint")}
								</span>
							</div>
						)}
					</div>
					<div className="setting-divider" />
				</>
			)}
		</>
	);
}
