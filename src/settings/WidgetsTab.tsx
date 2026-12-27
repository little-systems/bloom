import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { LayoutGrid, Sparkles } from "lucide-react";
import { t, useTranslation } from "../i18n";
import { SettingRow } from "./SettingRow";

interface WidgetsTabProps {
	widgetsEnabled: boolean;
	toggleWidgets: () => void;
}

export function WidgetsTab({ widgetsEnabled, toggleWidgets }: WidgetsTabProps) {
	useTranslation();
	const [error, setError] = useState("");

	const openLibrary = async () => {
		setError("");
		try {
			// Enables desktop widgets if needed, shows the desktop and opens the native library.
			await invoke("widgets_open_gallery");
		} catch (e) {
			setError(String(e));
		}
	};

	return (
		<>
			<div className="setting-group-label">{t("settings.groups.widgets")}</div>
			<div className="setting-group">
				<SettingRow
					previewId="desktop-widgets"
					icon={LayoutGrid}
					label={t("settings.desktopWidgets.enable")}
					desc={t("settings.desktopWidgets.enableDesc")}
				>
					<label className="toggle-switch">
						<input type="checkbox" checked={widgetsEnabled} onChange={toggleWidgets} />
						<span className="slider"></span>
					</label>
				</SettingRow>
				<SettingRow
					previewId="desktop-widgets-library"
					icon={Sparkles}
					label={t("settings.desktopWidgets.gallery")}
					desc={t("settings.desktopWidgets.galleryDesc")}
					divider={false}
				>
					<button
						type="button"
						className="onboarding-settings-launch"
						onClick={() => void openLibrary()}
					>
						{t("settings.desktopWidgets.addWidgets")}
					</button>
				</SettingRow>
			</div>
			{error && (
				<p className="widget-error" role="alert">
					{error}
				</p>
			)}
		</>
	);
}
