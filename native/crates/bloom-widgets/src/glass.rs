//! A rounded glass card: live backdrop blur, theme tint, ink fade, rim and shadow following one
//! compositor shape (`x`, `y`, `w`, `h`, `r` in physical pixels).
//!
//! Patterned after Smooth's `crates/compose/src/glass.rs` (MIT OR Apache-2.0) and Bloom's
//! native-notch spike. All five shape values can run on separate compositor springs, so drag/snap
//! motion stays off the CPU after a widget is painted.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows::core::{h, Interface, Result, HSTRING};
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::UI::Composition::*;
use windows_numerics::Vector2;

use crate::gfx::{Gfx, Layer};
use crate::motion::{Animated, Spring};

/// Card rectangle in host-window physical pixels. `r` is the corner radius.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
}

/// Per-property springs: `[x, y, w, h, r]`.
pub type Springs = [Option<Spring>; 5];

pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}

pub fn span(d: Duration) -> TimeSpan {
    TimeSpan {
        Duration: (d.as_nanos() / 100) as i64,
    }
}

fn ui_color(r: f32, g: f32, b: f32, a: f32) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color {
        A: q(a),
        R: q(r),
        G: q(g),
        B: q(b),
    }
}

fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32) -> Vec<u8> {
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
            let (qx, qy) = (px - edge + corner, py - edge + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            let soft = (1.0 - (d / reach + 0.12).clamp(0.0, 1.0)).powi(3) * 0.62;
            let tight = (1.0 - (d / (reach * 0.22)).clamp(0.0, 1.0)).powi(2) * 0.30;
            let a = ((soft + tight) * strength).clamp(0.0, 1.0);
            out.extend_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    out
}

struct ShadowStyle {
    brush: CompositionNineGridBrush,
    reach: f32,
}

impl ShadowStyle {
    fn new(gfx: &Rc<Gfx>, scale: f32, strength: f32) -> Result<(ShadowStyle, Layer)> {
        let (reach, corner) = ((34.0 * scale).round(), (22.0 * scale).round());
        let inset = reach + corner;
        let n = (inset * 2.0) as u32 + 2;
        let px = shadow_pixels(n, reach, corner, strength);
        let layer = gfx.layer()?;
        layer.paint_pixels(n, n, &px)?;
        layer.stretch()?;
        let brush = gfx.compositor.CreateNineGridBrush()?;
        brush.SetInsets(inset)?;
        brush.SetSource(&layer.brush)?;
        Ok((ShadowStyle { brush, reach }, layer))
    }
}

const NAMES: [&HSTRING; 5] = [h!("x"), h!("y"), h!("w"), h!("h"), h!("r")];

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    props: CompositionPropertySet,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    ink: SpriteVisual,
    rim_shape: CompositionSpriteShape,
    body: ContainerVisual,
    values: RefCell<[Animated; 5]>,
    _shadow_source: Layer,
    dark: RefCell<bool>,
}

impl Glass {
    /// `overlay` is the host window size in physical pixels. `live` selects host-backdrop blur and
    /// otherwise paints the solid fallback (used when transparency effects are disabled).
    pub fn new(
        gfx: &Rc<Gfx>,
        overlay: (f32, f32),
        scale: f32,
        live: bool,
        dark: bool,
        opacity: f32,
    ) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for name in NAMES.iter() {
            props.InsertScalar(name, 0.0)?;
        }
        let expr = |e: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(e)?;
            x.SetReferenceParameter(h!("g"), &props)?;
            Ok(x)
        };

        let clip = c.CreateRoundedRectangleGeometry()?;
        clip.StartAnimation(h!("Offset"), &expr(h!("Vector2(g.x, g.y)"))?)?;
        clip.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
        clip.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(g.r, g.r)"))?)?;

        let root = c.CreateContainerVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 {
            X: overlay.0,
            Y: overlay.1,
        })?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&clip)?)?;

        let backdrop = c.CreateSpriteVisual()?;
        let tint = c.CreateSpriteVisual()?;
        let ink = c.CreateSpriteVisual()?;
        for v in [&backdrop, &tint, &ink] {
            v.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.x, g.y, 0)"))?)?;
            v.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
            body.Children()?.InsertAtTop(v)?;
        }
        backdrop.SetBrush(&backdrop_brush(gfx, live, dark)?)?;

        // 1px rim inside the shape, catching light from the top.
        let rim = c.CreateShapeVisual()?;
        rim.SetSize(Vector2 {
            X: overlay.0,
            Y: overlay.1,
        })?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.StartAnimation(h!("Offset"), &expr(h!("Vector2(g.x + 0.5, g.y + 0.5)"))?)?;
        line.StartAnimation(
            h!("Size"),
            &expr(h!("Vector2(Max(g.w - 1, 0), Max(g.h - 1, 0))"))?,
        )?;
        line.StartAnimation(
            h!("CornerRadius"),
            &expr(h!("Vector2(Max(g.r - 0.5, 0), Max(g.r - 0.5, 0))"))?,
        )?;
        let rim_brush = c.CreateLinearGradientBrush()?;
        rim_brush.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        rim_brush.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        rim_brush.ColorStops()?.Append(
            &c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(1.0, 1.0, 1.0, 0.34))?,
        )?;
        rim_brush.ColorStops()?.Append(
            &c.CreateColorGradientStopWithOffsetAndColor(0.45, ui_color(1.0, 1.0, 1.0, 0.12))?,
        )?;
        rim_brush.ColorStops()?.Append(
            &c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(1.0, 1.0, 1.0, 0.05))?,
        )?;
        let rim_shape = c.CreateSpriteShapeWithGeometry(&line)?;
        rim_shape.SetStrokeThickness(1.0)?;
        rim_shape.SetStrokeBrush(&rim_brush)?;
        rim.Shapes()?.Append(&rim_shape)?;

        // Soft nine-grid shadow that follows the card shape.
        let (shadow_style, shadow_source) =
            ShadowStyle::new(gfx, scale, if dark { 0.90 } else { 0.55 })?;
        let shadow = c.CreateSpriteVisual()?;
        shadow.SetBrush(&shadow_style.brush)?;
        let reach = shadow_style.reach;
        let drop = (reach * 0.18).round();
        shadow.StartAnimation(
            h!("Offset"),
            &expr(&HSTRING::from(format!(
                "Vector3(g.x - {reach}, g.y - {reach} + {drop}, 0)"
            )))?,
        )?;
        shadow.StartAnimation(
            h!("Size"),
            &expr(&HSTRING::from(format!(
                "Vector2(g.w + {}, g.h + {})",
                reach * 2.0,
                reach * 2.0
            )))?,
        )?;

        let kids = root.Children()?;
        kids.InsertAtTop(&shadow)?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&rim)?;
        root.SetIsVisible(true)?;

        let glass = Glass {
            gfx: gfx.clone(),
            root,
            props,
            backdrop,
            tint,
            ink,
            rim_shape,
            body,
            values: RefCell::new([Animated::new(0.0); 5]),
            _shadow_source: shadow_source,
            dark: RefCell::new(dark),
        };
        glass.apply_theme(dark, opacity)?;
        Ok(glass)
    }

    /// Updates the glass wash for dark/light Bloom themes and the theme opacity setting.
    pub fn apply_theme(&self, dark: bool, opacity: f32) -> Result<()> {
        *self.dark.borrow_mut() = dark;
        let c = &self.gfx.compositor;
        let opacity = opacity.clamp(0.1, 1.0);
        let tint_alpha = if dark {
            (opacity * 0.68).clamp(0.25, 0.90)
        } else {
            (opacity * 0.78).clamp(0.30, 0.94)
        };
        let base = if dark {
            (0.0, 0.0, 0.0)
        } else {
            (1.0, 1.0, 1.0)
        };
        self.tint
            .SetBrush(&c.CreateColorBrushWithColor(ui_color(base.0, base.1, base.2, 1.0))?)?;
        self.tint.SetOpacity(tint_alpha)?;

        // Ink fade: denser at the top, bleeding to almost transparent toward the bottom.
        let ink_brush = c.CreateLinearGradientBrush()?;
        ink_brush.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        ink_brush.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        let stops: [(f32, f32); 4] = if dark {
            [(0.0, 0.36), (0.28, 0.22), (0.68, 0.08), (1.0, 0.01)]
        } else {
            [(0.0, 0.34), (0.28, 0.18), (0.68, 0.06), (1.0, 0.01)]
        };
        for (offset, alpha) in stops {
            ink_brush
                .ColorStops()?
                .Append(&c.CreateColorGradientStopWithOffsetAndColor(
                    offset,
                    ui_color(base.0, base.1, base.2, alpha),
                )?)?;
        }
        self.ink.SetBrush(&ink_brush)?;
        self.ink.SetOpacity(1.0)?;

        // A slightly brighter top rim keeps the card legible on both light and dark wallpapers.
        let rim_brush = c.CreateLinearGradientBrush()?;
        rim_brush.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        rim_brush.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        let top = if dark { 0.34 } else { 0.70 };
        rim_brush.ColorStops()?.Append(
            &c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(1.0, 1.0, 1.0, top))?,
        )?;
        rim_brush.ColorStops()?.Append(
            &c.CreateColorGradientStopWithOffsetAndColor(0.45, ui_color(1.0, 1.0, 1.0, 0.14))?,
        )?;
        rim_brush.ColorStops()?.Append(
            &c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(1.0, 1.0, 1.0, 0.06))?,
        )?;
        self.rim_shape.SetStrokeBrush(&rim_brush)?;
        Ok(())
    }

    /// Switches between live host-backdrop blur and the solid fallback.
    pub fn set_live(&self, live: bool) -> Result<()> {
        let dark = *self.dark.borrow();
        self.backdrop
            .SetBrush(&backdrop_brush(&self.gfx, live, dark)?)
    }

    /// Adds a painted content layer, clipped to the card shape and moved by the same shape values.
    pub fn attach_content(&self, visual: &Visual) -> Result<()> {
        self.body.Children()?.InsertAtTop(visual)?;
        let x = self
            .gfx
            .compositor
            .CreateExpressionAnimationWithExpression(h!("Vector3(g.x, g.y, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        visual.StartAnimation(h!("Offset"), &x)
    }

    pub fn set_visible(&self, visible: bool) -> Result<()> {
        self.root.SetIsVisible(visible)
    }

    /// Head for a shape. `None` jumps there; `Some(spring)` preserves position/velocity.
    pub fn move_to(&self, shape: Shape, springs: Springs) -> Result<()> {
        let now = Instant::now();
        let target = [shape.x, shape.y, shape.w, shape.h, shape.r];
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            if a.target() == target[i] && (springs[i].is_some() || a.settled(now)) {
                continue;
            }
            drive(
                &self.gfx.compositor,
                &self.props,
                NAMES[i],
                a,
                target[i],
                springs[i],
                now,
            )?;
        }
        Ok(())
    }
}

fn backdrop_brush(gfx: &Rc<Gfx>, live: bool, dark: bool) -> Result<CompositionBrush> {
    let c = &gfx.compositor;
    if live {
        // Blurs whatever is actually behind the host window at this sprite's area, clipped to the
        // card shape by the body container.
        if let Ok(brush) = c.CreateHostBackdropBrush() {
            return brush.cast();
        }
    }
    let color = if dark {
        ui_color(0.055, 0.06, 0.075, 1.0)
    } else {
        ui_color(0.90, 0.92, 0.96, 1.0)
    };
    c.CreateColorBrushWithColor(color)?.cast()
}

/// Run one shape value on a compositor spring from its current position/velocity.
pub fn drive(
    c: &Compositor,
    props: &CompositionPropertySet,
    name: &HSTRING,
    a: &mut Animated,
    target: f32,
    spring: Option<Spring>,
    now: Instant,
) -> Result<()> {
    let from = a.value(now);
    let v = a.go(now, target, spring);
    match spring {
        Some(s) if !a.settled(now) => {
            let x = c.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(from)?)?;
            x.SetInitialVelocity(v)?;
            x.SetFinalValue(&single(target)?)?;
            props.StartAnimation(name, &x)
        }
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

/// Set one number immediately, even if an animation is in flight.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}
