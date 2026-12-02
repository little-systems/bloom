import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export interface VpnStatus {
	/** Product name from the adapter, e.g. "Proton VPN". */
	name: string;
	connected: boolean;
}

export interface PublicIp {
	ip: string;
	country_code: string;
	country: string;
	city: string;
	org: string;
}

const VPN_INTERVAL_MS = 5_000;

/**
 * VPN tunnel state (cheap: read from the network adapters) and the public IP
 * behind it. The IP is looked up again whenever the tunnel connects or
 * disconnects, since the exit country changes; the backend caches it.
 */
export function useVpnStatus(active: boolean) {
	// undefined = not checked yet; null = no VPN adapter installed.
	const [vpn, setVpn] = useState<VpnStatus | null | undefined>(undefined);
	const [publicIp, setPublicIp] = useState<PublicIp | null>(null);
	const [ipError, setIpError] = useState(false);

	useEffect(() => {
		if (!active) return;
		let cancelled = false;
		const load = () =>
			invoke<VpnStatus | null>("get_vpn_status")
				.then((status) => {
					if (!cancelled) setVpn(status);
				})
				.catch(() => {});
		void load();
		const timer = setInterval(load, VPN_INTERVAL_MS);
		return () => {
			cancelled = true;
			clearInterval(timer);
		};
	}, [active]);

	const connected = vpn?.connected ?? false;
	useEffect(() => {
		if (!active || vpn === undefined) return;
		let cancelled = false;
		setIpError(false);
		invoke<PublicIp>("get_public_ip")
			.then((ip) => {
				if (!cancelled) setPublicIp(ip);
			})
			.catch((e) => {
				console.warn("[vpn] public ip:", e);
				if (!cancelled) {
					setPublicIp(null);
					setIpError(true);
				}
			});
		return () => {
			cancelled = true;
		};
		// Re-run on connect/disconnect, not on every poll.
	}, [active, connected, vpn === undefined]);

	return { vpn, publicIp, ipError };
}
