// SPDX-License-Identifier: Apache-2.0
//! Native Material 3 Expressive checkbox widget with organic.

use std::f32::consts::PI;

use crate::motion::{MotionRole, MotionScheme, Spring};
use crate::render::{with_alpha, Rgba, Scene};

#[derive(Clone, Debug)]
pub struct ExpressiveCheckbox {

    pub checked: bool,

    pub fill: Spring,

    pub check: Spring,

    pub press: Spring,

    pub hover: Spring,

    pub ripple: f32,

    pub ripple_active: bool,

    check_delay: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckboxState {

    pub fill: f32,

    pub check: f32,

    pub press: f32,

    pub hover: f32,

    pub ripple: f32,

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

    pub fn set_hovered(&mut self, hovered: bool) {
        self.hover.retarget(if hovered { 1.0 } else { 0.0 });
    }

    pub fn press_down(&mut self) {
        self.press.value = 0.84;
        self.press.velocity = -0.6;
        self.press.retarget(1.0);
    }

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

    pub fn toggle(&mut self) -> bool {
        let next = !self.checked;
        self.set_checked(next);
        next
    }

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

    let morph_bump = (fill_t * PI).sin().max(0.0);
    let box_d = size * scale * (1.0 + 0.06 * morph_bump + 0.05 * (fill_raw - 1.0).max(0.0));
    let radius = box_d * (0.29 + 0.21 * morph_bump);
    let bx = cx - box_d * 0.5;
    let by = cy - box_d * 0.5;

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

    if fill_raw > 0.01 {
        let bloom = (fill_raw * 1.04).clamp(0.0, 1.08);
        let fd = box_d * bloom;
        let fr = (fd * (0.50 - 0.21 * fill_t)).min(fd * 0.5);
        scene.round_rect(cx - fd * 0.5, cy - fd * 0.5, fd, fd, fr, accent);
    }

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

        cb.advance(0.03, false);
        assert!(cb.fill.value > 0.0);
        assert!(cb.check.value < 0.05);

        for _ in 0..8 {
            cb.advance(0.016, false);
        }
        assert!(cb.check.value > 0.1);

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
