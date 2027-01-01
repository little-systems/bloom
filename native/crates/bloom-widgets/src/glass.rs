//! A minimal flat glass card matching Bloom's existing surfaces: the theme background colour at
//! `bloom-theme-opacity` plus a 1px theme border. No host-backdrop blur, ink gradient or shadow.
//!
//! Card geometry is driven by five compositor properties (`x`, `y`, `w`, `h`, `r` in physical
//! pixels) so drag/size transitions run on compositor springs after a widget is painted.

use std::cell::RefCell;
use std::rc::Rc;

use windows::core::{h, Interface, Result, HSTRING};
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::UI::Composition::*;
use windows_numerics::Vector2;

use crate::gfx::Gfx;
use crate::motion::{Animated, Spring};
use crate::settings::BlurStyle;
use crate::theme::Palette;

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

pub fn span(d: std::time::Duration) -> TimeSpan {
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

const NAMES: [&HSTRING; 5] = [h!("x"), h!("y"), h!("w"), h!("h"), h!("r")];

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    props: CompositionPropertySet,
    /// Host-backdrop blur layer behind the tint fill (hidden unless widget glass is on).
    backdrop: Option<SpriteVisual>,
    fill: SpriteVisual,
    /// Diagonal specular highlight shown only for liquid glass.
    sheen: SpriteVisual,
    rim_shape: CompositionSpriteShape,
    rim: ShapeVisual,
    body: ContainerVisual,
    values: RefCell<[Animated; 5]>,
}

impl Glass {
    /// `overlay` is the host window size in physical pixels.
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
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

        // Host-backdrop layer clipped by the same rounded body geometry; its brush is assigned by
        // `apply_theme` depending on the selected glass style.
        let backdrop = {
            let visual = c.CreateSpriteVisual()?;
            visual.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.x, g.y, 0)"))?)?;
            visual.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
            visual.SetOpacity(0.0)?;
            body.Children()?.InsertAtBottom(&visual)?;
            Some(visual)
        };

        // One flat surface fill; alpha comes from the theme brush colour itself.
        let fill = c.CreateSpriteVisual()?;
        fill.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.x, g.y, 0)"))?)?;
        fill.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
        body.Children()?.InsertAtTop(&fill)?;

        // Diagonal specular sheen between the tint fill and the widget content: gives liquid glass
        // its bright top-left reflection without washing out text.
        let sheen = c.CreateSpriteVisual()?;
        sheen.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.x, g.y, 0)"))?)?;
        sheen.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
        let sheen_brush = c.CreateLinearGradientBrush()?;
        sheen_brush.SetMappingMode(CompositionMappingMode::Relative)?;
        sheen_brush.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        sheen_brush.SetEndPoint(Vector2 { X: 0.78, Y: 1.0 })?;
        let stops = sheen_brush.ColorStops()?;
        for (offset, alpha) in [(0.0_f32, 0.34_f32), (0.28, 0.08), (0.58, 0.0), (1.0, 0.05)] {
            stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(
                offset,
                ui_color(1.0, 1.0, 1.0, alpha),
            )?)?;
        }
        let sheen_brush: CompositionBrush = sheen_brush.cast()?;
        sheen.SetBrush(&sheen_brush)?;
        sheen.SetOpacity(0.0)?;
        body.Children()?.InsertAbove(&sheen, &fill)?;

        // 1px border inside the shape, matching Bloom's --bloom-border.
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
        let rim_shape = c.CreateSpriteShapeWithGeometry(&line)?;
        rim_shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&rim_shape)?;

        let kids = root.Children()?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&rim)?;
        root.SetIsVisible(true)?;

        Ok(Glass {
            gfx: gfx.clone(),
            root,
            props,
            backdrop,
            fill,
            sheen,
            rim_shape,
            rim: rim.clone(),
            body,
            values: RefCell::new([Animated::new(0.0); 5]),
        })
    }

    /// Updates the full-monitor overlay bounds used by the clip container and rim visual when the
    /// display resolution/DPI changes at runtime.
    pub fn set_overlay_size(&self, overlay: (f32, f32)) -> Result<()> {
        let size = Vector2 {
            X: overlay.0,
            Y: overlay.1,
        };
        self.body.SetSize(size)?;
        self.rim.SetSize(size)
    }

    /// Applies the Bloom surface fill, opacity, border and glass style. Falls back to the flat
    /// surface whenever the requested host-backdrop brush is unavailable.
    pub fn apply_theme(&self, palette: &Palette, style: BlurStyle) -> Result<()> {
        let c = &self.gfx.compositor;
        let brush = self.gfx.backdrop_brush(style);
        let active = if brush.is_some() {
            style
        } else {
            BlurStyle::Off
        };
        if let Some(backdrop) = &self.backdrop {
            if let Some(brush) = &brush {
                backdrop.SetBrush(brush)?;
            }
            backdrop.SetOpacity(if active == BlurStyle::Off { 0.0 } else { 1.0 })?;
        }
        let fill_alpha = match active {
            BlurStyle::Off => palette.opacity,
            BlurStyle::Frosted => (palette.opacity * 0.55).clamp(0.18, 0.62),
            // Liquid glass keeps the backdrop clear and colorful; the sheen and bright rim carry
            // the glass read instead of a heavy gray tint.
            BlurStyle::Liquid => (palette.opacity * 0.18).clamp(0.05, 0.24),
        };
        self.fill.SetBrush(&c.CreateColorBrushWithColor(ui_color(
            palette.bg.r,
            palette.bg.g,
            palette.bg.b,
            fill_alpha,
        ))?)?;
        let border = match active {
            BlurStyle::Off => palette.border,
            BlurStyle::Frosted => palette.text.fade((palette.border.a + 0.05).min(0.24)),
            BlurStyle::Liquid => palette.text.fade(if palette.dark { 0.30 } else { 0.18 }),
        };
        self.rim_shape.SetStrokeBrush(
            &c.CreateColorBrushWithColor(ui_color(border.r, border.g, border.b, border.a))?,
        )?;
        self.sheen.SetOpacity(if active == BlurStyle::Liquid {
            1.0
        } else {
            0.0
        })?;
        Ok(())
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

    /// Detaches a previously attached content layer (used to retire a morph crossfade snapshot).
    pub fn detach_content(&self, visual: &Visual) -> Result<()> {
        self.body.Children()?.Remove(visual)
    }

    pub fn set_visible(&self, visible: bool) -> Result<()> {
        self.root.SetIsVisible(visible)
    }

    /// Prepares a hidden, slightly shrunken card for the startup pop-out animation.
    pub fn prepare_pop_in(&self, shape: Shape, from_scale: f32) -> Result<()> {
        self.root.SetCenterPoint(windows_numerics::Vector3 {
            X: shape.x + shape.w / 2.0,
            Y: shape.y + shape.h / 2.0,
            Z: 0.0,
        })?;
        self.root.SetScale(windows_numerics::Vector3 {
            X: from_scale,
            Y: from_scale,
            Z: 1.0,
        })?;
        self.root.SetOpacity(0.0)?;
        Ok(())
    }

    /// Restores a fully visible, unscaled card if the startup animation could not be started.
    pub fn cancel_pop_in(&self) -> Result<()> {
        self.root.SetScale(windows_numerics::Vector3 {
            X: 1.0,
            Y: 1.0,
            Z: 1.0,
        })?;
        self.root.SetOpacity(1.0)
    }

    /// Plays the staggered compositor pop-out (fade + scale with a subtle overshoot).
    pub fn play_pop_in(&self, delay: std::time::Duration) -> Result<()> {
        use windows::core::{h, Interface};
        use windows_numerics::{Vector2, Vector3};
        let c = &self.gfx.compositor;
        let ease_out = c.CreateCubicBezierEasingFunction(
            Vector2 { X: 0.22, Y: 1.0 },
            Vector2 { X: 0.36, Y: 1.0 },
        )?;
        let ease_settle = c.CreateCubicBezierEasingFunction(
            Vector2 { X: 0.4, Y: 0.0 },
            Vector2 { X: 0.2, Y: 1.0 },
        )?;
        let scale = c.CreateVector3KeyFrameAnimation()?;
        scale.InsertKeyFrameWithEasingFunction(
            0.0,
            Vector3 {
                X: 0.82,
                Y: 0.82,
                Z: 1.0,
            },
            &ease_out,
        )?;
        scale.InsertKeyFrameWithEasingFunction(
            0.62,
            Vector3 {
                X: 1.045,
                Y: 1.045,
                Z: 1.0,
            },
            &ease_out,
        )?;
        scale.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 {
                X: 1.0,
                Y: 1.0,
                Z: 1.0,
            },
            &ease_settle,
        )?;
        scale.SetDuration(span(std::time::Duration::from_millis(560)))?;
        scale.SetDelayTime(span(delay))?;
        let visual: windows::UI::Composition::Visual = self.root.cast()?;
        visual.StartAnimation(h!("Scale"), &scale)?;

        let fade = c.CreateScalarKeyFrameAnimation()?;
        fade.InsertKeyFrame(0.0, 0.0)?;
        fade.InsertKeyFrame(1.0, 1.0)?;
        fade.SetDuration(span(std::time::Duration::from_millis(180)))?;
        fade.SetDelayTime(span(delay))?;
        visual.StartAnimation(h!("Opacity"), &fade)?;
        Ok(())
    }

    /// Head for a shape. `None` jumps there; `Some(spring)` preserves position/velocity.
    pub fn move_to(&self, shape: Shape, springs: Springs) -> Result<()> {
        let now = std::time::Instant::now();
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

/// Run one shape value on a compositor spring from its current position/velocity.
pub fn drive(
    c: &Compositor,
    props: &CompositionPropertySet,
    name: &HSTRING,
    a: &mut Animated,
    target: f32,
    spring: Option<Spring>,
    now: std::time::Instant,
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
pub fn put(o: &impl windows::core::Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(std::time::Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}
