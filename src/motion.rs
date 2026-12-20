// SPDX-License-Identifier: LicenseRef-Unknown
//! Material 3 Expressive motion tokens and spring integration.

use std::env;

use crate::motion::MotionRole::{
    DefaultEffects, DefaultSpatial, FastEffects, FastSpatial, SlowEffects, SlowSpatial,
};

/// Damping ratio ζ and stiffness k for a unit-mass spring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringSpec {
    pub damping: f32,
    pub stiffness: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MotionScheme {
    Expressive,
    Standard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MotionRole {
    FastSpatial,
    DefaultSpatial,
    SlowSpatial,
    FastEffects,
    DefaultEffects,
    SlowEffects,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoleClass {
    Spatial,
    Effects,
}

impl MotionRole {
    pub fn class(self) -> RoleClass {
        match self {
            FastSpatial | DefaultSpatial | SlowSpatial => RoleClass::Spatial,
            FastEffects | DefaultEffects | SlowEffects => RoleClass::Effects,
        }
    }
}

pub fn spec(scheme: MotionScheme, role: MotionRole) -> SpringSpec {
    let (damping, stiffness) = match (scheme, role) {
        (MotionScheme::Expressive, FastSpatial) => (0.6, 800.0),
        (MotionScheme::Expressive, DefaultSpatial) => (0.8, 380.0),
        (MotionScheme::Expressive, SlowSpatial) => (0.8, 200.0),
        (MotionScheme::Expressive, FastEffects) => (1.0, 3800.0),
        (MotionScheme::Expressive, DefaultEffects) => (1.0, 1600.0),
        (MotionScheme::Expressive, SlowEffects) => (1.0, 800.0),
        (MotionScheme::Standard, FastSpatial) => (0.9, 1400.0),
        (MotionScheme::Standard, DefaultSpatial) => (0.9, 700.0),
        (MotionScheme::Standard, SlowSpatial) => (0.9, 300.0),
        (MotionScheme::Standard, FastEffects) => (1.0, 3800.0),
        (MotionScheme::Standard, DefaultEffects) => (1.0, 1600.0),
        (MotionScheme::Standard, SlowEffects) => (1.0, 800.0),
    };
    SpringSpec { damping, stiffness }
}

const SPATIAL_SETTLE_X: f32 = 0.25;
const SPATIAL_SETTLE_V: f32 = 2.0;
const EFFECTS_SETTLE_X: f32 = 0.001;
const EFFECTS_SETTLE_V: f32 = 0.01;
const SUBSTEP: f32 = 0.001;
const MAX_STEP: f32 = 1.0;

/// A one-dimensional unit-mass spring integrated with semi-implicit Euler.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    target: f32,
    spec: SpringSpec,
    class: RoleClass,
    settled: bool,
}

impl Spring {
    /// A spatial spring at rest on `value`; use [`Spring::with_target`] or
    /// [`Spring::retarget`] to start motion.
    pub fn new(value: f32, spec: SpringSpec) -> Self {
        let value = if value.is_finite() { value } else { 0.0 };
        Self {
            value,
            velocity: 0.0,
            target: value,
            spec,
            class: RoleClass::Spatial,
            settled: true,
        }
    }

    pub fn spatial(value: f32, scheme: MotionScheme, role: MotionRole) -> Self {
        let role = if role.class() == RoleClass::Spatial {
            role
        } else {
            DefaultSpatial
        };
        let mut spring = Self::new(value, spec(scheme, role));
        spring.class = RoleClass::Spatial;
        spring
    }

    pub fn effects(value: f32, scheme: MotionScheme, role: MotionRole) -> Self {
        let role = if role.class() == RoleClass::Effects {
            role
        } else {
            DefaultEffects
        };
        let mut spring = Self::new(value, spec(scheme, role));
        spring.class = RoleClass::Effects;
        spring
    }

    pub fn with_target(mut self, target: f32) -> Self {
        self.retarget(target);
        self
    }

    /// Changes the target while preserving the current value and velocity.
    pub fn retarget(&mut self, target: f32) {
        if !target.is_finite() {
            return;
        }
        self.target = target;
        self.settled = self.value == target && self.velocity == 0.0;
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn spec(&self) -> SpringSpec {
        self.spec
    }

    pub fn snap(&mut self) {
        self.value = self.target;
        self.velocity = 0.0;
        self.settled = true;
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }

    /// Advances by `dt` seconds and returns the new value. Non-finite and
    /// non-positive steps are ignored.
    pub fn step(&mut self, dt: f32) -> f32 {
        if !dt.is_finite() || dt <= 0.0 || self.settled {
            return self.value;
        }
        let mut remaining = dt.min(MAX_STEP);
        while remaining > 0.0 {
            let h = remaining.min(SUBSTEP);
            self.integrate(h);
            remaining -= h;
            if self.is_within_settle() {
                self.snap();
                break;
            }
        }
        self.value
    }

    fn integrate(&mut self, h: f32) {
        let previous = self.value;
        let omega = self.spec.stiffness.sqrt();
        let acceleration = -self.spec.stiffness * (self.value - self.target)
            - 2.0 * self.spec.damping * omega * self.velocity;
        self.velocity += acceleration * h;
        self.value += self.velocity * h;

        if self.class == RoleClass::Effects {
            // Critically damped effects must not cross their target.
            let before = previous - self.target;
            let after = self.value - self.target;
            if before * after < 0.0 {
                self.snap();
            }
        }
    }

    fn is_within_settle(&self) -> bool {
        let (eps_x, eps_v) = match self.class {
            RoleClass::Spatial => (SPATIAL_SETTLE_X, SPATIAL_SETTLE_V),
            RoleClass::Effects => (EFFECTS_SETTLE_X, EFFECTS_SETTLE_V),
        };
        (self.value - self.target).abs() <= eps_x && self.velocity.abs() <= eps_v
    }
}

/// Reads `BWLISS_REDUCED_MOTION`; truthy values are `1`, `true`, `yes`, `on`.
pub fn reduced_motion_requested() -> bool {
    env::var("BWLISS_REDUCED_MOTION")
        .map(|value| reduced_motion_value(&value))
        .unwrap_or(false)
}

fn reduced_motion_value(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_until_settled(spring: &mut Spring, dt: f32, max_seconds: f32) {
        let limit = (max_seconds / dt).ceil() as usize;
        let mut steps = 0;
        while !spring.is_settled() && steps < limit {
            spring.step(dt);
            steps += 1;
        }
        assert!(
            spring.is_settled(),
            "spring did not settle within {max_seconds}s"
        );
        assert_eq!(spring.value, spring.target);
        assert_eq!(spring.velocity, 0.0);
    }

    #[test]
    fn tokens_match_m3_specs() {
        let cases = [
            (MotionScheme::Expressive, FastSpatial, 0.6, 800.0),
            (MotionScheme::Expressive, DefaultSpatial, 0.8, 380.0),
            (MotionScheme::Expressive, SlowSpatial, 0.8, 200.0),
            (MotionScheme::Expressive, FastEffects, 1.0, 3800.0),
            (MotionScheme::Expressive, DefaultEffects, 1.0, 1600.0),
            (MotionScheme::Expressive, SlowEffects, 1.0, 800.0),
            (MotionScheme::Standard, FastSpatial, 0.9, 1400.0),
            (MotionScheme::Standard, DefaultSpatial, 0.9, 700.0),
            (MotionScheme::Standard, SlowSpatial, 0.9, 300.0),
            (MotionScheme::Standard, FastEffects, 1.0, 3800.0),
            (MotionScheme::Standard, DefaultEffects, 1.0, 1600.0),
            (MotionScheme::Standard, SlowEffects, 1.0, 800.0),
        ];
        for (scheme, role, damping, stiffness) in cases {
            assert_eq!(
                spec(scheme, role),
                SpringSpec { damping, stiffness },
                "{scheme:?} {role:?}"
            );
        }
        assert_eq!(FastSpatial.class(), RoleClass::Spatial);
        assert_eq!(DefaultSpatial.class(), RoleClass::Spatial);
        assert_eq!(SlowSpatial.class(), RoleClass::Spatial);
        assert_eq!(FastEffects.class(), RoleClass::Effects);
        assert_eq!(DefaultEffects.class(), RoleClass::Effects);
        assert_eq!(SlowEffects.class(), RoleClass::Effects);
    }

    #[test]
    fn expressive_fast_spatial_overshoots_then_settles() {
        let mut spring =
            Spring::spatial(0.0, MotionScheme::Expressive, FastSpatial).with_target(100.0);
        assert!(!spring.is_settled());
        let mut peak = spring.value;
        for _ in 0..600 {
            spring.step(1.0 / 120.0);
            peak = peak.max(spring.value);
            if spring.is_settled() {
                break;
            }
        }
        assert!(spring.is_settled());
        assert_eq!(spring.value, 100.0);
        assert!(peak > 101.0, "expected visible overshoot, peak was {peak}");
    }

    #[test]
    fn standard_spatial_has_minimal_overshoot_and_settles() {
        for role in [FastSpatial, DefaultSpatial, SlowSpatial] {
            let mut spring = Spring::spatial(0.0, MotionScheme::Standard, role).with_target(100.0);
            let mut peak = spring.value;
            for _ in 0..1200 {
                spring.step(1.0 / 120.0);
                peak = peak.max(spring.value);
                if spring.is_settled() {
                    break;
                }
            }
            assert!(spring.is_settled(), "{role:?}");
            assert_eq!(spring.value, 100.0);
            assert!(
                peak <= 100.25,
                "{role:?} overshot to {peak}, expected <= 100.25"
            );
        }
    }

    #[test]
    fn effects_are_monotonic_without_overshoot_and_settle() {
        for scheme in [MotionScheme::Expressive, MotionScheme::Standard] {
            for role in [FastEffects, DefaultEffects, SlowEffects] {
                let mut spring = Spring::effects(0.0, scheme, role).with_target(1.0);
                let mut previous = spring.value;
                for _ in 0..1200 {
                    let value = spring.step(1.0 / 120.0);
                    assert!(
                        value >= previous,
                        "{scheme:?} {role:?} moved backwards: {previous} -> {value}"
                    );
                    assert!(value <= 1.0, "{scheme:?} {role:?} overshot to {value}");
                    previous = value;
                    if spring.is_settled() {
                        break;
                    }
                }
                assert!(spring.is_settled(), "{scheme:?} {role:?}");
                assert_eq!(spring.value, 1.0);
                assert_eq!(spring.velocity, 0.0);
            }
        }
    }

    #[test]
    fn retarget_preserves_value_and_velocity_and_converges() {
        let mut spring =
            Spring::spatial(0.0, MotionScheme::Expressive, DefaultSpatial).with_target(100.0);
        for _ in 0..10 {
            spring.step(1.0 / 120.0);
        }
        let value = spring.value;
        let velocity = spring.velocity;
        assert!(value > 0.0 && velocity > 0.0);
        spring.retarget(-20.0);
        assert_eq!(spring.value, value);
        assert_eq!(spring.velocity, velocity);
        assert_eq!(spring.target(), -20.0);
        assert!(!spring.is_settled());
        run_until_settled(&mut spring, 1.0 / 120.0, 4.0);
        assert_eq!(spring.value, -20.0);
    }

    #[test]
    fn large_steps_match_small_steps() {
        let total = 0.033_f32;
        let mut one =
            Spring::spatial(0.0, MotionScheme::Expressive, FastSpatial).with_target(100.0);
        let mut many = one;
        one.step(total);
        for _ in 0..33 {
            many.step(0.001);
        }
        assert!((one.value - many.value).abs() < 0.02);
        assert!((one.velocity - many.velocity).abs() < 0.2);

        let mut four =
            Spring::spatial(0.0, MotionScheme::Expressive, FastSpatial).with_target(100.0);
        for _ in 0..4 {
            four.step(0.033 / 4.0);
        }
        assert!((one.value - four.value).abs() < 0.05);
        assert!((one.velocity - four.velocity).abs() < 0.5);

        let mut one_effect =
            Spring::effects(0.0, MotionScheme::Expressive, FastEffects).with_target(1.0);
        let mut many_effects = one_effect;
        one_effect.step(total);
        for _ in 0..33 {
            many_effects.step(0.001);
        }
        assert!((one_effect.value - many_effects.value).abs() < 0.001);
    }

    #[test]
    fn invalid_and_zero_steps_are_noops() {
        let mut spring =
            Spring::spatial(1.0, MotionScheme::Expressive, FastSpatial).with_target(10.0);
        let before = (spring.value, spring.velocity);
        for dt in [0.0, -0.0, -0.01, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(spring.step(dt), before.0);
            assert_eq!(spring.value, before.0);
            assert_eq!(spring.velocity, before.1);
        }
        assert!(!spring.is_settled());
        spring.retarget(f32::NAN);
        assert_eq!(spring.target(), 10.0);
    }

    #[test]
    fn snap_and_with_target_work() {
        let mut spring =
            Spring::spatial(0.0, MotionScheme::Expressive, FastSpatial).with_target(50.0);
        for _ in 0..5 {
            spring.step(1.0 / 120.0);
        }
        spring.snap();
        assert_eq!(spring.value, 50.0);
        assert_eq!(spring.velocity, 0.0);
        assert!(spring.is_settled());
        assert_eq!(spring.step(1.0 / 120.0), 50.0);

        let settled = Spring::spatial(3.0, MotionScheme::Standard, DefaultSpatial);
        assert!(settled.is_settled());
        let moved = settled.with_target(3.0);
        assert!(moved.is_settled());
    }

    #[test]
    fn role_specific_constructors_normalize_class() {
        let spatial = Spring::spatial(0.0, MotionScheme::Expressive, FastEffects);
        assert_eq!(
            spatial.spec(),
            spec(MotionScheme::Expressive, DefaultSpatial)
        );
        let effects = Spring::effects(0.0, MotionScheme::Standard, FastSpatial);
        assert_eq!(effects.spec(), spec(MotionScheme::Standard, DefaultEffects));
    }

    #[test]
    fn reduced_motion_env_parser() {
        for value in ["1", "true", "TRUE", " yes ", "On"] {
            assert!(reduced_motion_value(value), "{value:?}");
        }
        for value in ["", "0", "false", "no", "off", "maybe"] {
            assert!(!reduced_motion_value(value), "{value:?}");
        }
    }
}
