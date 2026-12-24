// SPDX-License-Identifier: LicenseRef-Unknown
//! Native Material 3 Expressive checkbox widget with organic outlined-to-fill
//! shape morphing, press squash-and-bounce, ripple halo, and GPU SDF
//! stroke-drawn checkmark.

use std::f32::consts::PI;

use crate::motion::{MotionRole, MotionScheme, Spring};
use crate::render::{with_alpha, Rgba, Scene};

/// Spring-driven state for a Material 3 Expressive checkbox.
///
/// The transition is multi-phase and organic rather than a flat crossfade:
/// - `fill` expands from center with a gentle expressive overshoot while the
///   corner radius morphs toward a circle mid-flight and settles back to a
///   rounded square.
/// - `check` lags slightly behind `fill` when checking so the stroke writes
///   itself across the newly-filled badge, and retracts *first* when unchecking.
/// - `press` gives a crisp tactile squash-and-bounce on click.
/// - `ripple` drives a soft radial state halo ring on toggle.
#[derive(Clone, Debug)]
pub struct ExpressiveCheckbox {
    /// Logical checked state.
    pub checked: bool,
    /// Fill/morph spring (`0.0` outlined, `1.0` filled).
    pub fill: Spring,
    /// Checkmark stroke-draw spring (`0.0` hidden, `1.0` fully written).
    pub check: Spring,
    /// Scale multiplier driven by press/click (`1.0` rest).
    pub press: Spring,
    /// Hover state-layer intensity (`0.0..=1.0`).
    pub hover: Spring,
    /// Expanding toggle ripple (`0.0` idle/start -> `1.0` faded out).
    pub ripple: f32,
    /// True while a ripple wave is active.
    pub ripple_active: bool,
    /// Remaining stagger delay (seconds) before `check` begins drawing in.
    check_delay: f32,
}

/// Snapshot of a [`ExpressiveCheckbox`]'s animated parameters for scene
/// submission and value-type draw lists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckboxState {
    /// Fill/morph progress (`0.0` outlined, `1.0` filled; may briefly overshoot).
    pub fill: f32,
    /// Checkmark stroke-draw progress (`0.0..=1.0`).
    pub check: f32,
    /// Scale multiplier driven by press/click (`1.0` rest).
    pub press: f32,
    /// Hover state-layer intensity (`0.0..=1.0`).
    pub hover: f32,
    /// Expanding toggle ripple (`0.0..=1.0`).
    pub ripple: f32,
    /// True while a toggle ripple wave is visible.
    pub ripple_active: bool,
}

impl Default for CheckboxState {
    fn default() -> Self {
        Self {
            fill: 0.0,
            check: 0.0,
            press: 1.0,
            hover: 0.0,
            ripple: 1.0,
            ripple_active: false,
        }
    }
}

impl ExpressiveCheckbox {
    /// Returns a lightweight copyable snapshot for painting.
    #[must_use]
    pub fn snapshot(&self) -> CheckboxState {
        CheckboxState {
            fill: self.fill.value,
            check: self.check.value,
            press: self.press.value,
            hover: self.hover.value,
            ripple: self.ripple,
            ripple_active: self.ripple_active,
        }
    }

    /// Creates a checkbox settled at `checked`.
    #[must_use]
    pub fn new(checked: bool) -> Self {
        let v = if checked { 1.0 } else { 0.0 };
        Self {
            checked,
            fill: Spring::spatial(v, MotionScheme::Expressive, MotionRole::DefaultSpatial),
            check: Spring::spatial(v, MotionScheme::Expressive, MotionRole::FastSpatial),
            press: Spring::spatial(1.0, MotionScheme::Expressive, MotionRole::FastSpatial),
            hover: Spring::effects(0.0, MotionScheme::Expressive, MotionRole::DefaultEffects),
            ripple: 1.0,
            ripple_active: false,
            check_delay: 0.0,
        }
    }

    /// Snaps all springs immediately to `checked` without animating.
    pub fn snap(&mut self, checked: bool) {
        let v = if checked { 1.0 } else { 0.0 };
        self.checked = checked;
        self.fill = Spring::spatial(v, MotionScheme::Expressive, MotionRole::DefaultSpatial);
        self.check = Spring::spatial(v, MotionScheme::Expressive, MotionRole::FastSpatial);
        self.press = Spring::spatial(1.0, MotionScheme::Expressive, MotionRole::FastSpatial);
        self.ripple = 1.0;
        self.ripple_active = false;
        self.check_delay = 0.0;
    }

    /// Updates hover state-layer target.
    pub fn set_hovered(&mut self, hovered: bool) {
        self.hover.retarget(if hovered { 1.0 } else { 0.0 });
    }

    /// Triggers a tactile press squash.
    pub fn press_down(&mut self) {
        self.press.value = 0.84;
        self.press.velocity = -0.6;
        self.press.retarget(1.0);
    }

    /// Transitions to `checked` with the full M3 Expressive animation.
    pub fn set_checked(&mut self, checked: bool) {
        if self.checked == checked {
            return;
        }
        self.checked = checked;
        if checked {
            self.fill.retarget(1.0);
            self.fill.velocity = self.fill.velocity.max(0.8);
            self.check_delay = 0.055;
            self.check.retarget(0.0);
            self.press.value = 0.84;
            self.press.velocity = 1.2;
            self.press.retarget(1.0);
            self.ripple = 0.0;
            self.ripple_active = true;
        } else {
            self.check_delay = 0.0;
            self.check.retarget(0.0);
            self.fill.retarget(0.0);
            self.press.value = 0.90;
            self.press.velocity = 0.6;
            self.press.retarget(1.0);
            self.ripple = 0.0;
            self.ripple_active = true;
        }
    }

    /// Flips `checked` and plays the full organic toggle animation.
    pub fn toggle(&mut self) -> bool {
        let next = !self.checked;
        self.set_checked(next);
        next
    }

    /// Advances all checkbox springs by `dt` seconds. Returns `true` if any
    /// spring or ripple is still in motion.
    pub fn advance(&mut self, dt: f32, reduced: bool) -> bool {
        if reduced {
            self.snap(self.checked);
            return false;
        }
        let dt = dt.clamp(0.0, 0.05);
        self.fill.step(dt);
        if self.checked && self.check_delay > 0.0 {
            self.check_delay = (self.check_delay - dt).max(0.0);
            if self.check_delay == 0.0 {
                self.check.retarget(1.0);
            }
        }
        self.check.step(dt);
        self.press.step(dt);
        self.hover.step(dt);
        if self.ripple_active {
            self.ripple += dt / 0.42;
            if self.ripple >= 1.0 {
                self.ripple = 1.0;
                self.ripple_active = false;
            }
        }
        self.is_animating()
    }

    /// True while any visual parameter is still settling.
    #[must_use]
    pub fn is_animating(&self) -> bool {
        !self.fill.is_settled()
            || !self.check.is_settled()
            || !self.press.is_settled()
            || !self.hover.is_settled()
            || self.ripple_active
            || self.check_delay > 0.0
    }
}

/// Paints a Material 3 Expressive checkbox centered at `(cx, cy)` with logical
/// box edge `size`.
#[allow(clippy::too_many_arguments)]
pub fn paint_expressive_checkbox(
    scene: &mut Scene,
    cx: f32,
    cy: f32,
    size: f32,
    state: &ExpressiveCheckbox,
    accent: Rgba,
    on_accent: Rgba,
    outline: Rgba,
) {
    paint_expressive_checkbox_state(
        scene,
        cx,
        cy,
        size,
        state.snapshot(),
        accent,
        on_accent,
        outline,
    );
}

/// Paints a Material 3 Expressive checkbox from a copyable [`CheckboxState`]
/// snapshot centered at `(cx, cy)` with logical box edge `size`.
#[allow(clippy::too_many_arguments)]
pub fn paint_expressive_checkbox_state(
    scene: &mut Scene,
    cx: f32,
    cy: f32,
    size: f32,
    state: CheckboxState,
    accent: Rgba,
    on_accent: Rgba,
    outline: Rgba,
) {
    let fill_raw = state.fill;
    let fill_t = fill_raw.clamp(0.0, 1.0);
    let check_t = state.check.clamp(0.0, 1.0);
    let hover_t = state.hover.clamp(0.0, 1.0);
    let scale = state.press.clamp(0.75, 1.20);

    // 1. Expanding ripple halo wave on toggle.
    if state.ripple_active && state.ripple < 1.0 {
        let rt = state.ripple.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - rt).powi(3);
        let halo_d = size * (1.1 + 1.15 * ease);
        let halo_a = (1.0 - rt) * (1.0 - rt) * 0.28;
        scene.round_rect(
            cx - halo_d * 0.5,
            cy - halo_d * 0.5,
            halo_d,
            halo_d,
            halo_d * 0.5,
            with_alpha(accent, accent[3] * halo_a),
        );
    } else if hover_t > 0.01 {
        let halo_d = size * (1.55 + 0.15 * hover_t);
        scene.round_rect(
            cx - halo_d * 0.5,
            cy - halo_d * 0.5,
            halo_d,
            halo_d,
            halo_d * 0.5,
            with_alpha(accent, accent[3] * 0.10 * hover_t),
        );
    }

    // 2. Organic squircle corner morph: rounds toward a circle mid-transition
    //    and settles back to the Material rounded-square radius.
    let morph_bump = (fill_t * PI).sin().max(0.0);
    let box_d = size * scale * (1.0 + 0.06 * morph_bump + 0.05 * (fill_raw - 1.0).max(0.0));
    let radius = box_d * (0.29 + 0.21 * morph_bump);
    let bx = cx - box_d * 0.5;
    let by = cy - box_d * 0.5;

    // 3. Base outlined ring (contracts smoothly inward as the fill blooms).
    if fill_t < 0.99 {
        let border_w = (size * 0.10).max(1.5) * (1.0 + 0.85 * fill_t);
        let ring_color = [
            outline[0] + (accent[0] - outline[0]) * fill_t,
            outline[1] + (accent[1] - outline[1]) * fill_t,
            outline[2] + (accent[2] - outline[2]) * fill_t,
            outline[3] + (accent[3] - outline[3]) * fill_t,
        ];
        scene.outlined_round_rect(bx, by, box_d, box_d, radius, border_w, [0.0; 4], ring_color);
    }

    // 4. Liquid center-bloom fill (scales organically from center instead of
    //    a flat alpha crossfade).
    if fill_raw > 0.01 {
        let bloom = (fill_raw * 1.04).clamp(0.0, 1.08);
        let fd = box_d * bloom;
        let fr = (fd * (0.50 - 0.21 * fill_t)).min(fd * 0.5);
        scene.round_rect(cx - fd * 0.5, cy - fd * 0.5, fd, fd, fr, accent);
    }

    // 5. Analytic SDF round-cap stroke-draw checkmark.
    if check_t > 0.005 {
        let stroke = (size * 0.13).max(1.8) * scale;
        scene.check_mark(bx, by, box_d, stroke, check_t, on_accent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_animates_multi_phase_and_settles() {
        let mut cb = ExpressiveCheckbox::new(false);
        assert!(!cb.is_animating());
        assert!(cb.toggle());
        assert!(cb.is_animating());
        assert!(cb.ripple_active);

        // Immediately after toggle, fill starts moving while check lags.
        cb.advance(0.03, false);
        assert!(cb.fill.value > 0.0);
        assert!(cb.check.value < 0.05);

        // Mid-flight, check writes in behind the fill.
        for _ in 0..8 {
            cb.advance(0.016, false);
        }
        assert!(cb.check.value > 0.1);

        // Settles cleanly at checked.
        for _ in 0..120 {
            cb.advance(0.016, false);
        }
        assert!(!cb.is_animating());
        assert!((cb.fill.value - 1.0).abs() < 0.01);
        assert!((cb.check.value - 1.0).abs() < 0.01);

        let mut scene = Scene::new([0.0; 4]);
        paint_expressive_checkbox(
            &mut scene,
            50.0,
            50.0,
            20.0,
            &cb,
            [0.4, 0.7, 1.0, 1.0],
            [1.0, 1.0, 1.0, 1.0],
            [0.6, 0.6, 0.6, 1.0],
        );
        assert!(!scene.rects.is_empty());
    }
}
