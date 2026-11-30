import { t, useTranslation } from "../i18n";
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AppWindow, ChevronLeft, LoaderCircle } from "lucide-react";
import type { TrayApp } from "../dockApps";
import "./QuickPanel.css";

interface TrayAppsPanelProps {
	onBack: () => void;
}

/**
 * The apps with a notification icon, in the notch instead of Windows' tray
 * flyout. A click runs the icon's default action and a right-click opens its
 * own tray menu, as the dock does for background apps.
 */
export function TrayAppsPanel({ onBack }: TrayAppsPanelProps) {
	useTranslation();
	const [apps, setApps] = useState<TrayApp[] | null>(null);
	const [icons, setIcons] = useState<Record<string, string>>({});
	const [busy, setBusy] = useState<string | null>(null);
	const [error, setError] = useState<string | null>(null);

	const refresh = useCallback(async () => {
		const found = await invoke<TrayApp[]>("get_tray_apps").catch(() => [] as TrayApp[]);
		setApps(found.filter((app) => app.tray_ids.length > 0));
	}, []);

	useEffect(() => {
		void refresh();
	}, [refresh]);

	// Icons load one by one; a missing one keeps the generic glyph.
	useEffect(() => {
		if (!apps) return;
		let cancelled = false;
		for (const app of apps) {
			if (icons[app.path]) continue;
			invoke<string | null>("get_app_icon", { path: app.path, name: app.name || null, hwnd: null })
				.then((icon) => {
					if (icon && !cancelled) setIcons((prev) => ({ ...prev, [app.path]: icon }));
				})
				.catch(() => {});
		}
		return () => {
			cancelled = true;
		};
		// Only a new app list needs icons; `icons` changing must not refetch.
	}, [apps]);

	const interact = async (app: TrayApp, contextMenu: boolean) => {
		if (busy) return;
		setBusy(app.path);
		setError(null);
		try {
			await invoke(contextMenu ? "show_tray_context_menu" : "activate_tray_icon", {
				trayId: app.tray_ids[0]
			});
		} catch (e) {
			console.error(`[tray] ${app.name} failed:`, e);
			setError(t("ui.trayPanel.couldNotOpen", { name: app.name }));
			void refresh();
		} finally {
			setBusy(null);
		}
	};

	const renderApps = () => {
		if (apps === null) {
			return (
				<div className="qp-empty">
					<LoaderCircle className="qp-spin" />
				</div>
			);
		}
		if (apps.length === 0) {
			return <div className="qp-empty">{t("ui.trayPanel.noApps")}</div>;
		}
		return (
			<ul className="qp-grid">
				{apps.map((app) => (
					<li key={app.path}>
						<button
							className="qp-tile"
							disabled={busy !== null}
							title={t("ui.trayPanel.tileHint", { name: app.name })}
							onClick={() => void interact(app, false)}
							onContextMenu={(e) => {
								e.preventDefault();
								void interact(app, true);
							}}
						>
							<span className="qp-tile-icon">
								{busy === app.path ? (
									<LoaderCircle className="qp-spin" />
								) : icons[app.path] ? (
									<img src={icons[app.path]} alt="" draggable={false} />
								) : (
									<AppWindow />
								)}
							</span>
							<span className="qp-tile-name">{app.name}</span>
						</button>
					</li>
				))}
			</ul>
		);
	};

	return (
		<div className="qp" onClick={(e) => e.stopPropagation()}>
			<div className="qp-header">
				<button
					className="qp-icon-btn"
					onClick={onBack}
					aria-label={t("ui.trayPanel.backToControls")}
				>
					<ChevronLeft />
				</button>
				<span className="qp-title">{t("ui.trayPanel.title")}</span>
			</div>
			<div className="qp-body">
				{renderApps()}
				{error && <div className="qp-error qp-error-center">{error}</div>}
			</div>
			<button
				className="qp-footer"
				onClick={() => invoke("open_system_tray").catch(console.error)}
			>
				{t("ui.trayPanel.openWindowsTray")}
			</button>
		</div>
	);
}
