import { t, useTranslation } from "../i18n";
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronLeft, ExternalLink, LoaderCircle, Server, Square } from "lucide-react";
import "./QuickPanel.css";

interface ListeningPort {
	port: number;
	pid: number;
	process: string;
	local_only: boolean;
}

interface ServersPanelProps {
	onBack: () => void;
}

const REFRESH_MS = 3_000;
const keyOf = (p: ListeningPort) => `${p.port}:${p.pid}`;

/**
 * Servers listening on this PC (dev servers, databases, local tools) with the
 * process behind each port: open it in the browser, or stop it. Stopping
 * takes a second click on the same row.
 */
export function ServersPanel({ onBack }: ServersPanelProps) {
	useTranslation();
	const [ports, setPorts] = useState<ListeningPort[] | null>(null);
	const [confirming, setConfirming] = useState<string | null>(null);
	const [busy, setBusy] = useState<string | null>(null);
	const [error, setError] = useState<{ key: string; text: string } | null>(null);

	const refresh = useCallback(async () => {
		const found = await invoke<ListeningPort[]>("get_listening_ports").catch(
			() => [] as ListeningPort[]
		);
		setPorts(found);
	}, []);

	useEffect(() => {
		void refresh();
		const timer = setInterval(() => void refresh(), REFRESH_MS);
		return () => clearInterval(timer);
	}, [refresh]);

	// An unanswered confirmation expires instead of arming the row forever.
	useEffect(() => {
		if (!confirming) return;
		const timer = setTimeout(() => setConfirming(null), 4_000);
		return () => clearTimeout(timer);
	}, [confirming]);

	const openInBrowser = (p: ListeningPort) =>
		openUrl(`http://localhost:${p.port}`).catch(console.error);

	const stop = async (p: ListeningPort) => {
		const key = keyOf(p);
		if (confirming !== key) {
			setConfirming(key);
			setError(null);
			return;
		}
		setConfirming(null);
		setBusy(key);
		try {
			await invoke("stop_listening_process", { port: p.port, pid: p.pid });
		} catch (e) {
			console.error(`[servers] stop ${p.process}:`, e);
			setError({ key, text: t("ui.serversPanel.stopFailed", { process: p.process }) });
		} finally {
			setBusy(null);
			void refresh();
		}
	};

	const renderPorts = () => {
		if (ports === null) {
			return (
				<div className="qp-empty">
					<LoaderCircle className="qp-spin" />
				</div>
			);
		}
		if (ports.length === 0) {
			return <div className="qp-empty">{t("ui.serversPanel.noServers")}</div>;
		}
		return (
			<ul className="qp-list">
				{ports.map((p) => {
					const key = keyOf(p);
					const armed = confirming === key;
					return (
						<li key={key} className="qp-row">
							<div className="qp-row-main srv-row">
								<span className="qp-row-icon">
									<Server />
								</span>
								<span className="qp-row-text">
									<span className="qp-row-name">
										{p.process} <span className="srv-port">:{p.port}</span>
									</span>
									<span className="qp-row-sub">
										{p.local_only ? t("ui.serversPanel.localOnly") : t("ui.serversPanel.onNetwork")}
									</span>
								</span>
								<button
									className="qp-icon-btn srv-action"
									onClick={() => void openInBrowser(p)}
									title={t("ui.serversPanel.openInBrowser")}
									aria-label={t("ui.serversPanel.openInBrowser")}
								>
									<ExternalLink />
								</button>
								<button
									className={`srv-stop ${armed ? "armed" : ""}`}
									disabled={busy !== null}
									onClick={() => void stop(p)}
									title={t("ui.serversPanel.stopHint", { process: p.process })}
								>
									{busy === key ? (
										<LoaderCircle className="qp-spin" />
									) : armed ? (
										t("ui.serversPanel.confirmStop")
									) : (
										<Square />
									)}
								</button>
							</div>
							{error?.key === key && <div className="qp-error">{error.text}</div>}
						</li>
					);
				})}
			</ul>
		);
	};

	return (
		<div className="qp" onClick={(e) => e.stopPropagation()}>
			<div className="qp-header">
				<button
					className="qp-icon-btn"
					onClick={onBack}
					aria-label={t("ui.serversPanel.backToControls")}
				>
					<ChevronLeft />
				</button>
				<span className="qp-title">{t("ui.serversPanel.title")}</span>
			</div>
			<div className="qp-body">{renderPorts()}</div>
		</div>
	);
}
