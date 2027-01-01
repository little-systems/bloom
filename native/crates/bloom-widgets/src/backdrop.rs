//! Windows Composition backdrop effects implemented directly against `IGraphicsEffectD2D1Interop`
//! so host-backdrop glass needs no Win2D dependency. Supports Gaussian blur alone (frosted) or a
//! blur followed by a saturation-boost color matrix (liquid glass).

use std::sync::Mutex;

use windows::core::{implement, Interface, Result, GUID, HSTRING, PCWSTR};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{
    IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl,
};
use windows::Win32::Foundation::{E_INVALIDARG, E_POINTER};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1ColorMatrix, CLSID_D2D1GaussianBlur, Common::D2D1_BORDER_MODE_HARD,
    D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED,
};
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl, GRAPHICS_EFFECT_PROPERTY_MAPPING,
    GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
};
use windows::UI::Composition::{
    CompositionBackdropBrush, CompositionBrush, CompositionEffectSourceParameter, Compositor,
};

enum EffectKind {
    Blur(f32),
    Saturation(f32),
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    name: Mutex<HSTRING>,
    sources: Vec<IGraphicsEffectSource>,
    kind: EffectKind,
}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    fn SetName(&self, name: &HSTRING) -> Result<()> {
        *self.name.lock().unwrap_or_else(|e| e.into_inner()) = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(match self.kind {
            EffectKind::Blur(_) => CLSID_D2D1GaussianBlur,
            EffectKind::Saturation(_) => CLSID_D2D1ColorMatrix,
        })
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        if name.is_null() || index.is_null() || mapping.is_null() {
            return Err(E_POINTER.into());
        }
        let property_name =
            unsafe { name.to_string() }.map_err(|_| windows::core::Error::from(E_INVALIDARG))?;
        let property = match (&self.kind, property_name.as_str()) {
            (EffectKind::Blur(_), "BlurAmount") => 0,
            (EffectKind::Blur(_), "Optimization") => 1,
            (EffectKind::Blur(_), "BorderMode") => 2,
            (EffectKind::Saturation(_), "ColorMatrix") => 0,
            _ => return Err(E_INVALIDARG.into()),
        };
        unsafe {
            index.write(property);
            mapping.write(GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT);
        }
        Ok(())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(match self.kind {
            EffectKind::Blur(_) => 3,
            EffectKind::Saturation(_) => 1,
        })
    }

    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match &self.kind {
            EffectKind::Blur(sigma) => match index {
                0 => PropertyValue::CreateSingle(*sigma)?.cast(),
                1 => PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?
                    .cast(),
                2 => PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD.0 as u32)?.cast(),
                _ => Err(E_INVALIDARG.into()),
            },
            EffectKind::Saturation(amount) => {
                if index != 0 {
                    return Err(E_INVALIDARG.into());
                }
                // D2D1_COLOR_MATRIX: 4 rows (R,G,B,A) × 5 columns (r,g,b,a,offset), row-major.
                let s = *amount;
                let inv = 1.0 - s;
                let (lr, lg, lb) = (0.2126_f32, 0.7152_f32, 0.0722_f32);
                let matrix = [
                    lr * inv + s,
                    lg * inv,
                    lb * inv,
                    0.0,
                    0.0,
                    lr * inv,
                    lg * inv + s,
                    lb * inv,
                    0.0,
                    0.0,
                    lr * inv,
                    lg * inv,
                    lb * inv + s,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    1.0,
                    0.0,
                ];
                PropertyValue::CreateSingleArray(&matrix)?.cast()
            }
        }
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        self.sources
            .get(index as usize)
            .cloned()
            .ok_or_else(|| E_INVALIDARG.into())
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.len() as u32)
    }
}

fn gaussian_blur(source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
    Effect {
        name: Mutex::new(HSTRING::from("WidgetBackdropBlur")),
        sources: vec![source],
        kind: EffectKind::Blur(sigma),
    }
    .into()
}

fn saturation_boost(source: IGraphicsEffectSource, amount: f32) -> IGraphicsEffect {
    Effect {
        name: Mutex::new(HSTRING::from("WidgetBackdropSaturation")),
        sources: vec![source],
        kind: EffectKind::Saturation(amount),
    }
    .into()
}

/// Builds a reusable host-backdrop effect brush for card backgrounds. `saturation` above 1 adds
/// the extra color pop of liquid glass. Returns an error when the system cannot provide host
/// backdrop or composition effects; callers fall back to the flat fill.
pub fn host_backdrop_blur(
    compositor: &Compositor,
    sigma: f32,
    saturation: Option<f32>,
) -> Result<CompositionBrush> {
    let source_name = HSTRING::from("source");
    let parameter = CompositionEffectSourceParameter::Create(&source_name)?;
    let source: IGraphicsEffectSource = parameter.cast()?;
    let mut effect = gaussian_blur(source, sigma);
    if let Some(amount) = saturation {
        let blurred: IGraphicsEffectSource = effect.cast()?;
        effect = saturation_boost(blurred, amount);
    }
    let factory = compositor.CreateEffectFactory(&effect)?;
    let brush = factory.CreateBrush()?;
    let backdrop: CompositionBackdropBrush = compositor.CreateHostBackdropBrush()?;
    brush.SetSourceParameter(&source_name, &backdrop)?;
    brush.cast()
}
