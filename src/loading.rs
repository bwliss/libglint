// SPDX-License-Identifier: Apache-2.0
//! Stateless AndroidX indeterminate loading-indicator timing.
//!
//! The indeterminate [`LoadingIndicator`](https://m3.material.io/components/loading-indicator/overview)
//! morphs one shape through a seven-shape circular sequence. AndroidX drives
//! it with two independent animations (`LoadingIndicator.kt`, androidx-main):
//!
//! * every `MorphIntervalMillis` (650ms) a spring `(ζ = 0.6, k = 200,
//!   visibilityThreshold = 0.1)` runs from 0 to 1; once it settles the shape
//!   index advances by one and the quarter-turn rotation target advances 90°;
//! * a separate linear `tween(4666ms)` rotates the whole indicator 0 → 360°,
//!   restarted forever.
//!
//! Compositors cannot run Kotlin coroutines, so this module evaluates the same
//! motion from a single scalar `t` (elapsed time in 650ms steps), the value
//! callers already pass to `Scene::loading_indicator`. The spring uses its
//! analytic underdamped step response; the settle point is derived from ζ and
//! ω (the first time after which both displacement and velocity stay within
//! the visibility threshold), leaving a short per-step pause while the global
//! rotation keeps advancing. The morph is clamped to `[0, 1]` so only the
//! rotation carries the spring's overshoot — matching AndroidX's intent to
//! "eliminate any bounciness from the morph". Determinate variants are out of
//! scope.

use std::sync::OnceLock;

/// One shape-morph step in milliseconds (`MorphIntervalMillis`).
/// Official AndroidX Material 3 Expressive token (`LoadingIndicator.kt`): 650ms.
pub const STEP_MS: f32 = 650.0;
/// Period of the infinite linear global rotation in milliseconds
/// (`GlobalRotationDurationMillis`).
pub const GLOBAL_ROTATION_MS: f32 = 4666.0;
/// Damping ratio ζ of the morph spring (official AndroidX token: `0.6f`).
pub const DAMPING_RATIO: f32 = 0.6;
/// Stiffness k of the morph spring (official AndroidX token: `200f`);
/// its natural frequency is ω₀ = √k.
pub const STIFFNESS: f32 = 200.0;
/// Spring visibility threshold, applied to both displacement and velocity.
pub const VISIBILITY_THRESHOLD: f32 = 0.1;
/// Rotation added to the target angle at each step: a quarter turn, in degrees
/// (`QuarterRotation`).
pub const QUARTER_TURN_DEG: f32 = 90.0;

const STEP_SECONDS: f32 = STEP_MS / 1000.0;
const FULL_TURN_DEG: f32 = 360.0;

/// Analytic step response of the underdamped morph spring: `(position,
/// velocity)` at `seconds` after a 0 → 1 retarget from rest. ω₀ = √k,
/// ω_d = ω₀·√(1 − ζ²); with ζ = 0.6 the ratio ζω₀/ω_d is exactly 0.75.
/// Non-finite or negative times are treated as the start of the step.
pub fn spring_response(seconds: f32) -> (f32, f32) {
    if !seconds.is_finite() || seconds <= 0.0 {
        return (0.0, 0.0);
    }
    let omega = STIFFNESS.sqrt();
    let omega_d = omega * (1.0 - DAMPING_RATIO * DAMPING_RATIO).sqrt();
    let decay = (-DAMPING_RATIO * omega * seconds).exp();
    let phase = omega_d * seconds;
    let position = 1.0 - decay * (phase.cos() + (DAMPING_RATIO * omega / omega_d) * phase.sin());
    let velocity = (STIFFNESS / omega_d) * decay * phase.sin();
    (position, velocity)
}

fn within_threshold(seconds: f32) -> bool {
    let (position, velocity) = spring_response(seconds);
    (position - 1.0).abs() <= VISIBILITY_THRESHOLD && velocity.abs() <= VISIBILITY_THRESHOLD
}

static SETTLE_SECONDS: OnceLock<f32> = OnceLock::new();

/// Time in seconds from the start of a step at which the spring is settled.
///
/// This is derived from ζ/ω rather than hard-coded: it is the last moment the
/// response leaves the visibility band, so from here on position and velocity
/// stay within `VISIBILITY_THRESHOLD` until the next 650ms step begins. With
/// the AndroidX constants this lands near 514.6ms (≈135ms of pause per step).
pub fn settle_seconds() -> f32 {
    *SETTLE_SECONDS.get_or_init(|| {
        const COARSE: f32 = 0.0001; // 0.1 ms; fine enough for a 32-step refinement
        let mut last_outside = 0.0;
        let mut t = 0.0;
        while t <= STEP_SECONDS {
            if !within_threshold(t) {
                last_outside = t;
            }
            t += COARSE;
        }
        let (mut lo, mut hi) = (last_outside, (last_outside + COARSE).min(STEP_SECONDS));
        for _ in 0..32 {
            let mid = (lo + hi) * 0.5;
            if within_threshold(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        hi
    })
}

/// One frame of the indeterminate loading indicator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingIndicatorFrame {
    /// Current morph index (the circular sequence is applied by the caller).
    pub step: i64,
    /// Raw spring progress. Overshoots 1 at the peak, snaps to exactly 1 once
    /// settled. Rotation uses this value verbatim, so it overshoots the 90°
    /// quarter-turn by ≈8.5° before settling back.
    pub progress_raw: f32,
    /// Shape-morph progress, clamped to `[0, 1]`.
    pub morph: f32,
    /// Total clockwise rotation in degrees: global turn + step target + the
    /// raw spring contribution.
    pub rotation: f32,
}

/// Evaluates the indicator at `t_steps` (elapsed time in 650ms steps).
///
/// Non-finite and negative times are treated as `t = 0`. The shape index is
/// unbounded; callers apply `rem_euclid(sequence.len())` as before.
pub fn frame_at(t_steps: f32) -> LoadingIndicatorFrame {
    let t = if t_steps.is_finite() && t_steps > 0.0 {
        t_steps
    } else {
        0.0
    };
    let step = t.floor();
    let tau = (t - step) * STEP_SECONDS;
    let (mut raw, _) = spring_response(tau);
    if tau >= settle_seconds() {
        raw = 1.0;
    }
    let morph = raw.clamp(0.0, 1.0);

    let elapsed_ms = f64::from(t) * f64::from(STEP_MS);
    let turns = (elapsed_ms / f64::from(GLOBAL_ROTATION_MS)) % 1.0;
    let global = FULL_TURN_DEG * turns as f32;
    let rotation = global + step * QUARTER_TURN_DEG + raw * QUARTER_TURN_DEG;

    LoadingIndicatorFrame {
        step: step as i64,
        progress_raw: raw,
        morph,
        rotation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Highest raw spring position and when it occurs, sampled at 0.1ms.
    fn peak() -> (f32, f32) {
        let mut best = (0.0f32, 0.0f32);
        let mut t = 0.0;
        while t <= STEP_SECONDS {
            let (x, _) = spring_response(t);
            if x > best.0 {
                best = (x, t);
            }
            t += 0.0001;
        }
        best
    }

    #[test]
    fn peak_overshoots_the_quarter_turn() {
        assert_eq!(spring_response(0.0), (0.0, 0.0));
        assert_eq!(spring_response(f32::NAN), (0.0, 0.0));
        let (value, at) = peak();
        // Official AndroidX (ζ = 0.6, k = 200) peaks near 1.095 (~9.5% overshoot).
        assert!(value > 1.08 && value < 1.11, "peak {value}");
        assert!(at > 0.24 && at < 0.32, "peak at {}ms", at * 1000.0);
        let overshoot = frame_at(at / STEP_SECONDS).progress_raw * QUARTER_TURN_DEG;
        assert!(
            overshoot > 97.0 && overshoot < 100.0,
            "rotation overshoot {overshoot}°"
        );
    }

    #[test]
    fn spring_settles_then_holds_until_the_next_step() {
        let settle = settle_seconds() * 1000.0;
        assert!(settle > 500.0 && settle < STEP_MS, "settle at {settle}ms");
        let pause = STEP_MS - settle;
        assert!(
            pause > 100.0 && pause < 180.0,
            "pause of {pause}ms should stay distinct"
        );
        // The morph is clamped and then snapped to exactly 1 through the hold;
        // only the rotation keeps moving during the pause.
        for ms in [settle + 5.0, STEP_MS - 1.0] {
            let frame = frame_at(ms / STEP_MS);
            assert_eq!(frame.morph, 1.0, "morph at {ms}ms");
            assert_eq!(frame.progress_raw, 1.0, "raw progress at {ms}ms");
        }
        let early = frame_at(280.0 / STEP_MS);
        let late = frame_at((STEP_MS - 10.0) / STEP_MS);
        assert!(early.progress_raw > 1.0 && early.morph == 1.0);
        assert_eq!(early.morph, late.morph);
    }

    #[test]
    fn rotation_is_continuous_across_steps() {
        for n in 1..7 {
            let before = frame_at(n as f32 - 1e-4);
            let after = frame_at(n as f32 + 1e-4);
            let step_before =
                before.step as f32 * QUARTER_TURN_DEG + before.progress_raw * QUARTER_TURN_DEG;
            let step_after =
                after.step as f32 * QUARTER_TURN_DEG + after.progress_raw * QUARTER_TURN_DEG;
            assert!(
                (step_before - step_after).abs() < 0.05,
                "step {n}: {step_before}° -> {step_after}°"
            );
        }
        // 90° per step from the target plus 360·650/4666° from the global
        // turn: ≈140.15° of rotation per step.
        let a = frame_at(2.0).rotation;
        let b = frame_at(3.0).rotation;
        let expected = QUARTER_TURN_DEG + FULL_TURN_DEG * STEP_MS / GLOBAL_ROTATION_MS;
        assert!(
            (b - a - expected).abs() < 0.01,
            "per-step delta {}° (expected {expected}°)",
            b - a
        );
        // The 4666ms wrap is a visual no-op: 360° and 0° are the same angle.
        let just_before = frame_at((GLOBAL_ROTATION_MS / STEP_MS) - 1e-5);
        let just_after = frame_at(GLOBAL_ROTATION_MS / STEP_MS + 1e-5);
        let a = just_before.rotation.to_radians();
        let b = just_after.rotation.to_radians();
        assert!((a.sin() - b.sin()).abs() < 0.01 && (a.cos() - b.cos()).abs() < 0.01);
    }

    #[test]
    fn non_finite_and_negative_time_start_at_zero() {
        for t in [f32::NAN, f32::INFINITY, -1.0] {
            assert_eq!(frame_at(t), frame_at(0.0));
        }
        let zero = frame_at(0.0);
        assert_eq!(zero.step, 0);
        assert_eq!(zero.morph, 0.0);
        assert_eq!(zero.rotation, 0.0);
    }
}
