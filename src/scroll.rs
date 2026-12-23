// SPDX-License-Identifier: Apache-2.0
//! Canonical pointer-scroll normalization shared by every surface.
//!
//! Compositors report wheel and touchpad scrolling through three
//! channels at once (`wl_pointer.axis` + `axis_value120` +
//! `axis_discrete`): a wheel notch is `value120 = 120`,
//! `discrete = 1`, and `absolute = 1.0`; a touchpad swipe is many
//! small fractional events whose `value120` sums to the same scale
//! (120 units ≈ one notch of finger travel). Treating `absolute`
//! as pixels (a common shortcut) makes touchpads crawl, and
//! integer-dividing `value120` by 120 truncates touchpad micro-
//! events to zero.
//!
//! The formula here is the conventional content-based one:
//! normalize every source to fractional *notches*, then convert
//! with the viewport the user is looking at — one notch scrolls
//! a tenth of the visible page (the classic "three lines per
//! notch" at ~30 lines per page, scaled to the container so a
//! long list and a short menu both bear a consistent
//! relationship to their size).

/// Normalizes one axis report to fractional notches.
///
/// Prefers `value120` (the protocol's canonical high-resolution
/// measure: 120 units per logical step, present for both wheel
/// detents and continuous touchpad motion), then the legacy
/// `discrete` step count, then `absolute`, which is already
/// measured in notch units by the compositor — never pixels.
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

/// Converts fractional notches to pixels for a scroll container
/// whose visible extent along the scroll axis is `viewport`
/// logical pixels: one notch ≈ a tenth of the page, floored so
/// tiny viewports (dropdowns, menus) still step sensibly.
#[must_use]
pub fn scroll_px(notches: f32, viewport: f32) -> f32 {
    let step = (viewport * 0.1).max(24.0);
    notches * step
}

/// Accumulates fractional notches into whole item steps for
/// discrete pickers (one wallpaper per notch, one workspace per
/// notch, …). Returns `(whole_steps, remainder)`; feed the
/// remainder back in as `accum` on the next event so touchpad
/// micro-events sum up instead of being truncated or, worse,
/// each moving a whole item.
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
        // A slow finger drag: +7 value120 per motion event.
        let per_event = axis_notches(0.058, 0, 7);
        assert!((per_event - 7.0 / 120.0).abs() < 1e-6);
        assert!(per_event > 0.0);
    }

    #[test]
    fn pixels_scale_with_the_viewport() {
        // 900px page: one notch = 90px (ten notches per page).
        assert_eq!(scroll_px(1.0, 900.0), 90.0);
        assert_eq!(scroll_px(-2.0, 900.0), -180.0);
        // Tiny containers keep a usable step.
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
        // 20 micro-events ≈ 1.17 notches: exactly one whole step,
        // with the fraction carried over (not 0, not 20).
        assert_eq!(total, 1);
        assert!((accum - (140.0 / 120.0 - 1.0)).abs() < 1e-5);
    }
}
