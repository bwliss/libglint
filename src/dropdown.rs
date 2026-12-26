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
use crate::menu::{MenuEntry, MenuKey, MenuKeyOutcome, MenuMetrics};
use crate::motion::cubic_bezier_ease;
use crate::render::{FontFamily, Rect, Rgba, Scene, TextAnchor};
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
    pub fn reposition(
        &mut self,
        anchor: (f32, f32),
        bounds: Rect,
        scale: f32,
        metrics: &MenuMetrics,
    ) {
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
    pub fn pointer_release(
        &mut self,
        x: f32,
        y: f32,
        scale: f32,
        metrics: &MenuMetrics,
    ) -> Option<String> {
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

/// Visual metrics for a filterable combo box / pick list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComboBoxStyle {
    /// Preferred popup width in logical pixels.
    pub width: f32,
    /// Maximum popup height in logical pixels.
    pub max_height: f32,
    /// Field label font size.
    pub field_size: f32,
    /// Field horizontal padding.
    pub field_pad_x: f32,
    /// Field/popup corner radius.
    pub radius: f32,
    /// Popup row height.
    pub row_h: f32,
    /// Filter/search field height.
    pub search_h: f32,
    /// Number of rows visible before scrolling.
    pub visible_rows: usize,
    /// Popup inner padding.
    pub popup_pad: f32,
    /// Popup row font size.
    pub font_size: f32,
    /// Filter text size.
    pub search_size: f32,
    /// Show the filter field (`None` auto-shows when entries exceed 8).
    pub show_search: Option<bool>,
}

impl Default for ComboBoxStyle {
    fn default() -> Self {
        Self {
            width: 320.0,
            max_height: 360.0,
            field_size: 14.0,
            field_pad_x: 16.0,
            radius: 16.0,
            row_h: 36.0,
            search_h: 36.0,
            visible_rows: 6,
            popup_pad: 6.0,
            font_size: 14.0,
            search_size: 13.0,
            show_search: None,
        }
    }
}

/// Popup geometry shared by painting, hit-testing and pointer routing.
#[derive(Clone, Debug, PartialEq)]
pub struct ComboBoxPopupLayout {
    /// Outer popup card rect in window coordinates.
    pub card: Rect,
    /// Filter field rect.
    pub search: Rect,
    /// List content rect passed to the [`Menu`] core.
    pub list: Rect,
    /// Scrollbar track.
    pub track: Rect,
    /// Scrollbar thumb.
    pub thumb: Rect,
    /// Visible filtered rows: `(filtered_index, entry_index, rect)`.
    pub rows: Vec<(usize, usize, Rect)>,
    /// Total filtered entries.
    pub total: usize,
    /// First visible filtered index.
    pub first_visible: usize,
    /// Number of visible rows.
    pub visible_rows: usize,
}

/// Filterable combo box built on the shared [`Menu`] row core.
#[derive(Clone, Debug, Default)]
pub struct ComboBox {
    entries: Vec<String>,
    selected: Option<usize>,
    open: bool,
    filter: String,
    /// Caret byte index into `filter`.
    pub cursor: usize,
    /// Selection anchor byte index into `filter`.
    pub anchor: usize,
    /// Index into the filtered entries currently highlighted.
    pub highlighted: usize,
    /// First visible filtered index.
    pub first_visible: usize,
    chevron: DropdownChevron,
}

impl ComboBox {
    /// Creates a combo box from display strings and an optional selected index.
    pub fn new(entries: Vec<String>, selected: Option<usize>) -> Self {
        let selected = selected.filter(|&i| i < entries.len());
        Self {
            entries,
            selected,
            open: false,
            filter: String::new(),
            cursor: 0,
            anchor: 0,
            highlighted: 0,
            first_visible: 0,
            chevron: DropdownChevron::new(),
        }
    }

    /// Replaces entries and resets selection when out of range.
    pub fn set_entries(&mut self, entries: Vec<String>) {
        self.entries = entries;
        if self.selected.is_some_and(|i| i >= self.entries.len()) {
            self.selected = None;
        }
        self.highlighted = self
            .highlighted
            .min(self.filtered_indices().len().saturating_sub(1));
    }

    /// Returns all entries.
    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    /// Returns selected entry index.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Returns selected entry text.
    pub fn selected_label(&self) -> Option<&str> {
        self.selected
            .and_then(|i| self.entries.get(i))
            .map(String::as_str)
    }

    /// Sets selected entry index.
    pub fn set_selected(&mut self, index: Option<usize>) {
        self.selected = index.filter(|&i| i < self.entries.len());
    }

    /// Whether the popup is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Current filter text.
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Updates filter text and clamps the highlight/visible window.
    pub fn set_filter(&mut self, filter: impl Into<String>) {
        self.filter = filter.into();
        self.cursor = self.cursor.min(self.filter.len());
        self.anchor = self.anchor.min(self.filter.len());
        self.highlighted = 0;
        self.first_visible = 0;
    }

    /// Opens the popup, optionally focusing the current selection.
    pub fn open(&mut self, current_label: Option<&str>, visible_rows: usize) {
        self.open = true;
        self.chevron.set_open(true);
        self.filter.clear();
        self.cursor = 0;
        self.anchor = 0;
        let filtered = self.filtered_indices();
        self.highlighted = current_label
            .and_then(|label| {
                filtered.iter().position(|&i| {
                    self.entries
                        .get(i)
                        .is_some_and(|e| e.eq_ignore_ascii_case(label))
                })
            })
            .unwrap_or(0);
        self.first_visible = self.highlighted.saturating_sub(visible_rows / 2);
        self.ensure_visible(visible_rows);
    }

    /// Closes the popup and retracts the chevron.
    pub fn close(&mut self) {
        self.open = false;
        self.chevron.set_open(false);
    }

    /// Advances the chevron tween; true while animating.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.chevron.advance(dt)
    }

    /// Chevron animation progress (`0` closed, `1` open).
    pub fn chevron_progress(&self) -> f32 {
        self.chevron.progress()
    }

    /// Indices of entries matching the current case-insensitive filter.
    pub fn filtered_indices(&self) -> Vec<usize> {
        let query = self.filter.trim().to_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| query.is_empty() || entry.to_lowercase().contains(&query))
            .map(|(i, _)| i)
            .collect()
    }

    /// Keeps `highlighted` and `first_visible` inside `visible_rows`.
    pub fn ensure_visible(&mut self, visible_rows: usize) {
        let total = self.filtered_indices().len();
        let rows = visible_rows.max(1);
        if total == 0 {
            self.highlighted = 0;
            self.first_visible = 0;
            return;
        }
        self.highlighted = self.highlighted.min(total - 1);
        if self.highlighted < self.first_visible {
            self.first_visible = self.highlighted;
        } else if self.highlighted >= self.first_visible + rows {
            self.first_visible = self.highlighted + 1 - rows;
        }
        self.first_visible = self.first_visible.min(total.saturating_sub(rows));
    }

    /// Moves the highlighted row by `delta` in the filtered list.
    pub fn move_highlight(&mut self, delta: i32, visible_rows: usize) {
        let total = self.filtered_indices().len();
        if total == 0 {
            return;
        }
        let next = (self.highlighted as i64 + i64::from(delta)).rem_euclid(total as i64) as usize;
        self.highlighted = next;
        self.ensure_visible(visible_rows);
    }

    /// Moves highlight to the first matching entry (Home).
    pub fn highlight_first(&mut self) {
        self.highlighted = 0;
        self.first_visible = 0;
    }

    /// Moves highlight to the last matching entry (End).
    pub fn highlight_last(&mut self, visible_rows: usize) {
        let total = self.filtered_indices().len();
        self.highlighted = total.saturating_sub(1);
        self.ensure_visible(visible_rows);
    }

    /// Activates the highlighted filtered row; returns the chosen entry index.
    pub fn activate_highlighted(&mut self) -> Option<usize> {
        let filtered = self.filtered_indices();
        let entry = *filtered.get(self.highlighted)?;
        self.selected = Some(entry);
        self.close();
        Some(entry)
    }

    /// Scrolls the visible window by `delta` rows.
    pub fn scroll_rows(&mut self, delta: i32, visible_rows: usize) {
        let total = self.filtered_indices().len();
        let rows = visible_rows.max(1);
        let max_first = total.saturating_sub(rows);
        self.first_visible =
            (self.first_visible as i64 + i64::from(delta)).clamp(0, max_first as i64) as usize;
    }

    /// Builds the popup layout below (or above) `trigger` within `bounds`.
    /// Returns whether the popup shows the filter field.
    pub fn shows_search(&self, style: &ComboBoxStyle) -> bool {
        style
            .show_search
            .unwrap_or(self.entries.len() > 8 || !self.filter.is_empty())
    }

    /// Computes popup geometry for the open combo box.
    pub fn popup_layout(
        &self,
        trigger: Rect,
        bounds: Rect,
        scale: f32,
        style: &ComboBoxStyle,
    ) -> ComboBoxPopupLayout {
        let pad = style.popup_pad * scale;
        let has_search = self.shows_search(style);
        let search_h = if has_search {
            style.search_h * scale
        } else {
            0.0
        };
        let search_gap = if has_search { 4.0 } else { 0.0 };
        let row_h = style.row_h * scale;
        let filtered = self.filtered_indices();
        let total = filtered.len();
        let visible = total.min(style.visible_rows).max(1);
        let width = style.width.min((bounds.w - 16.0).max(120.0));
        let card_h = pad * 2.0 + search_h + search_gap + visible as f32 * row_h;
        let below = trigger.bottom() + 4.0;
        let card_y = if below + card_h <= bounds.bottom() - 8.0 {
            below
        } else {
            (trigger.y - 4.0 - card_h).max(bounds.y + 8.0)
        };
        let card_x = trigger.x.clamp(
            bounds.x + 8.0,
            (bounds.right() - width - 8.0).max(bounds.x + 8.0),
        );
        let card = Rect::new(card_x, card_y, width, card_h);
        let search = Rect::new(
            card.x + pad,
            card.y + pad,
            if has_search {
                (card.w - pad * 2.0).max(1.0)
            } else {
                0.0
            },
            search_h,
        );
        let list_top = search.bottom() + search_gap;
        let list_h = (visible as f32 * row_h).max(row_h);
        let list = Rect::new(card.x, list_top - pad, card.w, list_h + pad * 2.0);
        let mut rows = Vec::with_capacity(visible);
        let metrics = menu_metrics(style, scale);
        for offset in 0..visible {
            let filtered_index = self.first_visible + offset;
            if filtered_index >= total {
                break;
            }
            let entry_index = filtered[filtered_index];
            let row_rect = Rect::new(
                card.x + pad,
                list_top + offset as f32 * row_h,
                (card.w - pad * 2.0).max(1.0),
                row_h,
            );
            let _ = metrics;
            rows.push((filtered_index, entry_index, row_rect));
        }
        let track_h = list_h;
        let thumb_h = if total > visible {
            (track_h * visible as f32 / total as f32)
                .max(24.0 * scale)
                .min(track_h)
        } else {
            0.0
        };
        let track = Rect::new(
            card.right() - pad - 5.0 * scale,
            list_top,
            5.0 * scale,
            track_h,
        );
        let max_first = total.saturating_sub(visible).max(1);
        let thumb = Rect::new(
            track.x,
            track.y + (track_h - thumb_h) * (self.first_visible as f32 / max_first as f32),
            track.w,
            thumb_h,
        );
        ComboBoxPopupLayout {
            card,
            search,
            list,
            track,
            thumb,
            rows,
            total,
            first_visible: self.first_visible,
            visible_rows: visible,
        }
    }

    /// Paints the closed/open combo field surface, label and chevron.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_field(
        &self,
        scene: &mut Scene,
        rect: Rect,
        placeholder: &str,
        theme: &ThemePalette,
        style: &ComboBoxStyle,
        focused: bool,
        enabled: bool,
    ) {
        let bg = if enabled {
            theme.surface_container_highest
        } else {
            theme.surface_container_low
        };
        let border = if focused && enabled {
            theme.primary
        } else {
            theme.outline_variant
        };
        let alpha = if enabled {
            1.0
        } else {
            crate::design::STATE_DISABLED
        };
        let fill = [
            f32::from(bg[0]) / 255.0,
            f32::from(bg[1]) / 255.0,
            f32::from(bg[2]) / 255.0,
            if enabled { 1.0 } else { 0.55 },
        ];
        let edge = [
            f32::from(border[0]) / 255.0,
            f32::from(border[1]) / 255.0,
            f32::from(border[2]) / 255.0,
            alpha,
        ];
        scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            style.radius.min(rect.h * 0.5),
            if focused && enabled { 2.0 } else { 1.0 },
            fill,
            edge,
        );
        let shown = self
            .selected_label()
            .map(|label| {
                crate::desktop_widgets::fit_text(
                    label,
                    style.field_size,
                    500,
                    (rect.w - 64.0).max(20.0),
                )
            })
            .unwrap_or_else(|| placeholder.to_owned());
        let ink = if self.selected.is_some() {
            theme.on_surface
        } else {
            theme.on_surface_variant
        };
        if !shown.is_empty() {
            scene.text(
                rect.x + style.field_pad_x,
                crate::render::text_vcenter(rect.cy(), style.field_size),
                shown,
                style.field_size,
                500,
                [
                    f32::from(ink[0]) / 255.0,
                    f32::from(ink[1]) / 255.0,
                    f32::from(ink[2]) / 255.0,
                    alpha,
                ],
                FontFamily::Sans,
            );
        }
        let glyph = if self.open {
            "arrow_drop_up"
        } else {
            "arrow_drop_down"
        };
        scene.text_anchored(
            rect.right() - 16.0,
            crate::render::icon_vcenter(rect.cy(), 20.0),
            glyph,
            20.0,
            400,
            [
                f32::from(theme.on_surface_variant[0]) / 255.0,
                f32::from(theme.on_surface_variant[1]) / 255.0,
                f32::from(theme.on_surface_variant[2]) / 255.0,
                alpha,
            ],
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }

    /// Paints the popup on its own surface (or overlay layer). The row list
    /// is drawn by the shared [`Menu`] core, giving combo boxes the same row
    /// visuals, check marks and hover/focus treatment as every menu.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_popup(
        &self,
        scene: &mut Scene,
        layout: &ComboBoxPopupLayout,
        anchor: (f32, f32),
        enter_scale: f32,
        alpha: f32,
        scale: f32,
        theme: &ThemePalette,
        glass_alpha: f32,
        style: &ComboBoxStyle,
        caret_visible: bool,
    ) {
        self.paint_popup_layers(
            scene,
            None,
            layout,
            anchor,
            enter_scale,
            alpha,
            scale,
            theme,
            glass_alpha,
            style,
            caret_visible,
            Some(self.highlighted),
            (0.0, 0.0),
        );
    }

    /// Paints popup chrome and optionally separates the scrolling rows into a
    /// clipped layer. Row geometry comes from the same layout used for hits.
    /// A host can suppress the highlight while scrolling and provide the
    /// scrollbar's hover and drag progress.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_popup_layers(
        &self,
        scene: &mut Scene,
        row_layer: Option<&mut Scene>,
        layout: &ComboBoxPopupLayout,
        anchor: (f32, f32),
        enter_scale: f32,
        alpha: f32,
        scale: f32,
        theme: &ThemePalette,
        glass_alpha: f32,
        style: &ComboBoxStyle,
        caret_visible: bool,
        highlight: Option<usize>,
        scrollbar_state: (f32, f32),
    ) {
        if layout.card.w <= 0.0 || layout.card.h <= 0.0 || alpha <= 0.0005 {
            return;
        }
        let card = crate::widgets::menu_scaled_rect(layout.card, anchor, enter_scale);
        let glass = glass_alpha.clamp(0.95, 1.0);
        crate::widgets::shadow(
            scene,
            card,
            style.radius,
            crate::widgets::Elevation::Medium,
            theme,
        );
        let fill = [
            f32::from(theme.surface_container_high[0]) / 255.0,
            f32::from(theme.surface_container_high[1]) / 255.0,
            f32::from(theme.surface_container_high[2]) / 255.0,
            glass * alpha,
        ];
        let edge = [
            f32::from(theme.on_surface[0]) / 255.0,
            f32::from(theme.on_surface[1]) / 255.0,
            f32::from(theme.on_surface[2]) / 255.0,
            0.08 * alpha,
        ];
        scene.outlined_round_rect(
            card.x,
            card.y,
            card.w,
            card.h,
            style.radius,
            1.0,
            fill,
            edge,
        );
        let dx = card.x - layout.card.x;
        let dy = card.y - layout.card.y;
        let translated = |r: Rect| Rect::new(r.x + dx, r.y + dy, r.w, r.h);
        if layout.search.h > 0.0 {
            let search = translated(layout.search);
            let colors = crate::field::TextFieldColors::from_theme(theme, true);
            let field_style = crate::field::TextFieldStyle {
                background: [
                    f32::from(theme.surface_container_low[0]) / 255.0,
                    f32::from(theme.surface_container_low[1]) / 255.0,
                    f32::from(theme.surface_container_low[2]) / 255.0,
                    glass.max(0.97) * alpha,
                ],
                border: [
                    f32::from(theme.primary[0]) / 255.0,
                    f32::from(theme.primary[1]) / 255.0,
                    f32::from(theme.primary[2]) / 255.0,
                    alpha,
                ],
                border_width: 2.0,
                radius: search.h * 0.5,
                font_size: style.search_size * scale,
                weight: 420,
                pad_x: 14.0 * scale,
                leading_icon: None,
                trailing_icon: None,
                icon_size: style.search_size * 1.2 * scale,
                icon_gap: 8.0 * scale,
                enabled: true,
            };
            let placeholder = format!("Search {} options", self.entries.len());
            let field_spec = crate::field::TextFieldSpec {
                text: &self.filter,
                cursor: self.cursor,
                anchor: self.anchor,
                placeholder: &placeholder,
                caret_visible,
            };
            crate::field::paint_text_field(scene, search, &field_spec, &field_style, &colors);
        }
        // Menu core rows.
        let entries: Vec<crate::menu::MenuEntry> = layout
            .rows
            .iter()
            .map(|(_, entry_index, _)| {
                let label = self.entries.get(*entry_index).cloned().unwrap_or_default();
                let selected = self.selected == Some(*entry_index);
                crate::menu::MenuEntry::item(entry_index.to_string(), label).checked(selected)
            })
            .collect();
        let mut menu = crate::menu::Menu::new(entries);
        if let Some(offset) = layout
            .rows
            .iter()
            .position(|(filtered_index, _, _)| Some(*filtered_index) == highlight)
        {
            menu.set_focus(offset);
        }
        if let Some((_, _, first)) = layout.rows.first() {
            let metrics = menu_metrics(style, scale);
            let first = translated(*first);
            let rows_card = Rect::new(
                first.x - metrics.pad,
                first.y - metrics.pad,
                first.w + 2.0 * metrics.pad,
                layout.rows.len() as f32 * first.h + 2.0 * metrics.pad,
            );
            let rows_scene = if let Some(layer) = row_layer {
                let list = translated(layout.list);
                layer.clip = Some([list.x, list.y, list.w, list.h]);
                layer
            } else {
                &mut *scene
            };
            // Metrics are already in physical coordinates; Menu scales
            // them once, so use the unscaled style here.
            menu.paint_entries_in(rows_scene, rows_card, 1.0, &metrics, theme, glass, alpha);
        }
        if layout.thumb.h > 0.0 {
            if layout.search.h > 0.0 {
                scene.round_rect(
                    card.x + style.popup_pad * scale,
                    card.y + style.popup_pad * scale + style.search_h * scale + 4.0 * scale,
                    (card.w - style.popup_pad * 2.0 * scale).max(1.0),
                    1.0,
                    0.5,
                    [
                        f32::from(theme.outline_variant[0]) / 255.0,
                        f32::from(theme.outline_variant[1]) / 255.0,
                        f32::from(theme.outline_variant[2]) / 255.0,
                        0.45 * alpha,
                    ],
                );
            }
            let thumb = Rect::new(
                card.x + (layout.thumb.x - layout.card.x),
                card.y + (layout.thumb.y - layout.card.y),
                layout.thumb.w,
                layout.thumb.h,
            );
            let track = Rect::new(
                card.x + (layout.track.x - layout.card.x),
                card.y + (layout.track.y - layout.card.y),
                layout.track.w,
                layout.track.h,
            );
            crate::widgets::scrollbar_animated(
                scene,
                crate::widgets::ScrollbarMetrics { track, thumb },
                theme,
                scrollbar_state.0,
                scrollbar_state.1,
                5.0,
                8.0,
            );
        }
    }

    /// Returns the entry index under popup-local point `(x, y)`.
    pub fn hit_test_popup(
        &self,
        layout: &ComboBoxPopupLayout,
        x: f32,
        y: f32,
        card: Rect,
    ) -> Option<usize> {
        let dx = card.x - layout.card.x;
        let dy = card.y - layout.card.y;
        for (filtered_index, entry_index, rect) in &layout.rows {
            let local = Rect::new(rect.x + dx, rect.y + dy, rect.w, rect.h);
            if local.contains(x, y) {
                let _ = filtered_index;
                return Some(*entry_index);
            }
        }
        let _ = layout.total;
        None
    }

    /// Paints the wall behind the popup on its own surface (transparent
    /// fallback; the host can use a compositor-blurred popup surface).
    pub fn clear_popup_surface(&mut self) -> Scene {
        let _ = &mut self.open;
        Scene::new([0.0; 4])
    }
}

fn menu_metrics(style: &ComboBoxStyle, scale: f32) -> crate::menu::MenuMetrics {
    crate::menu::MenuMetrics {
        pad: style.popup_pad,
        row_h: style.row_h,
        sep_h: 9.0,
        heading_h: 26.0,
        radius: style.radius,
        icon_size: 18.0,
        font_size: style.font_size,
        hint_size: 12.0,
        min_w: style.width,
        max_w: style.width,
    }
    .scaled(scale)
}

/// Paints a closed/active select-field surface with display text and a
/// rotating chevron without owning a [`ComboBox`] state (for hosts whose
/// selection lives in their own preference model).
#[allow(clippy::too_many_arguments)]
pub fn paint_select_field(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    placeholder: &str,
    theme: &ThemePalette,
    radius: f32,
    font_size: f32,
    pad_x: f32,
    focused: bool,
    open: bool,
    enabled: bool,
) {
    let bg = if enabled {
        theme.surface_container_highest
    } else {
        theme.surface_container_low
    };
    let border = if focused || open {
        theme.primary
    } else {
        theme.outline_variant
    };
    let alpha = if enabled { 1.0 } else { 0.55 };
    let fill = [
        f32::from(bg[0]) / 255.0,
        f32::from(bg[1]) / 255.0,
        f32::from(bg[2]) / 255.0,
        if enabled { 1.0 } else { 0.5 },
    ];
    let edge = [
        f32::from(border[0]) / 255.0,
        f32::from(border[1]) / 255.0,
        f32::from(border[2]) / 255.0,
        alpha,
    ];
    scene.outlined_round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius.min(rect.h * 0.5),
        if focused || open { 2.0 } else { 1.0 },
        fill,
        edge,
    );
    let unset = label.trim().is_empty();
    let shown = if unset {
        placeholder.to_owned()
    } else {
        crate::desktop_widgets::fit_text(label, font_size, 500, (rect.w - pad_x - 48.0).max(20.0))
    };
    let ink = if unset {
        theme.on_surface_variant
    } else {
        theme.on_surface
    };
    if !shown.is_empty() {
        scene.text(
            rect.x + pad_x,
            crate::render::text_vcenter(rect.cy(), font_size),
            shown,
            font_size,
            500,
            [
                f32::from(ink[0]) / 255.0,
                f32::from(ink[1]) / 255.0,
                f32::from(ink[2]) / 255.0,
                alpha,
            ],
            FontFamily::Sans,
        );
    }
    let arrow_ink = [
        f32::from(theme.on_surface_variant[0]) / 255.0,
        f32::from(theme.on_surface_variant[1]) / 255.0,
        f32::from(theme.on_surface_variant[2]) / 255.0,
        alpha,
    ];
    let glyph_cx = if open {
        rect.right() - 22.0
    } else {
        rect.right() - 16.0
    };
    scene.text_anchored(
        glyph_cx,
        crate::render::icon_vcenter(rect.cy(), 20.0),
        if open {
            "arrow_drop_up"
        } else {
            "arrow_drop_down"
        },
        20.0,
        400,
        arrow_ink,
        FontFamily::Icons,
        TextAnchor::End,
    );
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

    #[test]
    fn combo_box_filters_scrolls_activates_and_paints_menu_rows() {
        let mut combo = ComboBox::new(
            vec!["Alpha".into(), "Beta".into(), "Alpine".into()],
            Some(0),
        );
        assert_eq!(combo.selected_label(), Some("Alpha"));
        combo.open(Some("Alpha"), 4);
        assert!(combo.is_open());
        combo.set_filter("al");
        assert_eq!(combo.filtered_indices(), vec![0, 2]);
        combo.move_highlight(1, 4);
        let trigger = Rect::new(40.0, 20.0, 260.0, 40.0);
        let bounds = Rect::new(0.0, 0.0, 800.0, 600.0);
        let style = ComboBoxStyle::default();
        let unfiltered = ComboBox::new(
            (0..6).map(|i| format!("Option {i}")).collect(),
            Some(0),
        );
        assert_eq!(
            unfiltered.popup_layout(trigger, bounds, 1.0, &style).search.h,
            0.0
        );
        let layout = combo.popup_layout(trigger, bounds, 1.0, &style);
        assert_eq!(layout.total, 2);
        assert_eq!(layout.rows.len(), 2);
        assert!(layout.card.y > trigger.bottom());
        let mut scene = Scene::new([0.0; 4]);
        combo.paint_popup(
            &mut scene,
            &layout,
            (layout.card.x, layout.card.y),
            1.0,
            1.0,
            1.0,
            &ThemePalette::default(),
            0.8,
            &style,
            true,
        );
        assert!(scene.texts.iter().any(|t| t.text == "Alpine"));
        assert!(scene.texts.iter().any(|t| t.text == "al"));
        assert_eq!(combo.activate_highlighted(), Some(2));
        assert_eq!(combo.selected_label(), Some("Alpine"));
        assert!(!combo.is_open());
    }
}
