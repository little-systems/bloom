//! Launch-at-login via a per-user Task Scheduler logon task.
//!
//! Bloom used to register itself under `HKCU\...\CurrentVersion\Run`. Explorer
//! processes that key serially and throttled — machine entries first, then the
//! user's, waiting for the system to go idle in between — which delayed Bloom by
//! 1–2 minutes after the desktop appeared, leaving the native taskbar on screen.
//! A logon task starts as soon as the user signs in, independent of that queue.
//!
//! The task runs Bloom with [`AUTOSTART_ARG`] so `main` can wait for Explorer's
//! taskbar before initializing (a logon task can fire before the shell exists).

use std::os::windows::process::CommandExt;
use std::process::Command;

use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, HKEY_CURRENT_USER, RRF_RT_ANY, RRF_RT_REG_BINARY,
};

/// Command-line flag passed by the logon task.
pub const AUTOSTART_ARG: &str = "--autostart";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LEGACY_RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const LEGACY_APPROVED_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
/// Value name the former tauri-plugin-autostart registration used.
const LEGACY_VALUE: PCWSTR = w!("bloom");

/// One task per Windows account, so several users on one PC don't overwrite
/// each other's task (tasks live in a machine-wide namespace).
fn task_name() -> String {
    task_name_for(&std::env::var("USERNAME").unwrap_or_default())
}

fn task_name_for(user: &str) -> String {
    // Task names reject the characters Windows also forbids in file names.
    let safe: String = user
        .chars()
        .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    if safe.trim().is_empty() {
        "Bloom autostart".to_string()
    } else {
        format!("Bloom autostart ({safe})")
    }
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Task definition: logon trigger for this user, no delay, normal priority
/// (tasks default to below-normal), no time limit, never stopped on battery.
fn task_xml(user_id: &str, exe: &str) -> String {
    let user_id = xml_escape(user_id);
    let exe = xml_escape(exe);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Starts Bloom when you sign in.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user_id}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user_id}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{exe}"</Command>
      <Arguments>{AUTOSTART_ARG}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn schtasks(args: &[&str]) -> std::io::Result<std::process::Output> {
    Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
}

pub fn is_enabled() -> bool {
    schtasks(&["/Query", "/TN", &task_name()]).is_ok_and(|out| out.status.success())
}

/// Creates (or rewrites) the logon task so it points at the running executable.
pub fn enable() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let user = std::env::var("USERNAME").map_err(|e| e.to_string())?;
    let user_id = match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.is_empty() => format!("{domain}\\{user}"),
        _ => user,
    };
    let xml = task_xml(&user_id, &exe.to_string_lossy());

    // schtasks reads the definition from a file; Task Scheduler expects UTF-16.
    let path = std::env::temp_dir().join(format!("bloom-autostart-{}.xml", std::process::id()));
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;

    let result = schtasks(&[
        "/Create",
        "/TN",
        &task_name(),
        "/XML",
        &path.to_string_lossy(),
        "/F",
    ]);
    let _ = std::fs::remove_file(&path);

    let out = result.map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    remove_legacy_run_entry();
    Ok(())
}

pub fn disable() -> Result<(), String> {
    remove_legacy_run_entry();
    if !is_enabled() {
        return Ok(());
    }
    let out = schtasks(&["/Delete", "/TN", &task_name(), "/F"]).map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Explorer marks a startup entry disabled (e.g. from Task Manager) by setting
/// the low bit of the first byte of its StartupApproved value.
// Only called from release builds (see main.rs).
#[cfg_attr(debug_assertions, allow(dead_code))]
fn approved_flag_enabled(first_byte: Option<u8>) -> bool {
    first_byte.is_none_or(|b| b & 1 == 0)
}

// Only called from release builds (see main.rs).
#[cfg_attr(debug_assertions, allow(dead_code))]
fn legacy_run_entry_state() -> Option<bool> {
    unsafe {
        let mut size = 0u32;
        let exists = RegGetValueW(
            HKEY_CURRENT_USER,
            LEGACY_RUN_KEY,
            LEGACY_VALUE,
            RRF_RT_ANY,
            None,
            None,
            Some(&mut size),
        )
        .is_ok();
        if !exists {
            return None;
        }

        let mut flags = [0u8; 12];
        let mut flags_size = flags.len() as u32;
        let first_byte = RegGetValueW(
            HKEY_CURRENT_USER,
            LEGACY_APPROVED_KEY,
            LEGACY_VALUE,
            RRF_RT_REG_BINARY,
            None,
            Some(flags.as_mut_ptr().cast()),
            Some(&mut flags_size),
        )
        .is_ok()
        .then_some(flags[0]);
        Some(approved_flag_enabled(first_byte))
    }
}

fn remove_legacy_run_entry() {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, LEGACY_RUN_KEY, LEGACY_VALUE);
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, LEGACY_APPROVED_KEY, LEGACY_VALUE);
    }
}

/// Release builds only: move a legacy `Run` registration to the logon task and
/// keep an existing task pointed at this executable (the install path can
/// change, and a `tauri dev` session may have registered the debug binary).
// Only called from release builds (see main.rs).
#[cfg_attr(debug_assertions, allow(dead_code))]
pub fn migrate_and_refresh() {
    let legacy = legacy_run_entry_state();
    let wanted = match legacy {
        Some(enabled) => enabled,
        None => is_enabled(),
    };
    let result = if wanted { enable() } else { disable() };
    if let Err(error) = result {
        crate::diagnostics::record("autostart_refresh", &error);
    }
}

/// Logon tasks can fire before Explorer has created its taskbar. Bloom hides
/// that taskbar and registers AppBars during init, so give the shell a moment.
pub fn wait_for_shell() {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    for _ in 0..120 {
        if unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    crate::diagnostics::record("autostart", "taskbar not found after 30s; continuing");
}

#[tauri::command]
pub async fn autostart_is_enabled() -> bool {
    tauri::async_runtime::spawn_blocking(is_enabled)
        .await
        .unwrap_or(false)
}

#[tauri::command]
pub async fn autostart_set(enabled: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || if enabled { enable() } else { disable() })
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_name_is_per_user_and_strips_reserved_characters() {
        assert_eq!(task_name_for("Admin"), "Bloom autostart (Admin)");
        assert_eq!(task_name_for("a<b>:c"), "Bloom autostart (abc)");
        assert_eq!(task_name_for(""), "Bloom autostart");
    }

    #[test]
    fn task_xml_escapes_and_passes_the_autostart_flag() {
        let xml = task_xml("PC\\Tom & Jerry", "C:\\Apps\\R&D\\bloom.exe");
        assert!(xml.contains("<UserId>PC\\Tom &amp; Jerry</UserId>"));
        assert!(xml.contains("<Command>\"C:\\Apps\\R&amp;D\\bloom.exe\"</Command>"));
        assert!(xml.contains(&format!("<Arguments>{AUTOSTART_ARG}</Arguments>")));
        assert!(xml.contains("<Priority>4</Priority>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
    }

    #[test]
    fn startup_approved_low_bit_means_disabled() {
        assert!(approved_flag_enabled(None));
        assert!(approved_flag_enabled(Some(0x02)));
        assert!(approved_flag_enabled(Some(0x06)));
        assert!(!approved_flag_enabled(Some(0x03)));
        assert!(!approved_flag_enabled(Some(0x01)));
    }
}
