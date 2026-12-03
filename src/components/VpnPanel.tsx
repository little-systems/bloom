import { t, useTranslation } from "../i18n";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ExternalLink, LoaderCircle, Shield, ShieldOff } from "lucide-react";
import { useVpnStatus } from "../hooks/useVpnStatus";
import "./QuickPanel.css";

const PROTON_NAME = "Proton VPN";

/** The VPN tunnel's state and the public IP, country and provider behind it. */
export function VpnPanel() {
	useTranslation();
	const { vpn, publicIp, ipError } = useVpnStatus(true);

	// Proton only creates its adapter while connected, so look for the app itself.
	const [protonLauncher, setProtonLauncher] = useState<string | null>(null);
	useEffect(() => {
		invoke<string | null>("get_proton_vpn_launcher")
			.then(setProtonLauncher)
			.catch(() => setProtonLauncher(null));
	}, []);

	const launch = (target: string) => {
		invoke("open_app", { appName: target }).catch(console.error);
	};

	// A disconnected Proton has no adapter: show it as Proton, not "No VPN".
	const name = vpn?.name ?? (protonLauncher ? PROTON_NAME : null);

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
						<span className="qp-row-name">{name ?? t("ui.vpnPanel.noVpn")}</span>
						<span className="qp-row-sub">
							{name === null
								? t("ui.vpnPanel.noVpnDesc")
								: vpn?.connected
									? t("ui.vpnPanel.connected")
									: t("ui.vpnPanel.disconnected")}
						</span>
					</span>
				</div>
				{protonLauncher ? (
					<button className="vpn-launch" onClick={() => launch(protonLauncher)}>
						<ExternalLink />
						{t("ui.vpnPanel.openApp", { name: PROTON_NAME })}
					</button>
				) : null}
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
				<span className="qp-row-icon bh-title-icon">
					<Shield />
				</span>
				<span className="qp-title">{t("ui.vpnPanel.title")}</span>
			</div>
			<div className="qp-body">{renderStatus()}</div>
			{protonLauncher ? null : (
				<button className="qp-footer" onClick={() => launch("ms-settings:network-vpn")}>
					{t("ui.vpnPanel.vpnSettings")}
				</button>
			)}
		</div>
	);
}
