// SPDX-License-Identifier: Apache-2.0
//! The shared menu core: entries, metrics, painting, hit-testing and
//! keyboard navigation for every popup menu in Bwliss.
//!
//! [`Menu`] knows nothing about windows, anchors or animation. The
//! popup widgets build on it:
//! - [`crate::context_menu::ContextMenu`] positions a `Menu` as a
//!   cursor-anchored popup with an enter tween (Files, shell menus).
//! - [`crate::context_menu::DesktopContextMenu`] is the desktop
//!   surface menu (the "access Widgets" right-click menu), same core.
//! - [`crate::dropdown::DropdownMenu`] pairs a `Menu` popup with the
//!   animated dropdown chevron of its select field.
//!
//! Painting uses a glass card fill (`surface_container_high` at the
//! caller's `glass_alpha`), so a compositor that frosts translucent
//! popup surfaces (KitWM layer/window blur) blurs behind the menu —
//! render menus on their own popup surface, GTK4/Libadwaita style.

use crate::desktop_widgets::{fit_text, text_width};
use crate::render::{icon_vcenter, text_vcenter, FontFamily, Rect, Rgba, Scene, TextAnchor};
use crate::theme::{Rgb, ThemePalette};
use crate::widgets::{self, Elevation};

fn rgba(rgb: Rgb, alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

/// One selectable row, or a structural entry.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuEntry {
    /// A clickable item carrying an opaque caller `id`.
    Item(Box<MenuItem>),
    /// Hairline separator.
    Separator,
    /// Small-caps section heading.
    Heading(String),
}

impl MenuEntry {
    /// Plain item with no icon/hint.
    pub fn item(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Item(Box::new(MenuItem::new(id, label)))
    }
    /// Item with a Material icon glyph.
    pub fn item_icon(id: impl Into<String>, label: impl Into<String>, icon: &'static str) -> Self {
        Self::Item(Box::new(MenuItem::new(id, label).icon(icon)))
    }
    /// Creates a separator row.
    pub fn separator() -> Self {
        Self::Separator
    }
    /// Creates a heading row with the supplied text.
    pub fn heading(text: impl Into<String>) -> Self {
        Self::Heading(text.into())
    }
    /// Sets the hint text for the menu entry.
    pub fn hint(self, hint: impl Into<String>) -> Self {
        self.mutate(|i| i.hint = hint.into())
    }
    /// Sets the checked state for the menu entry.
    pub fn checked(self, checked: bool) -> Self {
        self.mutate(|i| i.checked = checked)
    }
    /// Sets whether the menu entry can be activated.
    pub fn disabled(self, disabled: bool) -> Self {
        self.mutate(|i| i.disabled = disabled)
    }
    /// Sets whether the entry uses destructive styling.
    pub fn danger(self, danger: bool) -> Self {
        self.mutate(|i| i.danger = danger)
    }
    /// Sets whether the entry opens a submenu.
    pub fn submenu(self, submenu: bool) -> Self {
        self.mutate(|i| i.submenu = submenu)
    }
    fn mutate(mut self, f: impl FnOnce(&mut MenuItem)) -> Self {
        if let Self::Item(item) = &mut self {
            f(item);
        }
        self
    }
    /// Whether this entry can be hovered/activated.
    pub fn is_selectable(&self) -> bool {
        matches!(self, Self::Item(item) if !item.disabled)
    }
}

/// A single menu row.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    /// Opaque id handed back on activation.
    pub id: String,
    /// Human-readable label.
    pub label: String,
    /// Material icon name; empty with `checked` draws a check, empty
    /// otherwise reserves the icon slot silently.
    pub icon: &'static str,
    /// Whether the row reserves space for an icon.
    pub no_icon: bool,
    /// Right-aligned shortcut/hint text (e.g. `Ctrl+C`).
    pub hint: String,
    /// Whether the item is checked.
    pub checked: bool,
    /// Whether the item is disabled.
    pub disabled: bool,
    /// Whether the action uses destructive styling.
    pub danger: bool,
    /// Trailing chevron (submenu affordance).
    pub submenu: bool,
}

impl MenuItem {
    /// Creates an enabled menu item with the supplied identifier and label.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: "",
            no_icon: false,
            hint: String::new(),
            checked: false,
            disabled: false,
            danger: false,
            submenu: false,
        }
    }
    /// Sets the icon name for the menu item.
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = icon;
        self
    }
    /// Sets whether the item reserves an empty icon slot.
    pub fn no_icon(mut self, no_icon: bool) -> Self {
        self.no_icon = no_icon;
        self
    }
    /// Sets the secondary hint text.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
    /// Sets the checked state.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
    /// Sets whether the item can be activated.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Sets whether the item uses destructive styling.
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }
    /// Sets whether the item opens a submenu.
    pub fn submenu(mut self, submenu: bool) -> Self {
        self.submenu = submenu;
        self
    }
}

/// Logical metrics for a scale (all values in dp before `scale`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuMetrics {
    /// Horizontal padding in logical pixels.
    pub pad: f32,
    /// Menu item height in logical pixels.
    pub row_h: f32,
    /// Separator height in logical pixels.
    pub sep_h: f32,
    /// Heading height in logical pixels.
    pub heading_h: f32,
    /// Corner radius in logical pixels.
    pub radius: f32,
    /// Icon size in logical pixels.
    pub icon_size: f32,
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Hint text size in logical pixels.
    pub hint_size: f32,
    /// Minimum menu width in logical pixels.
    pub min_w: f32,
    /// Maximum menu width in logical pixels.
    pub max_w: f32,
}

impl Default for MenuMetrics {
    fn default() -> Self {
        Self {
            pad: 6.0,
            row_h: 36.0,
            sep_h: 9.0,
            heading_h: 26.0,
            radius: 16.0,
            icon_size: 18.0,
            font_size: 14.0,
            hint_size: 12.0,
            min_w: 212.0,
            max_w: 340.0,
        }
    }
}

impl MenuMetrics {
    /// Returns these dimensions multiplied by `scale`.
    pub fn scaled(&self, scale: f32) -> Self {
        let s = scale.max(0.01);
        Self {
            pad: self.pad * s,
            row_h: self.row_h * s,
            sep_h: self.sep_h * s,
            heading_h: self.heading_h * s,
            radius: self.radius * s,
            icon_size: self.icon_size * s,
            font_size: self.font_size * s,
            hint_size: self.hint_size * s,
            min_w: self.min_w * s,
            max_w: self.max_w * s,
        }
    }
}

/// Keyboard input for [`Menu::handle_key`], layout-independent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
    /// Move focus to the previous menu item.
    Up,
    /// Move focus to the next menu item.
    Down,
    /// Move focus to the first menu item.
    Home,
    /// Move focus to the last menu item.
    End,
    /// Activate the focused menu item.
    Enter,
    /// Close the menu.
    Escape,
    /// Type-ahead character.
    Char(char),
}

/// Outcome of a key press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuKeyOutcome {
    /// The menu did not handle the key.
    Unhandled,
    /// Focus/hover moved; repaint.
    Moved,
    /// Activate the focused entry (its id).
    Activate(String),
    /// Dismiss.
    Dismiss,
}

/// The shared menu core (entries + interaction + painting).
#[derive(Clone, Debug, Default)]
pub struct Menu {
    entries: Vec<MenuEntry>,
    hover: Option<usize>,
    focus: Option<usize>,
}

impl Menu {
    /// Creates a menu from its entries.
    pub fn new(entries: Vec<MenuEntry>) -> Self {
        let mut menu = Self {
            entries,
            hover: None,
            focus: None,
        };
        menu.focus = menu.first_selectable();
        menu
    }

    /// Returns the current menu entries.
    pub fn entries(&self) -> &[MenuEntry] {
        &self.entries
    }

    /// Replaces the menu entries.
    pub fn set_entries(&mut self, entries: Vec<MenuEntry>) {
        self.entries = entries;
        self.hover = None;
        self.focus = self.first_selectable();
    }

    /// Returns whether the menu has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the index of the hovered entry, if any.
    pub fn hover(&self) -> Option<usize> {
        self.hover
    }

    /// Returns the index of the focused entry, if any.
    pub fn focus(&self) -> Option<usize> {
        self.focus
    }

    /// Focuses entry `index` when it is selectable.
    pub fn set_focus(&mut self, index: usize) {
        if self.entries.get(index).is_some_and(|e| e.is_selectable()) {
            self.focus = Some(index);
            self.hover = Some(index);
        }
    }

    /// Clears pointer hover state.
    pub fn clear_hover(&mut self) {
        self.hover = None;
    }

    /// Clears keyboard focus.
    pub fn clear_focus(&mut self) {
        self.focus = None;
    }

    fn first_selectable(&self) -> Option<usize> {
        self.entries.iter().position(|e| e.is_selectable())
    }

    fn selectable_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_selectable())
            .map(|(i, _)| i)
            .collect()
    }

    /// Returns the identifier at `index`, if the entry has one.
    pub fn id_at(&self, index: usize) -> Option<&String> {
        match self.entries.get(index) {
            Some(MenuEntry::Item(item)) => Some(&item.id),
            _ => None,
        }
    }

    /// Entry height at `scale` under `metrics`.
    fn entry_h(entry: &MenuEntry, m: &MenuMetrics) -> f32 {
        match entry {
            MenuEntry::Separator => m.sep_h,
            MenuEntry::Heading(_) => m.heading_h,
            MenuEntry::Item(_) => m.row_h,
        }
    }

    /// (width, height) the card needs at `scale`, clamped to `max_w`.
    pub fn measure(&self, scale: f32, metrics: &MenuMetrics) -> (f32, f32) {
        let m = metrics.scaled(scale);
        let mut w = m.min_w;
        for entry in &self.entries {
            let need = match entry {
                MenuEntry::Separator => 0.0,
                MenuEntry::Heading(text) => {
                    m.pad * 2.0 + text_width(text, m.hint_size, 650) + 24.0 * scale
                }
                MenuEntry::Item(item) => {
                    let mut row = 52.0 * scale + text_width(&item.label, m.font_size, 550);
                    if !item.hint.is_empty() {
                        row += text_width(&item.hint, m.hint_size, 450) + 28.0 * scale;
                    }
                    if item.submenu {
                        row += 24.0 * scale;
                    }
                    row
                }
            };
            w = w.max(need);
        }
        let w = w.min(m.max_w);
        let mut h = m.pad * 2.0;
        for entry in &self.entries {
            h += Self::entry_h(entry, &m);
        }
        (w, h)
    }

    /// Row rect for entry `index` inside card `rect`, if it is an item.
    pub fn row_rect(&self, rect: Rect, index: usize, scale: f32, metrics: &MenuMetrics) -> Option<Rect> {
        let m = metrics.scaled(scale);
        let mut y = rect.y + m.pad;
        for (i, entry) in self.entries.iter().enumerate() {
            let h = Self::entry_h(entry, &m);
            if i == index {
                return match entry {
                    MenuEntry::Item(_) => Some(Rect::new(
                        rect.x + m.pad,
                        y,
                        (rect.w - m.pad * 2.0).max(0.0),
                        h,
                    )),
                    _ => None,
                };
            }
            y += h;
        }
        None
    }

    /// Entry index under `(x, y)` within card `rect` (selectable only).
    pub fn hit_at(&self, rect: Rect, x: f32, y: f32, scale: f32, metrics: &MenuMetrics) -> Option<usize> {
        let m = metrics.scaled(scale);
        if !rect.contains(x, y) {
            return None;
        }
        let mut y_acc = rect.y + m.pad;
        for (i, entry) in self.entries.iter().enumerate() {
            let h = Self::entry_h(entry, &m);
            if y >= y_acc && y < y_acc + h {
                return entry.is_selectable().then_some(i);
            }
            y_acc += h;
        }
        None
    }

    /// Updates hover/focus from a pointer position; returns the id.
    pub fn pointer_motion(&mut self, rect: Rect, x: f32, y: f32, scale: f32, metrics: &MenuMetrics) -> Option<String> {
        let hit = self.hit_at(rect, x, y, scale, metrics);
        self.hover = hit;
        if hit.is_some() {
            self.focus = hit;
        }
        hit.and_then(|i| self.id_at(i).cloned())
    }

    /// The id entry `index` would activate (does not mutate focus).
    pub fn activatable_id(&self, index: usize) -> Option<String> {
        if self.entries.get(index).is_some_and(|e| e.is_selectable()) {
            self.id_at(index).cloned()
        } else {
            None
        }
    }

    /// Handles a menu key and reports the resulting action.
    pub fn handle_key(&mut self, key: MenuKey, dismiss_on_escape: bool) -> MenuKeyOutcome {
        let selectable = self.selectable_indices();
        if selectable.is_empty() {
            return if key == MenuKey::Escape && dismiss_on_escape {
                MenuKeyOutcome::Dismiss
            } else {
                MenuKeyOutcome::Unhandled
            };
        }
        match key {
            MenuKey::Escape if dismiss_on_escape => MenuKeyOutcome::Dismiss,
            MenuKey::Escape => MenuKeyOutcome::Unhandled,
            MenuKey::Enter => match self.focus.or(self.hover) {
                Some(i) => match self.activatable_id(i) {
                    Some(id) => MenuKeyOutcome::Activate(id),
                    None => MenuKeyOutcome::Unhandled,
                },
                None => MenuKeyOutcome::Unhandled,
            },
            MenuKey::Down | MenuKey::Up => {
                let dir = if key == MenuKey::Down { 1isize } else { -1isize };
                let cur = self
                    .focus
                    .and_then(|f| selectable.iter().position(|&i| i == f))
                    .map(|p| p as isize)
                    .unwrap_or(if dir > 0 { -1 } else { selectable.len() as isize });
                let next = (cur + dir).rem_euclid(selectable.len() as isize) as usize;
                self.focus = Some(selectable[next]);
                self.hover = self.focus;
                MenuKeyOutcome::Moved
            }
            MenuKey::Home => {
                self.focus = selectable.first().copied();
                self.hover = self.focus;
                MenuKeyOutcome::Moved
            }
            MenuKey::End => {
                self.focus = selectable.last().copied();
                self.hover = self.focus;
                MenuKeyOutcome::Moved
            }
            MenuKey::Char(ch) => {
                let needle = ch.to_lowercase().next().unwrap_or(ch);
                let start = self.focus.unwrap_or(0);
                let n = self.entries.len();
                for step in 1..=n {
                    let idx = (start + step) % n.max(1);
                    if let Some(MenuEntry::Item(item)) = self.entries.get(idx) {
                        if !item.disabled
                            && item.label.trim_start().to_lowercase().starts_with(needle)
                        {
                            self.focus = Some(idx);
                            self.hover = Some(idx);
                            return MenuKeyOutcome::Moved;
                        }
                    }
                }
                MenuKeyOutcome::Unhandled
            }
        }
    }

    /// Paints the menu card and rows into `card` (the unscaled rect;
    /// `enter_scale` about `anchor` and `alpha` come from the popup
    /// wrapper's tween — pass 1.0/1.0 for a plain inline menu).
    #[allow(clippy::too_many_arguments)]
    pub fn paint_at(
        &self,
        scene: &mut Scene,
        card_rect: Rect,
        anchor: (f32, f32),
        enter_scale: f32,
        alpha: f32,
        scale: f32,
        metrics: &MenuMetrics,
        theme: &ThemePalette,
        glass_alpha: f32,
    ) {
        if card_rect.w <= 0.0 || card_rect.h <= 0.0 || alpha <= 0.0005 {
            return;
        }
        let m = metrics.scaled(scale);
        let card = widgets::menu_scaled_rect(card_rect, anchor, enter_scale);
        let glass = glass_alpha.clamp(0.0, 1.0);
        widgets::shadow(scene, card, m.radius, Elevation::Medium, theme);
        scene.outlined_round_rect(
            card.x,
            card.y,
            card.w,
            card.h,
            m.radius,
            1.0,
            rgba(theme.surface_container_high, glass * alpha),
            rgba(theme.on_surface, 0.08 * alpha),
        );
        let mut y = card.y + m.pad;
        for (index, entry) in self.entries.iter().enumerate() {
            match entry {
                MenuEntry::Separator => {
                    scene.round_rect(
                        card.x + 12.0 * scale,
                        y + m.sep_h * 0.5,
                        (card.w - 24.0 * scale).max(0.0),
                        1.0,
                        0.5,
                        rgba(theme.outline_variant, 0.5 * alpha),
                    );
                    y += m.sep_h;
                }
                MenuEntry::Heading(text) => {
                    let shown = fit_text(text, m.hint_size, 650, (card.w - 24.0 * scale).max(1.0));
                    scene.text(
                        card.x + 12.0 * scale,
                        text_vcenter(y + m.heading_h * 0.5, m.hint_size),
                        &shown,
                        m.hint_size,
                        650,
                        rgba(theme.primary, alpha),
                        FontFamily::Sans,
                    );
                    y += m.heading_h;
                }
                MenuEntry::Item(item) => {
                    let rect = Rect::new(
                        card.x + m.pad,
                        y,
                        (card.w - m.pad * 2.0).max(0.0),
                        m.row_h,
                    );
                    let focused = self.focus == Some(index);
                    let hovered = self.hover == Some(index);
                    if !item.disabled && (focused || hovered) {
                        scene.round_rect(
                            rect.x,
                            rect.y,
                            rect.w,
                            rect.h,
                            (10.0 * scale).min(rect.h * 0.5),
                            rgba(
                                if item.danger {
                                    theme.error_container
                                } else {
                                    theme.on_surface
                                },
                                if item.danger {
                                    if focused { 0.72 } else { 0.55 }
                                } else if hovered {
                                    0.06
                                } else {
                                    0.05
                                } * alpha,
                            ),
                        );
                    }
                    if focused {
                        scene.outlined_round_rect(
                            rect.x + 0.5,
                            rect.y + 0.5,
                            (rect.w - 1.0).max(0.0),
                            (rect.h - 1.0).max(0.0),
                            (10.0 * scale).min(rect.h * 0.5),
                            1.0 * scale,
                            [0.0; 4],
                            rgba(theme.primary, 0.05 * alpha),
                        );
                    }
                    let ink = if item.disabled {
                        rgba(theme.on_surface_variant, 0.38 * alpha)
                    } else if item.danger {
                        rgba(theme.error, alpha)
                    } else {
                        rgba(theme.on_surface, alpha)
                    };
                    let icon_color = if item.disabled {
                        rgba(theme.on_surface_variant, 0.38 * alpha)
                    } else if item.checked {
                        rgba(theme.primary, alpha)
                    } else if item.danger {
                        rgba(theme.error, alpha)
                    } else {
                        rgba(theme.on_surface_variant, alpha)
                    };
                    if !item.no_icon {
                        let glyph_name = if item.checked && item.icon.is_empty() {
                            "check"
                        } else {
                            item.icon
                        };
                        if !glyph_name.is_empty() {
                            scene.text_anchored(
                                rect.x + 18.0 * scale,
                                icon_vcenter(rect.cy(), m.icon_size),
                                glyph_name,
                                m.icon_size,
                                400,
                                icon_color,
                                FontFamily::Icons,
                                TextAnchor::Center,
                            );
                        }
                    }
                    let label_x = rect.x + 38.0 * scale;
                    let hint_reserve = if item.hint.is_empty() {
                        0.0
                    } else {
                        text_width(&item.hint, m.hint_size, 450) + 18.0 * scale
                    };
                    let sub_reserve = if item.submenu { 24.0 * scale } else { 0.0 };
                    let label_w = (rect.w - 48.0 * scale - hint_reserve - sub_reserve).max(20.0);
                    let shown = fit_text(&item.label, m.font_size, 550, label_w);
                    scene.text(
                        label_x,
                        text_vcenter(rect.cy(), m.font_size),
                        &shown,
                        m.font_size,
                        550,
                        ink,
                        FontFamily::Sans,
                    );
                    if !item.hint.is_empty() {
                        scene.text_anchored(
                            rect.right() - 10.0 * scale - sub_reserve,
                            text_vcenter(rect.cy(), m.hint_size),
                            &item.hint,
                            m.hint_size,
                            450,
                            rgba(theme.on_surface_variant, 0.72 * alpha),
                            FontFamily::Sans,
                            TextAnchor::End,
                        );
                    }
                    if item.submenu {
                        scene.text_anchored(
                            rect.right() - 12.0 * scale,
                            icon_vcenter(rect.cy(), m.icon_size),
                            "chevron_right",
                            m.icon_size,
                            400,
                            rgba(theme.on_surface_variant, alpha),
                            FontFamily::Icons,
                            TextAnchor::Center,
                        );
                    }
                    y += m.row_h;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Menu {
        Menu::new(vec![
            MenuEntry::heading("File"),
            MenuEntry::item_icon("open", "Open", "open_in_new").hint("Enter"),
            MenuEntry::separator(),
            MenuEntry::item("copy", "Copy").hint("Ctrl+C"),
            MenuEntry::item("gone", "Gone").disabled(true),
            MenuEntry::item("trash", "Move to Trash").danger(true),
        ])
    }

    #[test]
    fn keyboard_skips_disabled_and_separators() {
        let mut menu = sample();
        assert_eq!(menu.focus(), Some(1));
        assert_eq!(menu.handle_key(MenuKey::Down, true), MenuKeyOutcome::Moved);
        assert_eq!(menu.focus(), Some(3));
        assert_eq!(menu.handle_key(MenuKey::Char('m'), true), MenuKeyOutcome::Moved);
        assert_eq!(menu.focus(), Some(5));
        assert_eq!(
            menu.handle_key(MenuKey::Enter, true),
            MenuKeyOutcome::Activate("trash".to_owned())
        );
    }

    #[test]
    fn measure_hit_and_paint_agree() {
        let menu = sample();
        let (w, h) = menu.measure(1.0, &MenuMetrics::default());
        assert!(w >= 212.0 && h > 100.0, "{w}x{h}");
        let rect = Rect::new(10.0, 10.0, w, h);
        let row = menu.row_rect(rect, 3, 1.0, &MenuMetrics::default()).unwrap();
        assert_eq!(menu.hit_at(rect, row.cx(), row.cy(), 1.0, &MenuMetrics::default()), Some(3));
        let mut scene = Scene::new([0.0; 4]);
        menu.paint_at(&mut scene, rect, (10.0, 10.0), 1.0, 1.0, 1.0, &MenuMetrics::default(), &ThemePalette::default(), 0.85);
        assert!(scene.texts.iter().any(|t| t.text == "Open"));
    }
}
