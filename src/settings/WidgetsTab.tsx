import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Calendar, Clock, LayoutGrid, Plus, RotateCcw, Sparkles, X } from "lucide-react";
import { t, useTranslation } from "../i18n";
import { listen } from "../tauriEvent";
import { SettingRow } from "./SettingRow";

type WidgetKind = "clock" | "calendar";
type WidgetSize = "tile" | "square";

interface WidgetInstance {
	id: string;
	kind: WidgetKind;
	size: WidgetSize;
	display: string;
	placement:
		| { mode: "floating"; x: number; y: number }
		| { mode: "edge"; edge: "top" | "bottom" | "left" | "right"; offset: number };
}

interface WidgetsStatus {
	running: boolean;
	layout: { version: number; widgets: WidgetInstance[] };
	galleryOpen: boolean;
}

interface WidgetsTabProps {
	widgetsEnabled: boolean;
	toggleWidgets: () => void;
}

function placementLabel(widget: WidgetInstance): string {
	if (widget.placement.mode === "floating") return t("settings.desktopWidgets.placementFloating");
	switch (widget.placement.edge) {
		case "top":
			return t("settings.desktopWidgets.placementTop");
		case "bottom":
			return t("settings.desktopWidgets.placementBottom");
		case "left":
			return t("settings.desktopWidgets.placementLeft");
		case "right":
			return t("settings.desktopWidgets.placementRight");
	}
}

function kindLabel(kind: WidgetKind): string {
	return kind === "clock" ? t("settings.desktopWidgets.clock") : t("settings.desktopWidgets.calendar");
}

export function WidgetsTab({ widgetsEnabled, toggleWidgets }: WidgetsTabProps) {
	useTranslation();
	const [status, setStatus] = useState<WidgetsStatus | null>(null);
	const [galleryOpen, setGalleryOpen] = useState(false);
	const [error, setError] = useState("");

	const refresh = useCallback(async () => {
		try {
			const next = await invoke<WidgetsStatus>("widgets_status");
			setStatus(next);
			setGalleryOpen(next.galleryOpen);
		} catch (e) {
			setError(String(e));
		}
	}, []);

	useEffect(() => {
		void refresh();
		const changed = listen<WidgetsStatus>("widgets-changed", (event) => {
			setStatus(event.payload);
			setGalleryOpen(event.payload.galleryOpen);
		});
		const gallery = listen<boolean>("widgets-gallery", (event) => setGalleryOpen(event.payload));
		return () => {
			void changed.then((stop) => stop());
			void gallery.then((stop) => stop());
		};
	}, [refresh]);

	useEffect(() => {
		if (widgetsEnabled) {
			void refresh();
		} else {
			setStatus(null);
			setGalleryOpen(false);
		}
	}, [widgetsEnabled, refresh]);

	const run = async (action: () => Promise<unknown>) => {
		setError("");
		try {
			await action();
			await refresh();
		} catch (e) {
			setError(String(e));
		}
	};

	const running = status?.running ?? false;
	const widgets = status?.layout.widgets ?? [];
	const galleryBusy = !running && widgetsEnabled;

	return (
		<>
			<div className="setting-group-label">{t("settings.groups.widgets")}</div>
			<div className="setting-group">
				<SettingRow
					previewId="desktop-widgets"
					icon={LayoutGrid}
					label={t("settings.desktopWidgets.enable")}
					desc={t("settings.desktopWidgets.enableDesc")}
					divider={widgetsEnabled}
				>
					<label className="toggle-switch">
						<input type="checkbox" checked={widgetsEnabled} onChange={toggleWidgets} />
						<span className="slider"></span>
					</label>
				</SettingRow>

				{widgetsEnabled && (
					<SettingRow
						previewId="desktop-widgets-gallery"
						icon={Sparkles}
						label={t("settings.desktopWidgets.gallery")}
						desc={
							galleryOpen
								? t("settings.desktopWidgets.galleryOpen")
								: t("settings.desktopWidgets.galleryDesc")
						}
						divider={false}
					>
						<button
							type="button"
							className="onboarding-settings-launch"
							disabled={galleryBusy}
							onClick={() =>
								run(() =>
									invoke(galleryOpen ? "widgets_close_gallery" : "widgets_open_gallery")
								)
							}
						>
							{galleryOpen
								? t("settings.desktopWidgets.closeGallery")
								: t("settings.desktopWidgets.openGallery")}
						</button>
					</SettingRow>
				)}

			</div>

			{widgetsEnabled && (
				<>
					<div className="setting-group-label">
						{t("settings.desktopWidgets.addTitle")}
					</div>
					<p className="widget-hint">{t("settings.desktopWidgets.controlHint")}</p>
					<div className="setting-group widget-manager">
						<div className="widget-add-row">
							<button
								type="button"
								className="widget-add-btn"
								disabled={!running}
								onClick={() => run(() => invoke("widgets_add", { kind: "clock" }))}
							>
								<Clock size={13} strokeWidth={1.8} />
								<span>{t("settings.desktopWidgets.clock")}</span>
								<Plus size={12} strokeWidth={2} />
							</button>
							<button
								type="button"
								className="widget-add-btn"
								disabled={!running}
								onClick={() => run(() => invoke("widgets_add", { kind: "calendar" }))}
							>
								<Calendar size={13} strokeWidth={1.8} />
								<span>{t("settings.desktopWidgets.calendar")}</span>
								<Plus size={12} strokeWidth={2} />
							</button>
						</div>
						<div className="setting-divider" />
						{widgets.length === 0 ? (
							<p className="widget-empty">{t("settings.desktopWidgets.empty")}</p>
						) : (
							<div className="widget-instance-list">
								{widgets.map((widget) => (
									<div className="widget-instance-row" key={widget.id}>
										<div className="widget-instance-icon">
											{widget.kind === "clock" ? (
												<Clock size={14} strokeWidth={1.6} />
											) : (
												<Calendar size={14} strokeWidth={1.6} />
											)}
										</div>
										<div className="widget-instance-info">
											<span className="widget-instance-name">
												{kindLabel(widget.kind)}
											</span>
											<span className="widget-instance-placement">
												{placementLabel(widget)}
											</span>
										</div>
										<div
											className="widget-size-toggle"
											role="group"
											aria-label={t("settings.desktopWidgets.sizeLabel", {
												name: kindLabel(widget.kind)
											})}
										>
											<button
												type="button"
												className={widget.size === "square" ? "active" : ""}
												aria-pressed={widget.size === "square"}
												disabled={!running}
												onClick={() =>
													run(() =>
														invoke("widgets_set_size", {
															id: widget.id,
															size: "square"
														})
													)
												}
											>
												{t("settings.desktopWidgets.square")}
											</button>
											<button
												type="button"
												className={widget.size === "tile" ? "active" : ""}
												aria-pressed={widget.size === "tile"}
												disabled={!running}
												onClick={() =>
													run(() =>
														invoke("widgets_set_size", {
															id: widget.id,
															size: "tile"
														})
													)
												}
											>
												{t("settings.desktopWidgets.tile")}
											</button>
										</div>
										<button
											type="button"
											className="widget-remove-btn"
											disabled={!running}
											aria-label={t("settings.desktopWidgets.remove", {
												name: kindLabel(widget.kind)
											})}
											title={t("settings.desktopWidgets.remove", {
												name: kindLabel(widget.kind)
											})}
											onClick={() =>
												run(() =>
													invoke("widgets_remove", { id: widget.id })
												)
											}
										>
											<X size={13} strokeWidth={2} />
										</button>
									</div>
								))}
							</div>
						)}
					</div>

					{error && (
						<p className="widget-error" role="alert">
							{error}
						</p>
					)}

					<div className="setting-group">
						<SettingRow
							previewId="desktop-widgets-reset"
							icon={RotateCcw}
							label={t("settings.desktopWidgets.reset")}
							desc={t("settings.desktopWidgets.resetDesc")}
							action
							divider={false}
							onClick={() => run(() => invoke("widgets_reset_layout"))}
						/>
					</div>
				</>
			)}
		</>
	);
}
