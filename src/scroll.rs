// SPDX-License-Identifier: Apache-2.0
//! Canonical pointer-scroll normalization shared by every surface.

#[must_use]
pub fn axis_notches(absolute: f64, discrete: i32, value120: i32) -> f32 {
    if value120 != 0 {
        value120 as f32 / 120.0
    } else if discrete != 0 {
        discrete as f32
    } else {
        absolute as f32
    }
}

#[must_use]
pub fn scroll_px(notches: f32, viewport: f32) -> f32 {
    let step = (viewport * 0.1).max(24.0);
    notches * step
}

#[must_use]
pub fn accumulate_steps(accum: f32, notches: f32) -> (i32, f32) {
    let total = accum + notches;
    let whole = total.trunc() as i32;
    (whole, total - whole as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_notch_is_one_notch_by_every_channel() {
        assert_eq!(axis_notches(1.0, 1, 120), 1.0);
        assert_eq!(axis_notches(0.0, -2, 0), -2.0);
        assert_eq!(axis_notches(-1.0, 0, 0), -1.0);
    }

    #[test]
    fn touchpad_micro_events_stay_fractional() {

        let per_event = axis_notches(0.058, 0, 7);
        assert!((per_event - 7.0 / 120.0).abs() < 1e-6);
        assert!(per_event > 0.0);
    }

    #[test]
    fn pixels_scale_with_the_viewport() {

        assert_eq!(scroll_px(1.0, 900.0), 90.0);
        assert_eq!(scroll_px(-2.0, 900.0), -180.0);

        assert_eq!(scroll_px(1.0, 100.0), 24.0);
        assert_eq!(scroll_px(0.0, 900.0), 0.0);
    }

    #[test]
    fn steps_accumulate_without_truncating_touchpad_events() {
        let mut accum = 0.0;
        let mut total = 0;
        for _ in 0..20 {
            let (steps, rem) = accumulate_steps(accum, 7.0 / 120.0);
            accum = rem;
            total += steps;
        }

        assert_eq!(total, 1);
        assert!((accum - (140.0 / 120.0 - 1.0)).abs() < 1e-5);
    }
}
