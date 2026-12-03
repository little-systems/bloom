//! VPN and public IP status for the notch.
//!
//! The VPN state comes from the network adapters (a connected Proton VPN,
//! WireGuard, OpenVPN... tunnel is an adapter that is up), so it is cheap and
//! offline. The public IP/country is looked up on demand and cached; the cache
//! is dropped whenever the VPN connects or disconnects, since the exit changes.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
    GAA_FLAG_SKIP_UNICAST, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::AF_UNSPEC;

const PUBLIC_IP_URL: &str = "https://ipapi.co/json/";
const PUBLIC_IP_TTL: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Serialize, Debug, PartialEq)]
pub struct VpnStatus {
    /// Product name derived from the adapter (e.g. "Proton VPN").
    pub name: String,
    pub connected: bool,
}

#[derive(Clone, Serialize, Debug, PartialEq)]
pub struct PublicIp {
    pub ip: String,
    pub country_code: String,
    pub country: String,
    pub city: String,
    pub org: String,
}

/// Maps an adapter description to a VPN product. Mesh networks such as
/// Tailscale are not a VPN exit, so they are never reported.
fn vpn_product(description: &str) -> Option<&'static str> {
    let d = description.to_lowercase();
    if d.contains("tailscale") || d.contains("zerotier") {
        return None;
    }
    [
        ("proton", "Proton VPN"),
        ("nordlynx", "NordVPN"),
        ("mullvad", "Mullvad"),
        ("cloudflare warp", "Cloudflare WARP"),
        ("wireguard", "WireGuard"),
        ("openvpn", "OpenVPN"),
        ("tap-windows", "OpenVPN"),
    ]
    .into_iter()
    .find(|(needle, _)| d.contains(needle))
    .map(|(_, name)| name)
}

/// (description, is up) for every adapter.
fn adapters() -> Vec<(String, bool)> {
    let flags = GAA_FLAG_SKIP_UNICAST
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    for _ in 0..3 {
        // u64 storage keeps the adapter structs aligned.
        let mut buffer = vec![0u64; size as usize / 8 + 1];
        let status = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                flags,
                None,
                Some(buffer.as_mut_ptr().cast()),
                &mut size,
            )
        };
        if status == 111 {
            // ERROR_BUFFER_OVERFLOW: `size` now holds the required length.
            continue;
        }
        if status != 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut node = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        while !node.is_null() {
            unsafe {
                let adapter = &*node;
                let description = adapter.Description.to_string().unwrap_or_default();
                out.push((description, adapter.OperStatus == IfOperStatusUp));
                node = adapter.Next;
            }
        }
        return out;
    }
    Vec::new()
}

fn vpn_from_adapters(adapters: &[(String, bool)]) -> Option<VpnStatus> {
    let mut found: Option<VpnStatus> = None;
    for (description, up) in adapters {
        let Some(name) = vpn_product(description) else {
            continue;
        };
        // A connected tunnel wins over an installed-but-idle one.
        if found.as_ref().is_none_or(|v| !v.connected && *up) {
            found = Some(VpnStatus {
                name: name.to_string(),
                connected: *up,
            });
        }
    }
    found
}

fn parse_public_ip(body: &str) -> Result<PublicIp, String> {
    let root: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    if root.get("error").and_then(Value::as_bool) == Some(true) {
        let reason = root
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("error");
        return Err(reason.to_string());
    }
    let text = |key: &str| {
        root.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let ip = text("ip");
    if ip.is_empty() {
        return Err("no ip in response".into());
    }
    Ok(PublicIp {
        ip,
        country_code: text("country_code"),
        country: text("country_name"),
        city: text("city"),
        org: text("org"),
    })
}

/// (VPN connected at lookup, when, result).
static PUBLIC_IP: Mutex<Option<(bool, Instant, PublicIp)>> = Mutex::new(None);

fn public_ip(vpn_connected: bool) -> Result<PublicIp, String> {
    if let Ok(guard) = PUBLIC_IP.lock() {
        if let Some((vpn, at, value)) = guard.as_ref() {
            if *vpn == vpn_connected && at.elapsed() < PUBLIC_IP_TTL {
                return Ok(value.clone());
            }
        }
    }
    let value = parse_public_ip(&crate::web::get_text(
        PUBLIC_IP_URL,
        Duration::from_secs(8),
    )?)?;
    if let Ok(mut guard) = PUBLIC_IP.lock() {
        *guard = Some((vpn_connected, Instant::now(), value.clone()));
    }
    Ok(value)
}

/// The VPN tunnel's state; `None` when no VPN adapter is installed.
#[tauri::command]
pub async fn get_vpn_status() -> Option<VpnStatus> {
    tauri::async_runtime::spawn_blocking(|| vpn_from_adapters(&adapters()))
        .await
        .ok()
        .flatten()
}

/// The Proton VPN client's launcher, when it is installed. Proton only creates
/// its tunnel adapter while connected, so this is how the panel finds the app
/// even when the VPN is off.
#[tauri::command]
pub fn get_proton_vpn_launcher() -> Option<String> {
    ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(|var| std::env::var(var).ok())
        .map(|root| {
            format!(
                "{}\\Proton\\VPN\\ProtonVPN.Launcher.exe",
                root.trim_end_matches('\\')
            )
        })
        .find(|path| std::path::Path::new(path).is_file())
}

#[tauri::command]
pub async fn get_public_ip() -> Result<PublicIp, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let connected = vpn_from_adapters(&adapters()).is_some_and(|vpn| vpn.connected);
        public_ip(connected)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_vpn_adapters_but_not_mesh_networks() {
        assert_eq!(vpn_product("Proton VPN Windows Tunnel"), Some("Proton VPN"));
        assert_eq!(vpn_product("WireGuard Tunnel"), Some("WireGuard"));
        assert_eq!(vpn_product("TAP-Windows Adapter V9"), Some("OpenVPN"));
        assert_eq!(vpn_product("Tailscale Tunnel"), None);
        assert_eq!(vpn_product("Intel(R) Ethernet Connection"), None);
    }

    #[test]
    fn connected_tunnel_wins_over_idle_one() {
        let adapters = vec![
            ("TAP-Windows Adapter V9".to_string(), false),
            ("Proton VPN Windows Tunnel".to_string(), true),
            ("Tailscale Tunnel".to_string(), true),
        ];
        assert_eq!(
            vpn_from_adapters(&adapters),
            Some(VpnStatus {
                name: "Proton VPN".into(),
                connected: true
            })
        );
        assert_eq!(vpn_from_adapters(&[]), None);
    }

    #[test]
    fn parses_public_ip_and_rate_limit_errors() {
        let ok = parse_public_ip(
            r#"{"ip":"1.2.3.4","country_code":"US","country_name":"United States","city":"New York City","org":"Proton AG"}"#,
        )
        .unwrap();
        assert_eq!(ok.country_code, "US");
        assert_eq!(ok.org, "Proton AG");
        assert_eq!(
            parse_public_ip(r#"{"error":true,"reason":"RateLimited"}"#),
            Err("RateLimited".into())
        );
    }
}

/// Network smoke tests: `cargo test -- --ignored live_` (not run in CI).
#[cfg(test)]
mod live_tests {
    use super::*;

    #[test]
    #[ignore]
    fn live_vpn_and_public_ip() {
        println!("{:?}", vpn_from_adapters(&adapters()));
        println!("{:?}", public_ip(false).unwrap());
    }
}
