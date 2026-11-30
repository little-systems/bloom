import { t, useTranslation } from "../i18n";
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
	Cable,
	Check,
	ChevronLeft,
	Headphones,
	Headset,
	LoaderCircle,
	Monitor,
	Speaker,
	Volume2
} from "lucide-react";
import "./QuickPanel.css";

interface AudioOutput {
	id: string;
	name: string;
	kind: "speakers" | "headphones" | "headset" | "display" | "digital" | "other";
	is_default: boolean;
}

const ERROR_TEXT: Record<string, string> = {
	get "not-found"() {
		return t("ui.audioOutputPanel.notFound");
	}
};

const errorText = (e: unknown) => ERROR_TEXT[String(e)] ?? t("ui.audioOutputPanel.failed");

function KindIcon({ kind }: { kind: AudioOutput["kind"] }) {
	switch (kind) {
		case "speakers":
			return <Speaker />;
		case "headphones":
			return <Headphones />;
		case "headset":
			return <Headset />;
		case "display":
			return <Monitor />;
		case "digital":
			return <Cable />;
		default:
			return <Volume2 />;
	}
}

interface AudioOutputPanelProps {
	onBack: () => void;
}

/** Picks the Windows default sound output, from the controls panel. */
export function AudioOutputPanel({ onBack }: AudioOutputPanelProps) {
	useTranslation();
	const [outputs, setOutputs] = useState<AudioOutput[] | null>(null);
	const [busy, setBusy] = useState<string | null>(null);
	const [error, setError] = useState<{ id: string; text: string } | null>(null);

	const refresh = useCallback(async () => {
		try {
			setOutputs(await invoke<AudioOutput[]>("audio_output_list"));
		} catch (e) {
			console.error("[audio-output] list failed:", e);
			setOutputs([]);
		}
	}, []);

	useEffect(() => {
		void refresh();
		let debounce: number | null = null;
		const unlisten = listen("audio-outputs-changed", () => {
			if (debounce !== null) window.clearTimeout(debounce);
			debounce = window.setTimeout(() => {
				debounce = null;
				void refresh();
			}, 300);
		});
		return () => {
			if (debounce !== null) window.clearTimeout(debounce);
			unlisten.then((f) => f());
		};
	}, [refresh]);

	const select = async (output: AudioOutput) => {
		if (output.is_default || busy) return;
		setBusy(output.id);
		setError(null);
		try {
			await invoke("audio_output_set_default", { id: output.id });
		} catch (e) {
			console.error("[audio-output] switch failed:", e);
			setError({ id: output.id, text: errorText(e) });
		} finally {
			setBusy(null);
			void refresh();
		}
	};

	const statusText = (o: AudioOutput) => {
		if (busy === o.id) return t("ui.audioOutputPanel.switching");
		return o.is_default ? t("ui.audioOutputPanel.inUse") : t("ui.audioOutputPanel.clickToSwitch");
	};

	const renderOutputs = () => {
		if (outputs === null) {
			return (
				<div className="qp-empty">
					<LoaderCircle className="qp-spin" />
				</div>
			);
		}
		if (outputs.length === 0) {
			return <div className="qp-empty">{t("ui.audioOutputPanel.noOutputs")}</div>;
		}
		return (
			<ul className="qp-list" role="radiogroup" aria-label={t("ui.audioOutputPanel.title")}>
				{outputs.map((o) => (
					<li key={o.id} className={`qp-row ${o.is_default ? "active" : ""}`}>
						<button
							className="qp-row-main"
							role="radio"
							aria-checked={o.is_default}
							disabled={busy !== null}
							onClick={() => void select(o)}
						>
							<span className="qp-row-icon">
								<KindIcon kind={o.kind} />
							</span>
							<span className="qp-row-text">
								<span className="qp-row-name" title={o.name}>
									{o.name}
								</span>
								<span className="qp-row-sub">{statusText(o)}</span>
							</span>
							{busy === o.id ? (
								<LoaderCircle className="qp-row-badge qp-spin" />
							) : (
								o.is_default && <Check className="qp-row-badge" />
							)}
						</button>
						{error?.id === o.id && <div className="qp-error">{error.text}</div>}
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
					aria-label={t("ui.audioOutputPanel.backToControls")}
				>
					<ChevronLeft />
				</button>
				<span className="qp-title">{t("ui.audioOutputPanel.title")}</span>
			</div>
			<div className="qp-body">{renderOutputs()}</div>
			<button
				className="qp-footer"
				onClick={() => invoke("open_app", { appName: "ms-settings:sound" }).catch(console.error)}
			>
				{t("ui.audioOutputPanel.moreSoundSettings")}
			</button>
		</div>
	);
}
