// SPDX-License-Identifier: Apache-2.0
//! Interactive easing editors: a cubic-bezier curve editor and a
//! physical spring editor, both with a live motion preview and
//! Material 3 preset chips.
//!
//! The widgets are stateless paint + hit-test helpers in the usual
//! Glint style: the caller owns drag state and the preview clock
//! (`preview_t` is a `0..=1` loop phase). Plot geometry is shared
//! between paint and hit-testing through the `*_plot_rect` helpers
//! so handles always sit exactly under the pointer.

use crate::motion::{CubicBezier, SpringParams};
use crate::render::{text_vcenter, FontFamily, Rect, Rgba, Scene, TextAnchor};

/// Y range shown in the curve plot (allows overshoot/anticipation).
const CURVE_Y_MIN: f32 = -0.35;
/// See [`CURVE_Y_MIN`].
const CURVE_Y_MAX: f32 = 1.35;
/// Y range shown in the spring plot (unit step response).
const SPRING_Y_MIN: f32 = -0.15;
/// See [`SPRING_Y_MIN`].
const SPRING_Y_MAX: f32 = 1.25;

/// Named cubic-bezier presets (M3 motion tokens + CSS staples).
pub const CURVE_PRESETS: [(&str, CubicBezier); 6] = [
    ("Emph", CubicBezier::new(0.05, 0.9, 0.1, 1.12)),
    ("Decel", CubicBezier::new(0.05, 0.7, 0.1, 1.0)),
    ("Accel", CubicBezier::new(0.3, 0.0, 0.8, 0.15)),
    ("Quad", CubicBezier::new(0.25, 0.46, 0.45, 0.94)),
    ("Std", CubicBezier::new(0.2, 0.0, 0.0, 1.0)),
    ("Linear", CubicBezier::new(0.0, 0.0, 1.0, 1.0)),
];

/// Named spring presets: Hyprland's reflow plus M3-token conversions
/// (mass 1, `c = 2 * ζ * sqrt(k)`).
pub const SPRING_PRESETS: [(&str, SpringParams); 5] = [
    ("Reflow", SpringParams::new(190.0, 21.0, 1.0)),
    ("Snappy", SpringParams::new(800.0, 33.9, 1.0)),
    ("Standard", SpringParams::new(380.0, 31.2, 1.0)),
    ("Gentle", SpringParams::new(200.0, 22.6, 1.0)),
    ("Bouncy", SpringParams::new(120.0, 7.7, 1.0)),
];

fn plot_rect(rect: Rect) -> Rect {
    let pad = 10.0;
    Rect::new(
        rect.x + pad,
        rect.y + pad,
        (rect.w - pad * 2.0).max(40.0),
        (rect.h - 92.0).max(40.0),
    )
}

fn preview_track_rect(rect: Rect) -> Rect {
    Rect::new(
        rect.x + 14.0,
        rect.bottom() - 58.0,
        (rect.w - 28.0).max(40.0),
        14.0,
    )
}

fn preset_chip_rects(count: usize, rect: Rect) -> Vec<Rect> {
    let y = rect.bottom() - 34.0;
    let gap = 6.0;
    let total_w = (rect.w - 20.0).max(40.0);
    let chip_w = (total_w - gap * (count.max(1) - 1) as f32) / count.max(1) as f32;
    (0..count)
        .map(|i| {
            Rect::new(
                rect.x + 10.0 + i as f32 * (chip_w + gap),
                y,
                chip_w,
                24.0,
            )
        })
        .collect()
}

fn curve_value_to_xy(plot: Rect, x: f32, y: f32) -> (f32, f32) {
    let px = plot.x + x.clamp(0.0, 1.0) * plot.w;
    let t = ((y - CURVE_Y_MIN) / (CURVE_Y_MAX - CURVE_Y_MIN)).clamp(0.0, 1.0);
    (px, plot.bottom() - t * plot.h)
}

fn spring_value_to_xy(plot: Rect, frac_x: f32, value: f32) -> (f32, f32) {
    let px = plot.x + frac_x.clamp(0.0, 1.0) * plot.w;
    let t = ((value - SPRING_Y_MIN) / (SPRING_Y_MAX - SPRING_Y_MIN)).clamp(0.0, 1.0);
    (px, plot.bottom() - t * plot.h)
}

fn dot_line(
    scene: &mut Scene,
    from: (f32, f32),
    to: (f32, f32),
    spacing: f32,
    radius: f32,
    color: Rgba,
) {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let len = (dx * dx + dy * dy).sqrt();
    let steps = (len / spacing.max(0.5)).ceil().max(1.0) as i32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        scene.circle(from.0 + dx * t, from.1 + dy * t, radius, color);
    }
}

/// Readout label with a backing chip so the curve can never strike
/// through the numbers.
fn paint_readout(scene: &mut Scene, plot: Rect, text: &str, chip: Rgba, ink: Rgba) {
    // The field-metrics estimate can undershoot wide faces; take the
    // larger of it and a per-character mono estimate.
    let w = (crate::field::advance_width(text, 10.5) * 1.5)
        .max(text.chars().count() as f32 * 7.6)
        + 12.0;
    let x = plot.right() - w - 14.0;
    scene.round_rect(x, plot.y + 4.0, w + 10.0, 18.0, 9.0, chip);
    scene.text_anchored(
        plot.right() - 11.0,
        text_vcenter(plot.y + 13.0, 10.5),
        text,
        10.5,
        500,
        ink,
        FontFamily::Mono,
        TextAnchor::End,
    );
}

fn paint_preview_track(
    scene: &mut Scene,
    rect: Rect,
    eased: f32,
    track: Rgba,
    preview: Rgba,
    enabled: bool,
) {
    let alpha = if enabled { 1.0 } else { 0.4 };
    let tr = preview_track_rect(rect);
    scene.round_rect(tr.x, tr.y, tr.w, tr.h, tr.h * 0.5, track);
    let frac = eased.clamp(0.0, 1.0);
    if frac > 0.001 {
        scene.round_rect(
            tr.x,
            tr.y,
            (tr.w * frac).max(tr.h),
            tr.h,
            tr.h * 0.5,
            with_alpha(preview, alpha),
        );
    }
    // Thumb rides the unclamped eased value so overshoot visibly
    // travels past the track end (and anticipation backs before it).
    let thumb_t = eased.clamp(-0.08, 1.08);
    let cx = tr.x + tr.h * 0.5 + thumb_t * (tr.w - tr.h);
    let cy = tr.cy();
    scene.circle(cx, cy, 8.0, with_alpha(preview, alpha));
    scene.circle(cx, cy, 3.0, [1.0, 1.0, 1.0, alpha]);
}

fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    [color[0], color[1], color[2], alpha]
}

fn preset_selected_curve(value: CubicBezier, preset: CubicBezier) -> bool {
    (value.x1 - preset.x1).abs() < 0.005
        && (value.y1 - preset.y1).abs() < 0.005
        && (value.x2 - preset.x2).abs() < 0.005
        && (value.y2 - preset.y2).abs() < 0.005
}

fn preset_selected_spring(value: SpringParams, preset: SpringParams) -> bool {
    (value.stiffness - preset.stiffness).abs() < 0.6
        && (value.damping - preset.damping).abs() < 0.3
        && (value.mass - preset.mass).abs() < 0.01
}

fn paint_preset_chips(
    scene: &mut Scene,
    rect: Rect,
    labels: &[&str],
    selected: usize,
    idle: Rgba,
    idle_ink: Rgba,
    active: Rgba,
    on_active: Rgba,
    enabled: bool,
) {
    let alpha = if enabled { 1.0 } else { 0.4 };
    for (i, (label, chip)) in labels.iter().zip(preset_chip_rects(labels.len(), rect)).enumerate() {
        if i == selected {
            scene.round_rect(chip.x, chip.y, chip.w, chip.h, chip.h * 0.5, with_alpha(active, alpha));
            scene.text_anchored(
                chip.cx(),
                text_vcenter(chip.cy(), 11.0),
                *label,
                11.0,
                600,
                with_alpha(on_active, alpha),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        } else {
            scene.round_rect(chip.x, chip.y, chip.w, chip.h, chip.h * 0.5, with_alpha(idle, alpha));
            scene.text_anchored(
                chip.cx(),
                text_vcenter(chip.cy(), 11.0),
                *label,
                11.0,
                500,
                with_alpha(idle_ink, alpha),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }
}

/// Paint-time colours/geometry for the curve editor.
#[derive(Clone, Debug)]
pub struct CurveEditorSpec<'a> {
    /// Full editor rect (plot + preview + presets inside).
    pub rect: Rect,
    /// Current curve value.
    pub value: CubicBezier,
    /// Plot panel fill.
    pub panel: Rgba,
    /// Curve stroke colour.
    pub curve: Rgba,
    /// Handle fill colour.
    pub handle: Rgba,
    /// Grid line colour.
    pub grid: Rgba,
    /// Preview track idle colour.
    pub track: Rgba,
    /// Preview accent (fill, thumb, active chip).
    pub preview: Rgba,
    /// Ink on the preview accent.
    pub on_preview: Rgba,
    /// Idle preset chip fill.
    pub chip_idle: Rgba,
    /// Label ink.
    pub ink: Rgba,
    /// Loop phase `0..=1` for the motion preview.
    pub preview_t: f32,
    /// Handle currently being dragged (`0` or `1`), if any.
    pub active_handle: Option<usize>,
    /// Whether the editor is interactive/bright.
    pub enabled: bool,
    /// Optional hovered-handle highlight (`0` or `1`).
    pub hover_handle: Option<usize>,
    /// Unused lifetime anchor for symmetry with other specs.
    pub _marker: std::marker::PhantomData<&'a ()>,
}

/// Paints the cubic-bezier editor (plot, handles, preview, presets).
pub fn paint_curve_editor(scene: &mut Scene, spec: &CurveEditorSpec<'_>) {
    let rect = spec.rect;
    let alpha = if spec.enabled { 1.0 } else { 0.4 };
    let plot = plot_rect(rect);
    scene.round_rect(plot.x, plot.y, plot.w, plot.h, 12.0, with_alpha(spec.panel, alpha));
    // Grid: horizontal 0 / 0.5 / 1 and vertical middle.
    for gy in [0.0f32, 0.5, 1.0] {
        let (_, y) = curve_value_to_xy(plot, 0.0, gy);
        for x in (0..28).map(|i| plot.x + 6.0 + i as f32 * (plot.w - 12.0) / 27.0) {
            scene.circle(x, y, 1.0, with_alpha(spec.grid, alpha));
        }
    }
    let (mid_x, _) = curve_value_to_xy(plot, 0.5, 0.0);
    for i in 0..16 {
        let y = plot.y + 6.0 + i as f32 * (plot.h - 12.0) / 15.0;
        scene.circle(mid_x, y, 1.0, with_alpha(spec.grid, alpha));
    }
    // Handle guides.
    let start = curve_value_to_xy(plot, 0.0, 0.0);
    let end = curve_value_to_xy(plot, 1.0, 1.0);
    let h1 = curve_value_to_xy(plot, spec.value.x1, spec.value.y1);
    let h2 = curve_value_to_xy(plot, spec.value.x2, spec.value.y2);
    let guide = with_alpha(spec.handle, alpha * 0.55);
    dot_line(scene, start, h1, 5.0, 1.2, guide);
    dot_line(scene, end, h2, 5.0, 1.2, guide);
    // Curve itself as a dense dot trail.
    let steps = 80;
    for i in 0..=steps {
        let x = i as f32 / steps as f32;
        let (px, py) = curve_value_to_xy(plot, x, spec.value.ease(x));
        scene.circle(px, py, 2.1, with_alpha(spec.curve, alpha));
    }
    // Value readout (top-right inside the plot).
    let label = format!(
        "{:.2} {:.2} · {:.2} {:.2}",
        spec.value.x1, spec.value.y1, spec.value.x2, spec.value.y2
    );
    paint_readout(
        scene,
        plot,
        &label,
        with_alpha(spec.track, alpha),
        with_alpha(spec.ink, alpha * 0.85),
    );
    // Handles.
    for (idx, (hx, hy)) in [h1, h2].iter().enumerate() {
        let hot = spec.active_handle == Some(idx) || spec.hover_handle == Some(idx);
        if hot {
            scene.circle(*hx, *hy, 10.0, with_alpha(spec.preview, alpha * 0.35));
        }
        scene.circle(*hx, *hy, 7.0, with_alpha(spec.handle, alpha));
        scene.circle(*hx, *hy, 2.6, with_alpha(spec.on_preview, alpha));
    }
    // Endpoint caps.
    scene.circle(start.0, start.1, 3.0, with_alpha(spec.curve, alpha));
    scene.circle(end.0, end.1, 3.0, with_alpha(spec.curve, alpha));
    // Preview dot riding the curve.
    let t = spec.preview_t.clamp(0.0, 1.0);
    let (dx, dy) = curve_value_to_xy(plot, t, spec.value.ease(t));
    scene.circle(dx, dy, 7.5, with_alpha(spec.preview, alpha));
    scene.circle(dx, dy, 3.0, with_alpha(spec.on_preview, alpha));
    paint_preview_track(scene, rect, spec.value.ease(t), spec.track, spec.preview, spec.enabled);
    let selected = CURVE_PRESETS
        .iter()
        .position(|(_, preset)| preset_selected_curve(spec.value, *preset))
        .unwrap_or(usize::MAX);
    let labels: Vec<&str> = CURVE_PRESETS.iter().map(|(label, _)| *label).collect();
    paint_preset_chips(
        scene,
        rect,
        &labels,
        selected,
        spec.chip_idle,
        spec.ink,
        spec.preview,
        spec.on_preview,
        spec.enabled,
    );
}

/// Plot rect used by [`paint_curve_editor`] (hit-mapping source of truth).
#[must_use]
pub fn curve_editor_plot_rect(rect: Rect) -> Rect {
    plot_rect(rect)
}

/// Handle (`0`/`1`) under `(x, y)`, if within grab radius.
#[must_use]
pub fn curve_editor_handle_at(rect: Rect, value: CubicBezier, x: f32, y: f32) -> Option<usize> {
    let plot = plot_rect(rect);
    let handles = [
        curve_value_to_xy(plot, value.x1, value.y1),
        curve_value_to_xy(plot, value.x2, value.y2),
    ];
    let mut best: Option<(usize, f32)> = None;
    for (i, (hx, hy)) in handles.iter().enumerate() {
        let d = ((x - hx) * (x - hx) + (y - hy) * (y - hy)).sqrt();
        if d <= 18.0 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    best.map(|(i, _)| i)
}

/// Drags handle `handle` to `(x, y)`, returning the new curve value.
/// `x1`/`x2` clamp to `[0, 1]`; `y1`/`y2` to `[-0.5, 1.5]`; results
/// snap to 0.01 so stored values stay tidy.
#[must_use]
pub fn curve_editor_drag(rect: Rect, handle: usize, x: f32, y: f32, current: CubicBezier) -> CubicBezier {
    let plot = plot_rect(rect);
    let cx = ((x - plot.x) / plot.w.max(1.0)).clamp(0.0, 1.0);
    let cy = CURVE_Y_MIN
        + (1.0 - ((y - plot.y) / plot.h.max(1.0)).clamp(0.0, 1.0)) * (CURVE_Y_MAX - CURVE_Y_MIN);
    let snap = |v: f32| (v * 100.0).round() / 100.0;
    let mut next = current;
    match handle {
        0 => {
            next.x1 = snap(cx);
            next.y1 = snap(cy.clamp(-0.5, 1.5));
        }
        _ => {
            next.x2 = snap(cx);
            next.y2 = snap(cy.clamp(-0.5, 1.5));
        }
    }
    next
}

/// Curve preset chip index under `(x, y)`, if any.
#[must_use]
pub fn curve_preset_at(rect: Rect, x: f32, y: f32) -> Option<usize> {
    preset_chip_rects(CURVE_PRESETS.len(), rect)
        .iter()
        .position(|chip| chip.contains(x, y))
}

/// Time window (seconds) the spring editor plots: about 1.25x the
/// settle estimate, clamped to `[0.5, 3]`.
#[must_use]
pub fn spring_editor_window(params: SpringParams) -> f32 {
    (params.settle_secs() * 1.25).clamp(0.5, 3.0)
}

/// Whether the spring plot at `rect` contains `(x, y)` (for scrubbing
/// the preview by dragging in the plot).
#[must_use]
pub fn spring_editor_plot_rect(rect: Rect) -> Rect {
    plot_rect(rect)
}

/// Paint-time colours/geometry for the spring editor.
#[derive(Clone, Debug)]
pub struct SpringEditorSpec<'a> {
    /// Full editor rect (plot + preview + presets inside).
    pub rect: Rect,
    /// Current spring parameters.
    pub params: SpringParams,
    /// Plot panel fill.
    pub panel: Rgba,
    /// Curve stroke colour.
    pub curve: Rgba,
    /// Grid/goal-line colour.
    pub grid: Rgba,
    /// Preview track idle colour.
    pub track: Rgba,
    /// Preview accent (fill, thumb, active chip).
    pub preview: Rgba,
    /// Ink on the preview accent.
    pub on_preview: Rgba,
    /// Idle preset chip fill.
    pub chip_idle: Rgba,
    /// Label ink.
    pub ink: Rgba,
    /// Loop phase `0..=1` for the motion preview (maps onto the
    /// plotted time window).
    pub preview_t: f32,
    /// Whether the editor is interactive/bright.
    pub enabled: bool,
    /// Unused lifetime anchor for symmetry with other specs.
    pub _marker: std::marker::PhantomData<&'a ()>,
}

/// Paints the spring editor (step-response plot, preview, presets).
pub fn paint_spring_editor(scene: &mut Scene, spec: &SpringEditorSpec<'_>) {
    let rect = spec.rect;
    let alpha = if spec.enabled { 1.0 } else { 0.4 };
    let plot = plot_rect(rect);
    let window = spring_editor_window(spec.params);
    scene.round_rect(plot.x, plot.y, plot.w, plot.h, 12.0, with_alpha(spec.panel, alpha));
    // Zero and goal lines as dot rows.
    for value in [0.0f32, 1.0] {
        let (_, y) = spring_value_to_xy(plot, 0.0, value);
        for i in 0..28 {
            let x = plot.x + 6.0 + i as f32 * (plot.w - 12.0) / 27.0;
            scene.circle(x, y, if value == 1.0 { 1.4 } else { 1.0 }, with_alpha(spec.grid, alpha));
        }
    }
    // Step response.
    let steps = 56;
    for i in 0..=steps {
        let frac = i as f32 / steps as f32;
        let value = spec.params.unit_step(frac * window);
        let (px, py) = spring_value_to_xy(plot, frac, value);
        scene.circle(px, py, 2.1, with_alpha(spec.curve, alpha));
    }
    // Readout: parameters + damping ratio + settle time.
    let label = format!(
        "k{:.0} c{:.1} m{:.2} · ζ{:.2} · {:.2}s",
        spec.params.stiffness,
        spec.params.damping,
        spec.params.mass,
        spec.params.zeta(),
        spec.params.settle_secs()
    );
    paint_readout(
        scene,
        plot,
        &label,
        with_alpha(spec.track, alpha),
        with_alpha(spec.ink, alpha * 0.85),
    );
    // Preview dot at the loop phase.
    let t = spec.preview_t.clamp(0.0, 1.0);
    let (dx, dy) = spring_value_to_xy(plot, t, spec.params.unit_step(t * window));
    scene.circle(dx, dy, 7.5, with_alpha(spec.preview, alpha));
    scene.circle(dx, dy, 3.0, with_alpha(spec.on_preview, alpha));
    paint_preview_track(
        scene,
        rect,
        spec.params.unit_step(t * window),
        spec.track,
        spec.preview,
        spec.enabled,
    );
    let selected = SPRING_PRESETS
        .iter()
        .position(|(_, preset)| preset_selected_spring(spec.params, *preset))
        .unwrap_or(usize::MAX);
    let labels: Vec<&str> = SPRING_PRESETS.iter().map(|(label, _)| *label).collect();
    paint_preset_chips(
        scene,
        rect,
        &labels,
        selected,
        spec.chip_idle,
        spec.ink,
        spec.preview,
        spec.on_preview,
        spec.enabled,
    );
}

/// Spring preset chip index under `(x, y)`, if any.
#[must_use]
pub fn spring_preset_at(rect: Rect, x: f32, y: f32) -> Option<usize> {
    preset_chip_rects(SPRING_PRESETS.len(), rect)
        .iter()
        .position(|chip| chip.contains(x, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemePalette;

    fn test_theme() -> ThemePalette {
        ThemePalette::default()
    }

    fn rgba(rgb: [u8; 3], a: f32) -> Rgba {
        crate::widgets::rgba(rgb, a)
    }

    #[test]
    fn curve_editor_paints_handles_curve_and_preview() {
        let theme = test_theme();
        let mut scene = Scene::new([0.0; 4]);
        paint_curve_editor(
            &mut scene,
            &CurveEditorSpec {
                rect: Rect::new(0.0, 0.0, 340.0, 200.0),
                value: CubicBezier::new(0.05, 0.9, 0.1, 1.12),
                panel: rgba(theme.surface_container_highest, 1.0),
                curve: rgba(theme.primary, 1.0),
                handle: rgba(theme.primary, 1.0),
                grid: rgba(theme.outline_variant, 0.6),
                track: rgba(theme.surface_container_highest, 1.0),
                preview: rgba(theme.primary, 1.0),
                on_preview: rgba(theme.on_primary, 1.0),
                chip_idle: rgba(theme.surface_container_high, 1.0),
                ink: rgba(theme.on_surface, 1.0),
                preview_t: 0.5,
                active_handle: None,
                hover_handle: None,
                enabled: true,
                _marker: std::marker::PhantomData,
            },
        );
        assert!(scene.rects.len() > 40);
    }

    #[test]
    fn curve_drag_round_trips_through_plot_mapping() {
        let rect = Rect::new(0.0, 0.0, 340.0, 200.0);
        let value = CubicBezier::new(0.05, 0.9, 0.1, 1.12);
        let plot = curve_editor_plot_rect(rect);
        let (hx, hy) = curve_value_to_xy(plot, value.x1, value.y1);
        assert_eq!(curve_editor_handle_at(rect, value, hx, hy), Some(0));
        assert_eq!(curve_editor_handle_at(rect, value, plot.cx(), plot.cy()), None);
        let dragged = curve_editor_drag(rect, 0, plot.x + plot.w * 0.3, hy, value);
        assert!((dragged.x1 - 0.3).abs() < 0.011, "{dragged:?}");
        // Dragging past the plot clamps.
        let clamped = curve_editor_drag(rect, 1, plot.right() + 500.0, plot.y - 500.0, value);
        assert_eq!(clamped.x2, 1.0);
        assert_eq!(clamped.y2, CURVE_Y_MAX);
        // Presets hit-test inside their chips.
        let chip0 = preset_chip_rects(CURVE_PRESETS.len(), rect)[0];
        assert_eq!(curve_preset_at(rect, chip0.cx(), chip0.cy()), Some(0));
        assert_eq!(curve_preset_at(rect, plot.cx(), plot.cy()), None);
    }

    #[test]
    fn spring_editor_paints_step_and_presets() {
        let theme = test_theme();
        let mut scene = Scene::new([0.0; 4]);
        paint_spring_editor(
            &mut scene,
            &SpringEditorSpec {
                rect: Rect::new(0.0, 0.0, 340.0, 200.0),
                params: SpringParams::new(190.0, 21.0, 1.0),
                panel: rgba(theme.surface_container_highest, 1.0),
                curve: rgba(theme.primary, 1.0),
                grid: rgba(theme.outline_variant, 0.6),
                track: rgba(theme.surface_container_highest, 1.0),
                preview: rgba(theme.primary, 1.0),
                on_preview: rgba(theme.on_primary, 1.0),
                chip_idle: rgba(theme.surface_container_high, 1.0),
                ink: rgba(theme.on_surface, 1.0),
                preview_t: 0.35,
                enabled: true,
                _marker: std::marker::PhantomData,
            },
        );
        assert!(scene.rects.len() > 40);
        let rect = Rect::new(0.0, 0.0, 340.0, 200.0);
        let chip2 = preset_chip_rects(SPRING_PRESETS.len(), rect)[2];
        assert_eq!(spring_preset_at(rect, chip2.cx(), chip2.cy()), Some(2));
        assert!(spring_editor_window(SpringParams::new(190.0, 21.0, 1.0)) > 0.5);
    }
}
