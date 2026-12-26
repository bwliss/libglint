// SPDX-License-Identifier: Apache-2.0
//! Ready-made Material 3 Expressive drawing helpers built on [`Scene`].
//!
//! These helpers are optional conveniences: every function only emits
//! primitives into a [`Scene`], so callers can mix them with custom drawing
//! or replace individual pieces without losing control of the renderer.

use crate::design::{
    lerp, SHAPE_L, SHAPE_XL, STATE_DISABLED, STATE_FOCUS, STATE_HOVER, STATE_PRESSED,
};
use crate::render::{icon_vcenter, text_vcenter, FontFamily, Rect, Rgba, Scene, TextAnchor};
pub use crate::slide::{SlideAxis, SlideView};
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
    /// No raised shadow.
    Flat,
    /// Low raised shadow.
    Low,
    /// Medium raised shadow.
    Medium,
    /// High raised shadow.
    High,
}

impl Elevation {
    /// Returns the surface color for this elevation and theme.
    pub const fn surface_role(self, theme: &ThemePalette) -> Rgb {
        match self {
            Self::Flat => theme.surface_container_low,
            Self::Low => theme.surface_container,
            Self::Medium => theme.surface_container_high,
            Self::High => theme.surface_container_highest,
        }
    }

    const fn layers(self) -> &'static [(f32, f32, f32)] {
        // (vertical offset, Gaussian sigma, alpha), widest layer first:
        // a diffuse ambient term plus a tighter key term, as in Material
        // elevation shadows. These feed analytic Gaussian falloff in the
        // rect shader (`Scene::soft_shadow_round_rect`), so coverage is
        // continuous — the previous solid expanded-rect layers each left
        // one hard alpha step (10-19 output LSB on mid/light grounds).
        // Composite alpha just outside the surface,
        // `1 - (1-a1)(1-a2)`, matches the old stacked layers at Low
        // (0.31) and stays close at Medium/High (0.38 / 0.42 vs the old
        // 0.45 / 0.61): slightly lighter, but with a continuous tail
        // reaching roughly dy + 3.5*sigma instead of a cut-off edge.
        match self {
            Self::Flat => &[],
            Self::Low => &[(3.0, 6.0, 0.14), (2.0, 2.5, 0.20)],
            Self::Medium => &[(6.0, 11.0, 0.18), (2.0, 3.5, 0.24)],
            Self::High => &[(10.0, 17.0, 0.22), (3.0, 5.0, 0.26)],
        }
    }
}

/// Draws a soft layered drop shadow for `rect` at the chosen elevation.
/// Call before drawing the surface itself so the shadow stays underneath.
///
/// Each layer is one analytic Gaussian-blurred silhouette of `rect`
/// shifted down by the layer offset (see [`Scene::soft_shadow_round_rect`]),
/// not a solid expanded rect, so the composited profile is continuous at
/// every size and background.
pub fn shadow(
    scene: &mut Scene,
    rect: Rect,
    radius: f32,
    elevation: Elevation,
    theme: &ThemePalette,
) {
    for &(dy, sigma, alpha) in elevation.layers() {
        scene.soft_shadow_round_rect(
            rect.x,
            rect.y + dy,
            rect.w,
            rect.h,
            radius,
            sigma,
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
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        SHAPE_XL,
        1.0,
        rgba(fill, 0.0),
        rgba(theme.outline_variant, outline_alpha),
    );
}

/// Interactive visual state of a component.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ControlState {
    /// Whether the pointer is over the item.
    pub hovered: bool,
    /// Whether the item is pressed.
    pub pressed: bool,
    /// Whether the item has keyboard focus.
    pub focused: bool,
    /// Whether the item is disabled.
    pub disabled: bool,
}

/// Material button emphasis levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Filled background and foreground treatment.
    Filled,
    /// Container color treatment.
    Tonal,
    /// Bordered treatment.
    Outlined,
    /// Text-only treatment.
    Text,
}

fn role_size(role: TypeRole, type_scale: f32) -> f32 {
    role.authored_px()
        * if type_scale.is_finite() && type_scale > 0.0 {
            type_scale
        } else {
            0.9
        }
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

/// Corner radius of a button morphing on press: squarer than `rest`
/// by a fraction that grows with the button's smaller side, so a
/// small pill keeps a gentle morph while a large button's corners
/// visibly square up. `press` is the `0..=1` spring/tween progress
/// (clamped here, so spring overshoot cannot squish past the target).
#[must_use]
pub fn press_corner_radius(rest_radius: f32, min_side: f32, press: f32) -> f32 {
    let rest = rest_radius.max(0.0);
    let t = ((min_side - 24.0) / 32.0).clamp(0.0, 1.0);
    let pressed = rest * (0.55 + (0.40 - 0.55) * t);
    (rest + (pressed - rest) * press.clamp(0.0, 1.0)).clamp(0.0, rest)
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
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            1.5,
            rgba(theme.surface, 0.0),
            rgba(theme.outline, alpha),
        );
    } else if variant != ButtonVariant::Text {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            rgba(container, alpha),
        );
    }
    let layer = state_alpha(state);
    if layer > 0.0 {
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, rgba(content, layer));
    }
    if state.focused {
        scene.outlined_round_rect(
            rect.x - 2.0,
            rect.y - 2.0,
            rect.w + 4.0,
            rect.h + 4.0,
            radius + 2.0,
            2.0,
            rgba(theme.primary, 0.0),
            rgba(theme.primary, STATE_FOCUS * 2.5),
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

/// Draws a Material 3 Expressive destructive pill button: solid `theme.error`
/// fill with high-contrast dark `theme.on_error` label (and optional leading
/// Material icon), hover state layer, and subtle press scale.
pub fn destructive_button(
    scene: &mut Scene,
    rect: Rect,
    icon: Option<&str>,
    label: &str,
    theme: &ThemePalette,
    state: ControlState,
    type_scale: f32,
) {
    let alpha = if state.disabled { STATE_DISABLED } else { 1.0 };
    let draw = if state.pressed && !state.disabled {
        menu_scaled_rect(rect, (rect.cx(), rect.cy()), 0.95)
    } else {
        rect
    };
    let radius = draw.h * 0.5;
    scene.round_rect(
        draw.x,
        draw.y,
        draw.w,
        draw.h,
        radius,
        rgba(theme.error, alpha),
    );
    let layer = state_alpha(state);
    if layer > 0.0 && !state.disabled {
        scene.round_rect(
            draw.x,
            draw.y,
            draw.w,
            draw.h,
            radius,
            rgba(theme.on_error, layer),
        );
    }
    if state.focused {
        scene.outlined_round_rect(
            draw.x,
            draw.y,
            draw.w,
            draw.h,
            radius,
            2.0,
            rgba(theme.error, 0.0),
            rgba(theme.on_error, STATE_FOCUS * 2.5),
        );
    }
    let text_size = role_size(TypeRole::LabelLarge, type_scale);
    let text_w = label.chars().count() as f32 * text_size * 0.54;
    let content = rgba(theme.on_error, alpha);
    if let Some(glyph) = icon {
        let icon_size = (text_size * 1.25).min(draw.h * 0.58);
        let gap = (draw.h * 0.16).max(4.0);
        let group_w = icon_size + gap + text_w;
        let start_x = draw.cx() - group_w * 0.5;
        scene.text_anchored(
            start_x + icon_size * 0.5,
            icon_vcenter(draw.cy(), icon_size),
            glyph,
            icon_size,
            500,
            content,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.text(
            start_x + icon_size + gap,
            text_vcenter(draw.cy(), text_size),
            label,
            text_size,
            600,
            content,
            FontFamily::Sans,
        );
    } else {
        scene.text_anchored(
            draw.cx(),
            text_vcenter(draw.cy(), text_size),
            label,
            text_size,
            600,
            content,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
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
            rect.cx(),
            rect.cy(),
            rect.w.min(rect.h) * 0.5,
            rgba(theme.on_surface_variant, layer.max(STATE_HOVER * 0.6)),
        );
    }
    if state.focused {
        scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            rect.w.min(rect.h) * 0.5,
            2.0,
            rgba(theme.primary, 0.0),
            rgba(theme.primary, STATE_FOCUS * 2.5),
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
        (
            theme.secondary_container,
            theme.on_secondary_container,
            None,
        )
    } else {
        (
            theme.surface,
            theme.on_surface_variant,
            Some(theme.outline_variant),
        )
    };
    match border {
        Some(border) => scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            1.0,
            rgba(container, 0.35 * alpha),
            rgba(border, alpha),
        ),
        None => scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            rgba(container, alpha),
        ),
    };
    let layer = state_alpha(state);
    if layer > 0.0 {
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, rgba(content, layer));
    }
    if state.focused {
        scene.outlined_round_rect(
            rect.x - 2.0,
            rect.y - 2.0,
            rect.w + 4.0,
            rect.h + 4.0,
            radius + 2.0,
            2.0,
            rgba(theme.primary, 0.0),
            rgba(theme.primary, STATE_FOCUS * 2.5),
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
    card_with_elevation(
        scene,
        rect,
        theme,
        if elevated {
            Elevation::Medium
        } else {
            Elevation::Low
        },
    );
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
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        2.0,
        rgba(track_color, alpha),
        rgba(outline, alpha),
    );
    let thumb = rect.h - 8.0;
    let start = rect.x + 4.0;
    let end = rect.x + rect.w - thumb - 4.0;
    let cx = lerp(start + thumb * 0.5, end + thumb * 0.5, p);
    let thumb_color = crate::design::lerp_rgb(theme.outline, theme.on_primary, p);
    if state.hovered {
        scene.circle(
            cx,
            rect.cy(),
            thumb * 0.5 + 6.0,
            rgba(theme.on_surface, STATE_HOVER),
        );
    }
    if state.focused {
        scene.circle(
            cx,
            rect.cy(),
            thumb * 0.5 + 4.0,
            rgba(theme.primary, STATE_FOCUS),
        );
    }
    scene.circle(cx, rect.cy(), thumb * 0.5, rgba(thumb_color, alpha));
    let _ = on;
}

/// Draws a compact filled/tonal pill button with optional leading icon.
/// Used for tonal action buttons where colors are supplied explicitly
/// (including danger and disabled alpha variants).
#[allow(clippy::too_many_arguments)]
pub fn label_button(
    scene: &mut Scene,
    rect: Rect,
    glyph: Option<&str>,
    label: &str,
    fill: Rgba,
    ink: Rgba,
    font_size: f32,
    font_weight: u16,
    icon_size: f32,
    text_alpha_scale: f32,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.h * 0.5, fill);
    let size = font_size;
    let text_w = crate::desktop_widgets::text_width(label, size, font_weight);
    let icon_gap = if label.is_empty() { 0.0 } else { 6.0 };
    let icon_w = if glyph.is_some() {
        icon_size + icon_gap
    } else {
        0.0
    };
    let total = icon_w + text_w;
    let start = rect.cx() - total * 0.5;
    if let Some(glyph) = glyph {
        scene.text_anchored(
            start + icon_size * 0.5,
            icon_vcenter(rect.cy(), icon_size),
            glyph,
            icon_size,
            400,
            ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
    let ink = [
        ink[0],
        ink[1],
        ink[2],
        ink[3] * text_alpha_scale.clamp(0.0, 1.0),
    ];
    scene.text(
        start + icon_w,
        text_vcenter(rect.cy(), size),
        label,
        size,
        font_weight,
        ink,
        FontFamily::Sans,
    );
}

/// Draws a round icon toggle button (filled when checked, neutral otherwise).
#[allow(clippy::too_many_arguments)]
pub fn icon_tile_button(
    scene: &mut Scene,
    rect: Rect,
    glyph: &str,
    checked: bool,
    alpha: f32,
    checked_fill: Rgba,
    idle_fill: Rgba,
    checked_ink: Rgba,
    idle_ink: Rgba,
    icon_size: f32,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let fill = if checked { checked_fill } else { idle_fill };
    let ink = if checked { checked_ink } else { idle_ink };
    scene.circle(
        rect.cx(),
        rect.cy(),
        rect.w.min(rect.h) * 0.5,
        [fill[0], fill[1], fill[2], fill[3] * a],
    );
    scene.text_anchored(
        rect.cx(),
        icon_vcenter(rect.cy(), icon_size),
        glyph,
        icon_size,
        400,
        [ink[0], ink[1], ink[2], ink[3] * a],
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if checked {
        scene.icon_fill(1.0);
    }
}

/// Additional visual options for [`switch_styled`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchStyle {
    /// Overall opacity multiplier (`0..=1`), used by fading panels/sheets.
    pub alpha: f32,
    /// Whether the switch is disabled.
    pub disabled: bool,
    /// Thumb diameter multiplier on the on-state (`1.0` = plain Material).
    pub on_thumb_scale: f32,
}

impl Default for SwitchStyle {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            disabled: false,
            on_thumb_scale: 1.0,
        }
    }
}

/// Draws a switch with optional alpha, disabled state and on-thumb morph.
///
/// Unlike [`switch`], this variant lets shells preserve Lucid's slightly
/// larger on-state thumb and fade a switch with its parent sheet.
#[allow(clippy::too_many_arguments)]
pub fn switch_styled(
    scene: &mut Scene,
    rect: Rect,
    on: bool,
    progress: f32,
    theme: &ThemePalette,
    state: ControlState,
    style: &SwitchStyle,
) {
    let alpha = if style.disabled { STATE_DISABLED } else { 1.0 } * style.alpha.clamp(0.0, 1.0);
    if alpha <= 0.001 || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let p = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        f32::from(on)
    };
    let track_color = crate::design::lerp_rgb(theme.surface_container_highest, theme.primary, p);
    let outline = crate::design::lerp_rgb(theme.outline, theme.primary, p);
    let radius = rect.h * 0.5;
    let border_w = 2.0 * (1.0 - p);
    if border_w > 0.01 {
        scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            border_w,
            rgba(track_color, alpha),
            rgba(outline, alpha),
        );
    } else {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            rgba(track_color, alpha),
        );
    }
    let base_thumb = rect.h - 8.0;
    let thumb = base_thumb * (1.0 + (style.on_thumb_scale - 1.0) * p);
    let start = rect.x + 4.0;
    let end = rect.x + rect.w - base_thumb - 4.0;
    let cx = lerp(start + base_thumb * 0.5, end + base_thumb * 0.5, p);
    let thumb_color = crate::design::lerp_rgb(theme.outline, theme.on_primary, p);
    if state.hovered {
        scene.circle(
            cx,
            rect.cy(),
            thumb * 0.5 + 6.0,
            rgba(theme.on_surface, STATE_HOVER * alpha),
        );
    }
    if state.focused {
        scene.circle(
            cx,
            rect.cy(),
            thumb * 0.5 + 4.0,
            rgba(theme.primary, STATE_FOCUS * alpha),
        );
    }
    scene.circle(cx, rect.cy(), thumb * 0.5, rgba(thumb_color, alpha));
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
    let f = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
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

    let active_color = if enabled {
        theme.primary
    } else {
        theme.on_surface
    };
    let inactive_color = if enabled {
        theme.secondary_container
    } else {
        theme.on_surface
    };
    let handle_color = if enabled {
        theme.primary
    } else {
        theme.on_surface
    };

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
        let stop_color = if stop_covered {
            theme.on_primary
        } else {
            theme.on_secondary_container
        };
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
            rgba(
                theme.primary,
                if state.pressed {
                    STATE_PRESSED
                } else {
                    STATE_HOVER * 0.8
                },
            ),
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

/// Lucid tray-slot hover opacity (`Theme.stateHover + 0.02`).
pub const STATE_TRAY_HOVER: f32 = STATE_HOVER + 0.02;
/// Lucid tray-slot open-menu opacity (`Theme.stateHover + 0.06`).
pub const STATE_TRAY_OPEN: f32 = STATE_HOVER + 0.06;
/// Lucid tray-slot pressed opacity (`Theme.statePressed + 0.04`).
pub const STATE_TRAY_PRESSED: f32 = STATE_PRESSED + 0.04;

/// Standard interactive state-layer opacity matching Material 3 tokens.
pub fn state_layer_opacity(hovered: bool, pressed: bool) -> f32 {
    if pressed {
        STATE_PRESSED
    } else if hovered {
        STATE_HOVER
    } else {
        0.0
    }
}

/// Slot state-layer opacity matching Lucid `TraySlot.qml` (pressed, open, hover).
pub fn slot_state_layer_opacity(hovered: bool, pressed: bool, open: bool) -> f32 {
    if pressed {
        STATE_TRAY_PRESSED
    } else if open {
        STATE_TRAY_OPEN
    } else if hovered {
        STATE_TRAY_HOVER
    } else {
        0.0
    }
}

/// Applies the standard M3 hover/pressed opacity to `tint`.
pub fn state_layer_color(tint: Rgba, hovered: bool, pressed: bool) -> Rgba {
    let alpha = state_layer_opacity(hovered, pressed);
    [tint[0], tint[1], tint[2], (tint[3] * alpha).clamp(0.0, 1.0)]
}

/// Draws a rounded state-layer wash when `opacity` is visible.
pub fn state_layer(scene: &mut Scene, rect: Rect, radii: [f32; 4], tint: Rgba, opacity: f32) {
    let alpha = (tint[3] * opacity).clamp(0.0, 1.0);
    if alpha <= 0.0005 || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    scene.round_rect_radii(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radii,
        [tint[0], tint[1], tint[2], alpha],
    );
}

/// Anchor placement relative to a tooltip trigger.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TooltipAnchor {
    /// Place the tooltip centered above `bottom_y`.
    Above {
        /// Horizontal center of the trigger.
        center_x: f32,
        /// Top edge to stay above (gap is subtracted by the caller).
        bottom_y: f32,
    },
    /// Place the tooltip centered below `top_y`.
    Below {
        /// Horizontal center of the trigger.
        center_x: f32,
        /// Bottom edge to stay below (gap is added by the caller).
        top_y: f32,
    },
}

/// Visual styling for [`tooltip`], matching Lucid's `DockTooltip.qml`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipStyle {
    /// Corner radius in logical pixels.
    pub radius: f32,
    /// Horizontal padding inside the tooltip card.
    pub pad_x: f32,
    /// Vertical padding inside the tooltip card.
    pub pad_y: f32,
    /// Label font size in logical pixels.
    pub label_size: f32,
    /// Optional detail line font size in logical pixels.
    pub detail_size: f32,
    /// Vertical spacing between label and detail lines.
    pub line_gap: f32,
    /// Maximum text width before ellipsizing.
    pub max_width: f32,
    /// Subtle hairline border opacity (black outline).
    pub border_alpha: f32,
    /// Overall tooltip opacity (`0..=1`).
    pub alpha: f32,
    /// Entrance/exit scale (`1.0` at rest; Lucid enters from 0.75).
    /// Shrinks the whole card — metrics and text — around the edge
    /// attached to the anchor (bottom for `Above`, top for `Below`).
    pub scale: f32,
    /// Downward offset in logical pixels applied on top of the rest
    /// position (entrance starts shifted down, settles to `0.0`).
    pub y_offset: f32,
}

impl TooltipStyle {
    /// Returns Lucid-matched tooltip metrics scaled by `dpi_scale` and `font_scale`.
    pub fn lucid(dpi_scale: f32, font_scale: f32) -> Self {
        let s = if dpi_scale.is_finite() && dpi_scale > 0.0 {
            dpi_scale
        } else {
            1.0
        };
        let fs = if font_scale.is_finite() && font_scale > 0.0 {
            font_scale
        } else {
            1.0
        };
        Self {
            radius: (8.0 * s).max(4.0),
            pad_x: 10.0 * s,
            pad_y: 6.0 * s,
            label_size: (12.0 * fs).max(9.0),
            detail_size: (10.0 * fs).max(8.0),
            line_gap: 1.0 * s,
            max_width: 300.0 * s,
            border_alpha: 0.15,
            alpha: 1.0,
            scale: 1.0,
            y_offset: 0.0,
        }
    }
}

impl Default for TooltipStyle {
    fn default() -> Self {
        Self::lucid(1.0, 1.0)
    }
}

/// Draws a Lucid-style tooltip card clamped inside `bounds`, returning its rect.
pub fn tooltip(
    scene: &mut Scene,
    bounds: Rect,
    anchor: TooltipAnchor,
    label: &str,
    detail: Option<&str>,
    theme: &ThemePalette,
    style: TooltipStyle,
) -> Option<Rect> {
    let label = label.trim();
    if label.is_empty() || style.alpha <= 0.001 || bounds.w <= 0.0 || bounds.h <= 0.0 {
        return None;
    }
    let detail = detail.map(str::trim).filter(|s| !s.is_empty());
    // Entrance/exit scale shrinks metrics and text together (Lucid
    // scales the whole item). Non-finite or non-positive collapses
    // to nothing visible rather than a NaN rect.
    let scale = if style.scale.is_finite() && style.scale > 0.0 {
        style.scale.clamp(0.05, 2.0)
    } else {
        1.0
    };
    let pad_x = style.pad_x * scale;
    let pad_y = style.pad_y * scale;
    let label_size = (style.label_size * scale).max(1.0);
    let detail_size = (style.detail_size * scale).max(1.0);
    let max_text_w = style
        .max_width
        .min((bounds.w - pad_x * 2.0 - 8.0).max(24.0))
        .max(24.0);
    let fitted_label = crate::desktop_widgets::fit_text(label, label_size, 520, max_text_w);
    let label_w = crate::desktop_widgets::text_width(&fitted_label, label_size, 520);
    let fitted_detail =
        detail.map(|d| crate::desktop_widgets::fit_text(d, detail_size, 420, max_text_w));
    let detail_w = fitted_detail.as_deref().map_or(0.0, |d| {
        crate::desktop_widgets::text_width(d, detail_size, 420)
    });
    let line_gap = if fitted_detail.is_some() {
        style.line_gap * scale
    } else {
        0.0
    };
    let label_h = label_size * 1.22;
    let detail_h = if fitted_detail.is_some() {
        detail_size * 1.22
    } else {
        0.0
    };
    let w = (label_w.max(detail_w) + pad_x * 2.0).min(bounds.w);
    let h = (pad_y * 2.0 + label_h + line_gap + detail_h).min(bounds.h);
    let (center_x, raw_y) = match anchor {
        TooltipAnchor::Above { center_x, bottom_y } => (center_x, bottom_y - h),
        TooltipAnchor::Below { center_x, top_y } => (center_x, top_y),
    };
    let pad_edge = 4.0_f32.min((bounds.w - w).max(0.0) * 0.5);
    let x = (center_x - w * 0.5).clamp(
        bounds.x + pad_edge,
        (bounds.right() - w - pad_edge).max(bounds.x),
    );
    let y_offset = if style.y_offset.is_finite() {
        style.y_offset
    } else {
        0.0
    };
    let y = (raw_y + y_offset).clamp(bounds.y, (bounds.bottom() - h).max(bounds.y));
    let rect = Rect::new(x, y, w, h);
    let alpha = style.alpha.clamp(0.0, 1.0);
    let radius = (style.radius * scale).min(h * 0.5).max(0.0);
    // Background: palette colour nearest Lucid's anchor brown (never
    // the hardcoded tone); outline: very thin black at 15%.
    let bg = theme.tooltip_anchor_color();
    let luma = |c: [u8; 3]| (0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32) / 255.0;
    let bg_luma = luma(bg);
    // In light themes `tooltip_anchor_color()` can pick a dark/mid role close
    // to `on_surface_variant`, making detail text (e.g. "1 window") disappear.
    let label_rgb = if (bg_luma - luma(theme.on_surface)).abs() >= 0.35 {
        theme.on_surface
    } else if bg_luma < 0.5 {
        [245, 243, 240]
    } else {
        [24, 24, 28]
    };
    let detail_rgb = if (bg_luma - luma(theme.on_surface_variant)).abs() >= 0.28 {
        theme.on_surface_variant
    } else if bg_luma < 0.5 {
        [212, 208, 204]
    } else {
        [68, 68, 76]
    };
    scene.outlined_round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        1.0,
        rgba(bg, alpha),
        rgba([0, 0, 0], style.border_alpha.min(1.0).max(0.0) * alpha),
    );
    scene.text_anchored(
        rect.cx(),
        rect.y + pad_y,
        fitted_label,
        label_size,
        520,
        rgba(label_rgb, alpha),
        FontFamily::Sans,
        TextAnchor::Center,
    );
    if let Some(detail_text) = fitted_detail {
        scene.text_anchored(
            rect.cx(),
            rect.y + pad_y + label_h + line_gap,
            detail_text,
            detail_size,
            420,
            rgba(detail_rgb, alpha),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
    Some(rect)
}

/// Per-frame tooltip motion values produced by [`TooltipTracker`]:
/// feed straight into [`TooltipStyle`] (`alpha`, `scale`, `y_offset`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipMotion {
    /// Opacity from `0.0` (transparent) to `1.0` (opaque).
    pub alpha: f32,
    /// Scale factor.
    pub scale: f32,
    /// Vertical offset in logical pixels.
    pub y_offset: f32,
    /// True while entering or exiting (caller should keep repainting).
    pub animating: bool,
}

struct TooltipAnim {
    label: String,
    detail: Option<String>,
    shown_at: std::time::Instant,
    closing_at: Option<std::time::Instant>,
}

/// Enter/exit animation state for [`tooltip`], mirroring Lucid's
/// `DockTooltip.qml`: appear at 0% opacity, shifted down, 75% scale
/// → rest (opacity/y OutCubic, scale on the emphasized-decel bezier
/// `[0.05, 0.7, 0.1, 1]` — no overshoot); disappear is the exact
/// reverse. Hold one tracker per tooltip surface and call
/// [`TooltipTracker::update`] every frame with the current hover
/// target; paint the label/detail from [`TooltipTracker::current`]
/// so the exit keeps rendering the last target.
#[derive(Default)]
pub struct TooltipTracker {
    anim: Option<TooltipAnim>,
}

impl TooltipTracker {
    /// Creates a new tooltip tracker.
    pub fn new() -> Self {
        Self::default()
    }

    /// The label/detail currently on screen (last target while exiting).
    pub fn current(&self) -> Option<(&str, Option<&str>)> {
        self.anim
            .as_ref()
            .map(|a| (a.label.as_str(), a.detail.as_deref()))
    }

    /// Whether a frame is in flight at `now` (pure query, no mutation).
    pub fn is_animating_at(&self, now: std::time::Instant, enter_ms: f32, exit_ms: f32) -> bool {
        let Some(anim) = &self.anim else {
            return false;
        };
        if let Some(closed) = anim.closing_at {
            return now.saturating_duration_since(closed).as_secs_f32() * 1000.0 < exit_ms.max(1.0);
        }
        now.saturating_duration_since(anim.shown_at).as_secs_f32() * 1000.0 < enter_ms.max(1.0)
    }

    /// Advance toward `target` (`None` = pointer left). Returns the
    /// motion to paint this frame, or `None` when no tooltip shows.
    /// `shift_px` is the downward entrance offset in logical px.
    pub fn update(
        &mut self,
        target: Option<(&str, Option<&str>)>,
        now: std::time::Instant,
        enter_ms: f32,
        exit_ms: f32,
        shift_px: f32,
    ) -> Option<TooltipMotion> {
        let enter_ms = if enter_ms.is_finite() && enter_ms > 0.0 {
            enter_ms
        } else {
            180.0
        };
        let exit_ms = if exit_ms.is_finite() && exit_ms > 0.0 {
            exit_ms
        } else {
            120.0
        };
        let shift = if shift_px.is_finite() { shift_px } else { 0.0 };
        match target {
            Some((label, detail)) => {
                let stale = self
                    .anim
                    .as_ref()
                    .is_none_or(|a| a.label != label || a.detail.as_deref() != detail);
                if stale {
                    self.anim = Some(TooltipAnim {
                        label: label.to_owned(),
                        detail: detail.map(str::to_owned),
                        shown_at: now,
                        closing_at: None,
                    });
                } else if let Some(anim) = &mut self.anim {
                    if let Some(closed) = anim.closing_at.take() {
                        // Re-hover mid-exit: continue from the current
                        // (reversed) position instead of snapping back.
                        let q = (now.saturating_duration_since(closed).as_secs_f32() * 1000.0
                            / exit_ms)
                            .clamp(0.0, 1.0);
                        let back = (1.0 - q) * enter_ms / 1000.0;
                        anim.shown_at = now
                            .checked_sub(std::time::Duration::from_secs_f32(back))
                            .unwrap_or(now);
                    }
                }
                let anim = self.anim.as_ref().expect("just set");
                let t = (now.saturating_duration_since(anim.shown_at).as_secs_f32() * 1000.0
                    / enter_ms)
                    .clamp(0.0, 1.0);
                Some(Self::enter_motion(t, shift, t < 1.0))
            }
            None => {
                let anim = self.anim.as_mut()?;
                if anim.closing_at.is_none() {
                    anim.closing_at = Some(now);
                }
                let closed = anim.closing_at.expect("just set");
                let q = (now.saturating_duration_since(closed).as_secs_f32() * 1000.0 / exit_ms)
                    .clamp(0.0, 1.0);
                if q >= 1.0 {
                    self.anim = None;
                    return None;
                }
                // Exact reverse of the entrance.
                Some(Self::enter_motion(1.0 - q, shift, true))
            }
        }
    }

    fn enter_motion(t: f32, shift_px: f32, animating: bool) -> TooltipMotion {
        let alpha = crate::motion::out_cubic(t);
        let decel = crate::motion::cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0);
        TooltipMotion {
            alpha,
            scale: 0.75 + 0.25 * decel,
            y_offset: shift_px * (1.0 - alpha),
            animating,
        }
    }
}

/// Full blink cycle duration for editable text carets (matches GTK's 1000 ms).
pub const CARET_BLINK_PERIOD_SECS: f32 = 1.0;

/// Returns whether a blinking caret is visible at `elapsed_secs` since focus or last edit.
pub fn caret_blink_visible(elapsed_secs: f32) -> bool {
    if !elapsed_secs.is_finite() || elapsed_secs < 0.0 {
        return true;
    }
    elapsed_secs.rem_euclid(CARET_BLINK_PERIOD_SECS) < CARET_BLINK_PERIOD_SECS * 0.5
}

/// Shared caret-blink tracker for every editable field.
///
/// The epoch is reset on focus gain and on every handled edit, so the
/// caret is always solid right after interacting and its phase is a
/// pure function of the current time — it cannot drift out of sync
/// with edits the way ad-hoc per-surface `*_blink_at` timestamps did
/// (missed resets left the caret stuck invisible, stale epochs made
/// it jump). [`Self::visible_at`] is always correct for `now_ms`
/// whether or not [`Self::tick`] ran; `tick` only reports phase flips
/// so callers know when to repaint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaretBlink {
    epoch_ms: u64,
    visible: bool,
}

impl CaretBlink {
    /// A tracker whose caret is currently visible (epoch 0).
    pub fn new() -> Self {
        Self {
            epoch_ms: 0,
            visible: true,
        }
    }

    /// Restarts the blink cycle visible at `now_ms` (focus gain / edit).
    pub fn reset(&mut self, now_ms: u64) {
        self.epoch_ms = now_ms;
        self.visible = true;
    }

    /// Whether the caret is visible at `now_ms` (pure; always in track).
    pub fn visible_at(&self, now_ms: u64) -> bool {
        caret_blink_visible(now_ms.saturating_sub(self.epoch_ms) as f32 / 1000.0)
    }

    /// Cached visibility from the last [`Self::tick`] (or reset).
    pub fn visible(&self) -> bool {
        self.visible
    }

    /// Epoch of the current blink cycle (last reset time, ms).
    pub fn epoch_ms(&self) -> u64 {
        self.epoch_ms
    }

    /// Notices the phase at `now_ms`; true when visibility flipped
    /// since the last tick/reset (caller should repaint).
    pub fn tick(&mut self, now_ms: u64) -> bool {
        let visible = self.visible_at(now_ms);
        let changed = visible != self.visible;
        self.visible = visible;
        changed
    }
}

/// Draws a rounded vertical text caret centered at `center_y` when `visible`.
pub fn text_caret(
    scene: &mut Scene,
    x: f32,
    center_y: f32,
    height: f32,
    width: f32,
    color: Rgba,
    visible: bool,
) {
    if !visible || height <= 0.0 || width <= 0.0 || color[3] <= 0.0005 {
        return;
    }
    scene.round_rect(
        x,
        center_y - height * 0.5,
        width,
        height,
        width * 0.5,
        color,
    );
}

/// Computed track and thumb rectangles for a vertical scrollbar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarMetrics {
    /// Full clickable track area.
    pub track: Rect,
    /// Current draggable thumb area.
    pub thumb: Rect,
}

/// Computes scrollbar geometry when `content_h` exceeds `viewport_h`.
pub fn scrollbar_metrics(
    track: Rect,
    viewport_h: f32,
    content_h: f32,
    scroll: f32,
    min_thumb_h: f32,
) -> Option<ScrollbarMetrics> {
    if track.w <= 0.0 || track.h <= 0.0 || viewport_h <= 0.0 || content_h <= viewport_h + 0.5 {
        return None;
    }
    let max_scroll = (content_h - viewport_h).max(0.0);
    let frac = if max_scroll > 0.0 {
        (scroll / max_scroll).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let thumb_h = (track.h * (viewport_h / content_h)).clamp(min_thumb_h.min(track.h), track.h);
    let travel = (track.h - thumb_h).max(0.0);
    Some(ScrollbarMetrics {
        track,
        thumb: Rect::new(track.x, track.y + frac * travel, track.w, thumb_h),
    })
}

/// Maps a pointer `y` on the scrollbar track to a clamped scroll offset.
pub fn scrollbar_offset_at(metrics: ScrollbarMetrics, y: f32, max_scroll: f32) -> f32 {
    if max_scroll <= 0.0 || metrics.track.h <= 0.0 {
        return 0.0;
    }
    let travel = (metrics.track.h - metrics.thumb.h).max(0.0);
    if travel <= 0.0 {
        return 0.0;
    }
    let frac = ((y - metrics.track.y - metrics.thumb.h * 0.5) / travel).clamp(0.0, 1.0);
    frac * max_scroll
}

/// Computes horizontal scrollbar geometry when `content_w` exceeds
/// `viewport_w` (the thumb travels along `track`'s width).
pub fn scrollbar_metrics_h(
    track: Rect,
    viewport_w: f32,
    content_w: f32,
    scroll: f32,
    min_thumb_w: f32,
) -> Option<ScrollbarMetrics> {
    if track.w <= 0.0 || track.h <= 0.0 || viewport_w <= 0.0 || content_w <= viewport_w + 0.5 {
        return None;
    }
    let max_scroll = (content_w - viewport_w).max(0.0);
    let frac = if max_scroll > 0.0 {
        (scroll / max_scroll).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let thumb_w = (track.w * (viewport_w / content_w)).clamp(min_thumb_w.min(track.w), track.w);
    let travel = (track.w - thumb_w).max(0.0);
    Some(ScrollbarMetrics {
        track,
        thumb: Rect::new(track.x + frac * travel, track.y, thumb_w, track.h),
    })
}

/// Maps a pointer `x` on a horizontal scrollbar track to a clamped
/// scroll offset.
pub fn scrollbar_offset_at_h(metrics: ScrollbarMetrics, x: f32, max_scroll: f32) -> f32 {
    if max_scroll <= 0.0 || metrics.track.w <= 0.0 {
        return 0.0;
    }
    let travel = (metrics.track.w - metrics.thumb.w).max(0.0);
    if travel <= 0.0 {
        return 0.0;
    }
    let frac = ((x - metrics.track.x - metrics.thumb.w * 0.5) / travel).clamp(0.0, 1.0);
    frac * max_scroll
}

/// Per-channel linear interpolation between two straight-alpha colors.
pub fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// Animated hover/press drivers for one scrollbar (Lucid `Settings.qml`
/// `Behavior on implicitWidth`/`color`, durQuick). Drive with
/// [`ScrollbarMotion::sync`] each frame from the pointer state, advance
/// with [`ScrollbarMotion::advance`], and paint with [`scrollbar_animated`]
/// using [`ScrollbarMotion::progress`]. At rest `progress()` is `(0, 0)`,
/// which reproduces the static [`scrollbar`] look exactly.
#[derive(Clone, Copy, Debug)]
pub struct ScrollbarMotion {
    /// Hover animation state.
    pub hover: crate::motion::Spring,
    /// Press animation state.
    pub press: crate::motion::Spring,
}

impl Default for ScrollbarMotion {
    fn default() -> Self {
        Self::new()
    }
}

impl ScrollbarMotion {
    /// Creates a new scrollbar motion.
    pub fn new() -> Self {
        Self {
            hover: crate::motion::Spring::effects(
                0.0,
                crate::motion::MotionScheme::Expressive,
                crate::motion::MotionRole::FastEffects,
            ),
            press: crate::motion::Spring::effects(
                0.0,
                crate::motion::MotionScheme::Expressive,
                crate::motion::MotionRole::FastEffects,
            ),
        }
    }

    /// Retargets the hover/press springs (call once per frame).
    pub fn sync(&mut self, hovered: bool, pressed: bool) {
        self.hover
            .retarget(if hovered || pressed { 1.0 } else { 0.0 });
        self.press.retarget(if pressed { 1.0 } else { 0.0 });
    }

    /// `(hover, press)` progress in `0..=1` for [`scrollbar_animated`]
    /// (springs may only equal the targets at rest; mid-flight values are
    /// clamped).
    pub fn progress(&self) -> (f32, f32) {
        (
            self.hover.value.clamp(0.0, 1.0),
            self.press.value.clamp(0.0, 1.0),
        )
    }

    /// Advances the animation by the supplied time step.
    pub fn advance(&mut self, dt: f32) -> bool {
        let was = self.is_animating();
        if was {
            self.hover.step(dt);
            self.press.step(dt);
        }
        was || self.is_animating()
    }

    /// Returns whether animating.
    pub fn is_animating(&self) -> bool {
        !self.hover.is_settled() || !self.press.is_settled()
    }

    /// Moves the animated value directly to its target.
    pub fn snap(&mut self) {
        self.hover.snap();
        self.press.snap();
    }
}

/// Draws a scrollbar thumb with animated width and color: width sweeps
/// `idle_w -> active_w` with hover/press progress, color sweeps Lucid's
/// idle `alpha(text, 0.2)` -> hovered `alpha(text, 0.4)` -> pressed
/// `accent` (the theme primary — never the error role).
pub fn scrollbar_animated(
    scene: &mut Scene,
    metrics: ScrollbarMetrics,
    theme: &ThemePalette,
    hover_progress: f32,
    press_progress: f32,
    idle_w: f32,
    active_w: f32,
) {
    let hot = hover_progress
        .clamp(0.0, 1.0)
        .max(press_progress.clamp(0.0, 1.0));
    let w = lerp(idle_w, active_w, hot).min(metrics.track.w).max(1.0);
    let x = metrics.track.cx() - w * 0.5;
    let idle = rgba(theme.on_surface, 0.20);
    let hovered = rgba(theme.on_surface, 0.40);
    let pressed = rgba(theme.primary, 1.0);
    let color = lerp_rgba(
        lerp_rgba(idle, hovered, hover_progress),
        pressed,
        press_progress.clamp(0.0, 1.0),
    );
    scene.round_rect(x, metrics.thumb.y, w, metrics.thumb.h, w * 0.5, color);
}

/// Horizontal counterpart of [`scrollbar_animated`]: thickness sweeps
/// `idle_h -> active_h` centred on the thumb's horizontal band.
pub fn scrollbar_animated_h(
    scene: &mut Scene,
    metrics: ScrollbarMetrics,
    theme: &ThemePalette,
    hover_progress: f32,
    press_progress: f32,
    idle_h: f32,
    active_h: f32,
) {
    let hot = hover_progress
        .clamp(0.0, 1.0)
        .max(press_progress.clamp(0.0, 1.0));
    let h = lerp(idle_h, active_h, hot).min(metrics.track.h).max(1.0);
    let y = metrics.track.cy() - h * 0.5;
    let idle = rgba(theme.on_surface, 0.20);
    let hovered = rgba(theme.on_surface, 0.40);
    let pressed = rgba(theme.primary, 1.0);
    let color = lerp_rgba(
        lerp_rgba(idle, hovered, hover_progress),
        pressed,
        press_progress.clamp(0.0, 1.0),
    );
    scene.round_rect(metrics.thumb.x, y, metrics.thumb.w, h, h * 0.5, color);
}

/// Draws a Lucid-style slim vertical scrollbar thumb matching `Settings.qml`.
/// Static form of [`scrollbar_animated`]; prefer [`ScrollbarMotion`] +
/// `scrollbar_animated` where the caller can animate.
pub fn scrollbar(
    scene: &mut Scene,
    metrics: ScrollbarMetrics,
    theme: &ThemePalette,
    hovered: bool,
    pressed: bool,
    idle_w: f32,
    active_w: f32,
) {
    scrollbar_animated(
        scene,
        metrics,
        theme,
        if hovered || pressed { 1.0 } else { 0.0 },
        if pressed { 1.0 } else { 0.0 },
        idle_w,
        active_w,
    );
}

/// Cubic-bezier easing with control points `(x1, y1, x2, y2)` (implicit
/// endpoints 0 and 1), solved by bisection — the same curve shape QML's
/// `Easing.BezierSpline`/`Bezier` uses.
pub fn cubic_bezier_ease(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let axis = |u: f32, a: f32, b: f32| -> f32 {
        let v = 1.0 - u;
        3.0 * v * v * u * a + 3.0 * v * u * u * b + u * u * u
    };
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        if axis(mid, x1, x2) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    axis((lo + hi) * 0.5, y1, y2)
}

/// Lucid emphasized-deceleration curve (`Theme.easeEmphasizedDecel`).
pub fn emphasized_decel(t: f32) -> f32 {
    cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0)
}

/// Lucid standard curve (`Theme.curveStandard = [0.2, 0, 0, 1]`).
pub fn standard_ease(t: f32) -> f32 {
    cubic_bezier_ease(t, 0.2, 0.0, 0.0, 1.0)
}

/// Enter duration for context-menu cards (Lucid `durMedium`, 280 ms).
pub const MENU_ENTER_SECS: f32 = 0.28;
/// Opacity ramp within the menu enter (Lucid `durShort`, 180 ms).
pub const MENU_FADE_SECS: f32 = 0.18;
/// Resting scale an entering menu starts from (Lucid card `scale: 0.96`).
pub const MENU_ENTER_SCALE: f32 = 0.96;

/// Stateless elapsed-time menu enter: `(alpha, scale)` for a card opened
/// `elapsed_secs` ago, scaling about its anchor (top-left by default, as
/// in Lucid `LumenMenu`). Pass `reduced = true` for the settled card.
pub fn menu_enter_transform(elapsed_secs: f32, reduced_motion: bool) -> (f32, f32) {
    if reduced_motion || !elapsed_secs.is_finite() || elapsed_secs >= MENU_ENTER_SECS {
        return (1.0, 1.0);
    }
    let t = (elapsed_secs.max(0.0) / MENU_ENTER_SECS).clamp(0.0, 1.0);
    let scale_t = emphasized_decel(t);
    let alpha_t = (elapsed_secs.max(0.0) / MENU_FADE_SECS).clamp(0.0, 1.0);
    (alpha_t, lerp(MENU_ENTER_SCALE, 1.0, scale_t))
}

/// Scales `rect` about `origin` (absolute point) by `scale`, preserving
/// the anchor point — the menu-card transform at a given enter progress.
pub fn menu_scaled_rect(rect: Rect, origin: (f32, f32), scale: f32) -> Rect {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    Rect::new(
        origin.0 + (rect.x - origin.0) * s,
        origin.1 + (rect.y - origin.1) * s,
        rect.w * s,
        rect.h * s,
    )
}

/// Stateful menu-enter tween: `open()` on show, `advance(dt)` per frame,
/// then paint with [`menu_enter_transform`]/[`menu_scaled_rect`] via
/// [`MenuEnterTween::transform`]. Shared by settings text menus, tray and
/// dock menus, Files and widget menus so every context menu enters the
/// same way (adopters: drive `advance` from their existing motion tick and
/// keep repainting while [`MenuEnterTween::is_animating`]).
#[derive(Clone, Copy, Debug)]
pub struct MenuEnterTween {
    elapsed: f32,
    /// Multiplier on the authored durations (e.g. Lucid `motionScale`).
    pub scale: f32,
    /// Whether motion is reduced.
    pub reduced_motion: bool,
}

impl Default for MenuEnterTween {
    fn default() -> Self {
        Self::new()
    }
}

impl MenuEnterTween {
    /// Creates a new menu enter tween.
    pub fn new() -> Self {
        Self {
            elapsed: MENU_ENTER_SECS,
            scale: 1.0,
            reduced_motion: false,
        }
    }

    /// (Re)starts the enter animation.
    pub fn open(&mut self) {
        self.elapsed = 0.0;
    }

    /// Advances the animation by the supplied time step.
    pub fn advance(&mut self, dt: f32) -> bool {
        let was = self.is_animating();
        if was && dt.is_finite() && dt > 0.0 {
            self.elapsed += dt;
        }
        was || self.is_animating()
    }

    /// Returns whether animating.
    pub fn is_animating(&self) -> bool {
        !self.reduced_motion && self.elapsed < MENU_ENTER_SECS * self.duration_scale()
    }

    fn duration_scale(&self) -> f32 {
        if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }

    /// `(alpha, scale)` for the current elapsed time.
    pub fn transform(&self) -> (f32, f32) {
        if self.reduced_motion {
            return (1.0, 1.0);
        }
        menu_enter_transform(self.elapsed / self.duration_scale(), false)
    }

    /// Moves the animated value directly to its target.
    pub fn snap(&mut self) {
        self.elapsed = MENU_ENTER_SECS * self.duration_scale();
    }
}

/// Authored duration of a fold/unfold transition in seconds (Lucid
/// `durMedium`, 280 ms), multiplied by [`FoldTween::scale`].
pub const FOLD_SECS: f32 = 0.28;

/// Stateful fold/unfold tween shared by collapsible sections (Files sidebar
/// sections, the polkit card's Details rows). `progress` is the raw
/// openness in `0..=1`, moved linearly toward the current target so a
/// mid-flight reversal continues from the current position without a jump;
/// [`FoldTween::eased`] applies [`emphasized_decel`] for painting and
/// [`FoldTween::height`] scales a full height by that eased openness.
///
/// Callers set `scale` (motion scale) and `reduced_motion`, call
/// [`FoldTween::advance`] with the frame `dt` and keep repainting while it
/// returns `true`.
#[derive(Clone, Copy, Debug)]
pub struct FoldTween {
    progress: f32,
    target: f32,
    /// Multiplier on [`FOLD_SECS`] (e.g. Lucid `motionScale`). Values at or
    /// below zero snap.
    pub scale: f32,
    /// Snap open/closed immediately (reduced-motion preference).
    pub reduced_motion: bool,
}

impl Default for FoldTween {
    fn default() -> Self {
        Self::new(false)
    }
}

impl FoldTween {
    /// Creates a tween settled in the given state.
    pub fn new(open: bool) -> Self {
        let progress = if open { 1.0 } else { 0.0 };
        Self {
            progress,
            target: progress,
            scale: 1.0,
            reduced_motion: false,
        }
    }

    /// Sets the target state, preserving the current progress when
    /// reversing mid-flight. Snaps immediately when reduced motion is
    /// active (or the scale is non-positive).
    pub fn set_open(&mut self, open: bool) {
        self.target = if open { 1.0 } else { 0.0 };
        if self.snaps() {
            self.progress = self.target;
        }
    }

    /// Flips between open and closed, preserving progress mid-flight.
    pub fn toggle(&mut self) {
        self.set_open(!self.is_open());
    }

    /// Whether the current target is open (not whether it has finished
    /// opening; use `is_open() && !is_animating()` for fully revealed).
    pub fn is_open(&self) -> bool {
        self.target >= 0.5
    }

    /// Whether progress is still moving toward the target.
    pub fn is_animating(&self) -> bool {
        !self.snaps() && (self.target - self.progress).abs() > 1e-6
    }

    /// Advances by `dt` seconds. Returns `true` while the tween animates,
    /// including the frame it settles (or snaps under reduced motion) so
    /// callers repaint the final state.
    pub fn advance(&mut self, dt: f32) -> bool {
        if self.snaps() {
            let was_unsettled = (self.target - self.progress).abs() > 1e-6;
            self.progress = self.target;
            return was_unsettled;
        }
        let was = self.is_animating();
        if !was {
            return false;
        }
        if dt.is_finite() && dt > 0.0 {
            let step = dt / (FOLD_SECS * self.duration_scale());
            if self.progress < self.target {
                self.progress = (self.progress + step).min(self.target);
            } else {
                self.progress = (self.progress - step).max(self.target);
            }
            self.progress = self.progress.clamp(0.0, 1.0);
            if (self.target - self.progress).abs() <= 1e-5 {
                self.progress = self.target;
            }
        }
        was || self.is_animating()
    }

    /// Eased openness in `0..=1` for painting heights and cross-fades.
    pub fn eased(&self) -> f32 {
        emphasized_decel(self.progress.clamp(0.0, 1.0))
    }

    /// A collapsible body's animated height for its `full` open height.
    pub fn height(&self, full: f32) -> f32 {
        if !full.is_finite() || full <= 0.0 {
            return 0.0;
        }
        full * self.eased()
    }

    /// Jumps to the current target state.
    pub fn snap(&mut self) {
        self.progress = self.target;
    }

    fn snaps(&self) -> bool {
        self.reduced_motion || (self.scale.is_finite() && self.scale <= 0.0)
    }

    fn duration_scale(&self) -> f32 {
        if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }
}

/// Clamps a `w`×`h` menu opened at `(anchor_x, anchor_y)` inside `bounds`
/// with an 8 px edge inset, flipping above/left of the anchor when it
/// would overflow (Lucid `LumenMenu` card placement).
pub fn context_menu_rect(bounds: Rect, anchor_x: f32, anchor_y: f32, w: f32, h: f32) -> Rect {
    let edge = 8.0_f32.min((bounds.w - w).max(0.0) * 0.5);
    let x = if anchor_x + w > bounds.right() - edge {
        (anchor_x - w).clamp(bounds.x + edge, (bounds.right() - w - edge).max(bounds.x))
    } else {
        anchor_x.clamp(bounds.x + edge, (bounds.right() - w - edge).max(bounds.x))
    };
    let y = if anchor_y + h > bounds.bottom() - edge {
        (anchor_y - h).clamp(bounds.y + edge, (bounds.bottom() - h - edge).max(bounds.y))
    } else {
        anchor_y.clamp(bounds.y + edge, (bounds.bottom() - h - edge).max(bounds.y))
    };
    Rect::new(x, y, w.min(bounds.w), h.min(bounds.h))
}

/// Draws a menu card surface (opaque container + hairline border) at
/// `alpha`, matching Lucid's menu card. Radius defaults to the medium
/// shape token; callers needing Lucid metrics pass their own radius via
/// `rect.h` proportion — kept simple: 12 px fitted to the card.
pub fn menu_card(scene: &mut Scene, rect: Rect, alpha: f32, theme: &ThemePalette) {
    let alpha = alpha.clamp(0.0, 1.0);
    if alpha <= 0.0005 || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let radius = 12.0_f32.min(rect.h * 0.5);
    scene.outlined_round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        1.0,
        rgba(theme.surface_container_high, alpha),
        rgba(theme.on_surface, 0.08 * alpha),
    );
}

/// Draws a Lucid `StateLayer` press ripple: a circle growing from
/// `local_point` (press point **relative to `rect`'s top-left**, the same
/// coordinate space the hit rect is painted in) clipped to `rect`'s exact
/// rounded corners `radii`. `grow` is the `0..=1` OutCubic expansion,
/// `fade` the `0..=1` fade-out after the hold, `peak_alpha` the ripple
/// opacity at full strength (Lucid uses 0.12). Because the clip rect and
/// the press point share one rectangle, the wave can never drift outside
/// or offset from its parent button.
pub fn press_ripple(
    scene: &mut Scene,
    rect: Rect,
    radii: [f32; 4],
    local_point: (f32, f32),
    grow: f32,
    fade: f32,
    peak_alpha: f32,
    tint: Rgba,
) {
    let grow = grow.clamp(0.0, 1.0);
    let fade = fade.clamp(0.0, 1.0);
    let alpha = peak_alpha * (1.0 - fade);
    if alpha <= 0.0005 || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let first = scene.rects.len();
    scene.round_rect_radii(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radii,
        [tint[0], tint[1], tint[2], (tint[3] * alpha).clamp(0.0, 1.0)],
    );
    if let Some(item) = scene.rects.get_mut(first) {
        item.mask = crate::render::RectMask::Circle {
            center: local_point,
            radius: rect.w.hypot(rect.h) * grow,
        };
    }
}

/// Lucid ripple timing state for one press: grow over 420 ms (OutCubic),
/// hold, then fade over 300 ms after a 160 ms pause (`StateLayer.qml`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RippleTween {
    elapsed: f32,
    /// Multiplier applied to animation durations.
    pub duration_scale: f32,
}

impl Default for RippleTween {
    fn default() -> Self {
        Self::new()
    }
}

impl RippleTween {
    /// Creates a new ripple tween.
    pub fn new() -> Self {
        Self {
            elapsed: f32::INFINITY,
            duration_scale: 1.0,
        }
    }

    /// Updates the ripple tween start state.
    pub fn start(&mut self) {
        self.elapsed = 0.0;
    }

    /// Advances the animation by the supplied time step.
    pub fn advance(&mut self, dt: f32) -> bool {
        let was = self.is_active();
        if was && dt.is_finite() && dt > 0.0 {
            self.elapsed += dt;
        }
        was || self.is_active()
    }

    fn scale(&self) -> f32 {
        if self.duration_scale.is_finite() && self.duration_scale > 0.0 {
            self.duration_scale
        } else {
            1.0
        }
    }

    /// Returns whether active.
    pub fn is_active(&self) -> bool {
        self.elapsed < 0.46 * self.scale()
    }

    /// `(grow, fade)` at the current elapsed time; `(0, 1)` when finished.
    pub fn progress(&self) -> (f32, f32) {
        if !self.is_active() {
            return (0.0, 1.0);
        }
        let t = self.elapsed / self.scale();
        let grow_t = (t / 0.42).clamp(0.0, 1.0);
        let grow = 1.0 - 0.9 * (1.0 - grow_t).powi(3);
        let fade = ((t - 0.16) / 0.30).clamp(0.0, 1.0);
        (grow, fade)
    }

    /// Moves the animated value directly to its target.
    pub fn snap(&mut self) {
        self.elapsed = f32::INFINITY;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{hex, FontFamily, RectMask, Scene, TextAnchor};

    fn theme() -> ThemePalette {
        ThemePalette::default()
    }

    #[test]
    fn icon_only_label_button_centres_the_glyph() {
        let mut scene = Scene::new([0.0; 4]);
        let rect = Rect { x: 11.0, y: 7.0, w: 30.0, h: 30.0 };
        label_button(&mut scene, rect, Some("delete"), "", [0.0; 4], [1.0; 4], 10.0, 600, 16.0, 1.0);
        assert_eq!(scene.texts[0].x, rect.cx());
        assert_eq!(scene.texts[0].anchor, TextAnchor::Center);
    }

    #[test]
    fn press_corner_radius_scales_with_button_size() {
        // Rest and fully pressed endpoints stay in range at every size.
        assert_eq!(press_corner_radius(18.0, 36.0, 0.0), 18.0);
        let small_pressed = press_corner_radius(12.0, 24.0, 1.0);
        let large_pressed = press_corner_radius(32.0, 64.0, 1.0);
        assert!(
            (small_pressed - 12.0 * 0.55).abs() < 1e-4,
            "{small_pressed}"
        );
        assert!(
            (large_pressed - 32.0 * 0.40).abs() < 1e-4,
            "{large_pressed}"
        );
        // Midway interpolates; overshoot clamps to the target.
        let mid = press_corner_radius(18.0, 36.0, 0.5);
        assert!(mid < 18.0 && mid > press_corner_radius(18.0, 36.0, 1.0));
        assert_eq!(
            press_corner_radius(18.0, 36.0, 1.4),
            press_corner_radius(18.0, 36.0, 1.0)
        );
        assert_eq!(press_corner_radius(18.0, 36.0, -0.5), 18.0);
    }

    #[test]
    fn button_emits_surface_overlay_focus_and_label() {
        let mut scene = Scene::new(hex(0, 0.0));
        let state = ControlState {
            hovered: true,
            pressed: true,
            focused: true,
            disabled: false,
        };
        button(
            &mut scene,
            Rect::new(10.0, 10.0, 120.0, 40.0),
            "Save",
            &theme(),
            ButtonVariant::Filled,
            state,
            1.0,
        );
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
        switch(
            &mut a,
            Rect::new(0.0, 0.0, 52.0, 32.0),
            false,
            0.0,
            &theme(),
            ControlState::default(),
        );
        switch(
            &mut b,
            Rect::new(0.0, 0.0, 52.0, 32.0),
            true,
            1.0,
            &theme(),
            ControlState::default(),
        );
        assert_ne!(a.rects[0].fill, b.rects[0].fill);
        assert_ne!(a.rects.last().unwrap().x, b.rects.last().unwrap().x);
        let mut s = Scene::new(hex(0, 0.0));
        slider(
            &mut s,
            Rect::new(0.0, 0.0, 100.0, 44.0),
            0.5,
            &theme(),
            ControlState::default(),
        );
        // active segment + inactive segment + vertical handle
        assert!(s.rects.len() >= 3);
        assert!(s.rects.iter().any(|r| r.h >= 16.0 && r.w > 20.0));
        assert!(s.rects.iter().any(|r| r.w <= 4.5 && r.h >= 35.0));
        let mut hot = Scene::new(hex(0, 0.0));
        slider(
            &mut hot,
            Rect::new(0.0, 0.0, 100.0, 44.0),
            0.5,
            &theme(),
            ControlState {
                hovered: true,
                pressed: true,
                focused: true,
                disabled: false,
            },
        );
        assert!(hot.rects.len() > s.rects.len());
        let mut disabled = Scene::new(hex(0, 0.0));
        slider(
            &mut disabled,
            Rect::new(0.0, 0.0, 100.0, 44.0),
            0.5,
            &theme(),
            ControlState {
                disabled: true,
                ..Default::default()
            },
        );
        assert!(disabled.rects.iter().all(|r| r.fill[3] <= 0.38 + 1e-4));
    }

    #[test]
    fn elevation_draws_shadow_layers_and_distinct_tones() {
        use crate::render::RectMask;
        let mut flat = Scene::new(hex(0, 0.0));
        let mut high = Scene::new(hex(0, 0.0));
        card_with_elevation(
            &mut flat,
            Rect::new(10.0, 10.0, 100.0, 80.0),
            &theme(),
            Elevation::Flat,
        );
        card_with_elevation(
            &mut high,
            Rect::new(10.0, 10.0, 100.0, 80.0),
            &theme(),
            Elevation::High,
        );
        // Flat: fill + outline only. High: two analytic shadow layers
        // (ambient + key) before the same fill + outline.
        assert_eq!(flat.rects.len(), 2);
        assert_eq!(high.rects.len(), flat.rects.len() + 2);
        let shadow_sigmas: Vec<f32> = high
            .rects
            .iter()
            .filter_map(|r| match r.mask {
                RectMask::SoftShadow(sigma) => Some(sigma),
                _ => None,
            })
            .collect();
        assert_eq!(shadow_sigmas, [17.0, 5.0]);
        // Shadow silhouettes are the card rect shifted down, not expanded
        // solid rects, and their radii match the card's.
        assert_eq!(
            (
                high.rects[0].x,
                high.rects[0].y,
                high.rects[0].w,
                high.rects[0].h
            ),
            (10.0, 20.0, 100.0, 80.0)
        );
        assert_eq!((high.rects[1].x, high.rects[1].y), (10.0, 13.0));
        assert_eq!(high.rects[0].radii, high.rects[2].radii);
        assert_ne!(
            flat.rects.last().unwrap().fill,
            high.rects.last().unwrap().fill
        );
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
        let s = Scene::new(hex(0, 0.0));
        assert!(
            s.with_clip(Rect::new(10.0, 20.0, 100.0, 50.0)).clip == Some([10.0, 20.0, 100.0, 50.0])
        );
    }

    #[test]
    fn tooltip_tracker_enters_scales_and_exits_in_reverse() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let mut tracker = TooltipTracker::new();
        // Enter: starts invisible, down-shifted, 75% scale.
        let m = tracker
            .update(Some(("Firefox", None)), t0, 180.0, 120.0, 8.0)
            .expect("enter frame");
        assert_eq!(m.alpha, 0.0);
        assert_eq!(m.scale, 0.75);
        assert_eq!(m.y_offset, 8.0);
        assert!(m.animating);
        // Mid-enter, scale is between 0.75 and 1 (decel curve, no overshoot).
        let m = tracker
            .update(
                Some(("Firefox", None)),
                t0 + Duration::from_millis(90),
                180.0,
                120.0,
                8.0,
            )
            .expect("mid enter");
        assert!(m.alpha > 0.5 && m.alpha < 1.0, "alpha {}", m.alpha);
        assert!(m.scale > 0.85 && m.scale <= 1.0, "scale {}", m.scale);
        assert!(m.y_offset > 0.0 && m.y_offset < 8.0);
        // Settled.
        let m = tracker
            .update(
                Some(("Firefox", None)),
                t0 + Duration::from_millis(200),
                180.0,
                120.0,
                8.0,
            )
            .expect("settled");
        assert_eq!((m.alpha, m.scale, m.y_offset), (1.0, 1.0, 0.0));
        assert!(!m.animating);
        assert_eq!(tracker.current(), Some(("Firefox", None)));
        // Exit: exact reverse, label retained until done.
        let t1 = t0 + Duration::from_millis(400);
        let m = tracker
            .update(None, t1, 180.0, 120.0, 8.0)
            .expect("exit start");
        assert_eq!(m.alpha, 1.0);
        let m = tracker
            .update(None, t1 + Duration::from_millis(60), 180.0, 120.0, 8.0)
            .expect("mid exit");
        assert!(m.alpha > 0.0 && m.alpha < 1.0 && m.scale < 1.0);
        assert_eq!(tracker.current(), Some(("Firefox", None)));
        assert!(tracker
            .update(None, t1 + Duration::from_millis(120), 180.0, 120.0, 8.0)
            .is_none());
        assert_eq!(tracker.current(), None);
        // New target restarts the entrance.
        let m = tracker
            .update(Some(("Files", None)), t1, 180.0, 120.0, 8.0)
            .expect("new enter");
        assert_eq!(m.scale, 0.75);
    }

    #[test]
    fn state_layers_tooltip_caret_scrollbar_and_vertical_fade() {
        use crate::render::RectMask;

        assert_eq!(state_layer_opacity(false, false), 0.0);
        assert_eq!(state_layer_opacity(true, false), STATE_HOVER);
        assert_eq!(state_layer_opacity(true, true), STATE_PRESSED);
        assert_eq!(slot_state_layer_opacity(false, false, false), 0.0);
        assert_eq!(
            slot_state_layer_opacity(true, false, false),
            STATE_TRAY_HOVER
        );
        assert_eq!(
            slot_state_layer_opacity(false, false, true),
            STATE_TRAY_OPEN
        );
        assert_eq!(
            slot_state_layer_opacity(true, true, true),
            STATE_TRAY_PRESSED
        );

        let mut scene = Scene::new(hex(0, 0.0));
        let theme = theme();
        state_layer(
            &mut scene,
            Rect::new(0.0, 0.0, 40.0, 24.0),
            [8.0; 4],
            rgba(theme.on_surface, 1.0),
            0.0,
        );
        assert!(scene.rects.is_empty());
        state_layer(
            &mut scene,
            Rect::new(0.0, 0.0, 40.0, 24.0),
            [8.0; 4],
            rgba(theme.on_surface, 1.0),
            STATE_TRAY_HOVER,
        );
        assert_eq!(scene.rects.len(), 1);
        assert!((scene.rects[0].fill[3] - STATE_TRAY_HOVER).abs() < 1e-6);

        let bounds = Rect::new(0.0, 0.0, 200.0, 80.0);
        let tip = tooltip(
            &mut scene,
            bounds,
            TooltipAnchor::Above {
                center_x: 195.0,
                bottom_y: 60.0,
            },
            "Firefox",
            Some("Active window"),
            &theme,
            TooltipStyle::lucid(1.0, 1.0),
        )
        .expect("tooltip rect");
        assert!(tip.x >= bounds.x && tip.right() <= bounds.right());
        assert!(tip.y >= bounds.y && tip.bottom() <= 60.0 + 1e-4);
        assert!(scene.texts.iter().any(|t| t.text == "Firefox"));
        assert!(scene.texts.iter().any(|t| t.text == "Active window"));

        assert!(caret_blink_visible(0.0));
        assert!(caret_blink_visible(0.49));
        assert!(!caret_blink_visible(0.51));
        assert!(caret_blink_visible(1.05));
        let before = scene.rects.len();
        text_caret(
            &mut scene,
            10.0,
            20.0,
            16.0,
            1.5,
            rgba(theme.primary, 1.0),
            false,
        );
        assert_eq!(scene.rects.len(), before);
        text_caret(
            &mut scene,
            10.0,
            20.0,
            16.0,
            1.5,
            rgba(theme.primary, 1.0),
            true,
        );
        assert_eq!(scene.rects.len(), before + 1);

        assert!(
            scrollbar_metrics(Rect::new(0.0, 0.0, 10.0, 100.0), 100.0, 100.0, 0.0, 24.0).is_none()
        );
        let metrics =
            scrollbar_metrics(Rect::new(0.0, 0.0, 10.0, 100.0), 100.0, 400.0, 150.0, 24.0).unwrap();
        assert!((metrics.thumb.h - 25.0).abs() < 1e-4);
        assert!((metrics.thumb.y - 37.5).abs() < 1e-4);
        assert!((scrollbar_offset_at(metrics, 0.0, 300.0) - 0.0).abs() < 1e-4);
        assert!((scrollbar_offset_at(metrics, 100.0, 300.0) - 300.0).abs() < 1e-4);
        // Horizontal counterpart mirrors the vertical geometry.
        assert!(
            scrollbar_metrics_h(Rect::new(0.0, 0.0, 100.0, 10.0), 100.0, 100.0, 0.0, 24.0)
                .is_none()
        );
        let hmetrics =
            scrollbar_metrics_h(Rect::new(0.0, 0.0, 100.0, 10.0), 100.0, 400.0, 150.0, 24.0)
                .unwrap();
        assert!((hmetrics.thumb.w - 25.0).abs() < 1e-4);
        assert!((hmetrics.thumb.x - 37.5).abs() < 1e-4);
        assert!((scrollbar_offset_at_h(hmetrics, 0.0, 300.0) - 0.0).abs() < 1e-4);
        assert!((scrollbar_offset_at_h(hmetrics, 100.0, 300.0) - 300.0).abs() < 1e-4);
        let before_h = scene.rects.len();
        scrollbar_animated_h(&mut scene, hmetrics, &theme, 1.0, 0.0, 4.0, 8.0);
        assert_eq!(scene.rects.len(), before_h + 1);
        assert!((scene.rects.last().unwrap().h - 8.0).abs() < 1e-4);
        let before = scene.rects.len();
        scrollbar(&mut scene, metrics, &theme, true, false, 5.0, 8.0);
        assert_eq!(scene.rects.len(), before + 1);
        assert!((scene.rects.last().unwrap().w - 8.0).abs() < 1e-4);

        scene.vertical_fade_rect(
            0.0,
            0.0,
            100.0,
            28.0,
            [0.0; 4],
            rgba(theme.surface, 1.0),
            1.0,
            0.5,
            0.0,
        );
        assert!(
            matches!(scene.rects.last().unwrap().mask, RectMask::VerticalAlpha([a, b, c]) if (a - 1.0).abs() < 1e-5 && (b - 0.5).abs() < 1e-5 && c.abs() < 1e-5)
        );
    }

    #[test]
    fn tooltip_offset_never_leaves_bounds() {
        let bounds = Rect::new(0.0, 0.0, 200.0, 80.0);
        let theme = theme();

        // Negative lift at the top edge (dock tooltip at rest above a
        // magnified icon) must not push the card out of the surface.
        let mut scene = Scene::new(hex(0, 0.0));
        let mut style = TooltipStyle::lucid(1.0, 1.0);
        style.y_offset = -30.0;
        let tip = tooltip(
            &mut scene,
            bounds,
            TooltipAnchor::Above {
                center_x: 100.0,
                bottom_y: 12.0,
            },
            "Ghostty",
            Some("1 window"),
            &theme,
            style,
        )
        .expect("tooltip rect");
        assert!(tip.y >= bounds.y, "{tip:?}");
        assert!(tip.bottom() <= bounds.bottom(), "{tip:?}");

        // Positive entrance shift at the bottom edge likewise.
        let mut scene = Scene::new(hex(0, 0.0));
        let mut style = TooltipStyle::lucid(1.0, 1.0);
        style.y_offset = 30.0;
        let tip = tooltip(
            &mut scene,
            bounds,
            TooltipAnchor::Below {
                center_x: 100.0,
                top_y: 70.0,
            },
            "Tray",
            None,
            &theme,
            style,
        )
        .expect("tooltip rect");
        assert!(tip.y >= bounds.y, "{tip:?}");
        assert!(tip.bottom() <= bounds.bottom(), "{tip:?}");
    }

    #[test]
    fn animated_scrollbar_sweeps_width_and_accent_color() {
        let theme = theme();
        let metrics =
            scrollbar_metrics(Rect::new(10.0, 0.0, 10.0, 100.0), 100.0, 400.0, 0.0, 24.0).unwrap();
        let mut scene = Scene::new(hex(0, 0.0));
        scrollbar_animated(&mut scene, metrics, &theme, 0.0, 0.0, 5.0, 8.0);
        let idle = scene.rects.last().unwrap().clone();
        assert!(
            (idle.x - 12.5).abs() < 1e-4 && (idle.w - 5.0).abs() < 1e-4,
            "{idle:?}"
        );
        assert!((idle.fill[3] - 0.20).abs() < 1e-4);
        scrollbar_animated(&mut scene, metrics, &theme, 0.5, 0.0, 5.0, 8.0);
        let mid = scene.rects.last().unwrap().clone();
        assert!(
            (mid.w - 6.5).abs() < 1e-4 && (mid.x - 11.75).abs() < 1e-4,
            "{mid:?}"
        );
        assert!((mid.fill[3] - 0.30).abs() < 1e-4);
        scrollbar_animated(&mut scene, metrics, &theme, 1.0, 1.0, 5.0, 8.0);
        let pressed = scene.rects.last().unwrap();
        // Pressed is the accent (primary), full opacity — never the error role.
        assert_eq!(
            [pressed.fill[0], pressed.fill[1], pressed.fill[2]],
            rgba(theme.primary, 1.0)[0..3]
        );
        assert!((pressed.fill[3] - 1.0).abs() < 1e-4);
        assert_ne!(
            [pressed.fill[0], pressed.fill[1], pressed.fill[2]],
            rgba(theme.error, 1.0)[0..3]
        );

        let mut motion = ScrollbarMotion::new();
        assert_eq!(motion.progress(), (0.0, 0.0));
        motion.sync(true, true);
        assert!(motion.is_animating());
        for _ in 0..240 {
            motion.advance(1.0 / 120.0);
        }
        assert!(!motion.is_animating());
        assert_eq!(motion.progress(), (1.0, 1.0));
        motion.sync(false, false);
        for _ in 0..240 {
            motion.advance(1.0 / 120.0);
        }
        assert_eq!(motion.progress(), (0.0, 0.0));
    }

    #[test]
    fn press_ripple_clips_to_parent_rect_at_local_point() {
        let mut scene = Scene::new(hex(0, 0.0));
        // Button rect offset from the origin; press near its lower-right.
        let rect = Rect::new(100.0, 80.0, 120.0, 40.0);
        press_ripple(
            &mut scene,
            rect,
            [20.0; 4],
            (90.0, 30.0),
            0.5,
            0.25,
            0.12,
            [1.0, 1.0, 1.0, 1.0],
        );
        let item = &scene.rects[0];
        // Clip rect is exactly the parent rect; mask centre stays local.
        assert_eq!((item.x, item.y, item.w, item.h), (100.0, 80.0, 120.0, 40.0));
        assert_eq!(item.radii, [20.0; 4]);
        match item.mask {
            RectMask::Circle { center, radius } => {
                assert_eq!(center, (90.0, 30.0));
                assert!((radius - rect.w.hypot(rect.h) * 0.5).abs() < 1e-4);
            }
            other => panic!("expected circle mask, got {other:?}"),
        }
        assert!((item.fill[3] - 0.09).abs() < 1e-6);

        let mut tween = RippleTween::new();
        assert!(!tween.is_active());
        tween.start();
        assert!(tween.is_active());
        let (grow, fade) = tween.progress();
        assert!((grow - 0.1).abs() < 1e-6 && fade == 0.0, "{grow} {fade}");
        for _ in 0..200 {
            tween.advance(1.0 / 120.0);
        }
        assert!(!tween.is_active());
        assert_eq!(tween.progress(), (0.0, 1.0));
    }

    #[test]
    fn menu_enter_eases_scales_about_anchor_and_clamps() {
        assert_eq!(emphasized_decel(0.0), 0.0);
        assert_eq!(emphasized_decel(1.0), 1.0);
        let mid = emphasized_decel(0.5);
        assert!(
            mid > 0.7 && mid < 1.0,
            "emphasized decel should be mostly there by mid: {mid}"
        );
        assert_eq!(standard_ease(0.0), 0.0);
        assert!(standard_ease(0.5) > 0.5);

        let (alpha0, scale0) = menu_enter_transform(0.0, false);
        assert_eq!((alpha0, scale0), (0.0, MENU_ENTER_SCALE));
        let (alpha_mid, scale_mid) = menu_enter_transform(0.14, false);
        assert!(alpha_mid > 0.5 && alpha_mid < 1.0, "{alpha_mid}");
        assert!(
            scale_mid > MENU_ENTER_SCALE && scale_mid < 1.0,
            "{scale_mid}"
        );
        assert_eq!(menu_enter_transform(10.0, false), (1.0, 1.0));
        assert_eq!(menu_enter_transform(0.0, true), (1.0, 1.0));

        let rect = Rect::new(110.0, 60.0, 200.0, 100.0);
        let scaled = menu_scaled_rect(rect, (110.0, 60.0), 0.96);
        assert_eq!((scaled.x, scaled.y), (110.0, 60.0));
        assert!((scaled.w - 192.0).abs() < 1e-4);

        let clamped = context_menu_rect(
            Rect::new(0.0, 0.0, 300.0, 200.0),
            280.0,
            190.0,
            180.0,
            120.0,
        );
        assert!(
            clamped.right() <= 292.0 && clamped.bottom() <= 192.0,
            "{clamped:?}"
        );
        assert!(clamped.x >= 8.0 && clamped.y >= 8.0);
        let inside = context_menu_rect(Rect::new(0.0, 0.0, 300.0, 200.0), 20.0, 24.0, 180.0, 120.0);
        assert_eq!((inside.x, inside.y), (20.0, 24.0));

        let mut tween = MenuEnterTween::new();
        assert!(!tween.is_animating());
        tween.open();
        assert!(tween.is_animating());
        for _ in 0..120 {
            tween.advance(1.0 / 120.0);
        }
        assert!(!tween.is_animating());
        assert_eq!(tween.transform(), (1.0, 1.0));
    }

    #[test]
    fn fold_tween_is_monotonic_clamps_and_eases() {
        let mut tween = FoldTween::new(false);
        assert!(!tween.is_open());
        assert!(!tween.is_animating());
        assert_eq!(tween.eased(), 0.0);
        assert_eq!(tween.height(120.0), 0.0);

        tween.set_open(true);
        assert!(tween.is_open());
        assert!(tween.is_animating());
        let mut prev = tween.eased();
        for _ in 0..16 {
            assert!(tween.advance(1.0 / 60.0));
            let eased = tween.eased();
            let h = tween.height(120.0);
            assert!(eased >= prev && eased <= 1.0, "{prev} -> {eased}");
            assert!(h >= 0.0 && h <= 120.0, "{h}");
            prev = eased;
        }
        assert!(tween.is_animating());
        assert!(tween.advance(0.1));
        assert!(!tween.is_animating());
        assert_eq!(tween.eased(), 1.0);
        assert_eq!(tween.height(120.0), 120.0);
        assert!(!tween.advance(1.0 / 60.0));

        // A huge step clamps exactly to the target instead of overshooting.
        tween.set_open(false);
        assert!(tween.advance(100.0));
        assert!(!tween.is_animating());
        assert_eq!(tween.eased(), 0.0);
        assert_eq!(tween.height(120.0), 0.0);

        // Non-positive/non-finite full heights stay safe.
        let mut open = FoldTween::new(true);
        assert_eq!(open.height(-10.0), 0.0);
        assert_eq!(open.height(f32::NAN), 0.0);
        open.snap();
        assert!(!open.is_animating());
    }

    #[test]
    fn fold_tween_reversal_is_continuous_mid_flight() {
        let mut tween = FoldTween::new(false);
        tween.set_open(true);
        // Halfway through the authored 280 ms duration.
        assert!(tween.advance(FOLD_SECS * 0.5));
        assert!((tween.progress - 0.5).abs() < 1e-4, "{}", tween.progress);
        let mid_progress = tween.progress;
        let mid_eased = tween.eased();
        assert!((mid_eased - emphasized_decel(0.5)).abs() < 1e-5);
        let mid_h = tween.height(80.0);

        // Reversing must not jump: progress, eased height and painted value
        // stay exactly where they were on the toggle frame.
        tween.toggle();
        assert!(!tween.is_open());
        assert_eq!(tween.progress, mid_progress);
        assert_eq!(tween.eased(), mid_eased);
        assert_eq!(tween.height(80.0), mid_h);

        // Then it animates back down monotonically.
        assert!(tween.advance(0.05));
        assert!(tween.progress < mid_progress);
        assert!(tween.height(80.0) < mid_h);

        // Reversing again mid-flight preserves the new position too.
        let before = (tween.progress, tween.eased(), tween.height(80.0));
        tween.set_open(true);
        assert_eq!((tween.progress, tween.eased(), tween.height(80.0)), before);
        assert!(tween.advance(0.02));
        assert!(tween.progress > before.0);

        // and eventually settles fully open.
        let mut guard = 0;
        while tween.is_animating() && guard < 1000 {
            tween.advance(1.0 / 60.0);
            guard += 1;
        }
        assert!(!tween.is_animating());
        assert_eq!(tween.eased(), 1.0);
    }

    #[test]
    fn fold_tween_reduced_snaps_and_scale_two_is_half_speed() {
        let mut reduced = FoldTween::new(false);
        reduced.reduced_motion = true;
        reduced.set_open(true);
        assert!(reduced.is_open());
        assert!(!reduced.is_animating());
        assert_eq!(reduced.eased(), 1.0);
        assert_eq!(reduced.height(40.0), 40.0);
        assert!(!reduced.advance(1.0 / 60.0));
        reduced.toggle();
        assert!(!reduced.is_open());
        assert_eq!(reduced.eased(), 0.0);

        // A non-positive scale also snaps in set_open/advance.
        let mut zero = FoldTween::new(false);
        zero.scale = 0.0;
        zero.set_open(true);
        assert_eq!(zero.eased(), 1.0);

        // Scale 2 doubles the duration (half speed): after one authored
        // duration it is only halfway, and it settles at 560 ms.
        let mut slow = FoldTween::new(false);
        slow.scale = 2.0;
        slow.set_open(true);
        assert!(slow.advance(FOLD_SECS));
        assert!((slow.progress - 0.5).abs() < 1e-4, "{}", slow.progress);
        assert!(slow.is_animating());
        assert!(slow.advance(FOLD_SECS));
        assert!(!slow.is_animating());
        assert_eq!(slow.eased(), 1.0);

        // Scale 0.5 is twice as fast as scale 1.
        let mut fast = FoldTween::new(false);
        fast.scale = 0.5;
        fast.set_open(true);
        fast.advance(FOLD_SECS * 0.5);
        assert!((fast.progress - 1.0).abs() < 1e-4, "{}", fast.progress);
        assert!(!fast.is_animating());
    }

    #[test]
    fn fold_tween_ignores_invalid_dt_and_clamps_progress() {
        let mut tween = FoldTween::new(false);
        tween.set_open(true);
        for dt in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.1, 0.0] {
            assert!(tween.advance(dt));
            assert_eq!(tween.progress, 0.0);
            assert!(tween.is_animating());
        }
        assert!(tween.advance(0.1));
        assert!(tween.progress > 0.0 && tween.progress < 1.0);
        tween.snap();
        assert_eq!(tween.eased(), 1.0);
        assert!(!tween.is_animating());
        // Invalid scale falls back to the authored duration.
        let mut invalid_scale = FoldTween::new(false);
        invalid_scale.scale = f32::NAN;
        invalid_scale.set_open(true);
        invalid_scale.advance(FOLD_SECS * 0.5);
        assert!((invalid_scale.progress - 0.5).abs() < 1e-4);
    }
}
