// SPDX-License-Identifier: Apache-2.0
//! Container widgets: scroll state, list/grid layouts, modal.

use crate::render::{FontFamily, Rect, Rgba, Scene};
use crate::theme::ThemePalette;
use crate::widgets::{self, Elevation};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollState {

    pub offset: f32,

    pub target: f32,

    pub limit: f32,
}

impl ScrollState {

    pub fn new(offset: f32, limit: f32) -> Self {
        let limit = limit.max(0.0);
        let offset = offset.clamp(0.0, limit);
        Self {
            offset,
            target: offset,
            limit,
        }
    }

    pub fn set_limit(&mut self, limit: f32) {
        self.limit = limit.max(0.0);
        self.offset = self.offset.clamp(0.0, self.limit);
        self.target = self.target.clamp(0.0, self.limit);
    }

    pub fn scroll_to(&mut self, target: f32) {
        self.target = target.clamp(0.0, self.limit);
    }

    pub fn scroll_by(&mut self, delta: f32) {
        self.scroll_to(self.target + delta);
    }

    pub fn jump_to(&mut self, offset: f32) {
        let offset = offset.clamp(0.0, self.limit);
        self.offset = offset;
        self.target = offset;
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return (self.target - self.offset).abs() > 0.001;
        }
        self.offset = smooth_scroll_step(self.offset, self.target, dt);
        if (self.target - self.offset).abs() <= 0.001 {
            self.offset = self.target;
            false
        } else {
            true
        }
    }
}

pub fn smooth_scroll_step(current: f32, target: f32, dt: f32) -> f32 {
    let dt = dt.clamp(0.0, 0.25);
    let t = 1.0 - (-dt * 18.0).exp();
    current + (target - current) * t
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListMetrics {

    pub row_h: f32,

    pub gap: f32,

    pub pad_top: f32,

    pub pad_bottom: f32,
}

impl Default for ListMetrics {
    fn default() -> Self {
        Self {
            row_h: 42.0,
            gap: 0.0,
            pad_top: 0.0,
            pad_bottom: 0.0,
        }
    }
}

pub fn list_content_height(count: usize, metrics: &ListMetrics) -> f32 {
    if count == 0 {
        return metrics.pad_top + metrics.pad_bottom;
    }
    metrics.pad_top
        + count as f32 * metrics.row_h
        + count.saturating_sub(1) as f32 * metrics.gap
        + metrics.pad_bottom
}

pub fn list_row_rect(viewport: Rect, index: usize, scroll: f32, metrics: &ListMetrics) -> Rect {
    Rect::new(
        viewport.x,
        viewport.y + metrics.pad_top + index as f32 * (metrics.row_h + metrics.gap) - scroll,
        viewport.w,
        metrics.row_h,
    )
}

pub fn list_visible_range(
    count: usize,
    viewport_h: f32,
    scroll: f32,
    metrics: &ListMetrics,
) -> std::ops::Range<usize> {
    if count == 0 || viewport_h <= 0.0 {
        return 0..0;
    }
    let stride = (metrics.row_h + metrics.gap).max(0.001);
    let top = (scroll - metrics.pad_top).max(0.0);
    let bottom = (scroll + viewport_h - metrics.pad_top).max(0.0);
    let start = (top / stride).floor() as usize;
    let end = ((bottom / stride).ceil() as usize + 1).min(count);
    start.min(count)..end.min(count)
}

pub fn list_reveal_scroll(
    index: usize,
    viewport_h: f32,
    scroll: f32,
    metrics: &ListMetrics,
) -> f32 {
    let top = metrics.pad_top + index as f32 * (metrics.row_h + metrics.gap);
    let bottom = top + metrics.row_h;
    if top < scroll {
        top
    } else if bottom > scroll + viewport_h {
        bottom - viewport_h
    } else {
        scroll
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridMetrics {

    pub cell_w: f32,

    pub cell_h: f32,

    pub gap_x: f32,

    pub gap_y: f32,

    pub pad_top: f32,

    pub pad_bottom: f32,
}

impl Default for GridMetrics {
    fn default() -> Self {
        Self {
            cell_w: 96.0,
            cell_h: 96.0,
            gap_x: 8.0,
            gap_y: 8.0,
            pad_top: 8.0,
            pad_bottom: 8.0,
        }
    }
}

pub fn grid_columns(viewport_w: f32, metrics: &GridMetrics) -> usize {
    let stride = (metrics.cell_w + metrics.gap_x).max(0.001);
    (((viewport_w + metrics.gap_x) / stride).floor() as usize).max(1)
}

pub fn grid_rows(count: usize, columns: usize) -> usize {
    if columns == 0 || count == 0 {
        0
    } else {
        count.div_ceil(columns)
    }
}

pub fn grid_content_height(count: usize, viewport_w: f32, metrics: &GridMetrics) -> f32 {
    let columns = grid_columns(viewport_w, metrics);
    let rows = grid_rows(count, columns);
    if rows == 0 {
        return metrics.pad_top + metrics.pad_bottom;
    }
    metrics.pad_top
        + rows as f32 * metrics.cell_h
        + rows.saturating_sub(1) as f32 * metrics.gap_y
        + metrics.pad_bottom
}

pub fn grid_cell_rect(viewport: Rect, index: usize, scroll: f32, metrics: &GridMetrics) -> Rect {
    let columns = grid_columns(viewport.w, metrics);
    let col = index % columns;
    let row = index / columns;
    Rect::new(
        viewport.x + col as f32 * (metrics.cell_w + metrics.gap_x),
        viewport.y + metrics.pad_top + row as f32 * (metrics.cell_h + metrics.gap_y) - scroll,
        metrics.cell_w,
        metrics.cell_h,
    )
}

pub fn grid_visible_range(
    count: usize,
    viewport: Rect,
    scroll: f32,
    metrics: &GridMetrics,
) -> std::ops::Range<usize> {
    if count == 0 || viewport.h <= 0.0 {
        return 0..0;
    }
    let columns = grid_columns(viewport.w, metrics);
    let stride = (metrics.cell_h + metrics.gap_y).max(0.001);
    let top = (scroll - metrics.pad_top).max(0.0);
    let bottom = (scroll + viewport.h - metrics.pad_top).max(0.0);
    let first_row = (top / stride).floor() as usize;
    let last_row = (bottom / stride).ceil() as usize;
    let start = (first_row * columns).min(count);
    let end = ((last_row + 1) * columns).min(count);
    start..end
}

pub fn grid_reveal_scroll(
    index: usize,
    viewport_w: f32,
    viewport_h: f32,
    scroll: f32,
    metrics: &GridMetrics,
) -> f32 {
    let columns = grid_columns(viewport_w, metrics);
    let row = index / columns;
    let top = metrics.pad_top + row as f32 * (metrics.cell_h + metrics.gap_y);
    let bottom = top + metrics.cell_h;
    if top < scroll {
        top
    } else if bottom > scroll + viewport_h {
        bottom - viewport_h
    } else {
        scroll
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogStyle {

    pub radius: f32,

    pub glass_alpha: f32,

    pub elevation: Elevation,

    pub outline_width: f32,

    pub outline_alpha: f32,
}

impl DialogStyle {

    pub fn glass(radius: f32, glass_alpha: f32) -> Self {
        Self {
            radius,
            glass_alpha,
            elevation: Elevation::Medium,
            outline_width: 1.0,
            outline_alpha: 0.5,
        }
    }
}

pub fn paint_scrim(
    scene: &mut Scene,
    rect: Rect,
    theme: &ThemePalette,
    alpha: f32,
    center_ratio: f32,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 || alpha <= 0.0005 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    scene.vignette(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        [
            f32::from(theme.scrim[0]) / 255.0,
            f32::from(theme.scrim[1]) / 255.0,
            f32::from(theme.scrim[2]) / 255.0,
            a,
        ],
        center_ratio,
    );
}

pub fn paint_dialog_surface(
    scene: &mut Scene,
    rect: Rect,
    theme: &ThemePalette,
    style: &DialogStyle,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let radius = style.radius.min(rect.w.min(rect.h) * 0.5);
    if style.elevation != Elevation::Flat {
        widgets::shadow(scene, rect, radius, style.elevation, theme);
    }
    let fill = [
        f32::from(theme.surface_container[0]) / 255.0,
        f32::from(theme.surface_container[1]) / 255.0,
        f32::from(theme.surface_container[2]) / 255.0,
        style.glass_alpha.clamp(0.0, 1.0),
    ];
    scene.outlined_round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        style.outline_width.max(0.0),
        fill,
        [
            f32::from(theme.outline_variant[0]) / 255.0,
            f32::from(theme.outline_variant[1]) / 255.0,
            f32::from(theme.outline_variant[2]) / 255.0,
            style.outline_alpha.clamp(0.0, 1.0),
        ],
    );
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListTileStyle {

    pub pad_x: f32,

    pub pad_y: f32,

    pub title_size: f32,

    pub title_weight: u16,

    pub desc_size: f32,

    pub desc_weight: u16,

    pub gap: f32,
}

impl Default for ListTileStyle {
    fn default() -> Self {
        Self {
            pad_x: 22.0,
            pad_y: 14.0,
            title_size: 14.0,
            title_weight: 560,
            desc_size: 12.5,
            desc_weight: 430,
            gap: 6.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListTileSpec<'a> {

    pub rect: Rect,

    pub radii: [f32; 4],

    pub fill: Rgba,

    pub overlay: Option<Rgba>,

    pub title: &'a str,

    pub description: &'a str,

    pub trailing_width: f32,

    pub enabled: bool,

    pub title_ink: Rgba,

    pub desc_ink: Rgba,
}

pub fn paint_list_tile(scene: &mut Scene, spec: &ListTileSpec<'_>, style: &ListTileStyle) {
    let rect = spec.rect;
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    scene.round_rect_radii(rect.x, rect.y, rect.w, rect.h, spec.radii, spec.fill);
    if let Some(overlay) = spec.overlay {
        if overlay[3] > 0.0 {
            scene.round_rect_radii(rect.x, rect.y, rect.w, rect.h, spec.radii, overlay);
        }
    }
    let alpha = if spec.enabled { 1.0 } else { 0.6 };
    let title_color = [
        spec.title_ink[0],
        spec.title_ink[1],
        spec.title_ink[2],
        spec.title_ink[3] * alpha,
    ];
    let desc_color = [
        spec.desc_ink[0],
        spec.desc_ink[1],
        spec.desc_ink[2],
        spec.desc_ink[3] * alpha,
    ];
    scene.text(
        rect.x + style.pad_x,
        rect.y + style.pad_y,
        spec.title,
        style.title_size,
        style.title_weight,
        title_color,
        FontFamily::Sans,
    );
    let desc_w = (rect.w - style.pad_x * 2.0 - spec.trailing_width).max(40.0);
    let desc = if spec.enabled || spec.description.is_empty() {
        spec.description.to_owned()
    } else {
        spec.description.to_owned()
    };
    let desc_y = rect.y + style.pad_y + style.title_size * 1.32 + style.gap;
    if !desc.is_empty() {
        scene.paragraph(
            rect.x + style.pad_x,
            desc_y,
            desc,
            style.desc_size,
            style.desc_weight,
            desc_color,
            desc_w,
        );
    }
}

pub fn paint_card_surface(scene: &mut Scene, rect: Rect, radius: f32, fill: Rgba) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, fill);
}

pub fn paint_selection_band(scene: &mut Scene, rect: Rect, theme: &ThemePalette) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let accent = [
        f32::from(theme.primary[0]) / 255.0,
        f32::from(theme.primary[1]) / 255.0,
        f32::from(theme.primary[2]) / 255.0,
        1.0,
    ];
    scene.outlined_round_rect(
        rect.x.round(),
        rect.y.round(),
        rect.w.round(),
        rect.h.round(),
        0.0,
        1.0,
        [accent[0], accent[1], accent[2], 0.28],
        accent,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_state_eases_and_clamps() {
        let mut state = ScrollState::new(0.0, 200.0);
        state.scroll_to(400.0);
        assert_eq!(state.target, 200.0);
        let mut moving = true;
        for _ in 0..400 {
            moving = state.advance(1.0 / 60.0);
            if !moving {
                break;
            }
        }
        assert!(!moving);
        assert!((state.offset - 200.0).abs() < 0.01);
    }

    #[test]
    fn list_and_grid_layout_keep_selection_visible() {
        let metrics = ListMetrics {
            row_h: 40.0,
            gap: 4.0,
            pad_top: 8.0,
            pad_bottom: 8.0,
        };
        assert_eq!(list_content_height(3, &metrics), 8.0 + 120.0 + 8.0 + 8.0);
        assert_eq!(list_visible_range(10, 100.0, 0.0, &metrics), 0..4);
        let reveal = list_reveal_scroll(5, 100.0, 0.0, &metrics);
        assert!(reveal > 0.0);
        let revealed = list_row_rect(Rect::new(0.0, 0.0, 100.0, 100.0), 5, reveal, &metrics);
        assert_eq!(revealed.bottom(), 100.0);
        assert_eq!(revealed.y, 60.0);

        let grid = GridMetrics::default();
        assert_eq!(grid_columns(320.0, &grid), 3);
        let cell = grid_cell_rect(Rect::new(0.0, 0.0, 320.0, 300.0), 3, 0.0, &grid);
        assert_eq!(cell.x, 0.0);
        assert!(grid_reveal_scroll(12, 320.0, 200.0, 0.0, &grid) > 0.0);
        assert_eq!(
            grid_visible_range(30, Rect::new(0.0, 0.0, 320.0, 200.0), 0.0, &grid).start,
            0
        );
    }

    #[test]
    fn modal_and_tile_paint() {
        let theme = ThemePalette::default();
        let mut scene = Scene::new([0.0; 4]);
        paint_scrim(
            &mut scene,
            Rect::new(0.0, 0.0, 400.0, 300.0),
            &theme,
            0.4,
            0.8,
        );
        paint_dialog_surface(
            &mut scene,
            Rect::new(50.0, 40.0, 300.0, 200.0),
            &theme,
            &DialogStyle::glass(24.0, 0.5),
        );
        let mut tile_scene = Scene::new([0.0; 4]);
        paint_list_tile(
            &mut tile_scene,
            &ListTileSpec {
                rect: Rect::new(0.0, 0.0, 400.0, 80.0),
                radii: [20.0; 4],
                fill: [0.2, 0.2, 0.2, 1.0],
                overlay: None,
                title: "Interface font",
                description: "Font applied to the shell",
                trailing_width: 80.0,
                enabled: true,
                title_ink: [1.0; 4],
                desc_ink: [1.0, 1.0, 1.0, 0.7],
            },
            &ListTileStyle::default(),
        );
        assert!(tile_scene.texts.iter().any(|t| t.text == "Interface font"));
        assert!(tile_scene
            .texts
            .iter()
            .any(|t| t.text == "Font applied to the shell"));
    }
}
