import { t, useTranslation } from "../i18n";
import { invoke } from "@tauri-apps/api/core";
import { ChevronLeft, LoaderCircle, Shield, ShieldOff } from "lucide-react";
import { useVpnStatus } from "../hooks/useVpnStatus";
import "./QuickPanel.css";

interface VpnPanelProps {
	onBack: () => void;
}

// Proton VPN's default per-machine install; its launcher opens the client.
const PROTON_LAUNCHER = "C:\\Program Files\\Proton\\VPN\\ProtonVPN.Launcher.exe";

/** The VPN tunnel's state and the public IP, country and provider behind it. */
export function VpnPanel({ onBack }: VpnPanelProps) {
	useTranslation();
	const { vpn, publicIp, ipError } = useVpnStatus(true);

	const openClient = () => {
		const target = vpn?.name === "Proton VPN" ? PROTON_LAUNCHER : "ms-settings:network-vpn";
		invoke("open_app", { appName: target }).catch(console.error);
	};

	const renderStatus = () => {
		if (vpn === undefined) {
			return (
				<div className="qp-empty">
					<LoaderCircle className="qp-spin" />
				</div>
			);
		}
		const rows: [string, string][] = publicIp
			? [
					[t("ui.vpnPanel.publicIp"), publicIp.ip],
					[t("ui.vpnPanel.location"), [publicIp.city, publicIp.country].filter(Boolean).join(", ")],
					[t("ui.vpnPanel.provider"), publicIp.org]
				]
			: [];
		return (
			<>
				<div className={`vpn-hero ${vpn?.connected ? "on" : ""}`}>
					<span className="vpn-hero-icon">{vpn?.connected ? <Shield /> : <ShieldOff />}</span>
					<span className="qp-row-text">
						<span className="qp-row-name">{vpn?.name ?? t("ui.vpnPanel.noVpn")}</span>
						<span className="qp-row-sub">
							{vpn === null
								? t("ui.vpnPanel.noVpnDesc")
								: vpn.connected
									? t("ui.vpnPanel.connected")
									: t("ui.vpnPanel.disconnected")}
						</span>
					</span>
				</div>
				{rows.length > 0 ? (
					<dl className="vpn-facts">
						{rows.map(([label, value]) => (
							<div key={label} className="vpn-fact">
								<dt>{label}</dt>
								<dd title={value}>{value || "—"}</dd>
							</div>
						))}
					</dl>
				) : ipError ? (
					<div className="qp-note">{t("ui.vpnPanel.lookupFailed")}</div>
				) : (
					<div className="qp-empty">
						<LoaderCircle className="qp-spin" />
					</div>
				)}
			</>
		);
	};

	return (
		<div className="qp" onClick={(e) => e.stopPropagation()}>
			<div className="qp-header">
				<button
					className="qp-icon-btn"
					onClick={onBack}
					aria-label={t("ui.vpnPanel.backToControls")}
				>
					<ChevronLeft />
				</button>
				<span className="qp-title">{t("ui.vpnPanel.title")}</span>
			</div>
			<div className="qp-body">{renderStatus()}</div>
			<button className="qp-footer" onClick={openClient}>
				{vpn?.name === "Proton VPN"
					? t("ui.vpnPanel.openApp", { name: vpn.name })
					: t("ui.vpnPanel.vpnSettings")}
			</button>
		</div>
	);
}
