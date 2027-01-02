//! Image decoding for widgets: WIC decoding from files, memory and data URLs, embedded device-art
//! renders for the Battery widget, and the native file picker for choosing a Photos image.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;

use base64::Engine as _;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GENERIC_READ, HWND};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapDecoder, IWICFormatConverter,
    IWICImagingFactory, IWICPalette, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST,
    FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};

/// Decoded premultiplied BGRA image, capped to a sensible widget size.
#[derive(Clone)]
pub struct ImageFrame {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA pixels, `width * 4` bytes per row.
    pub pixels: Vec<u8>,
}

unsafe fn frame_from_converter(
    factory: &IWICImagingFactory,
    converter: &IWICFormatConverter,
    max_side: u32,
) -> Option<ImageFrame> {
    let (mut width, mut height) = (0u32, 0u32);
    converter.GetSize(&mut width, &mut height).ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    let factor = (max_side as f32 / width.max(height) as f32).min(1.0);
    let target_w = ((width as f32 * factor).round() as u32).max(1);
    let target_h = ((height as f32 * factor).round() as u32).max(1);
    let scaler = factory.CreateBitmapScaler().ok()?;
    scaler
        .Initialize(
            converter,
            target_w,
            target_h,
            WICBitmapInterpolationModeFant,
        )
        .ok()?;
    let stride = target_w * 4;
    let mut pixels = vec![0u8; (stride as usize) * (target_h as usize)];
    scaler
        .CopyPixels(std::ptr::null(), stride, &mut pixels)
        .ok()?;
    Some(ImageFrame {
        width: target_w,
        height: target_h,
        pixels,
    })
}

unsafe fn convert_frame(
    factory: &IWICImagingFactory,
    frame: &windows::Win32::Graphics::Imaging::IWICBitmapFrameDecode,
    max_side: u32,
) -> Option<ImageFrame> {
    let converter = factory.CreateFormatConverter().ok()?;
    converter
        .Initialize(
            frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None::<&IWICPalette>,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
        .ok()?;
    frame_from_converter(factory, &converter, max_side)
}

pub fn decode_file(path: &Path, max_side: u32) -> Option<ImageFrame> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder: IWICBitmapDecoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        convert_frame(&factory, &frame, max_side)
    }
}

pub fn decode_bytes(bytes: &[u8], max_side: u32) -> Option<ImageFrame> {
    if bytes.is_empty() {
        return None;
    }
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder: IWICBitmapDecoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        convert_frame(&factory, &frame, max_side)
    }
}

/// Decodes a `data:image/...;base64,...` URL (Bloom's artwork / source-icon format).
pub fn decode_data_url(url: &str, max_side: u32) -> Option<ImageFrame> {
    let (meta, payload) = url.split_once(',')?;
    if !meta.contains(";base64") {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .ok()?;
    decode_bytes(&bytes, max_side)
}

/// Decoded renders of Bloom's existing device art (pre-rendered from `src/devices/art.ts` and the
/// earbud case geometry), embedded so the Battery widget can show the same device visuals as the
/// notch/dock Connected devices panel without a WebView.
pub fn device_art(kind: &str) -> Option<&'static ImageFrame> {
    static STEM_BUDS: OnceLock<Option<ImageFrame>> = OnceLock::new();
    static ROUND_BUDS: OnceLock<Option<ImageFrame>> = OnceLock::new();
    static HEADPHONES: OnceLock<Option<ImageFrame>> = OnceLock::new();
    static SPEAKER: OnceLock<Option<ImageFrame>> = OnceLock::new();
    static PHONE: OnceLock<Option<ImageFrame>> = OnceLock::new();
    static CONTROLLER: OnceLock<Option<ImageFrame>> = OnceLock::new();
    static WATCH: OnceLock<Option<ImageFrame>> = OnceLock::new();
    static MOUSE: OnceLock<Option<ImageFrame>> = OnceLock::new();
    static KEYBOARD: OnceLock<Option<ImageFrame>> = OnceLock::new();
    static DEVICE: OnceLock<Option<ImageFrame>> = OnceLock::new();
    fn load(
        bytes: &'static [u8],
        slot: &'static OnceLock<Option<ImageFrame>>,
    ) -> Option<&'static ImageFrame> {
        slot.get_or_init(|| decode_bytes(bytes, 128)).as_ref()
    }
    match kind {
        "stem-buds" => load(
            include_bytes!("../assets/devices/stem-buds.png"),
            &STEM_BUDS,
        ),
        "round-buds" => load(
            include_bytes!("../assets/devices/round-buds.png"),
            &ROUND_BUDS,
        ),
        "headphones" => load(
            include_bytes!("../assets/devices/headphones.png"),
            &HEADPHONES,
        ),
        "speaker" => load(include_bytes!("../assets/devices/speaker.png"), &SPEAKER),
        "phone" => load(include_bytes!("../assets/devices/phone.png"), &PHONE),
        "controller" => load(
            include_bytes!("../assets/devices/controller.png"),
            &CONTROLLER,
        ),
        "watch" | "wearable" => load(include_bytes!("../assets/devices/watch.png"), &WATCH),
        "mouse" => load(include_bytes!("../assets/devices/mouse.png"), &MOUSE),
        "keyboard" => load(include_bytes!("../assets/devices/keyboard.png"), &KEYBOARD),
        _ => load(include_bytes!("../assets/devices/device.png"), &DEVICE),
    }
}

fn wide_string(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

/// Native file picker for choosing a Photos widget image. Returns the absolute path, or `None`
/// when cancelled. Must run on the host's COM STA thread.
pub fn pick_photo_file(
    owner: isize,
    title: &str,
    images_label: &str,
    all_files_label: &str,
) -> Option<String> {
    let title = wide_string(title);
    let images = wide_string(images_label);
    let all_files = wide_string(all_files_label);
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
        let filters = [
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(images.as_ptr()),
                pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp"),
            },
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(all_files.as_ptr()),
                pszSpec: w!("*.*"),
            },
        ];
        let _ = dialog.SetFileTypes(&filters);
        dialog
            .Show(Some(HWND(owner as *mut core::ffi::c_void)))
            .ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const core::ffi::c_void));
        path.filter(|path| !path.trim().is_empty())
    }
}

/// Native folder picker for Photos slideshow folders. Supports selecting multiple folders and
/// returns their absolute paths (empty when cancelled). Must run on the host's COM STA thread.
pub fn pick_folders(owner: isize, title: &str) -> Vec<String> {
    let title = wide_string(title);
    unsafe {
        let Ok(dialog) =
            CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
        else {
            return Vec::new();
        };
        let options = dialog.GetOptions().unwrap_or_default()
            | FOS_PICKFOLDERS
            | FOS_ALLOWMULTISELECT
            | FOS_FORCEFILESYSTEM
            | FOS_PATHMUSTEXIST;
        let _ = dialog.SetOptions(options);
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
        if dialog
            .Show(Some(HWND(owner as *mut core::ffi::c_void)))
            .is_err()
        {
            return Vec::new();
        }
        let Ok(results) = dialog.GetResults() else {
            return Vec::new();
        };
        let Ok(count) = results.GetCount() else {
            return Vec::new();
        };
        let mut folders = Vec::new();
        for index in 0..count {
            let Ok(item) = results.GetItemAt(index) else {
                continue;
            };
            let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) else {
                continue;
            };
            if let Ok(path) = name.to_string() {
                let path = path.trim().to_string();
                if !path.is_empty() {
                    folders.push(path);
                }
            }
            CoTaskMemFree(Some(name.0 as *const core::ffi::c_void));
        }
        folders
    }
}
