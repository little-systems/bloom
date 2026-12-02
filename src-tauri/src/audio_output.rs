//! The computer's audio outputs, for the notch's output picker.
//!
//! Lists the active render endpoints and makes one of them the default for
//! every role. Windows has no public API for changing the default endpoint:
//! the Sound control panel, and every switcher built on it, uses the
//! undocumented `IPolicyConfig` interface, which has kept its layout since
//! Windows 7. It's declared here.
//!
//! An endpoint notification client sends `audio-outputs-changed` when an
//! output appears, goes away or becomes the default, so an open picker
//! follows changes made elsewhere.

use serde::Serialize;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use windows::core::{implement, HSTRING, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, EDataFlow, ERole, IMMDevice,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
    PKEY_AudioEndpoint_FormFactor, DEVICE_STATE, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantToStringAlloc, PropVariantToUInt32,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};

/// How long endpoint changes are gathered before the picker is told: one
/// switch fires a default change for each role.
const GATHER: Duration = Duration::from_millis(300);

/// An output the picker can switch to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AudioOutput {
    /// The endpoint id Windows uses (`{0.0.0.00000000}.{guid}`).
    pub id: String,
    /// Its name in Windows' Sound settings, e.g. "Speakers (Realtek(R) Audio)".
    pub name: String,
    /// What it looks like, for the row's icon.
    pub kind: &'static str,
    /// Whether sound plays through it now.
    pub is_default: bool,
}

/// The icon kind for an endpoint's form factor (`EndpointFormFactor`).
pub fn kind_for(form_factor: u32) -> &'static str {
    match form_factor {
        1 | 2 => "speakers", // Speakers, LineLevel
        3 => "headphones",   // Headphones
        5 | 6 => "headset",  // Headset, Handset
        9 => "display",      // DigitalAudioDisplayDevice (HDMI, DisplayPort)
        7 | 8 => "digital",  // UnknownDigitalPassthrough, SPDIF
        _ => "other",
    }
}

/// The default output first, then the rest by name.
pub fn sort_outputs(mut outputs: Vec<AudioOutput>) -> Vec<AudioOutput> {
    outputs.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    outputs
}

mod policy_config {
    //! `IPolicyConfig`, as the Sound control panel uses it. Only
    //! `SetDefaultEndpoint` is called; the methods before it hold its place in
    //! the vtable.
    #![allow(dead_code, non_snake_case, clippy::upper_case_acronyms)]

    use std::ffi::c_void;
    use windows::core::{interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT, PCWSTR};
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::ERole;

    pub const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

    #[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub unsafe trait IPolicyConfig: IUnknown {
        fn GetMixFormat(&self, device: PCWSTR, format: *mut *mut c_void) -> HRESULT;
        fn GetDeviceFormat(
            &self,
            device: PCWSTR,
            default: i32,
            format: *mut *mut c_void,
        ) -> HRESULT;
        fn ResetDeviceFormat(&self, device: PCWSTR) -> HRESULT;
        fn SetDeviceFormat(
            &self,
            device: PCWSTR,
            endpoint: *mut c_void,
            mix: *mut c_void,
        ) -> HRESULT;
        fn GetProcessingPeriod(
            &self,
            device: PCWSTR,
            default: i32,
            default_period: *mut i64,
            min_period: *mut i64,
        ) -> HRESULT;
        fn SetProcessingPeriod(&self, device: PCWSTR, period: *mut i64) -> HRESULT;
        fn GetShareMode(&self, device: PCWSTR, mode: *mut c_void) -> HRESULT;
        fn SetShareMode(&self, device: PCWSTR, mode: *mut c_void) -> HRESULT;
        fn GetPropertyValue(
            &self,
            device: PCWSTR,
            store: i32,
            key: *const PROPERTYKEY,
            value: *mut c_void,
        ) -> HRESULT;
        fn SetPropertyValue(
            &self,
            device: PCWSTR,
            store: i32,
            key: *const PROPERTYKEY,
            value: *mut c_void,
        ) -> HRESULT;
        fn SetDefaultEndpoint(&self, device: PCWSTR, role: ERole) -> HRESULT;
        fn SetEndpointVisibility(&self, device: PCWSTR, visible: i32) -> HRESULT;
    }

    /// Makes `device` the default endpoint for `role`.
    pub unsafe fn set_default_endpoint(
        policy: &IPolicyConfig,
        device: PCWSTR,
        role: ERole,
    ) -> windows::core::Result<()> {
        policy.SetDefaultEndpoint(device, role).ok()
    }
}

/// Runs `f` on a blocking thread with COM initialized.
async fn with_com<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || unsafe {
        let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = f();
        if initialized {
            CoUninitialize();
        }
        result
    })
    .await
    .map_err(|e| e.to_string())?
}

fn enumerator() -> Result<IMMDeviceEnumerator, String> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string()) }
}

fn device_id(device: &IMMDevice) -> Option<String> {
    unsafe {
        let id = device.GetId().ok()?;
        let result = id.to_string().ok();
        CoTaskMemFree(Some(id.0 as *const _));
        result
    }
}

fn string_prop(device: &IMMDevice, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let value = device
            .OpenPropertyStore(STGM_READ)
            .ok()?
            .GetValue(key)
            .ok()?;
        let text = PropVariantToStringAlloc(&value).ok()?;
        let result = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const _));
        result
    }
}

fn form_factor(device: &IMMDevice) -> u32 {
    unsafe {
        device
            .OpenPropertyStore(STGM_READ)
            .and_then(|store| store.GetValue(&PKEY_AudioEndpoint_FormFactor))
            .and_then(|v| PropVariantToUInt32(&v))
            .unwrap_or(10)
    }
}

/// The active outputs, the default one first.
#[tauri::command]
pub async fn audio_output_list() -> Result<Vec<AudioOutput>, String> {
    with_com(|| unsafe {
        let enumerator = enumerator()?;
        let default_id = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .ok()
            .and_then(|d| device_id(&d));
        let devices = enumerator
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .map_err(|e| e.to_string())?;
        let mut outputs = Vec::new();
        for i in 0..devices.GetCount().unwrap_or(0) {
            let Ok(device) = devices.Item(i) else {
                continue;
            };
            let Some(id) = device_id(&device) else {
                continue;
            };
            outputs.push(AudioOutput {
                is_default: default_id.as_deref() == Some(id.as_str()),
                name: string_prop(&device, &PKEY_Device_FriendlyName).unwrap_or_else(|| id.clone()),
                kind: kind_for(form_factor(&device)),
                id,
            });
        }
        Ok(sort_outputs(outputs))
    })
    .await
}

/// Makes `id` the default output for every role, as the Sound settings do,
/// then sends the new output's volume so the sliders follow it at once (the
/// volume worker only notices the new device on its next check).
#[tauri::command]
pub async fn audio_output_set_default(app: AppHandle, id: String) -> Result<(), String> {
    set_default(id).await?;
    if let Ok(state) = crate::commands::get_volume_state().await {
        let _ = app.emit("volume-change", state);
    }
    Ok(())
}

async fn set_default(id: String) -> Result<(), String> {
    with_com(move || unsafe {
        use policy_config::{set_default_endpoint, IPolicyConfig, CLSID_POLICY_CONFIG};
        // Only an active output may become the default.
        let device = enumerator()?
            .GetDevice(&HSTRING::from(id.as_str()))
            .map_err(|_| "not-found".to_string())?;
        if device.GetState().map_err(|e| e.to_string())? != DEVICE_STATE_ACTIVE {
            return Err("not-found".into());
        }
        let policy: IPolicyConfig =
            CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let wide = HSTRING::from(id.as_str());
        for role in [eConsole, eMultimedia, eCommunications] {
            set_default_endpoint(&policy, PCWSTR(wide.as_ptr()), role)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
}

static APP: OnceLock<AppHandle> = OnceLock::new();

#[implement(IMMNotificationClient)]
struct Client {
    tx: Mutex<Sender<()>>,
}

impl Client {
    fn changed(&self) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(());
        }
    }
}

impl IMMNotificationClient_Impl for Client_Impl {
    fn OnDeviceStateChanged(
        &self,
        _id: &PCWSTR,
        _state: DEVICE_STATE,
    ) -> windows::core::Result<()> {
        self.changed();
        Ok(())
    }
    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        self.changed();
        Ok(())
    }
    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        self.changed();
        Ok(())
    }
    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        _role: ERole,
        _id: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender {
            self.changed();
        }
        Ok(())
    }
    fn OnPropertyValueChanged(
        &self,
        _id: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Emits `audio-outputs-changed` when the outputs or the default one change.
pub fn setup_audio_output_notifications(app: AppHandle) {
    let _ = APP.set(app);
    std::thread::spawn(|| {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let (tx, rx) = channel::<()>();
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                std::thread::sleep(GATHER);
                while rx.try_recv().is_ok() {}
                if let Some(app) = APP.get() {
                    let _ = app.emit("audio-outputs-changed", ());
                }
            }
        });
        let Ok(enumerator) = enumerator() else {
            return;
        };
        let client: IMMNotificationClient = Client { tx: Mutex::new(tx) }.into();
        unsafe {
            if enumerator
                .RegisterEndpointNotificationCallback(&client)
                .is_err()
            {
                return;
            }
        }
        // COM objects can't live in a static, so this thread keeps the
        // registration alive for the app's lifetime.
        let _kept = (enumerator, client);
        loop {
            std::thread::park();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(name: &str, is_default: bool) -> AudioOutput {
        AudioOutput {
            id: name.into(),
            name: name.into(),
            kind: "speakers",
            is_default,
        }
    }

    #[test]
    fn maps_form_factors_to_icon_kinds() {
        assert_eq!(kind_for(1), "speakers");
        assert_eq!(kind_for(2), "speakers");
        assert_eq!(kind_for(3), "headphones");
        assert_eq!(kind_for(5), "headset");
        assert_eq!(kind_for(9), "display");
        assert_eq!(kind_for(8), "digital");
        assert_eq!(kind_for(10), "other");
        assert_eq!(kind_for(0), "other");
    }

    #[test]
    fn puts_the_default_output_first_then_sorts_by_name() {
        let sorted = sort_outputs(vec![
            output("speakers", false),
            output("Monitor", false),
            output("Headphones", true),
        ]);
        let names: Vec<_> = sorted.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["Headphones", "Monitor", "speakers"]);
    }
}
