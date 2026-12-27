import { Monitor } from "lucide-react";
import { t, useTranslation } from "../i18n";
import { useMonitors } from "../hooks/useMonitors";
import {
	asMonitorSelectionMode,
	displayMeta,
	sameMonitorId,
	type MonitorSelectionMode
} from "../monitors";
import { SettingRow } from "./SettingRow";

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

	return (
		<>
			<SettingRow
				previewId="display-selection"
				icon={Monitor}
				label={t("settings.displays.showOn")}
				desc={description}
				divider={mode !== "selected"}
			>
				<select
					className="settings-select"
					value={mode}
					onChange={(event) => onModeChange(asMonitorSelectionMode(event.target.value))}
				>
					<option value="all">{t("settings.displays.allDisplays")}</option>
					<option value="primary">{t("settings.displays.primaryDisplay")}</option>
					<option value="selected">{t("settings.displays.selectedDisplays")}</option>
				</select>
			</SettingRow>
			{mode === "selected" && (
				<div
					data-preview-id="display-selection"
					className="setting-item"
					style={{ flexDirection: "column", alignItems: "flex-start", gap: "10px" }}
				>
					<div
						style={{
							display: "flex",
							gap: "8px",
							flexWrap: "wrap",
							paddingLeft: "40px"
						}}
					>
						{monitors.length === 0 && (
							<span className="setting-desc">{t("settings.displays.noDisplays")}</span>
						)}
						{monitors.map((monitor) => {
							const active = selectedIds.some((id) => sameMonitorId(id, monitor.id));
							return (
								<button
									key={monitor.id}
									type="button"
									className={`folder-chip ${active ? "active" : ""}`}
									onClick={() => onToggleId(monitor.id)}
									aria-pressed={active}
								>
									{t("settings.displays.displayName", { number: monitor.display_number })}
									{monitor.is_primary ? ` · ${t("settings.displays.primaryBadge")}` : ""}
									<span style={{ opacity: 0.6, marginLeft: "6px" }}>{displayMeta(monitor)}</span>
								</button>
							);
						})}
					</div>
					<span className="setting-desc" style={{ paddingLeft: "40px" }}>
						{t("settings.displays.selectedHint")}
					</span>
					<div className="setting-divider" />
				</div>
			)}
		</>
	);
}
