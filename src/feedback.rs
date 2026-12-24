// SPDX-License-Identifier: Apache-2.0
//! Progress, gauges, sparklines, badges, avatars and empty states.
//!
//! These are display widgets shared by every Glint host. They are pure
//! scene emitters: callers own value springs, hover states and data models.

use std::f32::consts::TAU;
use std::sync::Arc;

use crate::desktop_widgets::{fit_text, text_width};
use crate::icons::IconAsset;
use crate::render::{
    icon_vcenter, text_vcenter, FontFamily, Rect, Rgba, Scene, ShapeItem, ShapeSource, TextAnchor,
};
use crate::shapes::{Cubic, ShapeGeometry};
use crate::theme::ThemePalette;
use crate::widgets::rgba;

/// Style for a determinate horizontal progress bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearProgressStyle {
    /// Thickness in logical pixels.
    pub height: f32,
    /// Corner radius; negative uses half the height.
    pub radius: f32,
    /// Track fill.
    pub track: Rgba,
    /// Active fill.
    pub active: Rgba,
    /// Minimum active segment length when progress is non-zero.
    pub min_active: f32,
}

impl LinearProgressStyle {
    /// Creates a pill progress bar style for the supplied theme.
    pub fn from_theme(theme: &ThemePalette, height: f32, track_alpha: f32) -> Self {
        Self {
            height,
            radius: height * 0.5,
            track: rgba(theme.surface_container_highest, track_alpha),
            active: rgba(theme.primary, 1.0),
            min_active: height,
        }
    }
}

/// Paints a determinate linear progress bar at `fraction` (`0..=1`).
pub fn paint_linear_progress(
    scene: &mut Scene,
    rect: Rect,
    fraction: f32,
    style: &LinearProgressStyle,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let f = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let radius = if style.radius < 0.0 {
        rect.h * 0.5
    } else {
        style.radius.min(rect.h * 0.5)
    };
    scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, style.track);
    if f > 0.0 && style.active[3] > 0.0 {
        let active_w = (f * rect.w).max(style.min_active.min(rect.w)).min(rect.w);
        scene.round_rect(rect.x, rect.y, active_w, rect.h, radius, style.active);
    }
}

/// Style for a circular progress ring or gauge arc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingProgressStyle {
    /// Stroke thickness in logical pixels.
    pub thickness: f32,
    /// Track ring colour; use alpha `0.0` to omit the track.
    pub track: Rgba,
    /// Active arc colour.
    pub active: Rgba,
    /// Start angle in radians (`0` is 3 o'clock, `-PI/2` is 12 o'clock).
    pub start_angle: f32,
    /// Clockwise sweep at `fraction == 1`.
    pub full_sweep: f32,
}

impl RingProgressStyle {
    /// A full-circle ring starting at 12 o'clock.
    pub fn full(theme: &ThemePalette, thickness: f32, track_alpha: f32) -> Self {
        Self {
            thickness,
            track: rgba(theme.surface_container_highest, track_alpha),
            active: rgba(theme.primary, 1.0),
            start_angle: -std::f32::consts::FRAC_PI_2,
            full_sweep: TAU,
        }
    }
}

/// Paints a circular progress ring inside the supplied square bounds.
pub fn paint_ring_progress(
    scene: &mut Scene,
    rect: Rect,
    fraction: f32,
    style: &RingProgressStyle,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let thickness = style.thickness.clamp(0.5, rect.w.min(rect.h) * 0.5);
    if style.track[3] > 0.0 {
        scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            rect.w.min(rect.h) * 0.5,
            thickness,
            [0.0; 4],
            style.track,
        );
    }
    let f = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if f > 0.001 && style.active[3] > 0.0 {
        scene.ring_arc(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            thickness,
            style.start_angle,
            style.full_sweep * f,
            style.active,
        );
    }
}

/// A compact metric gauge: progress ring with a centred value and labels.
#[derive(Clone, Debug, PartialEq)]
pub struct GaugeSpec<'a> {
    /// Cell bounds (ring and labels are centred inside it).
    pub cell: Rect,
    /// Ring bounds inside `cell`.
    pub ring: Rect,
    /// `0..=1` progress fraction.
    pub value: f32,
    /// Main value text shown in the ring centre.
    pub center: &'a str,
    /// Label below the ring.
    pub label: &'a str,
    /// Secondary detail below the label.
    pub detail: &'a str,
    /// Ring thickness in logical pixels.
    pub thickness: f32,
    /// Center text size.
    pub center_size: f32,
    /// Label text size.
    pub label_size: f32,
    /// Detail text size.
    pub detail_size: f32,
    /// Whether the gauge is in an error state (uses theme error).
    pub error: bool,
}

/// Paints a [`GaugeSpec`] using the active theme palette.
pub fn paint_gauge(scene: &mut Scene, spec: &GaugeSpec<'_>, theme: &ThemePalette) {
    let tone = if spec.error {
        theme.error
    } else {
        theme.primary
    };
    let thickness = spec
        .thickness
        .clamp(1.0, spec.ring.w.min(spec.ring.h) * 0.25);
    paint_ring_progress(
        scene,
        spec.ring,
        spec.value,
        &RingProgressStyle {
            thickness,
            track: rgba(theme.surface_container_highest, 0.92),
            active: rgba(tone, 1.0),
            start_angle: -std::f32::consts::FRAC_PI_2,
            full_sweep: TAU,
        },
    );
    if !spec.center.is_empty() {
        scene.text_anchored(
            spec.ring.cx(),
            text_vcenter(spec.ring.cy(), spec.center_size),
            spec.center,
            spec.center_size,
            700,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
    let label_y = spec.ring.bottom() + 3.0;
    if !spec.label.is_empty() {
        let shown = fit_text(spec.label, spec.label_size, 560, spec.cell.w.max(1.0));
        scene.text_anchored(
            spec.cell.cx(),
            label_y,
            shown,
            spec.label_size,
            560,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
    if !spec.detail.is_empty() {
        let shown = fit_text(spec.detail, spec.detail_size, 450, spec.cell.w.max(1.0));
        scene.text_anchored(
            spec.cell.cx(),
            label_y + spec.label_size * 1.32,
            shown,
            spec.detail_size,
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
}

/// Style for a sparkline / line chart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SparklineStyle {
    /// Stroke width in logical pixels.
    pub width: f32,
    /// Line colour.
    pub color: Rgba,
    /// Optional area fill below the line.
    pub fill: Option<Rgba>,
    /// Fraction of the plot height reserved as bottom padding (`0..=1`).
    pub baseline: f32,
}

/// Paints a sparkline polyline from `values`, normalised to the local min/max.
pub fn paint_sparkline(scene: &mut Scene, rect: Rect, values: &[f32], style: &SparklineStyle) {
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    for &v in values {
        if v.is_finite() {
            min = min.min(v);
            max = max.max(v);
        }
    }
    if min.is_finite() && max.is_finite() {
        paint_sparkline_range(scene, rect, values, min, max, style);
    }
}

/// Paints a sparkline with an explicit value range (`min..=max`), for charts
/// that share one scale across multiple series.
pub fn paint_sparkline_range(
    scene: &mut Scene,
    rect: Rect,
    values: &[f32],
    min: f32,
    max: f32,
    style: &SparklineStyle,
) {
    if rect.w <= 1.0 || rect.h <= 1.0 || values.len() < 2 {
        return;
    }
    let span = (max - min).max(1e-4);
    let base = style.baseline.clamp(0.0, 0.5);
    let usable_h = rect.h * (1.0 - base * 2.0);
    let points: Vec<(f32, f32)> = values
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let x = rect.x + rect.w * i as f32 / (values.len() - 1) as f32;
            let norm = if v.is_finite() {
                ((v - min) / span).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (x, rect.bottom() - base * rect.h - norm * usable_h)
        })
        .collect();
    if let Some(fill) = style.fill {
        let mut poly = Vec::with_capacity(points.len() + 2);
        poly.push((points[0].0, rect.bottom()));
        poly.extend(points.iter().copied());
        poly.push((points[points.len() - 1].0, rect.bottom()));
        if let Some(outline) = polygon_outline(&poly, rect) {
            scene.shape(ShapeItem {
                x: rect.x,
                y: rect.y,
                w: rect.w,
                h: rect.h,
                source: ShapeSource::Outline(Arc::new(outline)),
                fill,
                border: None,
                rotation: 0.0,
            });
        }
    }
    let width = style.width.max(1.0);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len = (dx * dx + dy * dy).sqrt();
        if len <= 1e-4 {
            continue;
        }
        let nx = -dy / len * width * 0.5;
        let ny = dx / len * width * 0.5;
        let quad = [
            (a.0 + nx, a.1 + ny),
            (b.0 + nx, b.1 + ny),
            (b.0 - nx, b.1 - ny),
            (a.0 - nx, a.1 - ny),
        ];
        let min_x = quad.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
        let max_x = quad.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
        let min_y = quad.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let max_y = quad.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
        let bounds = Rect::new(
            min_x,
            min_y,
            (max_x - min_x).max(0.5),
            (max_y - min_y).max(0.5),
        );
        if let Some(outline) = polygon_outline(&quad, bounds) {
            scene.shape(ShapeItem {
                x: bounds.x,
                y: bounds.y,
                w: bounds.w,
                h: bounds.h,
                source: ShapeSource::Outline(Arc::new(outline)),
                fill: style.color,
                border: None,
                rotation: 0.0,
            });
        }
    }
}

/// Badge visual state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BadgeKind {
    /// Small notification dot.
    Dot,
    /// Pill showing a count or short label.
    Count,
}

/// Badge geometry and colours.
#[derive(Clone, Debug, PartialEq)]
pub struct BadgeSpec<'a> {
    /// Badge style.
    pub kind: BadgeKind,
    /// Text shown for `Count` badges.
    pub label: &'a str,
    /// Background fill.
    pub fill: Rgba,
    /// Text ink.
    pub ink: Rgba,
    /// Text size for count badges.
    pub font_size: f32,
    /// Minimum pill height/dot diameter.
    pub size: f32,
    /// Horizontal padding for count badges.
    pub pad_x: f32,
}

/// Returns the painted rect for a badge anchored at `anchor` (top-right of
/// the parent). `align_right` keeps the badge inside `bounds`.
pub fn badge_rect(
    anchor: (f32, f32),
    label: &str,
    size: f32,
    font_size: f32,
    pad_x: f32,
    kind: BadgeKind,
) -> Rect {
    match kind {
        BadgeKind::Dot => Rect::new(anchor.0, anchor.1, size, size),
        BadgeKind::Count => {
            let text_w = text_width(label, font_size, 650);
            let w = (text_w + pad_x * 2.0).max(size);
            Rect::new(anchor.0, anchor.1, w, size)
        }
    }
}

/// Paints a notification badge at its top-left rect.
pub fn paint_badge(scene: &mut Scene, rect: Rect, spec: &BadgeSpec<'_>) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.h * 0.5, spec.fill);
    if matches!(spec.kind, BadgeKind::Count) && !spec.label.is_empty() {
        let shown = fit_text(spec.label, spec.font_size, 650, (rect.w - 2.0).max(1.0));
        scene.text_anchored(
            rect.cx(),
            text_vcenter(rect.cy(), spec.font_size),
            shown,
            spec.font_size,
            650,
            spec.ink,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
}

/// Avatar visual: either an image asset or a generated initials disc.
#[derive(Clone, Debug)]
pub struct AvatarSpec<'a> {
    /// Bounds of the avatar (square).
    pub rect: Rect,
    /// Initials when no image is supplied.
    pub initials: &'a str,
    /// Optional raster avatar.
    pub image: Option<Arc<IconAsset>>,
    /// Background container colour.
    pub background: Rgba,
    /// Initials ink colour.
    pub ink: Rgba,
    /// Initials font size.
    pub font_size: f32,
}

/// Paints a circular avatar with image or initials fallback.
pub fn paint_avatar(scene: &mut Scene, spec: &AvatarSpec<'_>) {
    let rect = spec.rect;
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let radius = rect.w.min(rect.h) * 0.5;
    if let Some(image) = &spec.image {
        scene.image_rounded(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            Arc::clone(image),
            1.0,
        );
    } else {
        scene.circle(rect.cx(), rect.cy(), radius, spec.background);
        if !spec.initials.is_empty() {
            scene.text_anchored(
                rect.cx(),
                text_vcenter(rect.cy(), spec.font_size),
                spec.initials,
                spec.font_size,
                600,
                spec.ink,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }
}

/// Style for a standard empty-state illustration + copy block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmptyStateStyle {
    /// Icon size in logical pixels.
    pub icon_size: f32,
    /// Title font size.
    pub title_size: f32,
    /// Body font size.
    pub body_size: f32,
    /// Text/icon ink.
    pub ink: Rgba,
    /// Secondary ink.
    pub dim: Rgba,
}

/// Paints a centred empty-state block (icon, title, optional body) inside `area`.
pub fn paint_empty_state(
    scene: &mut Scene,
    area: Rect,
    icon: &str,
    title: &str,
    body: &str,
    style: &EmptyStateStyle,
) {
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let has_body = !body.is_empty();
    let gap = 8.0;
    let body_h = if has_body {
        style.body_size * 1.32 + gap
    } else {
        0.0
    };
    let total_h = style.icon_size + gap + style.title_size * 1.25 + body_h;
    let mut y = area.cy() - total_h * 0.5;
    if !icon.is_empty() {
        scene.text_anchored(
            area.cx(),
            icon_vcenter(y + style.icon_size * 0.5, style.icon_size),
            icon,
            style.icon_size,
            400,
            style.ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.icon_fill(1.0);
    }
    y += style.icon_size + gap;
    let shown_title = fit_text(title, style.title_size, 600, (area.w - 24.0).max(1.0));
    scene.text_anchored(
        area.cx(),
        text_vcenter(y + style.title_size * 0.5, style.title_size),
        shown_title,
        style.title_size,
        600,
        style.ink,
        FontFamily::Sans,
        TextAnchor::Center,
    );
    if has_body {
        y += style.title_size * 1.25 + gap;
        let shown_body = fit_text(body, style.body_size, 450, (area.w - 24.0).max(1.0));
        scene.text_anchored(
            area.cx(),
            text_vcenter(y + style.body_size * 0.5, style.body_size),
            shown_body,
            style.body_size,
            450,
            style.dim,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
}

fn polygon_outline(points: &[(f32, f32)], bounds: Rect) -> Option<ShapeGeometry> {
    if points.len() < 3 || bounds.w <= 0.0 || bounds.h <= 0.0 {
        return None;
    }
    let norm = |p: (f32, f32)| [(p.0 - bounds.x) / bounds.w, (p.1 - bounds.y) / bounds.h];
    let mut cubics = Vec::with_capacity(points.len());
    for i in 0..points.len() {
        let a = norm(points[i]);
        let b = norm(points[(i + 1) % points.len()]);
        cubics.push(Cubic::straight_line(a[0], a[1], b[0], b[1]));
    }
    Some(ShapeGeometry::new(cubics, [0.5, 0.5]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_clamps_and_paints_track_and_active() {
        let mut scene = Scene::new([0.0; 4]);
        let style = LinearProgressStyle::from_theme(&ThemePalette::default(), 6.0, 0.9);
        paint_linear_progress(&mut scene, Rect::new(0.0, 0.0, 100.0, 6.0), 0.5, &style);
        assert_eq!(scene.rects.len(), 2);
        assert!((scene.rects[1].w - 50.0).abs() < 0.01);
    }

    #[test]
    fn ring_and_gauge_draw_arc_and_labels() {
        let mut scene = Scene::new([0.0; 4]);
        let style = RingProgressStyle::full(&ThemePalette::default(), 4.0, 0.9);
        paint_ring_progress(&mut scene, Rect::new(0.0, 0.0, 60.0, 60.0), 0.25, &style);
        assert!(scene
            .rects
            .iter()
            .any(|r| matches!(r.mask, crate::render::RectMask::RingArc { .. })));
        let mut gauge = Scene::new([0.0; 4]);
        paint_gauge(
            &mut gauge,
            &GaugeSpec {
                cell: Rect::new(0.0, 0.0, 80.0, 100.0),
                ring: Rect::new(10.0, 10.0, 60.0, 60.0),
                value: 0.5,
                center: "50%",
                label: "CPU",
                detail: "4 cores",
                thickness: 4.0,
                center_size: 14.0,
                label_size: 11.0,
                detail_size: 10.0,
                error: false,
            },
            &ThemePalette::default(),
        );
        assert!(gauge.texts.iter().any(|t| t.text == "CPU"));
    }

    #[test]
    fn sparkline_badge_avatar_and_empty_state_emit_items() {
        let mut scene = Scene::new([0.0; 4]);
        paint_sparkline(
            &mut scene,
            Rect::new(0.0, 0.0, 100.0, 40.0),
            &[1.0, 4.0, 2.0, 8.0],
            &SparklineStyle {
                width: 2.0,
                color: [1.0; 4],
                fill: Some([1.0, 1.0, 1.0, 0.2]),
                baseline: 0.1,
            },
        );
        let rect = badge_rect((0.0, 0.0), "3", 16.0, 10.0, 4.0, BadgeKind::Count);
        paint_badge(
            &mut scene,
            rect,
            &BadgeSpec {
                kind: BadgeKind::Count,
                label: "3",
                fill: [1.0, 0.0, 0.0, 1.0],
                ink: [1.0; 4],
                font_size: 10.0,
                size: 16.0,
                pad_x: 4.0,
            },
        );
        paint_avatar(
            &mut scene,
            &AvatarSpec {
                rect: Rect::new(0.0, 0.0, 40.0, 40.0),
                initials: "BU",
                image: None,
                background: [0.2, 0.2, 0.2, 1.0],
                ink: [1.0; 4],
                font_size: 14.0,
            },
        );
        paint_empty_state(
            &mut scene,
            Rect::new(0.0, 0.0, 200.0, 120.0),
            "search_off",
            "Nothing here",
            "Try another query",
            &EmptyStateStyle {
                icon_size: 32.0,
                title_size: 16.0,
                body_size: 12.0,
                ink: [1.0; 4],
                dim: [1.0, 1.0, 1.0, 0.6],
            },
        );
        assert!(!scene.shapes.is_empty());
        assert!(scene.texts.iter().any(|t| t.text == "3"));
        assert!(scene.texts.iter().any(|t| t.text == "BU"));
        assert!(scene.texts.iter().any(|t| t.text == "Nothing here"));
    }
}
