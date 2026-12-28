//! Image decoding for widgets: WIC decoding from files, memory and data URLs, the daily photo
//! selection for the Photos widget, and the native file picker for choosing a custom photo.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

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
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};

use crate::calendar::LocalTime;

/// Decoded premultiplied BGRA image, capped to a sensible widget size.
#[derive(Clone)]
pub struct ImageFrame {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA pixels, `width * 4` bytes per row.
    pub pixels: Vec<u8>,
}

fn picture_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let profile = PathBuf::from(profile);
        dirs.push(profile.join("Pictures"));
        dirs.push(profile.join("OneDrive").join("Pictures"));
    }
    if let Some(public) = std::env::var_os("PUBLIC") {
        dirs.push(PathBuf::from(public).join("Pictures"));
    }
    dirs
}

fn is_image(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "bmp"
    )
}

fn collect_images(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if out.len() >= 300 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= 300 {
            return;
        }
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                collect_images(&path, depth - 1, out);
            }
        } else if is_image(&path) {
            out.push(path);
        }
    }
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

/// Loads the photo for today's date from the user's Pictures folders; returns `None` when there
/// are no readable images. Selection is deterministic per day, so no polling is required.
pub fn todays_photo(now: &LocalTime) -> Option<ImageFrame> {
    let mut files = Vec::new();
    for dir in picture_dirs() {
        collect_images(&dir, 1, &mut files);
    }
    files.sort();
    files.dedup();
    if files.is_empty() {
        return None;
    }
    let ordinal = (now.year.max(0) as usize)
        .wrapping_mul(372)
        .wrapping_add(now.month as usize * 31)
        .wrapping_add(now.day as usize);
    let start = ordinal % files.len();
    for offset in 0..files.len().min(6) {
        if let Some(frame) = decode_file(&files[(start + offset) % files.len()], 1024) {
            return Some(frame);
        }
    }
    None
}

/// Native file picker for choosing a Photos widget image. Returns the absolute path, or `None`
/// when cancelled. Must run on the host's COM STA thread.
pub fn pick_photo_file(owner: isize) -> Option<String> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let filters = [
            COMDLG_FILTERSPEC {
                pszName: w!("Images"),
                pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp"),
            },
            COMDLG_FILTERSPEC {
                pszName: w!("All files"),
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
