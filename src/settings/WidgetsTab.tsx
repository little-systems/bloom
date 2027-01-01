import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
	BatteryMedium,
	Blend,
	CalendarDays,
	Clock3,
	CloudSun,
	Image as ImageIcon,
	LayoutGrid,
	ListTodo,
	Music2,
	RectangleHorizontal,
	Sparkles,
	Square,
	StickyNote,
	type LucideIcon
} from "lucide-react";
import { t, useTranslation } from "../i18n";
import { listen } from "../tauriEvent";
import { SettingRow } from "./SettingRow";
import { SettingsSelect } from "./SettingsSelect";

type WidgetSize = "square" | "tile";

interface WidgetInstance {
	id: string;
	kind: string;
	size: WidgetSize;
}

interface WidgetCatalogEntry {
	id: string;
	name: string;
	description: string;
	defaultSize: WidgetSize;
	sizes: WidgetSize[];
}

interface WidgetsStatus {
	running: boolean;
	layout: { version: number; widgets: WidgetInstance[] };
	galleryOpen: boolean;
	catalog: WidgetCatalogEntry[];
}

interface WidgetsTabProps {
	widgetsEnabled: boolean;
	toggleWidgets: () => void;
	blurStyle: string;
	onBlurStyleChange: (value: string) => void;
}

const WIDGET_META: Record<string, { icon: LucideIcon; labelKey: string }> = {
	clock: { icon: Clock3, labelKey: "settings.desktopWidgets.widgetClock" },
	calendar: { icon: CalendarDays, labelKey: "settings.desktopWidgets.widgetCalendar" },
	battery: { icon: BatteryMedium, labelKey: "settings.desktopWidgets.widgetBattery" },
	weather: { icon: CloudSun, labelKey: "settings.desktopWidgets.widgetWeather" },
	nowPlaying: { icon: Music2, labelKey: "settings.desktopWidgets.widgetNowPlaying" },
	photos: { icon: ImageIcon, labelKey: "settings.desktopWidgets.widgetPhotos" },
	todo: { icon: ListTodo, labelKey: "settings.desktopWidgets.widgetTodo" },
	notes: { icon: StickyNote, labelKey: "settings.desktopWidgets.widgetNotes" }
};

export function WidgetsTab({
	widgetsEnabled,
	toggleWidgets,
	blurStyle,
	onBlurStyleChange
}: WidgetsTabProps) {
	useTranslation();
	const [error, setError] = useState("");
	const [widgets, setWidgets] = useState<WidgetInstance[]>([]);
	const [catalog, setCatalog] = useState<WidgetCatalogEntry[]>([]);
	const [pendingId, setPendingId] = useState<string | null>(null);

	const refresh = useCallback(async () => {
		try {
			const status = await invoke<WidgetsStatus>("widgets_status");
			setWidgets(status.layout.widgets);
			setCatalog(status.catalog ?? []);
		} catch {
			setWidgets([]);
		}
	}, []);

	useEffect(() => {
		if (!widgetsEnabled) {
			setWidgets([]);
			return;
		}
		void refresh();
		const changed = listen<WidgetsStatus>("widgets-changed", (event) => {
			setWidgets(event.payload.layout.widgets);
			setCatalog(event.payload.catalog ?? []);
		});
		return () => {
			void changed.then((stop) => stop());
		};
	}, [widgetsEnabled, refresh]);

	const openLibrary = async () => {
		setError("");
		try {
			// Enables desktop widgets if needed, shows the desktop and opens the native library.
			await invoke("widgets_open_gallery");
		} catch (e) {
			setError(String(e));
		}
	};

	const resizeWidget = async (id: string, size: WidgetSize) => {
		setError("");
		setPendingId(id);
		setWidgets((current) =>
			current.map((widget) => (widget.id === id ? { ...widget, size } : widget))
		);
		try {
			await invoke("widgets_set_size", { id, size });
		} catch (e) {
			setError(String(e));
			void refresh();
		} finally {
			setPendingId((current) => (current === id ? null : current));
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
					divider={true}
				>
					<button
						type="button"
						className="onboarding-settings-launch"
						onClick={() => void openLibrary()}
					>
						{t("settings.desktopWidgets.addWidgets")}
					</button>
				</SettingRow>
				<SettingRow
					previewId="desktop-widgets-blur"
					icon={Blend}
					label={t("settings.desktopWidgets.blur")}
					desc={t("settings.desktopWidgets.blurDesc")}
					divider={false}
				>
					<SettingsSelect
						value={blurStyle}
						ariaLabel={t("settings.desktopWidgets.blur")}
						options={[
							{ value: "off", label: t("settings.desktopWidgets.blurOff") },
							{ value: "frosted", label: t("settings.desktopWidgets.blurFrosted") },
							{ value: "liquid", label: t("settings.desktopWidgets.blurLiquid") }
						]}
						onChange={onBlurStyleChange}
					/>
				</SettingRow>
			</div>
			{widgetsEnabled && widgets.length > 0 && (
				<>
					<div className="setting-group-label setting-group-label--spaced">
						{t("settings.desktopWidgets.onDesktop")}
					</div>
					<div className="setting-group">
						{widgets.map((widget, index) => {
							const meta = WIDGET_META[widget.kind];
							const normalizedKind = widget.kind.replace(/[A-Z]/g, (ch) => `-${ch.toLowerCase()}`);
							const catalogEntry = catalog.find((entry) => entry.id === normalizedKind);
							const Icon = meta?.icon ?? LayoutGrid;
							// Built-in names are localized; plugin widgets fall back to their registry
							// manifest name supplied by the native backend.
							const label = meta
								? t(meta.labelKey)
								: (catalogEntry?.name ?? widget.kind);
							return (
								<SettingRow
									key={widget.id}
									icon={Icon}
									label={label}
									divider={index < widgets.length - 1}
								>
									<div
										className="widget-size-toggle"
										role="group"
										aria-label={t("settings.desktopWidgets.resizeWidget", {
											widget: label
										})}
									>
										{(["square", "tile"] as const).map((size) => (
											<button
												key={size}
												type="button"
												aria-pressed={widget.size === size}
												disabled={pendingId === widget.id}
												onClick={() => void resizeWidget(widget.id, size)}
											>
												{size === "square" ? (
													<Square size={11} />
												) : (
													<RectangleHorizontal size={12} />
												)}
												<span>
													{t(
														size === "square"
															? "settings.desktopWidgets.square"
															: "settings.desktopWidgets.tile"
													)}
												</span>
											</button>
										))}
									</div>
								</SettingRow>
							);
						})}
					</div>
				</>
			)}
			{error && (
				<p className="widget-error" role="alert">
					{error}
				</p>
			)}
		</>
	);
}
