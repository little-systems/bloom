//! Interruptible springs mirroring what the Windows compositor runs.
//!
//! Adapted from Smooth's `crates/motion` (MIT OR Apache-2.0, Copyright Smooth contributors) via
//! Bloom's native-notch spike. The host keeps an analytic model of every value so a new drag/snap
//! target starts from the exact on-screen position and velocity.

use std::time::{Duration, Instant};

/// What Windows calls the period of a spring animation (inverse angular frequency, measured).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub const fn new(omega: f32, zeta: f32) -> Self {
        Self { omega, zeta }
    }

    /// Period for `CompositionSpringScalarAnimation::SetPeriod`.
    pub fn period(&self) -> Duration {
        Duration::from_secs_f32(1.0 / self.omega)
    }

    /// Framer Motion spring parameters (`stiffness`, `damping`, `mass`) in mass-1 form.
    pub fn from_framer(stiffness: f32, damping: f32, mass: f32) -> Self {
        let omega = (stiffness / mass).sqrt();
        let zeta = damping / (2.0 * (stiffness * mass).sqrt());
        Self { omega, zeta }
    }

    /// Position/velocity `t` seconds after starting at `x0` with velocity `v0` toward `target`.
    pub fn sample(&self, x0: f32, v0: f32, target: f32, t: f32) -> (f32, f32) {
        let (w, z, d) = (self.omega, self.zeta, x0 - target);
        if t <= 0.0 {
            return (x0, v0);
        }
        if (z - 1.0).abs() < 1e-3 {
            let c = v0 + w * d;
            let e = (-w * t).exp();
            return (target + (d + c * t) * e, (c - w * (d + c * t)) * e);
        }
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * t).exp();
            let b = (v0 + z * w * d) / wd;
            let (s, c) = (wd * t).sin_cos();
            let x = e * (d * c + b * s);
            let v = -z * w * x + e * wd * (b * c - d * s);
            return (target + x, v);
        }
        let q = w * (z * z - 1.0).sqrt();
        let (r1, r2) = (-z * w + q, -z * w - q);
        let c2 = (v0 - r1 * d) / (r2 - r1);
        let c1 = d - c2;
        let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
        (target + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    }

    /// Time until the envelope is within `eps` of the travelled distance.
    pub fn settle(&self, eps: f32) -> f32 {
        let decay = if self.zeta <= 1.0 {
            self.zeta * self.omega
        } else {
            self.zeta * self.omega - self.omega * (self.zeta * self.zeta - 1.0).sqrt()
        };
        -eps.ln() / decay.max(1e-3)
    }
}

/// A value moving on a spring. Mirrors the compositor so retargeting is interruptible.
#[derive(Clone, Copy, Debug)]
pub struct Animated {
    spring: Spring,
    from: f32,
    velocity: f32,
    target: f32,
    start: Instant,
    instant: bool,
}

impl Animated {
    pub fn new(value: f32) -> Self {
        Self {
            spring: Spring::new(15.0, 1.0),
            from: value,
            velocity: 0.0,
            target: value,
            start: Instant::now(),
            instant: true,
        }
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn at(&self, now: Instant) -> (f32, f32) {
        if self.instant {
            return (self.target, 0.0);
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        if t > self.spring.settle(0.0005) {
            return (self.target, 0.0);
        }
        self.spring.sample(self.from, self.velocity, self.target, t)
    }

    pub fn value(&self, now: Instant) -> f32 {
        self.at(now).0
    }

    pub fn settled(&self, now: Instant) -> bool {
        self.instant
            || now.saturating_duration_since(self.start).as_secs_f32() > self.spring.settle(0.0005)
    }

    pub fn set(&mut self, value: f32) {
        *self = Self {
            target: value,
            from: value,
            velocity: 0.0,
            instant: true,
            ..*self
        };
    }

    /// Head for `target`, keeping position and velocity. Returns the starting velocity.
    pub fn go(&mut self, now: Instant, target: f32, spring: Option<Spring>) -> f32 {
        let Some(spring) = spring else {
            self.set(target);
            return 0.0;
        };
        let (x, v) = self.at(now);
        *self = Self {
            spring,
            from: x,
            velocity: v,
            target,
            start: now,
            instant: (x - target).abs() < 1e-4 && v.abs() < 1e-3,
        };
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framer_mapping_matches_mass_one_model() {
        let spring = Spring::from_framer(450.0, 29.0, 1.0);
        assert!((spring.omega - 450.0_f32.sqrt()).abs() < 1e-4);
        assert!((spring.zeta - 29.0 / (2.0 * 450.0_f32.sqrt())).abs() < 1e-4);
    }

    #[test]
    fn spring_converges_to_target() {
        let spring = Spring::new(18.0, 1.0);
        let (x, v) = spring.sample(0.0, 0.0, 100.0, 1.0);
        assert!((x - 100.0).abs() < 0.1);
        assert!(v.abs() < 1.0);
    }

    #[test]
    fn retarget_preserves_position() {
        let now = Instant::now();
        let mut a = Animated::new(10.0);
        a.go(now, 50.0, Some(Spring::new(20.0, 1.0)));
        let after = now + std::time::Duration::from_millis(40);
        let (x0, _) = a.at(after);
        a.go(after, 80.0, Some(Spring::new(20.0, 1.0)));
        let (x1, _) = a.at(after);
        assert!((x0 - x1).abs() < 1e-4);
    }

    #[test]
    fn none_spring_jumps_immediately() {
        let now = Instant::now();
        let mut a = Animated::new(0.0);
        a.go(now, 42.0, None);
        assert_eq!(a.value(now), 42.0);
        assert!(a.settled(now));
    }
}
