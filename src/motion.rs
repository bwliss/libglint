// SPDX-License-Identifier: Apache-2.0
//! Material 3 Expressive motion tokens and spring integration.

use std::env;

use crate::motion::MotionRole::{
    DefaultEffects, DefaultSpatial, FastEffects, FastSpatial, SlowEffects, SlowSpatial,
};

/// Damping ratio ζ and stiffness k for a unit-mass spring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringSpec {
    /// Spring damping coefficient.
    pub damping: f32,
    /// Spring stiffness coefficient.
    pub stiffness: f32,
}

impl SpringSpec {
    /// Analytical displacement of a unit-mass spring starting at `1.0` with
    /// zero velocity and targeting `0.0`, evaluated at `elapsed_secs`.
    pub fn displacement(self, elapsed_secs: f32) -> f32 {
        if !elapsed_secs.is_finite() || elapsed_secs <= 0.0 {
            return 1.0;
        }
        let k = if self.stiffness.is_finite() {
            self.stiffness.max(1e-4)
        } else {
            1.0
        };
        let z = if self.damping.is_finite() {
            self.damping.max(0.0)
        } else {
            1.0
        };
        let omega0 = k.sqrt();
        let t = elapsed_secs;
        if z < 1.0 - 1e-4 {
            let root = (1.0 - z * z).sqrt();
            let omega_d = omega0 * root;
            let decay = (-z * omega0 * t).exp();
            decay * ((omega_d * t).cos() + (z / root) * (omega_d * t).sin())
        } else if z > 1.0 + 1e-4 {
            let root = (z * z - 1.0).sqrt();
            let r1 = -omega0 * (z - root);
            let r2 = -omega0 * (z + root);
            (r2 * (r1 * t).exp() - r1 * (r2 * t).exp()) / (r2 - r1)
        } else {
            (-omega0 * t).exp() * (1.0 + omega0 * t)
        }
    }

    /// Evaluates a spring moving from `from` to `to` with zero initial velocity.
    pub fn sample(self, from: f32, to: f32, elapsed_secs: f32) -> f32 {
        to + (from - to) * self.displacement(elapsed_secs)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// Motion token set used to build spring parameters.
pub enum MotionScheme {
    /// Material 3 Expressive motion tokens.
    Expressive,
    /// Material 3 standard motion tokens.
    Standard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// Motion speed and damping role for an animation.
pub enum MotionRole {
    /// Fast spatial movement.
    FastSpatial,
    /// Default spatial movement.
    DefaultSpatial,
    /// Slow spatial movement.
    SlowSpatial,
    /// Fast opacity and color change.
    FastEffects,
    /// Default opacity and color change.
    DefaultEffects,
    /// Slow opacity and color change.
    SlowEffects,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// Category that selects spatial or effect motion tokens.
pub enum RoleClass {
    /// Position and size changes.
    Spatial,
    /// Opacity and color changes.
    Effects,
}

impl MotionRole {
    /// Returns whether this role controls spatial or effect motion.
    pub fn class(self) -> RoleClass {
        match self {
            FastSpatial | DefaultSpatial | SlowSpatial => RoleClass::Spatial,
            FastEffects | DefaultEffects | SlowEffects => RoleClass::Effects,
        }
    }
}

/// Returns spring parameters for the selected scheme and role.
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

/// Spring spec for a button press corner morph, scaled by the
/// button's smaller side: small buttons snap (stiff, lively), large
/// buttons settle calmly (softer, better damped) so the same morph
/// reads as intentional at every size. Interpolates between the
/// Expressive FastSpatial and DefaultSpatial specs.
#[must_use]
pub fn press_morph_spec(min_side: f32) -> SpringSpec {
    let t = ((min_side - 24.0) / 32.0).clamp(0.0, 1.0);
    SpringSpec {
        stiffness: 800.0 + (320.0 - 800.0) * t,
        damping: 0.62 + (0.88 - 0.62) * t,
    }
}

/// A press-morph spring at `value` for a button of the given smaller
/// side (logical px). See [`press_morph_spec`].
#[must_use]
pub fn press_morph_spring(value: f32, min_side: f32) -> Spring {
    Spring::new(value, press_morph_spec(min_side))
}

/// Duration scale for tween-driven press morphs: small buttons run
/// snappier than `base_ms`, large ones take longer (more mass to
/// move), clamped to `0.8..=1.35`×.
#[must_use]
pub fn press_morph_duration_ms(min_side: f32, base_ms: f32) -> f32 {
    base_ms * (min_side / 40.0).clamp(0.8, 1.35)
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
    /// Current animated value.
    pub value: f32,
    /// Current velocity in value units per second.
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

    /// Creates a position or size spring with the selected motion role.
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

    /// Creates an opacity or color spring with the selected motion role.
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

    /// Returns this spring with a new target value.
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

    /// Returns the spring target.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// Returns the spring parameters.
    pub fn spec(&self) -> SpringSpec {
        self.spec
    }

    /// Moves the spring value to its target and stops the animation.
    pub fn snap(&mut self) {
        self.value = self.target;
        self.velocity = 0.0;
        self.settled = true;
    }

    /// Returns whether the spring reached its target.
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

/// Evaluates a cubic-bezier easing curve (CSS `cubic-bezier(x1, y1,
/// x2, y2)`, endpoints pinned at (0,0) and (1,1)) at progress `x` ∈
/// `0..=1` by solving x(t) = x for t (bisection; output clamped 0..=1
/// so overshooting curves like Lucid's emphasized OutBack do not
/// leak past the endpoints here — callers wanting overshoot use
/// their own solver).
pub fn cubic_bezier_ease(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if !x.is_finite() || x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let cx = |t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * x1 + 3.0 * u * t * t * x2 + t * t * t
    };
    let cy = |t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * y1 + 3.0 * u * t * t * y2 + t * t * t
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..32 {
        let mid = (lo + hi) * 0.5;
        if cx(mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cy((lo + hi) * 0.5).clamp(0.0, 1.0)
}

/// Cubic ease-out: fast attack, gentle settle (`1 - (1-t)^3`).
/// Stateless counterpart to driving a [`Spring`] — for painters that
/// derive a frame purely from elapsed time (analog-clock hands easing
/// to the next second, shape turns) instead of integrating state.
pub fn out_cubic(t: f32) -> f32 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    1.0 - (1.0 - t).powi(3)
}

/// Ease from `prev` to `target` over `duration_secs`, having elapsed
/// `elapsed_secs` of the step. Snaps straight to `target` when
/// `reduced_motion` is set, the duration is non-positive/non-finite,
/// or the step has finished — so reduced-motion still lands exactly
/// on the rest value. This is the stateless form of Lucid's
/// `Behavior on rotation` step animations for clock hands/dots.
pub fn ease_step(
    prev: f32,
    target: f32,
    elapsed_secs: f32,
    duration_secs: f32,
    reduced_motion: bool,
) -> f32 {
    if reduced_motion
        || !duration_secs.is_finite()
        || duration_secs <= 0.0
        || !elapsed_secs.is_finite()
        || elapsed_secs >= duration_secs
    {
        return target;
    }
    if elapsed_secs <= 0.0 {
        return prev;
    }
    prev + (target - prev) * out_cubic(elapsed_secs / duration_secs)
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
    fn ease_step_glides_then_rests_and_reduced_snaps() {
        // Analog-clock timing: a 6-degree second step over 180ms.
        assert_eq!(ease_step(60.0, 66.0, 0.0, 0.18, false), 60.0);
        let mid = ease_step(60.0, 66.0, 0.09, 0.18, false);
        assert!(mid > 64.0 && mid < 66.0, "mid-step {mid}");
        // Monotonic across the step and lands exactly on target.
        let mut prev = f32::NEG_INFINITY;
        for ms in [0, 30, 60, 90, 120, 150, 180, 400] {
            let v = ease_step(60.0, 66.0, ms as f32 / 1000.0, 0.18, false);
            assert!(v >= prev && v <= 66.0, "ms {ms}: {v}");
            prev = v;
        }
        assert_eq!(ease_step(60.0, 66.0, 0.18, 0.18, false), 66.0);
        assert_eq!(ease_step(60.0, 66.0, 1.0, 0.18, false), 66.0);
        // Reduced motion (and zero duration) snap immediately.
        assert_eq!(ease_step(60.0, 66.0, 0.0, 0.18, true), 66.0);
        assert_eq!(ease_step(60.0, 66.0, 0.05, 0.18, true), 66.0);
        assert_eq!(ease_step(60.0, 66.0, 0.0, 0.0, false), 66.0);
        // Minute wrap: easing across 360 stays continuous.
        let wrap = ease_step(354.0, 360.0, 0.09, 0.18, false);
        assert!(wrap > 358.0 && wrap < 360.0, "wrap {wrap}");
        assert_eq!(out_cubic(0.0), 0.0);
        assert_eq!(out_cubic(1.0), 1.0);
        assert_eq!(out_cubic(2.0), 1.0);
    }

    #[test]
    fn press_morph_scales_with_button_size() {
        let small = press_morph_spec(24.0);
        let mid = press_morph_spec(40.0);
        let large = press_morph_spec(64.0);
        assert!(small.stiffness > mid.stiffness && mid.stiffness > large.stiffness);
        assert!(small.damping < mid.damping && mid.damping < large.damping);
        // Beyond the endpoints the spec saturates.
        assert_eq!(press_morph_spec(8.0), small);
        assert_eq!(press_morph_spec(200.0), large);
        let spring = press_morph_spring(0.0, 36.0);
        assert_eq!(spring.spec(), press_morph_spec(36.0));
        assert_eq!(spring.value, 0.0);

        assert!(press_morph_duration_ms(24.0, 350.0) < 350.0);
        assert!(press_morph_duration_ms(40.0, 350.0) == 350.0);
        assert!(press_morph_duration_ms(80.0, 350.0) > 350.0);
        assert!((press_morph_duration_ms(8.0, 350.0) - 280.0).abs() < 1e-3);
        assert!((press_morph_duration_ms(400.0, 350.0) - 350.0 * 1.35).abs() < 1e-3);
    }

    #[test]
    fn spring_spec_displacement_matches_integrated_spring() {
        let s = spec(MotionScheme::Expressive, FastSpatial);
        assert_eq!(s.displacement(0.0), 1.0);
        assert_eq!(s.sample(10.0, 40.0, 0.0), 10.0);
        let mut integrated = Spring::new(100.0, s).with_target(0.0);
        let mut min_val = 1.0f32;
        for step in 1..=300 {
            let t = step as f32 * 0.002;
            integrated.step(0.002);
            let exact = s.displacement(t);
            min_val = min_val.min(exact);
            if !integrated.is_settled() {
                assert!(
                    (exact * 100.0 - integrated.value).abs() < 1.5,
                    "t={t}: exact={} integrated={}",
                    exact * 100.0,
                    integrated.value
                );
            }
        }
        assert!(min_val < -0.05, "expected underdamped overshoot: {min_val}");
        assert!(s.displacement(2.0).abs() < 1e-3);
        let crit = spec(MotionScheme::Expressive, SlowEffects);
        assert!(crit.displacement(0.2) > 0.0 && crit.displacement(0.2) < 1.0);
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
