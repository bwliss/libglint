// SPDX-License-Identifier: Apache-2.0
//! Dropdown select field: an animated chevron plus a popup [`crate::Menu`].
//!
//! [`DropdownMenu`] is the one dropdown used everywhere (bar/dock
//! editor choice rows, colour-mode rows, settings selects):
//! - the host row paints [`DropdownChevron`] / [`DropdownMenu::paint_chevron`]
//!   in its trailing slot; the chevron turns right→down while open and
//!   back when the popup is dismissed or a value lands;
//! - the popup is a [`ContextMenu`] rendered on its own popup surface
//!   (glass card, compositor blur), flipping at screen edges;
//! - keyboard (arrows/type-ahead/enter/escape) and pointer hover are
//!   the shared menu core's, so every dropdown behaves identically.
//!
//! Drive it per frame: `advance(dt)` (chevron + enter tween), keep
//! repainting while it returns true.

use crate::context_menu::{paint_rotating_chevron, ContextMenu};
use crate::motion::cubic_bezier_ease;
use crate::menu::{MenuEntry, MenuKey, MenuKeyOutcome, MenuMetrics};
use crate::render::{Rect, Rgba, Scene};
use crate::theme::ThemePalette;

/// Emphasized-deceleration turn for the dropdown chevron.
const ENTER_CURVE: [f32; 4] = [0.05, 0.7, 0.1, 1.0];
const EXIT_CURVE: [f32; 4] = [0.3, 0.0, 0.8, 0.15];
/// Chevron turn duration (seconds).
pub const DROPDOWN_CHEVRON_SECS: f32 = 0.21;

/// The rotating trailing chevron of a dropdown row/field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropdownChevron {
    progress: f32,
    from: f32,
    to: f32,
    elapsed: f32,
    reduced_motion: bool,
}

impl Default for DropdownChevron {
    fn default() -> Self {
        Self::new()
    }
}

impl DropdownChevron {
    /// Creates a closed dropdown chevron.
    pub fn new() -> Self {
        Self {
            progress: 0.0,
            from: 0.0,
            to: 0.0,
            elapsed: 0.0,
            reduced_motion: false,
        }
    }

    /// Sets reduced motion to the supplied value.
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
        if reduced {
            self.progress = self.to;
            self.from = self.to;
        }
    }

    /// 0 = pointing right (closed), 1 = pointing down (open).
    pub fn progress(&self) -> f32 {
        self.progress
    }

    /// Returns whether the chevron points to the open state.
    pub fn is_open(&self) -> bool {
        self.to > 0.5
    }

    /// Returns whether the chevron transition is active.
    pub fn is_animating(&self) -> bool {
        (self.progress - self.to).abs() > 1e-4 && !self.reduced_motion
    }

    /// Targets the open (1) or closed (0) turn, continuing from the
    /// currently painted progress so a mid-flight reversal is smooth.
    pub fn set_open(&mut self, open: bool) {
        let target = f32::from(open);
        if (self.to - target).abs() <= 1e-4 && !self.is_animating() {
            self.progress = target;
            self.from = target;
            return;
        }
        self.from = self.progress;
        self.to = target;
        self.elapsed = 0.0;
        if self.reduced_motion {
            self.progress = target;
            self.from = target;
        }
    }

    /// Advances the turn; returns true while still moving.
    pub fn advance(&mut self, dt: f32) -> bool {
        if self.reduced_motion {
            self.progress = self.to;
            self.from = self.to;
            return false;
        }
        if (self.progress - self.to).abs() <= 1e-4 {
            self.progress = self.to;
            return false;
        }
        if dt.is_finite() && dt > 0.0 {
            self.elapsed += dt;
        }
        let t = (self.elapsed / DROPDOWN_CHEVRON_SECS).clamp(0.0, 1.0);
        let curve = if self.to > self.from {
            ENTER_CURVE
        } else {
            EXIT_CURVE
        };
        let eased = cubic_bezier_ease(t, curve[0], curve[1], curve[2], curve[3]);
        self.progress = self.from + (self.to - self.from) * eased;
        if t >= 1.0 {
            self.progress = self.to;
            self.from = self.to;
            return false;
        }
        true
    }

    /// Paints the chevron centred in `rect` (the glyph itself is sized
    /// to the rect height by the caller).
    pub fn paint(&self, scene: &mut Scene, rect: Rect, color: Rgba) {
        paint_rotating_chevron(scene, rect, self.progress, color);
    }
}

/// A select field's popup menu + its chevron, as one widget.
#[derive(Clone, Debug)]
pub struct DropdownMenu {
    menu: ContextMenu,
    chevron: DropdownChevron,
    /// Entry index pressed but not yet released (pointer activation).
    pressed_index: Option<usize>,
}

impl Default for DropdownMenu {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl DropdownMenu {
    /// Creates a closed dropdown menu with the supplied entries.
    pub fn new(entries: Vec<MenuEntry>) -> Self {
        Self {
            menu: ContextMenu::new(entries),
            chevron: DropdownChevron::new(),
            pressed_index: None,
        }
    }

    /// Sets reduced motion to the supplied value.
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.menu.set_reduced_motion(reduced);
        self.chevron.set_reduced_motion(reduced);
    }

    /// Returns the context menu.
    pub fn menu(&self) -> &ContextMenu {
        &self.menu
    }
    /// Returns mutable access to the context menu.
    pub fn menu_mut(&mut self) -> &mut ContextMenu {
        &mut self.menu
    }
    /// Returns the dropdown chevron.
    pub fn chevron(&self) -> &DropdownChevron {
        &self.chevron
    }
    /// Returns mutable access to the dropdown chevron.
    pub fn chevron_mut(&mut self) -> &mut DropdownChevron {
        &mut self.chevron
    }

    /// Returns the current menu entries.
    pub fn entries(&self) -> &[MenuEntry] {
        self.menu.entries()
    }

    /// Sets entries to the supplied value.
    pub fn set_entries(&mut self, entries: Vec<MenuEntry>) {
        self.menu.set_entries(entries);
    }

    /// Returns whether the dropdown menu is open.
    pub fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// Returns the bounds in logical coordinates.
    pub fn rect(&self) -> Rect {
        self.menu.rect()
    }

    /// Opens the popup anchored at `anchor` (flipping inside `bounds`)
    /// and turns the chevron down. Focuses `focused` when given.
    pub fn open_at(
        &mut self,
        anchor: (f32, f32),
        bounds: Rect,
        scale: f32,
        metrics: &MenuMetrics,
        focused: Option<usize>,
    ) {
        self.menu.open_at(anchor, bounds, scale, metrics);
        if let Some(idx) = focused {
            self.menu.set_focus(idx);
        }
        self.chevron.set_open(true);
        self.pressed_index = None;
    }

    /// Toggles: closes when open, otherwise opens at `anchor`.
    pub fn toggle(
        &mut self,
        anchor: (f32, f32),
        bounds: Rect,
        scale: f32,
        metrics: &MenuMetrics,
        focused: Option<usize>,
    ) {
        if self.is_open() {
            self.close();
        } else {
            self.open_at(anchor, bounds, scale, metrics, focused);
        }
    }

    /// Closes the popup and turns the chevron back.
    pub fn close(&mut self) {
        self.menu.close();
        self.chevron.set_open(false);
        self.pressed_index = None;
    }

    /// Repositions the open popup (anchor row moved, e.g. scrolled).
    pub fn reposition(&mut self, anchor: (f32, f32), bounds: Rect, scale: f32, metrics: &MenuMetrics) {
        self.menu.reposition(anchor, bounds, scale, metrics);
    }

    /// Drives chevron + enter tween; true while either is animating.
    pub fn advance(&mut self, dt: f32) -> bool {
        let chevron_moving = self.chevron.advance(dt);
        let menu_moving = self.menu.advance(dt);
        chevron_moving || menu_moving || self.chevron.is_animating() || self.menu.is_animating()
    }

    /// Returns whether the menu or chevron transition is active.
    pub fn is_animating(&self) -> bool {
        self.chevron.is_animating() || self.menu.is_animating()
    }

    /// Paints the trailing chevron for the host row.
    pub fn paint_chevron(&self, scene: &mut Scene, rect: Rect, color: Rgba) {
        self.chevron.paint(scene, rect, color);
    }

    /// Paints the popup on its own surface/scene.
    pub fn paint_popup(
        &self,
        scene: &mut Scene,
        scale: f32,
        metrics: &MenuMetrics,
        theme: &ThemePalette,
        glass_alpha: f32,
    ) {
        self.menu.paint(scene, scale, metrics, theme, glass_alpha);
    }

    /// Entry index under `(x, y)`.
    pub fn hit_at(&self, x: f32, y: f32, scale: f32, metrics: &MenuMetrics) -> Option<usize> {
        self.menu.hit_at(x, y, scale, metrics)
    }

    /// Hover update; returns the hovered entry id.
    pub fn pointer_motion(
        &mut self,
        x: f32,
        y: f32,
        scale: f32,
        metrics: &MenuMetrics,
    ) -> Option<String> {
        if !self.is_open() {
            return None;
        }
        self.menu.pointer_motion(x, y, scale, metrics)
    }

    /// Pointer press: records the pressed entry inside the popup, or
    /// dismisses when pressed outside. Returns true when consumed.
    pub fn pointer_press(&mut self, x: f32, y: f32, scale: f32, metrics: &MenuMetrics) -> bool {
        if !self.is_open() {
            return false;
        }
        self.pressed_index = self.menu.hit_at(x, y, scale, metrics);
        if self.pressed_index.is_none() {
            self.close();
        }
        true
    }

    /// Pointer release: activates when released over the pressed entry.
    pub fn pointer_release(&mut self, x: f32, y: f32, scale: f32, metrics: &MenuMetrics) -> Option<String> {
        if !self.is_open() {
            return None;
        }
        let hit = self.menu.hit_at(x, y, scale, metrics);
        let pressed = self.pressed_index.take();
        if hit.is_some() && hit == pressed {
            let id = self.menu.activate(hit.unwrap());
            self.chevron.set_open(false);
            id
        } else {
            None
        }
    }

    /// Handles a menu key and reports the resulting action.
    pub fn handle_key(&mut self, key: MenuKey) -> MenuKeyOutcome {
        if !self.is_open() {
            return MenuKeyOutcome::Unhandled;
        }
        let outcome = self.menu.handle_key(key);
        if matches!(
            outcome,
            MenuKeyOutcome::Activate(_) | MenuKeyOutcome::Dismiss
        ) {
            self.chevron.set_open(false);
            self.pressed_index = None;
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Rect as R;

    fn sample() -> DropdownMenu {
        DropdownMenu::new(vec![
            MenuEntry::item("auto", "Theme accent"),
            MenuEntry::item("custom", "Custom colour").checked(true),
        ])
    }

    #[test]
    fn chevron_turns_and_settles_both_ways() {
        let mut chevron = DropdownChevron::new();
        assert_eq!(chevron.progress(), 0.0);
        chevron.set_open(true);
        assert!(chevron.advance(0.1));
        let mid = chevron.progress();
        assert!(mid > 0.0 && mid < 1.0, "{mid}");
        // Mid-flight reversal continues from the painted progress.
        chevron.set_open(false);
        assert_eq!(chevron.progress(), mid);
        chevron.advance(1.0);
        assert_eq!(chevron.progress(), 0.0);
        chevron.set_reduced_motion(true);
        chevron.set_open(true);
        assert_eq!(chevron.progress(), 1.0);
    }

    #[test]
    fn dropdown_opens_activates_and_closes_chevron() {
        let mut dropdown = sample();
        dropdown.open_at(
            (10.0, 10.0),
            R::new(0.0, 0.0, 800.0, 600.0),
            1.0,
            &MenuMetrics::default(),
            Some(1),
        );
        assert!(dropdown.is_open());
        assert_eq!(dropdown.menu().focus(), Some(1));
        dropdown.advance(1.0);
        assert_eq!(dropdown.chevron().progress(), 1.0);
        assert_eq!(
            dropdown.handle_key(MenuKey::Enter),
            MenuKeyOutcome::Activate("custom".to_owned())
        );
        assert!(!dropdown.is_open());
        dropdown.advance(1.0);
        assert_eq!(dropdown.chevron().progress(), 0.0);
    }

    #[test]
    fn dropdown_pointer_press_release_and_outside_dismiss() {
        let mut dropdown = sample();
        dropdown.open_at(
            (10.0, 10.0),
            R::new(0.0, 0.0, 800.0, 600.0),
            1.0,
            &MenuMetrics::default(),
            None,
        );
        let row = dropdown
            .menu()
            .row_rect(0, 1.0, &MenuMetrics::default())
            .unwrap();
        assert!(dropdown.pointer_press(row.cx(), row.cy(), 1.0, &MenuMetrics::default()));
        assert_eq!(
            dropdown
                .pointer_release(row.cx(), row.cy(), 1.0, &MenuMetrics::default())
                .as_deref(),
            Some("auto")
        );
        assert!(!dropdown.is_open());

        dropdown.open_at(
            (10.0, 10.0),
            R::new(0.0, 0.0, 800.0, 600.0),
            1.0,
            &MenuMetrics::default(),
            None,
        );
        assert!(dropdown.pointer_press(790.0, 590.0, 1.0, &MenuMetrics::default()));
        assert!(!dropdown.is_open());
    }
}
