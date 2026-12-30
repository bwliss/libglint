// SPDX-License-Identifier: Apache-2.0
//! Material 3 Expressive motion tokens and spring integration.

use std::env;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::motion::MotionRole::{
    DefaultEffects, DefaultSpatial, FastEffects, FastSpatial, SlowEffects, SlowSpatial,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AnimationStyle {
    #[default]
    Dynamic,
    Regular,
    Fluent,
    /// Interruptible, slightly bouncy springs everywhere, in the manner of iOS.
    Fluid,
}

impl AnimationStyle {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dynamic => "dynamic",
            Self::Regular => "regular",
            Self::Fluent => "fluent",
            Self::Fluid => "fluid",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dynamic => "Dynamic",
            Self::Regular => "Regular",
            Self::Fluent => "Fluent",
            Self::Fluid => "Fluid",
        }
    }

    #[must_use]
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "regular" | "crisp" | "simple" | "none" => Self::Regular,
            "fluent" => Self::Fluent,
            "fluid" | "ios" | "apple" => Self::Fluid,
            _ => Self::Dynamic,
        }
    }

    #[must_use]
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Dynamic => 0,
            Self::Regular => 1,
            Self::Fluent => 2,
            Self::Fluid => 3,
        }
    }

    #[must_use]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Regular,
            2 => Self::Fluent,
            3 => Self::Fluid,
            _ => Self::Dynamic,
        }
    }

    /// Shorter duration in Regular to compensate for removed overshoot/spring settle.
    #[must_use]
    pub const fn duration_scale(self) -> f32 {
        match self {
            Self::Dynamic => 1.0,
            Self::Regular => 0.72,
            Self::Fluent => 0.88,
            // A spring spends its last part settling, so it needs a longer window to feel
            // equally quick.
            Self::Fluid => 1.25,
        }
    }

    #[must_use]
    pub const fn has_overshoot(self) -> bool {
        matches!(self, Self::Dynamic | Self::Fluid)
    }

    #[must_use]
    pub const fn spatial_spec(self, role: MotionRole) -> SpringSpec {
        let (damping, stiffness) = match (self, role) {
            (Self::Dynamic, FastSpatial) => (0.56, 820.0),
            (Self::Dynamic, DefaultSpatial) => (0.68, 420.0),
            (Self::Dynamic, SlowSpatial) => (0.74, 220.0),
            (Self::Regular, FastSpatial) => (1.0, 1650.0),
            (Self::Regular, DefaultSpatial) => (1.0, 900.0),
            (Self::Regular, SlowSpatial) => (1.0, 460.0),
            // iOS SwiftUI spring physics (response ≈ 0.28 / 0.35 / 0.48s, near-critical damping).
            (Self::Fluent, FastSpatial) => (0.96, 520.0),
            (Self::Fluent, DefaultSpatial) => (0.98, 320.0),
            (Self::Fluent, SlowSpatial) => (1.0, 175.0),
            // response ≈ 0.27 / 0.36 / 0.48s with a small, visible overshoot.
            (Self::Fluid, FastSpatial) => (0.78, 540.0),
            (Self::Fluid, DefaultSpatial) => (0.82, 305.0),
            (Self::Fluid, SlowSpatial) => (0.86, 171.0),
            (Self::Dynamic, FastEffects) => (1.0, 3800.0),
            (Self::Dynamic, DefaultEffects) => (1.0, 1600.0),
            (Self::Dynamic, SlowEffects) => (1.0, 800.0),
            (Self::Regular, FastEffects) => (1.0, 5200.0),
            (Self::Regular, DefaultEffects) => (1.0, 2600.0),
            (Self::Regular, SlowEffects) => (1.0, 1400.0),
            (Self::Fluent, FastEffects) => (1.0, 2800.0),
            (Self::Fluent, DefaultEffects) => (1.0, 1200.0),
            (Self::Fluent, SlowEffects) => (1.0, 620.0),
            (Self::Fluid, FastEffects) => (1.0, 2200.0),
            (Self::Fluid, DefaultEffects) => (1.0, 1100.0),
            (Self::Fluid, SlowEffects) => (1.0, 600.0),
        };
        SpringSpec { damping, stiffness }
    }

    #[must_use]
    pub fn spatial_curve(self, t: f32) -> f32 {
        match self {
            Self::Dynamic => cubic_bezier_unclamped(t, 0.38, 1.21, 0.22, 1.0),
            Self::Regular => cubic_bezier_ease(t, 0.2, 0.0, 0.0, 1.0),
            // Apple iOS sheet/navigation presentation curve.
            Self::Fluent => cubic_bezier_ease(t, 0.32, 0.72, 0.0, 1.0),
            Self::Fluid => normalized_spring(t, 0.84),
        }
    }

    #[must_use]
    pub fn fast_spatial_curve(self, t: f32) -> f32 {
        match self {
            Self::Dynamic => cubic_bezier_unclamped(t, 0.42, 1.67, 0.21, 0.9),
            Self::Regular => cubic_bezier_ease(t, 0.2, 0.0, 0.0, 1.0),
            // iOS snappy spring-equivalent bezier, zero overshoot.
            Self::Fluent => cubic_bezier_ease(t, 0.22, 1.0, 0.36, 1.0),
            Self::Fluid => normalized_spring(t, 0.78),
        }
    }

    #[must_use]
    pub fn morph_curve(self, t: f32) -> f32 {
        match self {
            Self::Dynamic => cubic_bezier_ease(t, 0.4, 0.0, 0.2, 1.0),
            Self::Regular => cubic_bezier_ease(t, 0.2, 0.0, 0.0, 1.0),
            Self::Fluent => cubic_bezier_ease(t, 0.32, 0.72, 0.0, 1.0),
            Self::Fluid => cubic_bezier_ease(t, 0.24, 0.7, 0.1, 1.0),
        }
    }

    #[must_use]
    pub fn effects_curve(self, t: f32) -> f32 {
        match self {
            Self::Dynamic => cubic_bezier_ease(t, 0.31, 0.94, 0.34, 1.0),
            Self::Regular => cubic_bezier_ease(t, 0.2, 0.0, 0.0, 1.0),
            // CoreAnimation kCAMediaTimingFunctionDefault.
            Self::Fluent => cubic_bezier_ease(t, 0.25, 0.1, 0.25, 1.0),
            // Fades lead the movement, so nothing travels while it is still invisible.
            Self::Fluid => cubic_bezier_ease(t, 0.31, 0.94, 0.34, 1.0),
        }
    }

    #[must_use]
    pub fn decel_curve(self, t: f32) -> f32 {
        match self {
            Self::Dynamic => out_cubic(t),
            Self::Regular => cubic_bezier_ease(t, 0.2, 0.0, 0.0, 1.0),
            Self::Fluent => cubic_bezier_ease(t, 0.32, 0.72, 0.0, 1.0),
            Self::Fluid => normalized_spring(t, 1.0),
        }
    }

    #[must_use]
    pub fn emphasized_decel_curve(self, t: f32) -> f32 {
        let c = self.enter_control_points();
        cubic_bezier_ease(t, c[0], c[1], c[2], c[3])
    }

    #[must_use]
    pub fn emphasized_accel_curve(self, t: f32) -> f32 {
        let c = self.exit_control_points();
        cubic_bezier_ease(t, c[0], c[1], c[2], c[3])
    }

    #[must_use]
    pub fn standard_curve(self, t: f32) -> f32 {
        match self {
            Self::Dynamic | Self::Regular => cubic_bezier_ease(t, 0.2, 0.0, 0.0, 1.0),
            Self::Fluent => cubic_bezier_ease(t, 0.25, 0.1, 0.25, 1.0),
            Self::Fluid => cubic_bezier_ease(t, 0.24, 0.7, 0.1, 1.0),
        }
    }

    #[must_use]
    pub fn popup_enter_curve(self, t: f32, overshoot: bool) -> f32 {
        match self {
            Self::Dynamic if overshoot => cubic_bezier_unclamped(t, 0.05, 0.7, 0.1, 1.12),
            Self::Dynamic => cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0),
            Self::Regular => cubic_bezier_ease(t, 0.2, 0.0, 0.0, 1.0),
            Self::Fluent => cubic_bezier_ease(t, 0.32, 0.72, 0.0, 1.0),
            Self::Fluid => normalized_spring(t, if overshoot { 0.80 } else { 1.0 }),
        }
    }

    #[must_use]
    pub fn back_out_curve(self, t: f32, overshoot: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if self == Self::Fluid {
            self.fast_spatial_curve(t)
        } else if self.has_overshoot() {
            let c1 = overshoot;
            let c3 = c1 + 1.0;
            let u = t - 1.0;
            1.0 + c3 * u * u * u + c1 * u * u
        } else {
            self.fast_spatial_curve(t)
        }
    }

    #[must_use]
    pub const fn enter_control_points(self) -> [f32; 4] {
        match self {
            Self::Dynamic => [0.05, 0.7, 0.1, 1.0],
            Self::Regular => [0.2, 0.0, 0.0, 1.0],
            Self::Fluent => [0.32, 0.72, 0.0, 1.0],
            Self::Fluid => [0.12, 0.8, 0.14, 1.0],
        }
    }

    #[must_use]
    pub const fn exit_control_points(self) -> [f32; 4] {
        match self {
            Self::Dynamic => [0.3, 0.0, 0.8, 0.15],
            Self::Regular => [0.4, 0.0, 1.0, 1.0],
            Self::Fluent => [0.36, 0.0, 0.66, 1.0],
            Self::Fluid => [0.35, 0.0, 0.7, 0.3],
        }
    }

    #[must_use]
    pub const fn spatial_control_points(self) -> [f32; 4] {
        match self {
            Self::Dynamic => [0.38, 1.21, 0.22, 1.0],
            Self::Regular => [0.2, 0.0, 0.0, 1.0],
            Self::Fluent => [0.32, 0.72, 0.0, 1.0],
            Self::Fluid => [0.3, 1.12, 0.3, 1.0],
        }
    }

    #[must_use]
    pub const fn fast_spatial_control_points(self) -> [f32; 4] {
        match self {
            Self::Dynamic => [0.42, 1.67, 0.21, 0.9],
            Self::Regular => [0.2, 0.0, 0.0, 1.0],
            Self::Fluent => [0.22, 1.0, 0.36, 1.0],
            Self::Fluid => [0.3, 1.3, 0.36, 1.0],
        }
    }

    #[must_use]
    pub fn scaled_secs(self, secs: f32) -> f32 {
        (secs * self.duration_scale()).max(0.0)
    }
}

/// Natural frequency, in radians per animation, that settles within the unit interval.
const NORMALIZED_SPRING_OMEGA: f32 = 9.0;

/// Speed the spring starts with, in distances per animation. From a standstill the first
/// frames would barely move, which reads as input lag.
const NORMALIZED_SPRING_KICK: f32 = 4.5;

/// A spring step response over `0..=1` that lands exactly on 1.
fn normalized_spring(t: f32, damping: f32) -> f32 {
    if !(t > 0.0) {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let spec = SpringSpec {
        damping,
        stiffness: NORMALIZED_SPRING_OMEGA * NORMALIZED_SPRING_OMEGA,
    };
    let left = |t: f32| {
        let decay = (-damping * NORMALIZED_SPRING_OMEGA * t).exp();
        let root = (1.0 - damping * damping).max(0.0).sqrt();
        let kick = if root > 1e-3 {
            let omega_d = NORMALIZED_SPRING_OMEGA * root;
            (omega_d * t).sin() / omega_d
        } else {
            t
        };
        spec.displacement(t) - NORMALIZED_SPRING_KICK * decay * kick
    };
    // Spread the leftover displacement over the curve so the end does not jump.
    1.0 - left(t) + left(1.0) * t
}

static ACTIVE_STYLE: AtomicU8 = AtomicU8::new(0);

pub fn set_active_style(style: AnimationStyle) {
    ACTIVE_STYLE.store(style.to_u8(), Ordering::Relaxed);
}

#[must_use]
pub fn active_style() -> AnimationStyle {
    AnimationStyle::from_u8(ACTIVE_STYLE.load(Ordering::Relaxed))
}

#[must_use]
pub fn active_style_spec(role: MotionRole) -> SpringSpec {
    active_style().spatial_spec(role)
}

#[must_use]
pub fn read_prefs_animation_style() -> AnimationStyle {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".config")));
    let Some(config) = config else {
        return AnimationStyle::Dynamic;
    };
    // The second path is where releases before the bwliss rename kept it.
    ["bwliss/preferences.json", "quickshell/lucidprefs/prefs.json"]
        .iter()
        .find_map(|relative| {
            let bytes = std::fs::read(config.join(relative)).ok()?;
            let prefs = serde_json::from_slice::<serde_json::Value>(&bytes).ok()?;
            prefs
                .get("animationStyle")?
                .as_str()
                .map(AnimationStyle::from_str_lossy)
        })
        .unwrap_or_default()
}

pub fn cubic_bezier_unclamped(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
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
    cy((lo + hi) * 0.5)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringSpec {

    pub damping: f32,

    pub stiffness: f32,
}

impl SpringSpec {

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

    pub fn sample(self, from: f32, to: f32, elapsed_secs: f32) -> f32 {
        to + (from - to) * self.displacement(elapsed_secs)
    }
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

#[must_use]
pub fn press_morph_spec(min_side: f32) -> SpringSpec {
    let t = ((min_side - 24.0) / 32.0).clamp(0.0, 1.0);
    SpringSpec {
        stiffness: 800.0 + (320.0 - 800.0) * t,
        damping: 0.62 + (0.88 - 0.62) * t,
    }
}

#[must_use]
pub fn press_morph_spring(value: f32, min_side: f32) -> Spring {
    Spring::new(value, press_morph_spec(min_side))
}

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

#[derive(Clone, Copy, Debug)]
pub struct Spring {

    pub value: f32,

    pub velocity: f32,
    target: f32,
    spec: SpringSpec,
    class: RoleClass,
    style_role: Option<MotionRole>,
    settled: bool,
}

impl Spring {

    pub fn new(value: f32, spec: SpringSpec) -> Self {
        let value = if value.is_finite() { value } else { 0.0 };
        Self {
            value,
            velocity: 0.0,
            target: value,
            spec,
            class: RoleClass::Spatial,
            style_role: None,
            settled: true,
        }
    }

    pub fn styled(value: f32, role: MotionRole) -> Self {
        let mut spring = Self::new(value, active_style_spec(role));
        spring.class = role.class();
        spring.style_role = Some(role);
        spring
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
        self.style_role.map_or(self.spec, active_style_spec)
    }

    pub fn set_spec(&mut self, spec: SpringSpec) {
        self.spec = spec;
        self.style_role = None;
    }

    pub fn snap(&mut self) {
        self.value = self.target;
        self.velocity = 0.0;
        self.settled = true;
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }

    pub fn step(&mut self, dt: f32) -> f32 {
        if !dt.is_finite() || dt <= 0.0 || self.settled {
            return self.value;
        }
        if let Some(role) = self.style_role {
            self.spec = active_style_spec(role);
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier {

    pub x1: f32,

    pub y1: f32,

    pub x2: f32,

    pub y2: f32,
}

impl CubicBezier {

    #[must_use]
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    #[must_use]
    pub fn point(self, t: f32) -> (f32, f32) {
        let (x1, y1, x2, y2) = (self.x1, self.y1, self.x2, self.y2);
        let cubic = |c1: f32, c2: f32| {
            let u = 1.0 - t;
            3.0 * u * u * t * c1 + 3.0 * u * t * t * c2 + t * t * t
        };
        (cubic(x1, x2), cubic(y1, y2))
    }

    #[must_use]
    pub fn ease(self, x: f32) -> f32 {
        if !(self.x1.is_finite()
            && self.y1.is_finite()
            && self.x2.is_finite()
            && self.y2.is_finite())
        {
            return if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 };
        }
        if !(x > 0.0) {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let (x1, x2) = (f64::from(self.x1), f64::from(self.x2));
        let cubic = |t: f64, c1: f64, c2: f64| {
            let mt = 1.0 - t;
            3.0 * mt * mt * t * c1 + 3.0 * mt * t * t * c2 + t * t * t
        };
        let deriv = |t: f64| {
            let mt = 1.0 - t;
            3.0 * mt * mt * x1 + 6.0 * mt * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2)
        };
        let target = f64::from(x);
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        let mut t = target;
        for _ in 0..32 {
            let err = cubic(t, x1, x2) - target;
            if err.abs() < 1e-7 {
                break;
            }
            if err < 0.0 {
                lo = t;
            } else {
                hi = t;
            }
            let d = deriv(t);
            let candidate = if d.abs() > 1e-9 { t - err / d } else { (lo + hi) * 0.5 };
            t = if candidate > lo && candidate < hi {
                candidate
            } else {
                (lo + hi) * 0.5
            };
        }
        cubic(t, f64::from(self.y1), f64::from(self.y2)) as f32
    }

    #[must_use]
    pub fn ease_clamped(self, x: f32) -> f32 {
        self.ease(x).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringParams {

    pub stiffness: f32,

    pub damping: f32,

    pub mass: f32,
}

impl SpringParams {

    #[must_use]
    pub const fn new(stiffness: f32, damping: f32, mass: f32) -> Self {
        Self {
            stiffness,
            damping,
            mass,
        }
    }

    #[must_use]
    pub fn from_m3(spec: SpringSpec) -> Self {
        let k = if spec.stiffness.is_finite() {
            spec.stiffness.max(1e-4)
        } else {
            1.0
        };
        let z = if spec.damping.is_finite() {
            spec.damping.max(0.0)
        } else {
            1.0
        };
        Self {
            stiffness: k,
            damping: 2.0 * z * k.sqrt(),
            mass: 1.0,
        }
    }

    fn omega_zeta(self) -> (f64, f64) {
        let mass = sanitized_positive(f64::from(self.mass), 1.0);
        let stiffness = sanitized_positive(f64::from(self.stiffness), 1.0);
        let damping = if self.damping.is_finite() {
            f64::from(self.damping).max(0.0)
        } else {
            0.0
        };
        let omega = (stiffness / mass).sqrt();
        let zeta = damping / (2.0 * (stiffness * mass).sqrt());
        (omega, zeta)
    }

    #[must_use]
    pub fn omega0(self) -> f32 {
        self.omega_zeta().0 as f32
    }

    #[must_use]
    pub fn zeta(self) -> f32 {
        self.omega_zeta().1 as f32
    }

    #[must_use]
    pub fn unit_step(self, t_secs: f32) -> f32 {
        if t_secs.is_nan() || t_secs <= 0.0 {
            return 0.0;
        }
        if !t_secs.is_finite() {
            return 1.0;
        }
        let (omega, zeta) = self.omega_zeta();
        let alpha = zeta * omega;
        let t = f64::from(t_secs);
        let d0 = -1.0f64;
        let (d, v) = if zeta < 1.0 - 1e-6 {
            let wd = omega * (1.0 - zeta * zeta).sqrt();
            let decay = (-alpha * t).exp();
            let coeff = alpha * d0 / wd;
            let (sin, cos) = (wd * t).sin_cos();
            (
                decay * (d0 * cos + coeff * sin),
                decay * (0.0 * cos - (d0 * wd + alpha * coeff) * sin),
            )
        } else if zeta > 1.0 + 1e-6 {
            let beta = omega * (zeta * zeta - 1.0).sqrt();
            let r1 = -alpha + beta;
            let r2 = -alpha - beta;
            let a = (0.0 - r2 * d0) / (r1 - r2);
            let b = d0 - a;
            let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
            (a * e1 + b * e2, a * r1 * e1 + b * r2 * e2)
        } else {
            let decay = (-omega * t).exp();
            let slope = omega * d0;
            (decay * (d0 + slope * t), decay * (-omega * slope * t))
        };
        if d.abs() <= 1e-3 && v.abs() <= 1e-2 {
            1.0
        } else {
            (1.0 + d) as f32
        }
    }

    #[must_use]
    pub fn sample(self, from: f32, to: f32, t_secs: f32) -> f32 {
        to + (from - to) * (1.0 - self.unit_step(t_secs))
    }

    #[must_use]
    pub fn settle_secs(self) -> f32 {
        let (omega, zeta) = self.omega_zeta();
        let alpha = zeta * omega;
        if !alpha.is_finite() || alpha <= 0.0 {
            return 10.0;
        }
        let secs = (1000.0f64).ln() / alpha;
        if !secs.is_finite() || secs <= 0.0 {
            0.0
        } else {
            secs.min(10.0) as f32
        }
    }
}

fn sanitized_positive(value: f64, fallback: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}

pub fn out_cubic(t: f32) -> f32 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    1.0 - (1.0 - t).powi(3)
}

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

        assert_eq!(ease_step(60.0, 66.0, 0.0, 0.18, false), 60.0);
        let mid = ease_step(60.0, 66.0, 0.09, 0.18, false);
        assert!(mid > 64.0 && mid < 66.0, "mid-step {mid}");

        let mut prev = f32::NEG_INFINITY;
        for ms in [0, 30, 60, 90, 120, 150, 180, 400] {
            let v = ease_step(60.0, 66.0, ms as f32 / 1000.0, 0.18, false);
            assert!(v >= prev && v <= 66.0, "ms {ms}: {v}");
            prev = v;
        }
        assert_eq!(ease_step(60.0, 66.0, 0.18, 0.18, false), 66.0);
        assert_eq!(ease_step(60.0, 66.0, 1.0, 0.18, false), 66.0);

        assert_eq!(ease_step(60.0, 66.0, 0.0, 0.18, true), 66.0);
        assert_eq!(ease_step(60.0, 66.0, 0.05, 0.18, true), 66.0);
        assert_eq!(ease_step(60.0, 66.0, 0.0, 0.0, false), 66.0);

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
    fn cubic_bezier_ease_overshoots_and_clamps() {
        let c = CubicBezier::new(0.05, 0.9, 0.1, 1.12);
        assert_eq!(c.ease(0.0), 0.0);
        assert_eq!(c.ease(1.0), 1.0);
        let peak = (0..=100)
            .map(|i| c.ease(i as f32 / 100.0))
            .fold(f32::MIN, f32::max);
        assert!(peak > 1.01 && peak < 1.2, "overshoot peak {peak}");
        assert_eq!(c.ease_clamped(0.5).clamp(0.0, 1.0), c.ease_clamped(0.5));
        assert!(c.ease_clamped(0.5) <= 1.0);

        assert_eq!(c.point(0.0), (0.0, 0.0));
        assert_eq!(c.point(1.0), (1.0, 1.0));

        for i in 1..20 {
            let t = i as f32 / 20.0;
            let (x, y) = c.point(t);
            assert!((c.ease(x) - y).abs() < 0.002, "t={t} x={x} y={y}");
        }

        let bad = CubicBezier::new(f32::NAN, 0.0, 0.0, 1.0);
        assert_eq!(bad.ease(0.3), 0.3);
    }

    #[test]
    fn spring_params_step_matches_m3_spec_and_settles() {

        let m3 = spec(MotionScheme::Expressive, FastSpatial);
        let physical = SpringParams::from_m3(m3);
        assert_eq!(physical.mass, 1.0);
        assert_eq!(physical.stiffness, m3.stiffness);
        assert!((physical.zeta() - m3.damping).abs() < 1e-4);
        for i in 0..=50 {
            let t = i as f32 * 0.02;
            let expected = 1.0 - m3.displacement(t);
            let got = physical.unit_step(t);
            assert!(
                (got - expected).abs() < 0.01,
                "t={t}: physical {got} vs m3 {expected}"
            );
        }

        let reflow = SpringParams::new(190.0, 21.0, 1.0);
        assert!(reflow.zeta() > 0.7 && reflow.zeta() < 0.85, "{}", reflow.zeta());
        let peak = (0..=200)
            .map(|i| reflow.unit_step(i as f32 * 0.005))
            .fold(f32::MIN, f32::max);
        assert!(peak > 1.01 && peak < 1.06, "reflow overshoot {peak}");
        assert!(reflow.settle_secs() > 0.3 && reflow.settle_secs() < 1.5);
        assert_eq!(reflow.unit_step(5.0), 1.0);
        assert_eq!(reflow.sample(10.0, 40.0, 0.0), 10.0);
        assert_eq!(reflow.sample(10.0, 40.0, 5.0), 40.0);

        let crit = SpringParams::new(100.0, 20.0, 1.0);
        assert!((crit.zeta() - 1.0).abs() < 1e-6);
        let peak = (0..=200)
            .map(|i| crit.unit_step(i as f32 * 0.01))
            .fold(f32::MIN, f32::max);
        assert!(peak <= 1.0 + 1e-6, "crit overshot to {peak}");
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

    #[test]
    fn animation_styles_separate_overshoot_and_curves() {
        let peak = |f: &dyn Fn(f32) -> f32| {
            (0..=100)
                .map(|i| f(i as f32 / 100.0))
                .fold(f32::MIN, f32::max)
        };
        let dyn_style = AnimationStyle::Dynamic;
        let reg_style = AnimationStyle::Regular;
        let flu_style = AnimationStyle::Fluent;

        assert!(peak(&|t| dyn_style.popup_enter_curve(t, true)) > 1.01);
        assert!(peak(&|t| dyn_style.spatial_curve(t)) > 1.01);
        assert!(peak(&|t| dyn_style.fast_spatial_curve(t)) > 1.05);
        assert!(peak(&|t| dyn_style.back_out_curve(t, 1.7)) > 1.05);

        for style in [reg_style, flu_style] {
            assert!(peak(&|t| style.popup_enter_curve(t, true)) <= 1.0001);
            assert!(peak(&|t| style.spatial_curve(t)) <= 1.0001);
            assert!(peak(&|t| style.fast_spatial_curve(t)) <= 1.0001);
            assert!(peak(&|t| style.back_out_curve(t, 1.7)) <= 1.0001);
            assert!(peak(&|t| style.emphasized_decel_curve(t)) <= 1.0001);
            assert!(peak(&|t| style.emphasized_accel_curve(t)) <= 1.0001);
        }

        assert!(
            (reg_style.popup_enter_curve(0.25, true) - flu_style.popup_enter_curve(0.25, true))
                .abs()
                > 0.01
        );
        assert!(reg_style.duration_scale() < flu_style.duration_scale());
        assert!(flu_style.duration_scale() < dyn_style.duration_scale());
    }

    #[test]
    fn fluid_is_a_spring_that_lands_on_its_target() {
        let style = AnimationStyle::Fluid;
        assert_eq!(AnimationStyle::from_str_lossy("ios"), style);
        assert_eq!(AnimationStyle::from_str_lossy(style.as_str()), style);
        assert_eq!(AnimationStyle::from_u8(style.to_u8()), style);
        let curves: [&dyn Fn(f32) -> f32; 4] = [
            &|t| style.spatial_curve(t),
            &|t| style.fast_spatial_curve(t),
            &|t| style.popup_enter_curve(t, true),
            &|t| style.back_out_curve(t, 1.7),
        ];
        for curve in curves {
            let peak = (0..=100).map(|i| curve(i as f32 / 100.0)).fold(0.0, f32::max);
            assert!(peak > 1.005 && peak < 1.06, "{peak}");
            assert_eq!(curve(0.0), 0.0);
            assert_eq!(curve(1.0), 1.0);
            assert!((curve(0.999) - 1.0).abs() < 0.005);
        }
        // Opacity and clip progress must never leave the unit interval.
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            for value in [style.effects_curve(t), style.morph_curve(t), style.decel_curve(t)] {
                assert!((0.0..=1.0001).contains(&value), "{t} {value}");
            }
        }
    }
}
