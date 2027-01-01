//! Minimal Direct2D/DirectWrite content layers on the Windows compositor.
//!
//! Patterned after Smooth's `compose/gfx.rs` (MIT OR Apache-2.0) via Bloom's native-notch spike: a
//! WARP D3D11 device feeds a Direct2D device; `CompositionGraphicsDevice` turns drawings into
//! composition surfaces. Content is painted once per state change and then moved by the compositor.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use windows::core::*;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::{HMODULE, POINT};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::UI::Composition::*;
use windows_numerics::{Matrix3x2, Vector2};

use crate::settings::BlurStyle;

struct BackdropCache {
    ready: Cell<bool>,
    brush: RefCell<Option<CompositionBrush>>,
}

impl BackdropCache {
    fn new() -> Self {
        Self {
            ready: Cell::new(false),
            brush: RefCell::new(None),
        }
    }
}

pub struct Gfx {
    pub compositor: Compositor,
    pub dwrite: IDWriteFactory,
    pub round: ID2D1StrokeStyle,
    _device: ID2D1Device,
    _d3d: ID3D11Device,
    surfaces: CompositionGraphicsDevice,
    backdrop_frosted: BackdropCache,
    backdrop_liquid: BackdropCache,
}

/// WARP keeps painting on the CPU and avoids pulling in a hardware D2D driver device; the system
/// compositor still moves every finished surface on the GPU.
fn d3d_device() -> Result<ID3D11Device> {
    unsafe {
        let mut dev = None;
        let mut last = Error::empty();
        for kind in [D3D_DRIVER_TYPE_WARP, D3D_DRIVER_TYPE_HARDWARE] {
            match D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                None,
            ) {
                Ok(()) => break,
                Err(e) => last = e,
            }
        }
        dev.ok_or(last)
    }
}

impl Gfx {
    /// The calling thread needs a DispatcherQueue controller and WinRT initialized first.
    pub fn new() -> Result<Rc<Gfx>> {
        unsafe {
            let compositor = Compositor::new()?;
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let cap = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                ..Default::default()
            };
            let round = factory
                .cast::<ID2D1Factory>()?
                .CreateStrokeStyle(&cap, None)?;
            let d3d = d3d_device()?;
            let device = factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
            let surfaces = compositor
                .cast::<ICompositorInterop>()?
                .CreateGraphicsDevice(&device)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Rc::new(Gfx {
                compositor,
                dwrite,
                round,
                _device: device,
                _d3d: d3d,
                surfaces,
                backdrop_frosted: BackdropCache::new(),
                backdrop_liquid: BackdropCache::new(),
            }))
        }
    }

    /// Lazily creates the shared host-backdrop brush for a glass style. Returns `None` when glass
    /// is off or the system cannot provide host backdrop/composition effects.
    pub fn backdrop_brush(&self, style: BlurStyle) -> Option<CompositionBrush> {
        let (cache, sigma, saturation) = match style {
            BlurStyle::Off => return None,
            BlurStyle::Frosted => (&self.backdrop_frosted, 24.0, None),
            // Liquid glass: stronger blur plus saturation so wallpaper colors stay vivid through
            // the much thinner theme tint.
            BlurStyle::Liquid => (&self.backdrop_liquid, 28.0, Some(1.55)),
        };
        if !cache.ready.replace(true) {
            let brush =
                crate::backdrop::host_backdrop_blur(&self.compositor, sigma, saturation).ok();
            *cache.brush.borrow_mut() = brush;
        }
        cache.brush.borrow().clone()
    }

    pub fn layer(self: &Rc<Self>) -> Result<Layer> {
        Ok(Layer {
            visual: self.compositor.CreateSpriteVisual()?,
            brush: self.compositor.CreateSurfaceBrush()?,
            gfx: self.clone(),
            surface: RefCell::new(None),
            size: RefCell::new((0, 0)),
        })
    }
}

/// One painted content surface: one visual, one brush, one reusable drawing surface.
pub struct Layer {
    pub visual: SpriteVisual,
    pub(crate) brush: CompositionSurfaceBrush,
    gfx: Rc<Gfx>,
    surface: RefCell<Option<CompositionDrawingSurface>>,
    size: RefCell<(i32, i32)>,
}

impl Layer {
    /// Paint `w` x `h` DIPs at `scale`; `draw` gets a D2D context transformed to DIPs.
    pub fn paint(
        &self,
        w: f32,
        h: f32,
        scale: f32,
        draw: impl FnOnce(&ID2D1DeviceContext),
    ) -> Result<()> {
        let px = (
            (w * scale).ceil().max(1.0) as i32,
            (h * scale).ceil().max(1.0) as i32,
        );
        unsafe {
            let mut slot = self.surface.borrow_mut();
            if slot.is_none() {
                let s = self.gfx.surfaces.CreateDrawingSurface(
                    Size {
                        Width: px.0 as f32,
                        Height: px.1 as f32,
                    },
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    DirectXAlphaMode::Premultiplied,
                )?;
                self.brush.SetSurface(&s)?;
                self.brush.SetStretch(CompositionStretch::None)?;
                self.brush.SetHorizontalAlignmentRatio(0.0)?;
                self.brush.SetVerticalAlignmentRatio(0.0)?;
                self.visual.SetBrush(&self.brush)?;
                *slot = Some(s);
                *self.size.borrow_mut() = px;
            }
            let interop: ICompositionDrawingSurfaceInterop = slot.as_ref().unwrap().cast()?;
            if *self.size.borrow() != px {
                interop.Resize(windows::Win32::Foundation::SIZE { cx: px.0, cy: px.1 })?;
                *self.size.borrow_mut() = px;
            }
            self.visual.SetSize(Vector2 {
                X: px.0 as f32,
                Y: px.1 as f32,
            })?;
            let mut at = POINT::default();
            let dc: ID2D1DeviceContext = interop.BeginDraw(None, &mut at)?;
            dc.SetDpi(96.0, 96.0);
            let base = Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: at.x as f32,
                M32: at.y as f32,
            };
            dc.SetTransform(&base);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.Clear(None);
            draw(&dc);
            interop.EndDraw()?;
            Ok(())
        }
    }

    /// Animates the layer's Opacity (compositor-side, off the CPU).
    pub fn fade(
        &self,
        from: Option<f32>,
        to: f32,
        duration: Duration,
        delay: Duration,
    ) -> Result<()> {
        let visual: windows::UI::Composition::Visual = self.visual.cast()?;
        let compositor = visual.Compositor()?;
        let animation = compositor.CreateScalarKeyFrameAnimation()?;
        if let Some(from) = from {
            animation.InsertKeyFrame(0.0, from)?;
        }
        animation.InsertKeyFrame(1.0, to)?;
        animation.SetDuration(crate::glass::span(duration))?;
        if !delay.is_zero() {
            animation.SetDelayTime(crate::glass::span(delay))?;
            animation.SetDelayBehavior(
                windows::UI::Composition::AnimationDelayBehavior::SetInitialValueBeforeDelay,
            )?;
        }
        visual.StartAnimation(&windows::core::HSTRING::from("Opacity"), &animation)
    }
}
