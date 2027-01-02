import { Fragment, useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
	BatteryMedium,
	Blend,
	CalendarDays,
	Clock3,
	CloudSun,
	FolderOpen,
	Image as ImageIcon,
	LayoutGrid,
	ListTodo,
	Maximize2,
	Monitor,
	Music2,
	RectangleHorizontal,
	Sparkles,
	Square,
	StickyNote,
	Trash2,
	type LucideIcon
} from "lucide-react";
import { t, useTranslation } from "../i18n";
import { listen } from "../tauriEvent";
import { SettingRow } from "./SettingRow";

type WidgetSize = "square" | "tile";

interface WidgetSlideshowState {
	enabled: boolean;
	folders: string[];
	intervalSecs: number;
	shuffle: boolean;
	fade: boolean;
	paused: boolean;
}

interface WidgetInstance {
	id: string;
	kind: string;
	size: WidgetSize;
	state?: Record<string, unknown> & {
		slideshow?: Partial<WidgetSlideshowState>;
		clockStyle?: string;
	};
}

const CLOCK_STYLES = ["signature", "ticks", "analog", "editorial", "split"] as const;

const CLOCK_STYLE_LABEL_KEYS: Record<(typeof CLOCK_STYLES)[number], string> = {
	signature: "settings.desktopWidgets.clockStyleSignature",
	ticks: "settings.desktopWidgets.clockStyleTicks",
	analog: "settings.desktopWidgets.clockStyleAnalog",
	editorial: "settings.desktopWidgets.clockStyleEditorial",
	split: "settings.desktopWidgets.clockStyleSplit"
};

function clockStyleFor(widget: WidgetInstance): string {
	const raw = typeof widget.state?.clockStyle === "string" ? widget.state.clockStyle : "";
	switch (raw.trim().toLowerCase()) {
		case "ticks":
		case "tick":
		case "minimal":
		case "rim":
		case "outline":
			return "ticks";
		case "analog":
		case "analogue":
			return "analog";
		case "editorial":
			return "editorial";
		case "split":
		case "mono":
		case "monospace":
			return "split";
		default:
			return "signature";
	}
}

const DEFAULT_SLIDESHOW: WidgetSlideshowState = {
	enabled: false,
	folders: [],
	intervalSecs: 30,
	shuffle: false,
	fade: true,
	paused: false
};

const SLIDESHOW_INTERVALS = [10, 30, 60, 300, 900, 3600];

function slideshowFor(widget: WidgetInstance): WidgetSlideshowState {
	const raw = widget.state?.slideshow;
	if (!raw || typeof raw !== "object") return { ...DEFAULT_SLIDESHOW };
	return {
		enabled: raw.enabled === true,
		folders: Array.isArray(raw.folders)
			? raw.folders.filter((folder): folder is string => typeof folder === "string")
			: [],
		intervalSecs:
			typeof raw.intervalSecs === "number" && Number.isFinite(raw.intervalSecs)
				? Math.min(3600, Math.max(5, Math.round(raw.intervalSecs)))
				: DEFAULT_SLIDESHOW.intervalSecs,
		shuffle: raw.shuffle === true,
		fade: raw.fade !== false,
		paused: raw.paused === true
	};
}

function folderLabel(path: string): string {
	const trimmed = path.replace(/[\\/]+$/, "");
	const parts = trimmed.split(/[\\/]/);
	return parts[parts.length - 1] || path;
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
	blurEnabled: boolean;
	toggleBlur: () => void;
	widgetsScale: number;
	handleWidgetsScaleChange: (value: number) => void;
	widgetsScaleMatch: boolean;
	toggleWidgetsScaleMatch: () => void;
	interfaceScale: number;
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
	blurEnabled,
	toggleBlur,
	widgetsScale,
	handleWidgetsScaleChange,
	widgetsScaleMatch,
	toggleWidgetsScaleMatch,
	interfaceScale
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

	const updateSlideshow = async (
		widget: WidgetInstance,
		patch: Partial<WidgetSlideshowState>
	) => {
		setError("");
		const next = { ...slideshowFor(widget), ...patch };
		setWidgets((current) =>
			current.map((item) =>
				item.id === widget.id
					? {
							...item,
							state: {
								...(item.state ?? {}),
								slideshow: next
							}
						}
					: item
			)
		);
		try {
			await invoke("widgets_set_slideshow", { id: widget.id, slideshow: next });
		} catch (e) {
			setError(String(e));
			void refresh();
		}
	};

	const pickSlideshowFolders = async (id: string) => {
		setError("");
		try {
			await invoke("widgets_pick_slideshow_folders", { id });
		} catch (e) {
			setError(String(e));
		}
	};

	const updateClockStyle = async (widget: WidgetInstance, style: string) => {
		setError("");
		setWidgets((current) =>
			current.map((item) =>
				item.id === widget.id
					? {
							...item,
							state: {
								...(item.state ?? {}),
								clockStyle: style
							}
						}
					: item
			)
		);
		try {
			await invoke("widgets_set_clock_style", { id: widget.id, style });
		} catch (e) {
			setError(String(e));
			void refresh();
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
					divider={true}
				>
					<label className="toggle-switch">
						<input type="checkbox" checked={blurEnabled} onChange={toggleBlur} />
						<span className="slider"></span>
					</label>
				</SettingRow>
				<SettingRow
					previewId="desktop-widgets-scale"
					icon={Maximize2}
					label={t("settings.desktopWidgets.scale")}
					desc={
						widgetsScaleMatch
							? t("settings.desktopWidgets.scaleMatchActive", {
									percent: Math.round(interfaceScale * 100)
								})
							: t("settings.desktopWidgets.scaleDesc", {
									percent: Math.round(widgetsScale * 100)
								})
					}
					divider={true}
				>
					<div className="scale-button-container">
						<button
							type="button"
							onClick={() => handleWidgetsScaleChange(widgetsScale - 0.1)}
							disabled={widgetsScaleMatch || widgetsScale <= 0.8}
							className="scale-adjust-btn"
						>
							—
						</button>
						<span className="scale-display-value">
							{Math.round((widgetsScaleMatch ? interfaceScale : widgetsScale) * 100)}%
						</span>
						<button
							type="button"
							onClick={() => handleWidgetsScaleChange(widgetsScale + 0.1)}
							disabled={widgetsScaleMatch || widgetsScale >= 1.3}
							className="scale-adjust-btn"
						>
							+
						</button>
					</div>
				</SettingRow>
				<SettingRow
					previewId="desktop-widgets-scale-match"
					icon={Monitor}
					label={t("settings.desktopWidgets.scaleMatch")}
					desc={t("settings.desktopWidgets.scaleMatchDesc", {
						percent: Math.round(interfaceScale * 100)
					})}
					divider={false}
				>
					<label className="toggle-switch">
						<input
							type="checkbox"
							checked={widgetsScaleMatch}
							onChange={toggleWidgetsScaleMatch}
						/>
						<span className="slider"></span>
					</label>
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
							const isPhotos = widget.kind === "photos";
							const isClock = widget.kind === "clock";
							const clockStyle = isClock ? clockStyleFor(widget) : "signature";
							const slideshow = isPhotos ? slideshowFor(widget) : null;
							const intervals = slideshow
								? Array.from(
										new Set([...SLIDESHOW_INTERVALS, slideshow.intervalSecs])
									).sort((a, b) => a - b)
								: SLIDESHOW_INTERVALS;
							return (
								<Fragment key={widget.id}>
									<SettingRow
										icon={Icon}
										label={label}
										divider={index < widgets.length - 1 || isPhotos || isClock}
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
									{isClock && (
										<div className="widget-slideshow widget-clock-style">
											<div className="widget-slideshow-head">
												<div>
													<div className="widget-slideshow-title">
														{t("settings.desktopWidgets.clockStyle")}
													</div>
													<div className="widget-slideshow-desc">
														{t("settings.desktopWidgets.clockStyleDesc")}
													</div>
												</div>
											</div>
											<div
												className="widget-size-toggle widget-clock-style-options"
												role="group"
												aria-label={t("settings.desktopWidgets.clockStyle")}
											>
												{CLOCK_STYLES.map((style) => (
													<button
														key={style}
														type="button"
														aria-pressed={clockStyle === style}
														onClick={() =>
															void updateClockStyle(widget, style)
														}
													>
														<span>{t(CLOCK_STYLE_LABEL_KEYS[style])}</span>
													</button>
												))}
											</div>
										</div>
									)}
									{isPhotos && slideshow && (
										<div className="widget-slideshow">
											<div className="widget-slideshow-head">
												<div>
													<div className="widget-slideshow-title">
														{t("settings.desktopWidgets.slideshow")}
													</div>
													<div className="widget-slideshow-desc">
														{t("settings.desktopWidgets.slideshowDesc")}
													</div>
												</div>
												<label className="toggle-switch">
													<input
														type="checkbox"
														checked={slideshow.enabled}
														onChange={() =>
															void updateSlideshow(widget, {
																enabled: !slideshow.enabled
															})
														}
													/>
													<span className="slider"></span>
												</label>
											</div>
											{slideshow.enabled && (
												<div className="widget-slideshow-body">
													<div className="widget-slideshow-folders">
														<div className="widget-slideshow-folders-row">
															<button
																type="button"
																className="widget-slideshow-add"
																onClick={() =>
																	void pickSlideshowFolders(widget.id)
																}
															>
																<FolderOpen size={12} />
																<span>
																	{t(
																		"settings.desktopWidgets.slideshowAddFolders"
																	)}
																</span>
															</button>
														</div>
														{slideshow.folders.length === 0 ? (
															<div className="widget-slideshow-empty">
																{t(
																	"settings.desktopWidgets.slideshowNoFolders"
																)}
															</div>
														) : (
															<div className="widget-slideshow-chips">
																{slideshow.folders.map((folder) => (
																	<span
																		className="widget-slideshow-chip"
																		key={folder}
																		title={folder}
																	>
																		<span className="widget-slideshow-chip-name">
																			{folderLabel(folder)}
																		</span>
																		<button
																			type="button"
																			aria-label={t(
																				"settings.desktopWidgets.slideshowRemoveFolder",
																				{ folder }
																			)}
																			title={t(
																				"settings.desktopWidgets.slideshowRemoveFolder",
																				{ folder }
																			)}
																			onClick={() =>
																				void updateSlideshow(
																					widget,
																					{
																						folders: slideshow.folders.filter(
																							(item) =>
																								item !==
																								folder
																						)
																					}
																				)
																			}
																		>
																			<Trash2 size={11} />
																		</button>
																	</span>
																))}
															</div>
														)}
													</div>
													<div className="widget-slideshow-options">
														<label className="widget-slideshow-option">
															<span>
																{t(
																	"settings.desktopWidgets.slideshowInterval"
																)}
															</span>
															<select
																value={slideshow.intervalSecs}
																onChange={(event) =>
																	void updateSlideshow(widget, {
																		intervalSecs: Number(
																			event.target.value
																		)
																	})
																}
															>
																{intervals.map((seconds) => (
																	<option
																		key={seconds}
																		value={seconds}
																	>
																		{[
																			10, 30, 60, 300, 900, 3600
																		].includes(seconds)
																			? t(
																					`settings.desktopWidgets.slideshowInterval${seconds}`
																				)
																			: t(
																					"settings.desktopWidgets.slideshowSeconds",
																					{ count: seconds }
																				)}
																	</option>
																))}
															</select>
														</label>
														<label className="widget-slideshow-check">
															<input
																type="checkbox"
																checked={slideshow.shuffle}
																onChange={() =>
																	void updateSlideshow(widget, {
																		shuffle: !slideshow.shuffle
																	})
																}
															/>
															<span>
																{t(
																	"settings.desktopWidgets.slideshowShuffle"
																)}
															</span>
														</label>
														<label className="widget-slideshow-check">
															<input
																type="checkbox"
																checked={slideshow.fade}
																onChange={() =>
																	void updateSlideshow(widget, {
																		fade: !slideshow.fade
																	})
																}
															/>
															<span>
																{t(
																	"settings.desktopWidgets.slideshowFade"
																)}
															</span>
														</label>
														<label className="widget-slideshow-check">
															<input
																type="checkbox"
																checked={slideshow.paused}
																onChange={() =>
																	void updateSlideshow(widget, {
																		paused: !slideshow.paused
																	})
																}
															/>
															<span>
																{t(
																	"settings.desktopWidgets.slideshowPaused"
																)}
															</span>
														</label>
													</div>
												</div>
											)}
										</div>
									)}
								</Fragment>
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
