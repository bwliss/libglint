// SPDX-License-Identifier: Apache-2.0
//! Segmented controls, radio buttons and shape-morphing toggle.

use crate::design::{lerp, lerp_rgb, SHAPE_L, STATE_DISABLED, STATE_HOVER, STATE_PRESSED};
use crate::render::{icon_vcenter, text_vcenter, FontFamily, Rect, Rgba, Scene, TextAnchor};
use crate::shapes::MaterialShape;
use crate::theme::{Rgb, ThemePalette};
use crate::widgets::rgba;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentedStyle {

    pub gap: f32,

    pub radius: f32,

    pub inner_radius: f32,

    pub font_size: f32,

    pub weight: u16,

    pub check_size: f32,

    pub enabled: bool,
}

impl Default for SegmentedStyle {
    fn default() -> Self {
        Self {
            gap: 2.0,
            radius: 20.0,
            inner_radius: 8.0,
            font_size: 14.0,
            weight: 500,
            check_size: 18.0,
            enabled: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentedColors {

    pub idle_bg: Rgba,

    pub selected_bg: Rgba,

    pub idle_ink: Rgba,

    pub selected_ink: Rgba,

    pub state_tint: Rgba,
}

impl SegmentedColors {

    pub fn from_theme(theme: &ThemePalette) -> Self {
        Self {
            idle_bg: rgba(theme.surface_container_highest, 1.0),
            selected_bg: rgba(theme.primary, 1.0),
            idle_ink: rgba(theme.on_surface, 1.0),
            selected_ink: rgba(theme.on_primary, 1.0),
            state_tint: rgba(theme.on_surface, 1.0),
        }
    }
}

pub fn segmented_rects(area: Rect, count: usize, style: &SegmentedStyle) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let gap = style.gap.max(0.0);
    let width = ((area.w - gap * (count.saturating_sub(1)) as f32) / count as f32).max(1.0);
    (0..count)
        .map(|index| Rect {
            x: area.x + index as f32 * (width + gap),
            y: area.y,
            w: width,
            h: area.h,
        })
        .collect()
}

pub fn segmented_hit(rects: &[Rect], x: f32, y: f32) -> Option<usize> {
    rects.iter().position(|rect| rect.contains(x, y))
}

#[allow(clippy::too_many_arguments)]
pub fn paint_segment(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    icon: Option<&'static str>,
    selected_t: f32,
    is_selected: bool,
    index: usize,
    count: usize,
    state_alpha: f32,
    style: &SegmentedStyle,
    colors: &SegmentedColors,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let sel = lerp(0.0, 1.0, selected_t.clamp(0.0, 1.0));
    let bg = lerp_rgba(colors.idle_bg, colors.selected_bg, sel);
    let edge = style.inner_radius + (style.radius - style.inner_radius) * sel;
    let left = if index == 0 { style.radius } else { edge };
    let right = if index + 1 == count {
        style.radius
    } else {
        edge
    };
    let radii = [left, right, right, left];
    scene.round_rect_radii(rect.x, rect.y, rect.w, rect.h, radii, bg);
    if state_alpha > 0.001 && style.enabled {
        scene.round_rect_radii(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radii,
            [
                colors.state_tint[0],
                colors.state_tint[1],
                colors.state_tint[2],
                state_alpha,
            ],
        );
    }
    let ink = lerp_rgba(colors.idle_ink, colors.selected_ink, sel);
    let ink = if style.enabled {
        ink
    } else {
        [ink[0], ink[1], ink[2], ink[3] * STATE_DISABLED]
    };
    let lg = crate::layout::centered_text_y(rect.cy(), style.font_size);
    let label_w = crate::desktop_widgets::text_width(label, style.font_size, style.weight);
    let icon_size = style.check_size.max(style.font_size * 1.2);
    let with_icon = icon.is_some() || (is_selected && label_w + icon_size + 8.0 <= rect.w);
    let (icon_cx, text_cx) = if with_icon {
        let total = icon_size + 6.0 + label_w;
        let start = rect.cx() - total * 0.5;
        (
            start + icon_size * 0.5,
            start + icon_size + 6.0 + label_w * 0.5,
        )
    } else {
        (rect.cx(), rect.cx())
    };
    if let Some(glyph) = icon {
        scene.text_anchored(
            icon_cx,
            icon_vcenter(rect.cy(), icon_size),
            glyph,
            icon_size,
            500,
            ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    } else if is_selected && with_icon {
        scene.text_anchored(
            icon_cx,
            icon_vcenter(rect.cy(), icon_size),
            "check",
            icon_size * sel.clamp(0.5, 1.0),
            500,
            [ink[0], ink[1], ink[2], ink[3] * sel],
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
    scene.text_anchored(
        text_cx,
        lg,
        label,
        style.font_size,
        style.weight,
        ink,
        FontFamily::Sans,
        TextAnchor::Center,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn paint_sliding_segment_group(
    scene: &mut Scene,
    rects: &[(Rect, String, bool)],
    selected_pos: f32,
    alpha: f32,
    theme: &ThemePalette,
    font_size: f32,
    selected_font_size: f32,
) {
    let Some((first, _, _)) = rects.first() else {
        return;
    };
    let last = rects.last().map(|(rect, _, _)| *rect).unwrap_or(*first);
    let group = Rect {
        x: first.x,
        y: first.y,
        w: last.right() - first.x,
        h: first.h,
    };
    let radius = group.h * 0.5;
    scene.round_rect(
        group.x,
        group.y,
        group.w,
        group.h,
        radius,
        [
            f32::from(theme.surface_container_highest[0]) / 255.0,
            f32::from(theme.surface_container_highest[1]) / 255.0,
            f32::from(theme.surface_container_highest[2]) / 255.0,
            alpha,
        ],
    );
    let fill = [
        f32::from(theme.primary_container[0]) / 255.0,
        f32::from(theme.primary_container[1]) / 255.0,
        f32::from(theme.primary_container[2]) / 255.0,
        alpha,
    ];
    if rects.len() > 1 {
        let max_idx = (rects.len() - 1) as f32;
        let clamped = selected_pos.clamp(0.0, max_idx);
        let lo = clamped.floor() as usize;
        let hi = (lo + 1).min(rects.len() - 1);
        let frac = clamped - lo as f32;
        let a = rects[lo].0;
        let b = rects[hi].0;
        let px = a.x + (b.x - a.x) * frac;
        let pw = a.w + (b.w - a.w) * frac;
        scene.round_rect(
            px + 2.0,
            a.y + 2.0,
            (pw - 4.0).max(1.0),
            (a.h - 4.0).max(1.0),
            (radius - 2.0).max(1.0),
            fill,
        );
    } else if rects[0].2 {
        let r = rects[0].0;
        scene.round_rect(
            r.x + 2.0,
            r.y + 2.0,
            (r.w - 4.0).max(1.0),
            (r.h - 4.0).max(1.0),
            (radius - 2.0).max(1.0),
            fill,
        );
    }
    for (rect, label, selected) in rects {
        let ink = if *selected {
            [
                f32::from(theme.on_primary_container[0]) / 255.0,
                f32::from(theme.on_primary_container[1]) / 255.0,
                f32::from(theme.on_primary_container[2]) / 255.0,
                alpha,
            ]
        } else {
            [
                f32::from(theme.on_surface_variant[0]) / 255.0,
                f32::from(theme.on_surface_variant[1]) / 255.0,
                f32::from(theme.on_surface_variant[2]) / 255.0,
                alpha,
            ]
        };
        let size = if *selected {
            selected_font_size
        } else {
            font_size
        };
        let weight = if *selected { 600 } else { 500 };
        let shown = crate::desktop_widgets::fit_text(label, size, weight, (rect.w - 8.0).max(1.0));
        scene.text_anchored(
            rect.cx(),
            text_vcenter(rect.cy(), size),
            shown,
            size,
            weight,
            ink,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_segmented_control(
    scene: &mut Scene,
    area: Rect,
    labels: &[&str],
    selected: Option<usize>,
    select_t: Option<&[f32]>,
    hovered: Option<usize>,
    pressed: Option<usize>,
    style: &SegmentedStyle,
    colors: &SegmentedColors,
) {
    let rects = segmented_rects(area, labels.len(), style);
    for (index, (rect, label)) in rects.iter().zip(labels.iter()).enumerate() {
        let sel = select_t
            .and_then(|values| values.get(index))
            .copied()
            .unwrap_or_else(|| f32::from(selected == Some(index)));
        let state = if pressed == Some(index) {
            STATE_PRESSED
        } else if hovered == Some(index) {
            STATE_HOVER
        } else {
            0.0
        };
        paint_segment(
            scene,
            *rect,
            label,
            None,
            sel,
            selected == Some(index),
            index,
            labels.len(),
            state,
            style,
            colors,
        );
    }
}

pub fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadioStyle {

    pub size: f32,

    pub font_size: f32,

    pub weight: u16,

    pub gap: f32,

    pub enabled: bool,
}

impl Default for RadioStyle {
    fn default() -> Self {
        Self {
            size: 20.0,
            font_size: 14.0,
            weight: 500,
            gap: 10.0,
            enabled: true,
        }
    }
}

pub fn paint_radio(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    selected: bool,
    hovered: bool,
    style: &RadioStyle,
    theme: &ThemePalette,
) {
    let d = style.size;
    let cx = rect.x + d * 0.5;
    let cy = rect.cy();
    let accent = if style.enabled {
        theme.primary
    } else {
        theme.on_surface
    };
    if hovered && style.enabled {
        scene.circle(
            cx,
            cy,
            d * 0.5 + 6.0,
            rgba(theme.on_surface, STATE_HOVER * 0.5),
        );
    }
    scene.outlined_round_rect(
        cx - d * 0.5,
        cy - d * 0.5,
        d,
        d,
        d * 0.5,
        2.0,
        [0.0; 4],
        rgba(accent, if style.enabled { 1.0 } else { STATE_DISABLED }),
    );
    if selected {
        scene.circle(
            cx,
            cy,
            d * 0.27,
            rgba(accent, if style.enabled { 1.0 } else { STATE_DISABLED }),
        );
    }
    if !label.is_empty() {
        scene.text(
            rect.x + d + style.gap,
            text_vcenter(cy, style.font_size),
            label,
            style.font_size,
            style.weight,
            rgba(
                theme.on_surface,
                if style.enabled { 1.0 } else { STATE_DISABLED },
            ),
            FontFamily::Sans,
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileStyle {

    pub icon_size: f32,

    pub label_size: f32,

    pub label_weight: u16,

    pub radius: f32,

    pub off_shape: MaterialShape,

    pub on_shape: MaterialShape,

    pub icon_box: f32,

    pub enabled: bool,
}

impl Default for TileStyle {
    fn default() -> Self {
        Self {
            icon_size: 22.0,
            label_size: 12.0,
            label_weight: 500,
            radius: SHAPE_L,
            off_shape: MaterialShape::Circle,
            on_shape: MaterialShape::Cookie9Sided,
            icon_box: 40.0,
            enabled: true,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_shape_toggle(
    scene: &mut Scene,
    rect: Rect,
    progress: f32,
    off_shape: MaterialShape,
    on_shape: MaterialShape,
    fill: Rgba,
    checked_radius: f32,
    morph_enabled: bool,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let t = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if morph_enabled {
        scene.shape_morph_rotated(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            off_shape,
            on_shape,
            t,
            if t > 0.5 { 0.0 } else { -60.0 },
            fill,
        );
    } else {
        let radius = if t > 0.5 {
            checked_radius.min(rect.h * 0.5)
        } else {
            rect.w.min(rect.h) * 0.5
        };
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, fill);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_toggle_tile(
    scene: &mut Scene,
    rect: Rect,
    icon: &str,
    label: &str,
    on: bool,
    progress: f32,
    hovered: bool,
    pressed: bool,
    style: &TileStyle,
    theme: &ThemePalette,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let t = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        f32::from(on)
    };
    let active = if on {
        theme.primary
    } else {
        theme.surface_container_highest
    };
    let idle = theme.surface_container_highest;
    let fill_rgb = lerp_rgb(idle, active, t);
    let alpha = if style.enabled { 1.0 } else { STATE_DISABLED };
    scene.outlined_round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        style.radius,
        1.0,
        rgba(theme.surface_container_high, 0.72 * alpha),
        rgba(theme.outline_variant, 0.35 * alpha),
    );
    if hovered && style.enabled {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            style.radius,
            rgba(
                theme.on_surface,
                if pressed {
                    STATE_PRESSED
                } else {
                    STATE_HOVER * 0.55
                },
            ),
        );
    }
    let box_size = style.icon_box.min(rect.w.max(1.0));
    let cx = rect.cx();
    let cy = rect.y + rect.h * 0.42;
    let ink = lerp_rgb(theme.on_surface_variant, theme.on_primary, t);
    scene.material_shape_bordered(
        cx - box_size * 0.5,
        cy - box_size * 0.5,
        box_size,
        box_size,
        if on { style.on_shape } else { style.off_shape },
        rgba(fill_rgb, alpha),
        0.0,
        [0.0; 4],
    );
    scene.text_anchored(
        cx,
        icon_vcenter(cy, style.icon_size),
        icon,
        style.icon_size,
        400,
        rgba(ink, alpha),
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if !label.is_empty() {
        let shown = crate::desktop_widgets::fit_text(
            label,
            style.label_size,
            style.label_weight,
            (rect.w - 12.0).max(1.0),
        );
        scene.text_anchored(
            cx,
            text_vcenter(rect.y + rect.h * 0.78, style.label_size),
            shown,
            style.label_size,
            style.label_weight,
            rgba(theme.on_surface, alpha),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
}

pub fn rgb_with_alpha(color: Rgb, alpha: f32) -> Rgba {
    rgba(color, alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segmented_rects_and_hit_agree() {
        let style = SegmentedStyle::default();
        let rects = segmented_rects(Rect::new(0.0, 0.0, 304.0, 40.0), 3, &style);
        assert_eq!(rects.len(), 3);
        assert_eq!(segmented_hit(&rects, rects[1].cx(), rects[1].cy()), Some(1));
        assert_eq!(segmented_hit(&rects, -10.0, 0.0), None);
    }

    #[test]
    fn segmented_radio_and_tile_paint_text_and_shapes() {
        let theme = ThemePalette::default();
        let colors = SegmentedColors::from_theme(&theme);
        let mut scene = Scene::new([0.0; 4]);
        paint_segmented_control(
            &mut scene,
            Rect::new(0.0, 0.0, 200.0, 40.0),
            &["Auto", "Dark", "Light"],
            Some(2),
            None,
            None,
            None,
            &SegmentedStyle::default(),
            &colors,
        );
        assert!(scene.texts.iter().any(|t| t.text == "Light"));
        paint_radio(
            &mut scene,
            Rect::new(0.0, 50.0, 200.0, 24.0),
            "Option",
            true,
            false,
            &RadioStyle::default(),
            &theme,
        );
        assert!(scene.texts.iter().any(|t| t.text == "Option"));
        paint_toggle_tile(
            &mut scene,
            Rect::new(0.0, 80.0, 120.0, 100.0),
            "wifi",
            "Wi-Fi",
            true,
            1.0,
            false,
            false,
            &TileStyle::default(),
            &theme,
        );
        assert!(scene.texts.iter().any(|t| t.text == "Wi-Fi"));
        assert!(!scene.shapes.is_empty());
    }
}
