// SPDX-License-Identifier: Apache-2.0
//! Higher-level slider presentations: value-bubble number sliders and the
//! Lucid/Material lying and standing sliders with inset icons and grow
//! animations.

use crate::render::{
    icon_vcenter, slider::Slider, text_vcenter, FontFamily, Rect, Rgba, Scene, TextAnchor,
};
use crate::theme::ThemePalette;
use crate::widgets::rgba;

fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// Settings/number slider with hover growth, drag handle thinning, step
/// ticks and a floating value bubble.
#[derive(Clone, Debug, PartialEq)]
pub struct NumberSliderSpec<'a> {
    /// Slider bounds; the track is vertically centred inside it.
    pub bounds: Rect,
    /// Current fraction `0..=1`.
    pub fraction: f32,
    /// Hover/hot progress (may overshoot slightly, clamped by the painter).
    pub hot_t: f32,
    /// Drag progress `0..=1` that thins the handle and fills the bubble.
    pub drag_t: f32,
    /// Number of equal intervals for optional tick dots (`1..=10`).
    pub intervals: u32,
    /// Value label shown in the floating bubble.
    pub label: &'a str,
    /// Accent/active ink.
    pub accent: Rgba,
    /// Inactive track base.
    pub inactive_base: Rgba,
    /// Inactive track hot tint.
    pub inactive_hot: Rgba,
    /// On-accent ink (tick dots left of the handle).
    pub on_accent: Rgba,
    /// Idle bubble fill.
    pub bubble_idle: Rgba,
    /// Idle bubble ink.
    pub bubble_idle_ink: Rgba,
}

/// Paints a settings/expressive value slider with bubble and ticks.
pub fn paint_number_slider(scene: &mut Scene, spec: &NumberSliderSpec<'_>) {
    let bounds = spec.bounds;
    if bounds.w <= 0.0 || bounds.h <= 0.0 {
        return;
    }
    let hot_t = spec.hot_t.clamp(0.0, 1.2);
    let drag_t = spec.drag_t.clamp(0.0, 1.0);
    let base_w = 4.0 + (5.5 - 4.0) * hot_t;
    let handle_w = (base_w + (2.5 - base_w) * drag_t).max(2.0);
    let handle_h = 44.0 + (49.28 - 44.0) * hot_t;
    let slider = Slider {
        track: Rect::new(bounds.x, bounds.cy() - 8.0, bounds.w, 16.0),
        handle_w,
        handle_h,
        gap: 6.0,
        active: spec.accent,
        inactive: lerp_rgba(spec.inactive_base, spec.inactive_hot, hot_t.clamp(0.0, 1.0)),
    };
    slider.paint(scene, spec.fraction, None);
    let center = slider.center(spec.fraction);
    if (1..=10).contains(&spec.intervals) && bounds.w >= 12.0 {
        for i in 0..=spec.intervals {
            let x = slider
                .center(i as f32 / spec.intervals as f32)
                .clamp(bounds.x + 6.0, bounds.right() - 6.0);
            if (x - center).abs() >= 10.0 {
                scene.circle(
                    x,
                    bounds.cy(),
                    2.0,
                    if x < center {
                        spec.on_accent
                    } else {
                        spec.inactive_base
                    },
                );
            }
        }
    }
    let label_w = (crate::field::advance_width(spec.label, 12.0) + 18.0).min(bounds.w);
    let x = (center - label_w * 0.5).clamp(bounds.x, (bounds.right() - label_w).max(bounds.x));
    let y = bounds.cy() - 46.0 - 2.0 * hot_t;
    let bubble_bg = lerp_rgba(spec.bubble_idle, spec.accent, drag_t);
    let bubble_fg = lerp_rgba(spec.bubble_idle_ink, spec.on_accent, drag_t);
    scene.round_rect(x, y, label_w, 22.0, 11.0, bubble_bg);
    scene.text_anchored(
        x + label_w * 0.5,
        text_vcenter(y + 11.0, 12.0),
        spec.label,
        12.0,
        600,
        bubble_fg,
        FontFamily::Mono,
        TextAnchor::Center,
    );
}

/// Geometry and animated values for a Lucid lying or standing slider.
#[derive(Clone, Debug, PartialEq)]
pub struct LucidSliderSpec<'a> {
    /// Full row rect (used for drag-bubble placement).
    pub row: Rect,
    /// Track rect.
    pub track: Rect,
    /// Value fraction `0..=1`.
    pub fraction: f32,
    /// Hover grow progress (`0..=1`).
    pub grow: f32,
    /// Animated handle thickness in logical pixels (2..=12).
    pub handle_thickness: f32,
    /// Active fill colour.
    pub active: Rgba,
    /// Inactive track colour.
    pub inactive: Rgba,
    /// Hover state-layer opacity on the inactive track.
    pub state_alpha: f32,
    /// Optional inset glyph.
    pub glyph: Option<&'a str>,
    /// Inset glyph box size.
    pub glyph_size: f32,
    /// Ink when the glyph fits on the active fill.
    pub glyph_active_ink: Rgba,
    /// Ink when the glyph steps onto the inactive track.
    pub glyph_idle_ink: Rgba,
    /// Optional drag value bubble.
    pub bubble: Option<LucidBubble<'a>>,
    /// Track outer corner radius before clamping to a pill.
    pub outer_radius: f32,
    /// Track inner corner radius near the gap.
    pub inner_radius: f32,
    /// Gap between the active and inactive track segments.
    pub gap: f32,
    /// Resting track thickness (or width for a vertical slider).
    pub track_rest: f32,
    /// Resting handle length (height horizontally, width vertically).
    pub handle_rest: f32,
    /// Track thickness added at full hover grow.
    pub track_grow: f32,
    /// Handle length added at full hover grow.
    pub handle_grow: f32,
    /// Whether to draw the end stop dot on the inactive track.
    pub stop_dot: bool,
}

/// Drag bubble state for a Lucid slider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LucidBubble<'a> {
    /// Percentage/value label shown in the bubble.
    pub label: &'a str,
    /// Bubble opacity `0..=1`.
    pub opacity: f32,
    /// Bubble scale `~0.3..=1.4`.
    pub scale: f32,
    /// Bubble fill.
    pub fill: Rgba,
    /// Bubble ink.
    pub ink: Rgba,
    /// Font size.
    pub font_size: f32,
}

fn paint_lyin_track(scene: &mut Scene, spec: &LucidSliderSpec<'_>, vertical: bool) {
    let look_grow = spec.grow.clamp(0.0, 1.0);
    let base_track = spec.track_rest.max(4.0);
    let track_thick = (base_track + look_grow * spec.track_grow.max(0.0)).max(2.0);
    let handle_len =
        (spec.handle_rest.max(base_track) + look_grow * spec.handle_grow.max(0.0)).max(4.0);
    let outer_r = if spec.outer_radius >= base_track * 0.5 {
        track_thick * 0.5
    } else {
        spec.outer_radius
    };
    let inner_r = spec.inner_radius.max(1.0);
    let handle_thick = spec.handle_thickness.clamp(2.0, 12.0).max(1.0);
    let f = if spec.fraction.is_finite() {
        spec.fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };

    if vertical {
        let cx = spec.track.cx();
        let top = spec.track.y;
        let bottom = spec.track.bottom();
        let span = spec.track.h.max(2.0);
        let handle_y = bottom - (handle_thick * 0.5 + f * (span - handle_thick));
        let active_h = ((bottom - handle_y) - handle_thick * 0.5 - spec.gap).max(0.0);
        let active_y = (bottom - active_h).max(top);
        let inactive_h = ((handle_y - handle_thick * 0.5 - spec.gap) - top).max(0.0);
        let track_x = cx - track_thick * 0.5;
        if active_h > 0.5 {
            scene.round_rect_radii(
                track_x,
                active_y,
                track_thick,
                active_h.min(span),
                [inner_r, inner_r, outer_r, outer_r],
                spec.active,
            );
        }
        let inactive_y = top;
        if inactive_h > 0.5 {
            scene.round_rect_radii(
                track_x,
                inactive_y,
                track_thick,
                inactive_h,
                [outer_r, outer_r, inner_r, inner_r],
                spec.inactive,
            );
            if spec.state_alpha > 0.001 {
                scene.round_rect_radii(
                    track_x,
                    inactive_y,
                    track_thick,
                    inactive_h,
                    [outer_r, outer_r, inner_r, inner_r],
                    [
                        spec.glyph_idle_ink[0],
                        spec.glyph_idle_ink[1],
                        spec.glyph_idle_ink[2],
                        spec.state_alpha,
                    ],
                );
            }
            if spec.stop_dot && inactive_h > spec.glyph_size {
                let d = 4.0;
                scene.circle(cx, top + d * 0.5 + 2.0, d * 0.5, spec.active);
            }
        }
        scene.round_rect(
            cx - handle_len * 0.5,
            handle_y - handle_thick * 0.5,
            handle_len,
            handle_thick,
            handle_thick * 0.5,
            spec.active,
        );
        if let Some(glyph) = spec.glyph {
            if !glyph.is_empty() && track_thick >= spec.glyph_size.max(12.0) {
                let icon_size = spec.glyph_size.max(12.0);
                let fits_active = active_h >= track_thick + 8.0;
                let icon_cy = if fits_active {
                    bottom - track_thick * 0.5
                } else {
                    (handle_y - handle_thick * 0.5 - spec.gap - track_thick * 0.5)
                        .max(top + icon_size * 0.5 + 2.0)
                };
                let ink = if fits_active {
                    spec.glyph_active_ink
                } else {
                    spec.glyph_idle_ink
                };
                scene.text_anchored(
                    cx,
                    icon_vcenter(icon_cy, icon_size),
                    glyph,
                    icon_size,
                    400,
                    ink,
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
        }
        if let Some(bubble) = spec.bubble {
            if bubble.opacity > 0.001 {
                let text_w = crate::field::advance_width(bubble.label, bubble.font_size);
                let full_w = 36.0_f32.max(text_w + 20.0);
                let full_h = 30.0_f32.max(bubble.font_size * 2.1);
                let scale = bubble.scale.clamp(0.3, 1.4);
                let bw = full_w * scale;
                let bh = full_h * scale;
                let bx = (cx - bw * 0.5).clamp(spec.row.x, (spec.row.right() - bw).max(spec.row.x));
                let by = (handle_y - bh - 10.0).max(spec.row.y);
                let bg = [
                    bubble.fill[0],
                    bubble.fill[1],
                    bubble.fill[2],
                    bubble.opacity,
                ];
                let fg = [bubble.ink[0], bubble.ink[1], bubble.ink[2], bubble.opacity];
                scene.round_rect(bx, by, bw, bh, bh * 0.5, bg);
                scene.text_anchored(
                    bx + bw * 0.5,
                    text_vcenter(by + bh * 0.5, bubble.font_size * scale.max(0.5)),
                    bubble.label,
                    bubble.font_size * scale.max(0.5),
                    500,
                    fg,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }
        return;
    }

    let track_x = spec.track.x;
    let track_w = spec.track.w.max(1.0);
    let cy = spec.track.cy();
    let handle_h = handle_len;
    let handle_rel = handle_thick * 0.5 + f * (track_w - handle_thick);
    let handle_x = track_x + handle_rel;
    let y = cy - track_thick * 0.5;
    let left_end = handle_rel - handle_thick * 0.5 - spec.gap;
    let right_start = handle_rel + handle_thick * 0.5 + spec.gap;
    let active_w = left_end.max(0.0);
    if active_w > 0.5 {
        scene.round_rect_radii(
            track_x,
            y,
            active_w,
            track_thick,
            [outer_r, inner_r, inner_r, outer_r],
            spec.active,
        );
    }
    let inactive_x = track_x + right_start;
    let inactive_w = (track_x + track_w) - inactive_x;
    if inactive_w > 0.5 {
        scene.round_rect_radii(
            inactive_x,
            y,
            inactive_w,
            track_thick,
            [inner_r, outer_r, outer_r, inner_r],
            spec.inactive,
        );
        if spec.state_alpha > 0.001 {
            scene.round_rect_radii(
                inactive_x,
                y,
                inactive_w,
                track_thick,
                [inner_r, outer_r, outer_r, inner_r],
                [
                    spec.glyph_idle_ink[0],
                    spec.glyph_idle_ink[1],
                    spec.glyph_idle_ink[2],
                    spec.state_alpha,
                ],
            );
        }
        if spec.stop_dot && inactive_w > 14.0 {
            let dot = 4.0;
            scene.circle(track_x + track_w - 5.0, cy, dot * 0.5, spec.active);
        }
    }
    scene.round_rect(
        handle_x - handle_thick * 0.5,
        cy - handle_h * 0.5,
        handle_thick,
        handle_h,
        handle_thick * 0.5,
        spec.active,
    );
    if let Some(glyph) = spec.glyph {
        if !glyph.is_empty() && track_thick >= spec.glyph_size.max(12.0) {
            let icon_size = spec.glyph_size.max(12.0);
            let fits_active = active_w >= track_thick + 8.0;
            let base_x = if fits_active { track_x } else { inactive_x };
            let icon_cx = base_x + icon_size * 0.5 + 2.0;
            let ink = if fits_active {
                spec.glyph_active_ink
            } else {
                spec.glyph_idle_ink
            };
            scene.text_anchored(
                icon_cx,
                icon_vcenter(cy, icon_size),
                glyph,
                icon_size,
                400,
                ink,
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }
    }
    if let Some(bubble) = spec.bubble {
        if bubble.opacity > 0.001 {
            let text_w = crate::field::advance_width(bubble.label, bubble.font_size);
            let full_w = 36.0_f32.max(text_w + 20.0);
            let full_h = 30.0_f32.max(bubble.font_size * 2.1);
            let scale = bubble.scale.clamp(0.3, 1.4);
            let bw = full_w * scale;
            let bh = full_h * scale;
            let bottom = spec.row.y - 8.0;
            let bx = handle_x - bw * 0.5;
            let by = bottom - bh;
            let bg = [
                bubble.fill[0],
                bubble.fill[1],
                bubble.fill[2],
                bubble.opacity,
            ];
            let fg = [bubble.ink[0], bubble.ink[1], bubble.ink[2], bubble.opacity];
            scene.round_rect(bx, by, bw, bh, bh * 0.5, bg);
            scene.text_anchored(
                handle_x,
                text_vcenter(by + bh * 0.5, bubble.font_size * scale.max(0.5)),
                bubble.label,
                bubble.font_size * scale.max(0.5),
                500,
                fg,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }
}

/// Paints a horizontal Lucid lying slider.
pub fn paint_lucid_horizontal_slider(scene: &mut Scene, spec: &LucidSliderSpec<'_>) {
    paint_lyin_track(scene, spec, false);
}

/// Paints a vertical Lucid standing slider.
pub fn paint_lucid_vertical_slider(scene: &mut Scene, spec: &LucidSliderSpec<'_>) {
    paint_lyin_track(scene, spec, true);
}

/// Convenience theme-derived Lucid slider colours.
pub fn lucid_slider_colors(
    theme: &ThemePalette,
    muted: bool,
    glass_alpha: f32,
) -> (Rgba, Rgba, Rgba) {
    let active = if muted {
        rgba(theme.outline, 1.0)
    } else {
        rgba(theme.primary, 1.0)
    };
    let mut inactive = rgba(theme.surface_container_highest, 1.0);
    inactive[3] *= glass_alpha.clamp(0.0, 1.0);
    let on_active = rgba(theme.on_primary, 1.0);
    (active, inactive, on_active)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_slider_paints_track_thumb_and_bubble() {
        let theme = ThemePalette::default();
        let mut scene = Scene::new([0.0; 4]);
        paint_number_slider(
            &mut scene,
            &NumberSliderSpec {
                bounds: Rect::new(0.0, 50.0, 320.0, 44.0),
                fraction: 0.5,
                hot_t: 1.0,
                drag_t: 0.0,
                intervals: 4,
                label: "0.5x",
                accent: rgba(theme.primary, 1.0),
                inactive_base: rgba(theme.surface_container_highest, 1.0),
                inactive_hot: rgba(theme.secondary_container, 1.0),
                on_accent: rgba(theme.on_primary, 1.0),
                bubble_idle: rgba(theme.surface_container_highest, 1.0),
                bubble_idle_ink: rgba(theme.on_surface_variant, 1.0),
            },
        );
        assert!(scene.rects.len() >= 4);
        assert!(scene.texts.iter().any(|t| t.text == "0.5x"));
    }

    #[test]
    fn lucid_slider_draws_glyph_and_bubble() {
        let theme = ThemePalette::default();
        let mut scene = Scene::new([0.0; 4]);
        let (active, inactive, on_active) = lucid_slider_colors(&theme, false, 0.5);
        paint_lucid_horizontal_slider(
            &mut scene,
            &LucidSliderSpec {
                row: Rect::new(0.0, 40.0, 300.0, 50.0),
                track: Rect::new(10.0, 64.0, 280.0, 38.0),
                fraction: 0.5,
                grow: 1.0,
                handle_thickness: 4.0,
                active,
                inactive,
                state_alpha: 0.1,
                glyph: Some("volume_up"),
                glyph_size: 18.0,
                glyph_active_ink: on_active,
                glyph_idle_ink: rgba(theme.on_surface_variant, 1.0),
                bubble: Some(LucidBubble {
                    label: "50%",
                    opacity: 1.0,
                    scale: 1.0,
                    fill: rgba(theme.inverse_surface, 1.0),
                    ink: rgba(theme.inverse_on_surface, 1.0),
                    font_size: 13.0,
                }),
                outer_radius: 12.0,
                inner_radius: 2.0,
                gap: 5.0,
                track_rest: 38.0,
                handle_rest: 50.0,
                track_grow: 2.0,
                handle_grow: 4.0,
                stop_dot: true,
            },
        );
        assert!(scene.texts.iter().any(|t| t.text == "volume_up"));
        assert!(scene.texts.iter().any(|t| t.text == "50%"));
    }

    #[test]
    fn vertical_lucid_slider_keeps_inactive_track_above_handle_and_draws_glyph() {
        let theme = ThemePalette::default();
        let mut scene = Scene::new([0.0; 4]);
        let (active, inactive, on_active) = lucid_slider_colors(&theme, false, 0.5);
        let track = Rect::new(40.0, 20.0, 38.0, 200.0);
        paint_lucid_vertical_slider(
            &mut scene,
            &LucidSliderSpec {
                row: Rect::new(20.0, 10.0, 78.0, 260.0),
                track,
                fraction: 0.3,
                grow: 0.0,
                handle_thickness: 4.0,
                active,
                inactive,
                state_alpha: 0.0,
                glyph: Some("volume_down"),
                glyph_size: 20.0,
                glyph_active_ink: on_active,
                glyph_idle_ink: rgba(theme.on_surface_variant, 1.0),
                bubble: None,
                outer_radius: 12.0,
                inner_radius: 2.0,
                gap: 5.0,
                track_rest: 38.0,
                handle_rest: 50.0,
                track_grow: 2.0,
                handle_grow: 4.0,
                stop_dot: false,
            },
        );
        for r in &scene.rects {
            assert!(
                r.y >= track.y - 0.5 && r.y + r.h <= track.bottom() + 0.5,
                "vertical slider rect {r:?} escaped track {track:?}"
            );
        }
        assert!(scene.texts.iter().any(|t| t.text == "volume_down"));
    }
}
