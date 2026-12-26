// SPDX-License-Identifier: Apache-2.0
//! Stateless AndroidX indeterminate loading-indicator timing.

use std::sync::OnceLock;

pub const STEP_MS: f32 = 650.0;

pub const GLOBAL_ROTATION_MS: f32 = 4666.0;

pub const DAMPING_RATIO: f32 = 0.6;

pub const STIFFNESS: f32 = 200.0;

pub const VISIBILITY_THRESHOLD: f32 = 0.1;

pub const QUARTER_TURN_DEG: f32 = 90.0;

const STEP_SECONDS: f32 = STEP_MS / 1000.0;
const FULL_TURN_DEG: f32 = 360.0;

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

pub fn settle_seconds() -> f32 {
    *SETTLE_SECONDS.get_or_init(|| {
        const COARSE: f32 = 0.0001;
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingIndicatorFrame {

    pub step: i64,

    pub progress_raw: f32,

    pub morph: f32,

    pub rotation: f32,
}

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

        let a = frame_at(2.0).rotation;
        let b = frame_at(3.0).rotation;
        let expected = QUARTER_TURN_DEG + FULL_TURN_DEG * STEP_MS / GLOBAL_ROTATION_MS;
        assert!(
            (b - a - expected).abs() < 0.01,
            "per-step delta {}° (expected {expected}°)",
            b - a
        );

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
