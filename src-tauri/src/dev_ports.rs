//! Local servers for the notch: listening TCP ports and the process behind
//! each, with a guarded "stop" action.
//!
//! Windows components (anything under the Windows directory) and the dynamic
//! port range are left out: they are system plumbing and ephemeral listeners,
//! not the dev servers and databases this panel is for.

use std::collections::BTreeMap;

use serde::Serialize;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};

const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;
/// IANA dynamic/private range: ephemeral listeners, rarely a server you run.
const DYNAMIC_PORT_START: u16 = 49152;

#[derive(Clone, Serialize, Debug, PartialEq)]
pub struct ListeningPort {
    pub port: u16,
    pub pid: u32,
    pub process: String,
    /// True when reachable only from this PC (bound to loopback).
    pub local_only: bool,
}

/// Raw rows of the listener table for one address family.
fn listener_rows(family: u32) -> Vec<(u16, u32, bool)> {
    let mut size = 0u32;
    unsafe {
        GetExtendedTcpTable(
            None,
            &mut size,
            false,
            family,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
    }
    // u32 storage keeps rows aligned; leave room for listeners opened meanwhile.
    let mut buffer = vec![0u32; size as usize / 4 + 256];
    size = (buffer.len() * 4) as u32;
    let status = unsafe {
        GetExtendedTcpTable(
            Some(buffer.as_mut_ptr().cast()),
            &mut size,
            false,
            family,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        )
    };
    if status != 0 {
        return Vec::new();
    }
    let count = buffer[0] as usize;
    let room = (buffer.len() - 1) * 4;
    let port = |value: u32| u16::from_be(value as u16);
    unsafe {
        if family == AF_INET {
            let rows = std::slice::from_raw_parts(
                buffer.as_ptr().add(1).cast::<MIB_TCPROW_OWNER_PID>(),
                count.min(room / std::mem::size_of::<MIB_TCPROW_OWNER_PID>()),
            );
            rows.iter()
                .map(|row| {
                    // dwLocalAddr is in network byte order: first octet is the low byte.
                    let loopback = (row.dwLocalAddr & 0xFF) == 127;
                    (port(row.dwLocalPort), row.dwOwningPid, loopback)
                })
                .collect()
        } else {
            let rows = std::slice::from_raw_parts(
                buffer.as_ptr().add(1).cast::<MIB_TCP6ROW_OWNER_PID>(),
                count.min(room / std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>()),
            );
            rows.iter()
                .map(|row| {
                    let mut loopback = [0u8; 16];
                    loopback[15] = 1;
                    (
                        port(row.dwLocalPort),
                        row.dwOwningPid,
                        row.ucLocalAddr == loopback,
                    )
                })
                .collect()
        }
    }
}

fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        ok.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn windows_dir() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    format!("{}\\", root.trim_end_matches('\\')).to_lowercase()
}

fn is_system_path(path: &str, windows_dir: &str) -> bool {
    path.to_lowercase().starts_with(windows_dir)
}

fn process_name(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    file.strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))
        .unwrap_or(file)
        .to_string()
}

/// Merges IPv4/IPv6 rows: one entry per (port, pid); it is local-only only if
/// every socket for it is bound to loopback.
fn merge_rows(rows: impl IntoIterator<Item = (u16, u32, bool)>) -> BTreeMap<(u16, u32), bool> {
    let mut merged = BTreeMap::new();
    for (port, pid, loopback) in rows {
        if port >= DYNAMIC_PORT_START || pid <= 4 {
            continue;
        }
        merged
            .entry((port, pid))
            .and_modify(|local: &mut bool| *local &= loopback)
            .or_insert(loopback);
    }
    merged
}

fn listening_ports() -> Vec<ListeningPort> {
    let own_pid = std::process::id();
    let windows_dir = windows_dir();
    let rows = listener_rows(AF_INET)
        .into_iter()
        .chain(listener_rows(AF_INET6));
    merge_rows(rows)
        .into_iter()
        .filter(|((_, pid), _)| *pid != own_pid)
        .filter_map(|((port, pid), local_only)| {
            // Unreadable owners are protected system processes.
            let path = process_path(pid)?;
            if is_system_path(&path, &windows_dir) {
                return None;
            }
            Some(ListeningPort {
                port,
                pid,
                process: process_name(&path),
                local_only,
            })
        })
        .collect()
}

#[tauri::command]
pub async fn get_listening_ports() -> Vec<ListeningPort> {
    tauri::async_runtime::spawn_blocking(listening_ports)
        .await
        .unwrap_or_default()
}

/// Stops the process listening on `port`. The PID must still own that port,
/// so a stale list can't kill a process that reused the PID.
#[tauri::command]
pub async fn stop_listening_process(port: u16, pid: u32) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let still_owner = listening_ports()
            .iter()
            .any(|entry| entry.port == port && entry.pid == pid);
        if !still_owner {
            return Err("process no longer listens on that port".into());
        }
        unsafe {
            let process = OpenProcess(PROCESS_TERMINATE, false, pid).map_err(|e| e.to_string())?;
            let result = TerminateProcess(process, 1).map_err(|e| e.to_string());
            let _ = CloseHandle(process);
            result
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_dedupes_families_and_drops_noise() {
        let merged = merge_rows([
            (1420, 100, true),
            (1420, 100, false),
            (5432, 200, true),
            (5432, 200, true),
            (135, 4, false),
            (50000, 300, false),
        ]);
        assert_eq!(merged.len(), 2);
        assert!(!merged[&(1420, 100)]);
        assert!(merged[&(5432, 200)]);
    }

    #[test]
    fn system_paths_and_names() {
        let dir = "c:\\windows\\";
        assert!(is_system_path("C:\\Windows\\System32\\svchost.exe", dir));
        assert!(!is_system_path("C:\\Program Files\\nodejs\\node.exe", dir));
        assert_eq!(process_name("C:\\Program Files\\nodejs\\node.exe"), "node");
        assert_eq!(process_name("C:\\x\\Postgres.EXE"), "Postgres");
        assert_eq!(process_name("bun"), "bun");
    }
}

/// Machine smoke test: `cargo test -- --ignored live_` (not run in CI).
#[cfg(test)]
mod live_tests {
    #[test]
    #[ignore]
    fn live_listening_ports() {
        for entry in super::listening_ports() {
            println!("{entry:?}");
        }
    }
}
