// SPDX-License-Identifier: Apache-2.0
//! Native popup context menu — a [`crate::menu::Menu`] positioned.

use crate::menu::{Menu, MenuEntry, MenuKey, MenuKeyOutcome, MenuMetrics};
use crate::render::{Rect, Rgba, Scene, ShapeItem, ShapeSource};
use crate::shapes::{Cubic, ShapeGeometry};
use crate::theme::ThemePalette;
use crate::widgets::{self, MenuEnterTween};
use std::sync::{Arc, OnceLock};

pub use crate::menu::MenuEntry as ContextMenuEntry;

pub use crate::menu::MenuItem as ContextMenuItem;

pub use crate::menu::MenuKey as ContextMenuKey;

pub use crate::menu::MenuKeyOutcome as ContextMenuKeyOutcome;

pub use crate::menu::MenuMetrics as ContextMenuMetrics;

#[derive(Clone, Debug)]
pub struct ContextMenu {
    menu: Menu,
    rect: Rect,
    anchor: (f32, f32),

    pub open: bool,
    tween: MenuEnterTween,
    reduced_motion: bool,
}

impl Default for ContextMenu {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl ContextMenu {

    pub fn new(entries: Vec<MenuEntry>) -> Self {
        Self {
            menu: Menu::new(entries),
            rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            anchor: (0.0, 0.0),
            open: false,
            tween: MenuEnterTween::new(),
            reduced_motion: false,
        }
    }

    pub fn core(&self) -> &Menu {
        &self.menu
    }

    pub fn core_mut(&mut self) -> &mut Menu {
        &mut self.menu
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
        self.tween.reduced_motion = reduced;
        if reduced {
            self.tween.snap();
        }
    }

    pub fn entries(&self) -> &[MenuEntry] {
        self.menu.entries()
    }

    pub fn set_entries(&mut self, entries: Vec<MenuEntry>) {
        self.menu.set_entries(entries);
    }

    pub fn replace(
        &mut self,
        entries: Vec<MenuEntry>,
        anchor: (f32, f32),
        bounds: Rect,
        scale: f32,
        metrics: &MenuMetrics,
    ) {
        self.menu.set_entries(entries);
        self.open_at(anchor, bounds, scale, metrics);
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn rect(&self) -> Rect {
        self.rect
    }

    pub fn anchor(&self) -> (f32, f32) {
        self.anchor
    }

    pub fn hover(&self) -> Option<usize> {
        self.menu.hover()
    }

    pub fn focus(&self) -> Option<usize> {
        self.menu.focus()
    }

    pub fn set_focus(&mut self, index: usize) {
        self.menu.set_focus(index);
    }

    pub fn measure(&self, scale: f32, metrics: &MenuMetrics) -> (f32, f32) {
        self.menu.measure(scale, metrics)
    }

    pub fn open_at(&mut self, anchor: (f32, f32), bounds: Rect, scale: f32, metrics: &MenuMetrics) {
        let (w, h) = self.menu.measure(scale, metrics);
        self.rect = widgets::context_menu_rect(bounds, anchor.0, anchor.1, w, h);
        self.anchor = anchor;
        self.open = true;
        if self.reduced_motion {
            self.tween.snap();
        } else {
            self.tween.open();
        }
    }

    pub fn reposition(
        &mut self,
        anchor: (f32, f32),
        bounds: Rect,
        scale: f32,
        metrics: &MenuMetrics,
    ) {
        let (w, h) = self.menu.measure(scale, metrics);
        self.rect = widgets::context_menu_rect(bounds, anchor.0, anchor.1, w, h);
        self.anchor = anchor;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.menu.clear_hover();
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        self.tween.advance(dt)
    }

    pub fn is_animating(&self) -> bool {
        self.tween.is_animating()
    }

    pub fn transform(&self) -> (f32, f32) {
        if self.reduced_motion {
            (1.0, 1.0)
        } else {
            self.tween.transform()
        }
    }

    pub fn row_rect(&self, index: usize, scale: f32, metrics: &MenuMetrics) -> Option<Rect> {
        self.menu.row_rect(self.rect, index, scale, metrics)
    }

    pub fn hit_at(&self, x: f32, y: f32, scale: f32, metrics: &MenuMetrics) -> Option<usize> {
        self.menu.hit_at(self.rect, x, y, scale, metrics)
    }

    pub fn pointer_motion(
        &mut self,
        x: f32,
        y: f32,
        scale: f32,
        metrics: &MenuMetrics,
    ) -> Option<String> {
        self.menu.pointer_motion(self.rect, x, y, scale, metrics)
    }

    pub fn id_at(&self, index: usize) -> Option<&String> {
        self.menu.id_at(index)
    }

    pub fn activate(&mut self, index: usize) -> Option<String> {
        let id = self.menu.activatable_id(index)?;
        self.close();
        Some(id)
    }

    pub fn handle_key(&mut self, key: MenuKey) -> MenuKeyOutcome {
        if !self.open {
            return MenuKeyOutcome::Unhandled;
        }
        let outcome = self.menu.handle_key(key, true);
        match &outcome {
            MenuKeyOutcome::Activate(_) | MenuKeyOutcome::Dismiss => self.close(),
            _ => {}
        }
        outcome
    }

    pub fn paint(
        &self,
        scene: &mut Scene,
        scale: f32,
        metrics: &MenuMetrics,
        theme: &ThemePalette,
        glass_alpha: f32,
    ) {
        if !self.open || self.rect.w <= 0.0 {
            return;
        }
        let (alpha, enter_scale) = self.transform();
        self.menu.paint_at(
            scene,
            self.rect,
            self.anchor,
            enter_scale,
            alpha,
            scale,
            metrics,
            theme,
            glass_alpha,
        );
    }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopContextMenu {
    inner: ContextMenu,
}

impl DesktopContextMenu {

    pub fn new(entries: Vec<MenuEntry>) -> Self {
        Self {
            inner: ContextMenu::new(entries),
        }
    }

    pub fn inner(&self) -> &ContextMenu {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut ContextMenu {
        &mut self.inner
    }

    pub fn core(&self) -> &Menu {
        self.inner.core()
    }

    pub fn core_mut(&mut self) -> &mut Menu {
        self.inner.core_mut()
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.inner.set_reduced_motion(reduced);
    }

    pub fn open_at_cursor(
        &mut self,
        cursor: (f32, f32),
        bounds: Rect,
        scale: f32,
        metrics: &MenuMetrics,
    ) {
        self.inner.open_at(cursor, bounds, scale, metrics);
    }

    pub fn close(&mut self) {
        self.inner.close();
    }

    pub fn is_open(&self) -> bool {
        self.inner.is_open()
    }

    pub fn rect(&self) -> Rect {
        self.inner.rect()
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        self.inner.advance(dt)
    }

    pub fn is_animating(&self) -> bool {
        self.inner.is_animating()
    }

    pub fn hit_at(&self, x: f32, y: f32, scale: f32, metrics: &MenuMetrics) -> Option<usize> {
        self.inner.hit_at(x, y, scale, metrics)
    }

    pub fn pointer_motion(
        &mut self,
        x: f32,
        y: f32,
        scale: f32,
        metrics: &MenuMetrics,
    ) -> Option<String> {
        self.inner.pointer_motion(x, y, scale, metrics)
    }

    pub fn activate(&mut self, index: usize) -> Option<String> {
        self.inner.activate(index)
    }

    pub fn handle_key(&mut self, key: MenuKey) -> MenuKeyOutcome {
        self.inner.handle_key(key)
    }

    pub fn paint(
        &self,
        scene: &mut Scene,
        scale: f32,
        metrics: &MenuMetrics,
        theme: &ThemePalette,
        glass_alpha: f32,
    ) {
        self.inner.paint(scene, scale, metrics, theme, glass_alpha);
    }
}

fn chevron_geometry() -> Arc<ShapeGeometry> {
    static CHEVRON: OnceLock<Arc<ShapeGeometry>> = OnceLock::new();
    Arc::clone(CHEVRON.get_or_init(|| {

        let half = 0.052_f32;
        let d = std::f32::consts::FRAC_1_SQRT_2;
        let a = [0.39_f32, 0.25_f32];
        let b = [0.64_f32, 0.50_f32];
        let c = [0.39_f32, 0.75_f32];
        let n1 = [d * half, -d * half];
        let n2 = [d * half, d * half];
        let add = |p: [f32; 2], v: [f32; 2]| [p[0] + v[0], p[1] + v[1]];
        let sub = |p: [f32; 2], v: [f32; 2]| [p[0] - v[0], p[1] - v[1]];
        let outer_a = add(a, n1);
        let outer_b = [b[0] + half * std::f32::consts::SQRT_2, b[1]];
        let outer_c = add(c, n2);
        let inner_c = sub(c, n2);
        let inner_b = [b[0] - half * std::f32::consts::SQRT_2, b[1]];
        let inner_a = sub(a, n1);
        let pts = [outer_a, outer_b, outer_c, inner_c, inner_b, inner_a];
        let mut cubics = Vec::with_capacity(pts.len());
        for i in 0..pts.len() {
            let p0 = pts[i];
            let p1 = pts[(i + 1) % pts.len()];
            cubics.push(Cubic::straight_line(p0[0], p0[1], p1[0], p1[1]));
        }
        Arc::new(ShapeGeometry::new(cubics, [0.5, 0.5]))
    }))
}

pub fn paint_rotating_chevron(scene: &mut Scene, rect: Rect, progress: f32, color: Rgba) {
    let p = progress.clamp(0.0, 1.0);
    let size = rect.w.min(rect.h);
    if size <= 0.0 || color[3] <= 0.001 {
        return;
    }
    scene.shape(ShapeItem {
        x: rect.cx() - size * 0.5,
        y: rect.cy() - size * 0.5,
        w: size,
        h: size,
        source: ShapeSource::Outline(chevron_geometry()),
        fill: color,
        border: None,
        rotation: p * 90.0,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::MenuMetrics;

    fn sample() -> ContextMenu {
        ContextMenu::new(vec![
            ContextMenuEntry::heading("File"),
            ContextMenuEntry::item_icon("open", "Open", "open_in_new").hint("Enter"),
            ContextMenuEntry::separator(),
            ContextMenuEntry::item("copy", "Copy").hint("Ctrl+C"),
            ContextMenuEntry::item("gone", "Gone").disabled(true),
            ContextMenuEntry::item("trash", "Move to Trash").danger(true),
        ])
    }

    #[test]
    fn measure_and_open_flip_inside_bounds() {
        let mut menu = sample();
        let (w, h) = menu.measure(1.0, &MenuMetrics::default());
        assert!(w >= 212.0 && h > 100.0, "{w}x{h}");
        menu.open_at(
            (990.0, 990.0),
            Rect::new(0.0, 0.0, 1000.0, 1000.0),
            1.0,
            &MenuMetrics::default(),
        );
        assert!(menu.is_open());
        assert!(menu.rect().right() <= 1000.0);
        assert!(menu.rect().bottom() <= 1000.0);
        assert_eq!(menu.focus(), Some(1));
    }

    #[test]
    fn hit_and_keyboard_skip_disabled_and_separators() {
        let mut menu = sample();
        menu.open_at(
            (10.0, 10.0),
            Rect::new(0.0, 0.0, 800.0, 600.0),
            1.0,
            &MenuMetrics::default(),
        );
        let row = menu.row_rect(3, 1.0, &MenuMetrics::default()).unwrap();
        assert_eq!(
            menu.hit_at(row.cx(), row.cy(), 1.0, &MenuMetrics::default()),
            Some(3)
        );
        assert_eq!(menu.id_at(3).unwrap(), "copy");
        assert_eq!(menu.handle_key(MenuKey::Down), MenuKeyOutcome::Moved);
        assert_eq!(menu.focus(), Some(3));
        assert_eq!(menu.handle_key(MenuKey::Char('m')), MenuKeyOutcome::Moved);
        assert_eq!(menu.focus(), Some(5));
        assert_eq!(
            menu.handle_key(MenuKey::Enter),
            MenuKeyOutcome::Activate("trash".to_owned())
        );
        assert!(!menu.is_open());
    }

    #[test]
    fn paint_emits_card_and_rows() {
        let mut menu = sample();
        menu.open_at(
            (10.0, 10.0),
            Rect::new(0.0, 0.0, 800.0, 600.0),
            1.0,
            &MenuMetrics::default(),
        );
        menu.tween.snap();
        let mut scene = Scene::new([0.0; 4]);
        menu.paint(
            &mut scene,
            1.0,
            &MenuMetrics::default(),
            &ThemePalette::default(),
            0.85,
        );
        assert!(!scene.rects.is_empty());
        assert!(scene.texts.iter().any(|t| t.text == "Open"));
    }

    #[test]
    fn desktop_menu_opens_at_cursor_on_shared_core() {
        let mut menu = DesktopContextMenu::new(vec![
            ContextMenuEntry::item_icon("widgets", "Widgets", "widgets"),
            ContextMenuEntry::item("settings", "Settings"),
        ]);
        menu.open_at_cursor(
            (790.0, 590.0),
            Rect::new(0.0, 0.0, 800.0, 600.0),
            1.0,
            &MenuMetrics::default(),
        );
        assert!(menu.is_open());
        assert!(menu.rect().right() <= 800.0);
        assert_eq!(menu.activate(1).as_deref(), Some("settings"));
        assert!(!menu.is_open());
    }
}
