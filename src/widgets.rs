// SPDX-License-Identifier: Apache-2.0
//! Ready-made Material 3 Expressive drawing helpers built on [`Scene`].
//!
//! These helpers are optional conveniences: every function only emits
//! primitives into a [`Scene`], so callers can mix them with custom drawing
//! or replace individual pieces without losing control of the renderer.

use crate::design::{
    lerp, SHAPE_L, SHAPE_XL, STATE_DISABLED, STATE_FOCUS, STATE_HOVER, STATE_PRESSED,
};
use crate::render::{
    icon_vcenter, text_vcenter, FontFamily, Rect, Rgba, Scene, TextAnchor,
};
use crate::theme::{Rgb, ThemePalette};
use crate::typography::TypeRole;

/// Convert an sRGB byte triplet into a straight-alpha scene color.
pub fn rgba(rgb: Rgb, alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

/// Elevation levels rendered with tonal surface shifts and soft shadows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Elevation {
    #[default]
    Flat,
    Low,
    Medium,
    High,
}

impl Elevation {
    pub const fn surface_role(self, theme: &ThemePalette) -> Rgb {
        match self {
            Self::Flat => theme.surface_container_low,
            Self::Low => theme.surface_container,
            Self::Medium => theme.surface_container_high,
            Self::High => theme.surface_container_highest,
        }
    }

    const fn layers(self) -> &'static [(f32, f32, f32)] {
        // (vertical offset, spread, alpha)
        match self {
            Self::Flat => &[],
            Self::Low => &[(4.0, 8.0, 0.16), (2.0, 3.0, 0.18)],
            Self::Medium => &[(10.0, 18.0, 0.16), (6.0, 10.0, 0.18), (2.0, 4.0, 0.20)],
            Self::High => &[
                (18.0, 30.0, 0.18),
                (10.0, 18.0, 0.20),
                (5.0, 10.0, 0.22),
                (2.0, 4.0, 0.24),
            ],
        }
    }
}

/// Draws a soft layered drop shadow for `rect` at the chosen elevation.
/// Call before drawing the surface itself so the shadow stays underneath.
pub fn shadow(scene: &mut Scene, rect: Rect, radius: f32, elevation: Elevation, theme: &ThemePalette) {
    for &(dy, spread, alpha) in elevation.layers() {
        scene.round_rect(
            rect.x - spread,
            rect.y - spread + dy,
            rect.w + spread * 2.0,
            rect.h + spread * 2.0,
            radius + spread,
            rgba(theme.shadow, alpha),
        );
    }
}

/// Draws a card with a distinct tonal elevation level, shadow and subtle
/// outline. Higher levels are lighter in dark themes and cast a wider shadow.
pub fn card_with_elevation(
    scene: &mut Scene,
    rect: Rect,
    theme: &ThemePalette,
    elevation: Elevation,
) {
    shadow(scene, rect, SHAPE_XL, elevation, theme);
    let fill = elevation.surface_role(theme);
    scene.round_rect(rect.x, rect.y, rect.w, rect.h, SHAPE_XL, rgba(fill, 1.0));
    let outline_alpha = match elevation {
        Elevation::Flat => 0.55,
        Elevation::Low => 0.40,
        Elevation::Medium => 0.32,
        Elevation::High => 0.24,
    };
    scene.outlined_round_rect(
        rect.x, rect.y, rect.w, rect.h, SHAPE_XL, 1.0,
        rgba(fill, 0.0), rgba(theme.outline_variant, outline_alpha),
    );
}

/// Interactive visual state of a component.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ControlState {
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
}

/// Material button emphasis levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Filled,
    Tonal,
    Outlined,
    Text,
}

fn role_size(role: TypeRole, type_scale: f32) -> f32 {
    role.authored_px() * if type_scale.is_finite() && type_scale > 0.0 { type_scale } else { 0.9 }
}

fn state_alpha(state: ControlState) -> f32 {
    if !state.hovered {
        0.0
    } else if state.pressed {
        STATE_PRESSED
    } else {
        STATE_HOVER
    }
}

/// Draws a pill-shaped Material 3 Expressive button with state and focus layers.
pub fn button(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    theme: &ThemePalette,
    variant: ButtonVariant,
    state: ControlState,
    type_scale: f32,
) {
    let alpha = if state.disabled { STATE_DISABLED } else { 1.0 };
    let radius = rect.h * 0.5;
    let (container, content) = match variant {
        ButtonVariant::Filled => (theme.primary, theme.on_primary),
        ButtonVariant::Tonal => (theme.secondary_container, theme.on_secondary_container),
        ButtonVariant::Outlined | ButtonVariant::Text => (theme.surface, theme.primary),
    };
    if variant == ButtonVariant::Outlined {
        scene.outlined_round_rect(
            rect.x, rect.y, rect.w, rect.h, radius, 1.5,
            rgba(theme.surface, 0.0), rgba(theme.outline, alpha),
        );
    } else if variant != ButtonVariant::Text {
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, rgba(container, alpha));
    }
    let layer = state_alpha(state);
    if layer > 0.0 {
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, rgba(content, layer));
    }
    if state.focused {
        scene.outlined_round_rect(
            rect.x - 2.0, rect.y - 2.0, rect.w + 4.0, rect.h + 4.0,
            radius + 2.0, 2.0, rgba(theme.primary, 0.0), rgba(theme.primary, STATE_FOCUS * 2.5),
        );
    }
    let size = role_size(TypeRole::LabelLarge, type_scale);
    scene.text_anchored(
        rect.cx(),
        text_vcenter(rect.cy(), size),
        label,
        size,
        TypeRole::LabelLarge.weight(),
        rgba(content, alpha),
        FontFamily::Sans,
        TextAnchor::Center,
    );
}

/// Draws a Material icon button (a circular state layer with a symbol glyph).
pub fn icon_button(
    scene: &mut Scene,
    rect: Rect,
    icon: &str,
    theme: &ThemePalette,
    state: ControlState,
    type_scale: f32,
) {
    let alpha = if state.disabled { STATE_DISABLED } else { 1.0 };
    let layer = state_alpha(state);
    if layer > 0.0 || state.hovered {
        scene.circle(
            rect.cx(), rect.cy(), rect.w.min(rect.h) * 0.5,
            rgba(theme.on_surface_variant, layer.max(STATE_HOVER * 0.6)),
        );
    }
    if state.focused {
        scene.outlined_round_rect(
            rect.x, rect.y, rect.w, rect.h, rect.w.min(rect.h) * 0.5, 2.0,
            rgba(theme.primary, 0.0), rgba(theme.primary, STATE_FOCUS * 2.5),
        );
    }
    let size = role_size(TypeRole::TitleLarge, type_scale) * 1.15;
    scene.text_anchored(
        rect.cx(),
        icon_vcenter(rect.cy(), size),
        icon,
        size,
        TypeRole::TitleLarge.weight(),
        rgba(theme.on_surface_variant, alpha),
        FontFamily::Icons,
        TextAnchor::Center,
    );
}

/// Draws a chip with optional selected and leading-icon states.
pub fn chip(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    leading_icon: Option<&str>,
    selected: bool,
    theme: &ThemePalette,
    state: ControlState,
    type_scale: f32,
) {
    let alpha = if state.disabled { STATE_DISABLED } else { 1.0 };
    let radius = SHAPE_L.min(rect.h * 0.5);
    let (container, content, border) = if selected {
        (theme.secondary_container, theme.on_secondary_container, None)
    } else {
        (theme.surface, theme.on_surface_variant, Some(theme.outline_variant))
    };
    match border {
        Some(border) => scene.outlined_round_rect(
            rect.x, rect.y, rect.w, rect.h, radius, 1.0,
            rgba(container, 0.35 * alpha), rgba(border, alpha),
        ),
        None => scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, rgba(container, alpha)),
    };
    let layer = state_alpha(state);
    if layer > 0.0 {
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, rgba(content, layer));
    }
    if state.focused {
        scene.outlined_round_rect(
            rect.x - 2.0, rect.y - 2.0, rect.w + 4.0, rect.h + 4.0,
            radius + 2.0, 2.0, rgba(theme.primary, 0.0), rgba(theme.primary, STATE_FOCUS * 2.5),
        );
    }
    let size = role_size(TypeRole::LabelLarge, type_scale);
    let icon_size = size * 1.25;
    let text = if let Some(icon) = leading_icon {
        let icon_x = rect.x + 14.0;
        scene.text_anchored(
            icon_x + icon_size * 0.5,
            icon_vcenter(rect.cy(), icon_size),
            icon,
            icon_size,
            TypeRole::LabelLarge.weight(),
            rgba(content, alpha),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        (rect.x + 14.0 + icon_size + 8.0, TextAnchor::Start)
    } else {
        (rect.cx(), TextAnchor::Center)
    };
    scene.text_anchored(
        text.0,
        text_vcenter(rect.cy(), size),
        label,
        size,
        TypeRole::LabelLarge.weight(),
        rgba(content, alpha),
        FontFamily::Sans,
        text.1,
    );
}

/// Draws a card surface with the Material 3 Extra Large corner radius.
/// `elevated` selects Medium elevation; otherwise Low elevation is used.
pub fn card(scene: &mut Scene, rect: Rect, theme: &ThemePalette, elevated: bool) {
    card_with_elevation(scene, rect, theme, if elevated { Elevation::Medium } else { Elevation::Low });
}

/// Draws a switch whose thumb position is driven by `progress` in `0..=1`.
///
/// Pass an animated spring value when you want lively motion, or `1.0`/`0.0`
/// for an immediate toggle.
pub fn switch(
    scene: &mut Scene,
    rect: Rect,
    on: bool,
    progress: f32,
    theme: &ThemePalette,
    state: ControlState,
) {
    let alpha = if state.disabled { STATE_DISABLED } else { 1.0 };
    let p = progress.clamp(0.0, 1.0);
    let track_color = crate::design::lerp_rgb(theme.surface_container_highest, theme.primary, p);
    let outline = crate::design::lerp_rgb(theme.outline, theme.primary, p);
    let radius = rect.h * 0.5;
    scene.outlined_round_rect(
        rect.x, rect.y, rect.w, rect.h, radius, 2.0,
        rgba(track_color, alpha), rgba(outline, alpha),
    );
    let thumb = rect.h - 8.0;
    let start = rect.x + 4.0;
    let end = rect.x + rect.w - thumb - 4.0;
    let cx = lerp(start + thumb * 0.5, end + thumb * 0.5, p);
    let thumb_color = crate::design::lerp_rgb(theme.outline, theme.on_primary, p);
    if state.hovered {
        scene.circle(cx, rect.cy(), thumb * 0.5 + 6.0, rgba(theme.on_surface, STATE_HOVER));
    }
    if state.focused {
        scene.circle(cx, rect.cy(), thumb * 0.5 + 4.0, rgba(theme.primary, STATE_FOCUS));
    }
    scene.circle(cx, rect.cy(), thumb * 0.5, rgba(thumb_color, alpha));
    let _ = on;
}

/// Draws a Material 3 Expressive slider with `fraction` in `0..=1`.
///
/// The control is a thick rounded track split into active and inactive
/// segments with a clear gap around a tall vertical rounded handle and a stop
/// indicator at the end. Hover/press swell the track and handle; disabled uses
/// the standard 38% content opacity; focused draws a visible focus ring.
pub fn slider(
    scene: &mut Scene,
    rect: Rect,
    fraction: f32,
    theme: &ThemePalette,
    state: ControlState,
) {
    let enabled = !state.disabled;
    let alpha = if enabled { 1.0 } else { STATE_DISABLED };
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 };
    let hot = enabled && (state.hovered || state.pressed);
    let track_h = if hot { 18.0 } else { 16.0 };
    let handle_w = if !enabled {
        4.0
    } else if state.pressed {
        2.0
    } else if hot {
        6.0
    } else {
        4.0
    };
    let handle_h = (if hot { 42.0_f32 } else { 36.0_f32 }).min(rect.h.max(36.0));
    let gap = 6.0;
    let cy = rect.cy();
    let handle_x = rect.x + handle_w * 0.5 + f * (rect.w - handle_w);
    let active_end = (handle_x - handle_w * 0.5 - gap).max(rect.x);
    let inactive_start = (handle_x + handle_w * 0.5 + gap).min(rect.right());
    let outer_r = track_h * 0.5;
    let inner_r = 2.0;

    let active_color = if enabled { theme.primary } else { theme.on_surface };
    let inactive_color = if enabled { theme.secondary_container } else { theme.on_surface };
    let handle_color = if enabled { theme.primary } else { theme.on_surface };

    if state.focused {
        scene.outlined_round_rect(
            rect.x - 4.0,
            cy - handle_h * 0.5 - 4.0,
            rect.w + 8.0,
            handle_h + 8.0,
            14.0,
            2.0,
            rgba(theme.primary, 0.0),
            rgba(theme.primary, 0.65),
        );
    }

    // Active left segment: rounded on the outer left, tighter into the gap.
    let active_w = active_end - rect.x;
    if active_w > 0.5 {
        scene.round_rect_radii(
            rect.x,
            cy - track_h * 0.5,
            active_w,
            track_h,
            [outer_r, inner_r, inner_r, outer_r],
            rgba(active_color, alpha),
        );
    }
    // Inactive right segment: tighter on the gap side, rounded outer right.
    let inactive_w = rect.right() - inactive_start;
    if inactive_w > 0.5 {
        scene.round_rect_radii(
            inactive_start,
            cy - track_h * 0.5,
            inactive_w,
            track_h,
            [inner_r, outer_r, outer_r, inner_r],
            rgba(inactive_color, alpha),
        );
        if hot {
            scene.round_rect_radii(
                inactive_start,
                cy - track_h * 0.5,
                inactive_w,
                track_h,
                [inner_r, outer_r, outer_r, inner_r],
                rgba(theme.on_surface, STATE_HOVER),
            );
        }
    }

    // Stop indicator at the far end, masked when the handle is nearby.
    let stop_size = 4.0;
    let stop_cx = rect.right() - 8.0;
    let stop_visible = (stop_cx - handle_x).abs() > handle_w * 0.5 + gap + stop_size * 0.5;
    if stop_visible {
        let stop_covered = stop_cx <= active_end;
        let stop_color = if stop_covered { theme.on_primary } else { theme.on_secondary_container };
        scene.circle(stop_cx, cy, stop_size * 0.5, rgba(stop_color, alpha));
    }

    // Vertical rounded handle with a state-layer halo when hot.
    if hot {
        let halo_w = handle_w + 12.0;
        scene.round_rect(
            handle_x - halo_w * 0.5,
            cy - handle_h * 0.5 - 3.0,
            halo_w,
            handle_h + 6.0,
            halo_w * 0.5,
            rgba(theme.primary, if state.pressed { STATE_PRESSED } else { STATE_HOVER * 0.8 }),
        );
    }
    scene.round_rect(
        handle_x - handle_w * 0.5,
        cy - handle_h * 0.5,
        handle_w,
        handle_h,
        handle_w * 0.5,
        rgba(handle_color, alpha),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{hex, FontFamily, Scene, TextAnchor};

    fn theme() -> ThemePalette { ThemePalette::default() }

    #[test]
    fn button_emits_surface_overlay_focus_and_label() {
        let mut scene = Scene::new(hex(0, 0.0));
        let state = ControlState { hovered: true, pressed: true, focused: true, disabled: false };
        button(&mut scene, Rect::new(10.0, 10.0, 120.0, 40.0), "Save", &theme(), ButtonVariant::Filled, state, 1.0);
        assert!(scene.rects.len() >= 3);
        let text = scene.texts.last().unwrap();
        assert_eq!(text.text, "Save");
        assert_eq!(text.anchor, TextAnchor::Center);
        assert_eq!(text.family, FontFamily::Sans);
    }

    #[test]
    fn switch_and_slider_respond_to_progress() {
        let mut a = Scene::new(hex(0, 0.0));
        let mut b = Scene::new(hex(0, 0.0));
        switch(&mut a, Rect::new(0.0, 0.0, 52.0, 32.0), false, 0.0, &theme(), ControlState::default());
        switch(&mut b, Rect::new(0.0, 0.0, 52.0, 32.0), true, 1.0, &theme(), ControlState::default());
        assert_ne!(a.rects[0].fill, b.rects[0].fill);
        assert_ne!(a.rects.last().unwrap().x, b.rects.last().unwrap().x);
        let mut s = Scene::new(hex(0, 0.0));
        slider(&mut s, Rect::new(0.0, 0.0, 100.0, 44.0), 0.5, &theme(), ControlState::default());
        // active segment + inactive segment + vertical handle
        assert!(s.rects.len() >= 3);
        assert!(s.rects.iter().any(|r| r.h >= 16.0 && r.w > 20.0));
        assert!(s.rects.iter().any(|r| r.w <= 4.5 && r.h >= 35.0));
        let mut hot = Scene::new(hex(0, 0.0));
        slider(&mut hot, Rect::new(0.0, 0.0, 100.0, 44.0), 0.5, &theme(), ControlState { hovered: true, pressed: true, focused: true, disabled: false });
        assert!(hot.rects.len() > s.rects.len());
        let mut disabled = Scene::new(hex(0, 0.0));
        slider(&mut disabled, Rect::new(0.0, 0.0, 100.0, 44.0), 0.5, &theme(), ControlState { disabled: true, ..Default::default() });
        assert!(disabled.rects.iter().all(|r| r.fill[3] <= 0.38 + 1e-4));
    }

    #[test]
    fn elevation_draws_shadow_layers_and_distinct_tones() {
        let mut flat = Scene::new(hex(0, 0.0));
        let mut high = Scene::new(hex(0, 0.0));
        card_with_elevation(&mut flat, Rect::new(10.0, 10.0, 100.0, 80.0), &theme(), Elevation::Flat);
        card_with_elevation(&mut high, Rect::new(10.0, 10.0, 100.0, 80.0), &theme(), Elevation::High);
        assert!(high.rects.len() > flat.rects.len() + 3);
        assert_ne!(flat.rects.last().unwrap().fill, high.rects.last().unwrap().fill);
    }
    #[test]
    fn icon_widgets_center_on_controls_at_every_type_scale() {
        let theme = theme();
        for scale in [0.75_f32, 0.95, 1.15, 1.35] {
            let rect = Rect::new(10.0, 20.0, 160.0, 48.0);
            let mut button_scene = Scene::new(hex(0, 0.0));
            icon_button(
                &mut button_scene,
                rect,
                "wifi",
                &theme,
                ControlState::default(),
                scale,
            );
            let icon = button_scene.texts.last().unwrap();
            assert_eq!(icon.family, FontFamily::Icons);
            assert!(
                (icon.y + icon.size * 0.5 - rect.cy()).abs() < 1e-4,
                "icon_button off center at scale {scale}"
            );

            let mut chip_scene = Scene::new(hex(0, 0.0));
            chip(
                &mut chip_scene,
                rect,
                "Connected",
                Some("wifi"),
                false,
                &theme,
                ControlState::default(),
                scale,
            );
            let icon = chip_scene
                .texts
                .iter()
                .find(|item| item.family == FontFamily::Icons)
                .expect("chip leading icon");
            assert!(
                (icon.y + icon.size * 0.5 - rect.cy()).abs() < 1e-4,
                "chip icon off center at scale {scale}"
            );
            let label = chip_scene
                .texts
                .iter()
                .find(|item| item.family == FontFamily::Sans)
                .expect("chip label");
            assert!(
                (label.y + crate::render::line_height(label.size) * 0.5 - rect.cy()).abs() < 1e-4,
                "chip label off center at scale {scale}"
            );
        }
    }

}
