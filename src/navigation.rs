// SPDX-License-Identifier: Apache-2.0
//! Shared navigation and chrome widgets: tab bars, navigation rails,
//! sidebars, top app bars and toolbars.
//!
//! Layout helpers return plain [`Rect`]s and painters emit only scene
//! primitives, so hosts keep their data models and motion while sharing one
//! visual and hit-testing contract.

use crate::desktop_widgets::{fit_text, text_width};
use crate::render::{icon_vcenter, text_vcenter, FontFamily, Rect, Rgba, Scene, TextAnchor};
use crate::theme::ThemePalette;
use crate::widgets::rgba;

/// One tab in a tab bar.
#[derive(Clone, Debug, PartialEq)]
pub struct TabItem<'a> {
    /// Visible label.
    pub label: &'a str,
    /// Optional leading Material symbol.
    pub icon: Option<&'static str>,
}

/// Visual style for an individual tab or icon-tab button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabStyle {
    /// Label font size.
    pub font_size: f32,
    /// Label font weight.
    pub weight: f32,
    /// Selected label weight.
    pub selected_weight: f32,
    /// Icon size.
    pub icon_size: f32,
    /// Gap between icon and label.
    pub icon_gap: f32,
    /// Horizontal padding from the pill edge to content.
    pub leading_pad: f32,
    /// Trailing padding from content to the pill edge.
    pub trailing_pad: f32,
    /// Resting ink.
    pub idle_ink: Rgba,
    /// Selected ink.
    pub selected_ink: Rgba,
    /// Selected pill fill.
    pub active_fill: Rgba,
    /// Hover/pressed state tint.
    pub state_tint: Rgba,
}

impl TabStyle {
    /// Derives a tab style from a theme palette.
    pub fn from_theme(theme: &ThemePalette, font_size: f32, icon_size: f32) -> Self {
        Self {
            font_size,
            weight: 560.0,
            selected_weight: 650.0,
            icon_size,
            icon_gap: 7.0,
            leading_pad: 12.0,
            trailing_pad: 14.0,
            idle_ink: rgba(theme.on_surface_variant, 1.0),
            selected_ink: rgba(theme.on_primary, 1.0),
            active_fill: rgba(theme.primary, 1.0),
            state_tint: rgba(theme.on_surface, 1.0),
        }
    }
}

/// Natural width of a tab at rest/selected expansion.
pub fn tab_item_width(item: &TabItem<'_>, selected: bool, style: &TabStyle) -> f32 {
    let label = text_width(
        item.label,
        style.font_size,
        if selected {
            style.selected_weight as u16
        } else {
            style.weight as u16
        },
    );
    let icon = if item.icon.is_some() {
        style.icon_size + style.icon_gap
    } else {
        0.0
    };
    (style.leading_pad + icon + label + style.trailing_pad).max(style.icon_size)
}

/// Equal-width tab rects inside `area`.
pub fn equal_tab_rects(area: Rect, count: usize) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let w = (area.w / count as f32).max(1.0);
    (0..count)
        .map(|index| Rect::new(area.x + index as f32 * w, area.y, w, area.h))
        .collect()
}

/// Paints one tab with animated selection (`selected_t` 0..=1), hover/press
/// state layer and optional icon. `alpha` fades the whole tab; `scale` is
/// applied by the caller's rect when entrance motion is used.
#[allow(clippy::too_many_arguments)]
pub fn paint_tab_item(
    scene: &mut Scene,
    rect: Rect,
    item: &TabItem<'_>,
    selected_t: f32,
    selected: bool,
    hovered: bool,
    pressed: bool,
    alpha: f32,
    style: &TabStyle,
) {
    paint_tab_item_progress(
        scene,
        rect,
        item,
        selected_t,
        selected,
        if hovered { 1.0 } else { 0.0 },
        if pressed { 1.0 } else { 0.0 },
        alpha,
        style,
    );
}

/// Same as [`paint_tab_item`] with animated hover/press progress (`0..=1`).
/// Composite hover states on the parent tab stay continuous while a child
/// control (close button) is hovered or pressed.
#[allow(clippy::too_many_arguments)]
pub fn paint_tab_item_progress(
    scene: &mut Scene,
    rect: Rect,
    item: &TabItem<'_>,
    selected_t: f32,
    selected: bool,
    hover_t: f32,
    press_t: f32,
    alpha: f32,
    style: &TabStyle,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 || alpha <= 0.0005 {
        return;
    }
    let t = if selected_t.is_finite() {
        selected_t.clamp(0.0, 1.0)
    } else {
        f32::from(selected)
    };
    let radius = rect.h * 0.5;
    let hover = if hover_t.is_finite() {
        hover_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let press = if press_t.is_finite() {
        press_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let state = (crate::design::STATE_HOVER * hover).max(crate::design::STATE_PRESSED * press);
    if state > 0.0005 {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            [
                style.state_tint[0],
                style.state_tint[1],
                style.state_tint[2],
                state * alpha,
            ],
        );
    }
    if t > 0.0005 {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            [
                style.active_fill[0],
                style.active_fill[1],
                style.active_fill[2],
                style.active_fill[3] * t * alpha,
            ],
        );
    }
    let ink = [
        style.idle_ink[0] + (style.selected_ink[0] - style.idle_ink[0]) * t,
        style.idle_ink[1] + (style.selected_ink[1] - style.idle_ink[1]) * t,
        style.idle_ink[2] + (style.selected_ink[2] - style.idle_ink[2]) * t,
        (style.idle_ink[3] + (style.selected_ink[3] - style.idle_ink[3]) * t) * alpha,
    ];
    let weight = if selected {
        style.selected_weight as u16
    } else {
        style.weight as u16
    };
    let label_w = text_width(item.label, style.font_size, weight as u16);
    let content_w = label_w + item.icon.map_or(0.0, |_| style.icon_size + style.icon_gap);
    let start_x = rect.cx() - content_w * 0.5;
    let mut text_x = start_x;
    if let Some(icon) = item.icon {
        scene.text_anchored(
            start_x + style.icon_size * 0.5,
            icon_vcenter(rect.cy(), style.icon_size),
            icon,
            style.icon_size,
            400,
            ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        text_x += style.icon_size + style.icon_gap;
    }
    scene.text(
        text_x,
        text_vcenter(rect.cy(), style.font_size),
        fit_text(
            item.label,
            style.font_size,
            weight as u16,
            (rect.right() - text_x - 2.0).max(1.0),
        ),
        style.font_size,
        weight as u16,
        ink,
        FontFamily::Sans,
    );
}

/// Paints just a tab's icon and label at explicit positions (for hosts with
/// custom sliding-icon/pill motion that still want shared typography).
#[allow(clippy::too_many_arguments)]
pub fn paint_tab_glyph_label(
    scene: &mut Scene,
    icon_cx: Option<f32>,
    label_x: f32,
    cy: f32,
    icon: Option<&str>,
    label: &str,
    icon_size: f32,
    icon_weight: u16,
    label_size: f32,
    label_weight: u16,
    icon_ink: Rgba,
    label_ink: Rgba,
) {
    if let Some(glyph) = icon {
        scene.text_anchored(
            icon_cx.unwrap_or(label_x),
            icon_vcenter(cy, icon_size),
            glyph,
            icon_size,
            icon_weight,
            icon_ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
    if label_ink[3] > 0.001 {
        scene.text(
            label_x,
            text_vcenter(cy, label_size),
            label,
            label_size,
            label_weight,
            label_ink,
            FontFamily::Sans,
        );
    }
}

/// One item in a navigation rail or sidebar.
#[derive(Clone, Debug, PartialEq)]
pub struct NavItem<'a> {
    /// Visible label.
    pub label: &'a str,
    /// Material symbol icon.
    pub icon: &'static str,
    /// Optional right-aligned count/badge text.
    pub badge: Option<&'a str>,
    /// Whether the item is the active destination.
    pub selected: bool,
    /// Whether the glyph always uses its filled variant (hover/selected
    /// filled state still applies on top for unfilled items).
    pub filled: bool,
}

/// Style for navigation-rail rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavRailStyle {
    /// Row height.
    pub row_h: f32,
    /// Row corner radius.
    pub radius: f32,
    /// Icon size.
    pub icon_size: f32,
    /// Label font size.
    pub font_size: f32,
    /// Label font weight.
    pub weight: f32,
    /// Selected label weight.
    pub selected_weight: f32,
    /// Selection indicator fill.
    pub selected_fill: Rgba,
    /// Selected icon/label ink.
    pub selected_ink: Rgba,
    /// Idle icon/label ink.
    pub idle_ink: Rgba,
    /// Hover state tint.
    pub state_tint: Rgba,
    /// Inset from the row's left edge to the expanded icon box.
    pub icon_inset: f32,
    /// Gap between the icon box and the label.
    pub icon_gap: f32,
}

impl NavRailStyle {
    /// Standard Material navigation rail row style.
    pub fn from_theme(theme: &ThemePalette) -> Self {
        Self {
            row_h: 44.0,
            radius: 22.0,
            icon_size: 22.0,
            font_size: 14.0,
            weight: 520.0,
            selected_weight: 640.0,
            selected_fill: rgba(theme.secondary_container, 1.0),
            selected_ink: rgba(theme.on_secondary_container, 1.0),
            idle_ink: rgba(theme.on_surface_variant, 1.0),
            state_tint: rgba(theme.on_surface, 1.0),
            icon_inset: 12.0,
            icon_gap: 5.0,
        }
    }
}

/// Icon size under hover grow (`1.12` on hover, `0.92` on press),
/// quantized to half-pixel steps. A continuous fractional size makes
/// the glyph cache re-rasterize a slightly different outline every
/// frame, which reads as shivering; half-pixel steps settle cleanly.
pub fn hover_grown_icon_size(base: f32, hover_t: f32, press_t: f32) -> f32 {
    let hover = if hover_t.is_finite() {
        hover_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let press = if press_t.is_finite() {
        press_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    quantize_icon_size(base * (1.0 + 0.12 * hover - 0.08 * press))
}

/// Snaps an icon pixel size to the nearest half pixel for stable rasterization.
pub fn quantize_icon_size(size: f32) -> f32 {
    if size.is_finite() && size > 0.0 {
        (size * 2.0).round() / 2.0
    } else {
        size
    }
}

/// Paints one navigation rail/sidebar row.
///
/// `hovered` / `pressed` are convenience booleans for hosts without motion
/// springs; hosts with animated state should call
/// [`paint_nav_item_progress`] so fading highlights stay continuous and
/// multiple rows never ghost at full strength.
#[allow(clippy::too_many_arguments)]
pub fn paint_nav_item(
    scene: &mut Scene,
    rect: Rect,
    item: &NavItem<'_>,
    label_fade: f32,
    hovered: bool,
    pressed: bool,
    style: &NavRailStyle,
) {
    paint_nav_item_progress(
        scene,
        rect,
        item,
        label_fade,
        if hovered { 1.0 } else { 0.0 },
        if pressed { 1.0 } else { 0.0 },
        style,
    );
}

/// Paints one navigation rail/sidebar row with explicit animated hover and
/// press progress (`0..=1`). Hover and press use independent smooth blends
/// and `max` composition, so moving through rows or pressing a child control
/// never snaps or drops the highlight.
#[allow(clippy::too_many_arguments)]
pub fn paint_nav_item_progress(
    scene: &mut Scene,
    rect: Rect,
    item: &NavItem<'_>,
    label_fade: f32,
    hover_t: f32,
    press_t: f32,
    style: &NavRailStyle,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let radius = style.radius.min(rect.h * 0.5);
    let fill = if item.selected {
        style.selected_fill
    } else {
        [0.0; 4]
    };
    if fill[3] > 0.0 {
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, fill);
    }
    if !item.selected {
        let hover = if hover_t.is_finite() {
            hover_t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let press = if press_t.is_finite() {
            press_t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let alpha = (crate::design::STATE_HOVER * hover).max(crate::design::STATE_PRESSED * press);
        if alpha > 0.0005 {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                radius,
                [
                    style.state_tint[0],
                    style.state_tint[1],
                    style.state_tint[2],
                    alpha,
                ],
            );
        }
    }
    let ink = if item.selected {
        style.selected_ink
    } else {
        style.idle_ink
    };
    let open_icon_cx = rect.x + style.icon_inset + style.icon_size * 0.5;
    let icon_cx = rect.cx() + (open_icon_cx - rect.cx()) * label_fade.clamp(0.0, 1.0);
    // Lucid sidebar glyphs swell under the pointer (1.12 hover, 0.92 pressed)
    // and fill in as they do; selected rows stay filled.
    let hover_t = if hover_t.is_finite() {
        hover_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let press_t = if press_t.is_finite() {
        press_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let icon_size = hover_grown_icon_size(style.icon_size, hover_t, press_t);
    scene.text_anchored(
        icon_cx,
        icon_vcenter(rect.cy(), icon_size),
        item.icon,
        icon_size,
        400,
        ink,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let fill = hover_t.max(if item.selected || item.filled {
        1.0
    } else {
        0.0
    });
    scene.icon_fill((fill * 8.0).round() / 8.0);
    if label_fade > 0.01 {
        let text_x = open_icon_cx + style.icon_size * 0.5 + style.icon_gap;
        let weight = if item.selected {
            style.selected_weight
        } else {
            style.weight
        };
        let badge_w = item.badge.map_or(0.0, |b| text_width(b, 12.0, 600) + 24.0);
        let max_w = (rect.right() - 14.0 - badge_w - text_x).max(8.0);
        scene.text(
            text_x,
            text_vcenter(rect.cy(), style.font_size),
            fit_text(item.label, style.font_size, weight as u16, max_w),
            style.font_size,
            weight as u16,
            [ink[0], ink[1], ink[2], ink[3] * label_fade],
            FontFamily::Sans,
        );
    }
    if let Some(badge) = item.badge {
        let w = text_width(badge, 12.0, 600) + 14.0;
        let r = Rect::new(rect.right() - w - 12.0, rect.cy() - 11.0, w, 22.0);
        scene.round_rect(r.x, r.y, r.w, r.h, 11.0, [ink[0], ink[1], ink[2], 0.14]);
        scene.text_anchored(
            r.cx(),
            text_vcenter(r.cy(), 12.0),
            badge,
            12.0,
            600,
            ink,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
}

/// A section header row for sidebars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SectionHeaderStyle {
    /// Font size.
    pub font_size: f32,
    /// Font weight.
    pub weight: u16,
    /// Text ink.
    pub ink: Rgba,
    /// Disclosure icon.
    pub disclosure: Option<&'static str>,
    /// Disclosure glyph size.
    pub disclosure_size: f32,
}

/// Paints a sidebar/app-bar section heading with optional disclosure glyph.
pub fn paint_section_header(
    scene: &mut Scene,
    rect: Rect,
    title: &str,
    style: &SectionHeaderStyle,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let x = rect.x + 12.0;
    if let Some(icon) = style.disclosure {
        scene.text_anchored(
            x + style.disclosure_size * 0.5,
            icon_vcenter(rect.cy(), style.disclosure_size),
            icon,
            style.disclosure_size,
            400,
            style.ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
    let text_x = x + if style.disclosure.is_some() {
        style.disclosure_size + 6.0
    } else {
        0.0
    };
    let shown = fit_text(
        title,
        style.font_size,
        style.weight,
        (rect.right() - 10.0 - text_x).max(1.0),
    );
    scene.text(
        text_x,
        text_vcenter(rect.cy(), style.font_size),
        shown,
        style.font_size,
        style.weight,
        style.ink,
        FontFamily::Sans,
    );
}

/// Top app bar title layout and style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppBarStyle {
    /// Title font size.
    pub title_size: f32,
    /// Title font weight.
    pub title_weight: u16,
    /// Subtitle/blurb font size.
    pub subtitle_size: f32,
    /// Subtitle font weight.
    pub subtitle_weight: u16,
    /// Title ink.
    pub title_ink: Rgba,
    /// Subtitle ink.
    pub subtitle_ink: Rgba,
}

/// Paints a top app bar's title block at `rect.x` with vertical centring.
pub fn paint_app_bar_title(
    scene: &mut Scene,
    rect: Rect,
    icon: Option<&str>,
    title: &str,
    subtitle: &str,
    style: &AppBarStyle,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let mut text_x = rect.x;
    if let Some(glyph) = icon {
        let size = style.title_size * 1.1;
        scene.text_anchored(
            rect.x + size * 0.5,
            icon_vcenter(rect.y + style.title_size * 0.75, size),
            glyph,
            size,
            400,
            style.title_ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        text_x += size + 10.0;
    }
    let max_w = (rect.right() - text_x).max(1.0);
    scene.text(
        text_x,
        text_vcenter(rect.y + style.title_size * 0.75, style.title_size),
        fit_text(title, style.title_size, style.title_weight, max_w),
        style.title_size,
        style.title_weight,
        style.title_ink,
        FontFamily::Sans,
    );
    if !subtitle.is_empty() {
        scene.text(
            text_x,
            text_vcenter(rect.y + style.title_size * 1.5 + 14.0, style.subtitle_size),
            fit_text(subtitle, style.subtitle_size, style.subtitle_weight, max_w),
            style.subtitle_size,
            style.subtitle_weight,
            style.subtitle_ink,
            FontFamily::Sans,
        );
    }
}

/// A toolbar action button.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolbarButton<'a> {
    /// Material symbol glyph.
    pub icon: &'static str,
    /// Accessible label / optional tooltip text.
    pub label: &'a str,
    /// Active / pressed-in toggle state.
    pub active: bool,
    /// Disabled state.
    pub disabled: bool,
}

/// Visual style for toolbar buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolbarStyle {
    /// Button box size.
    pub button_size: f32,
    /// Icon size.
    pub icon_size: f32,
    /// Hover/pressed tint.
    pub state_tint: Rgba,
    /// Active/pressed-in fill.
    pub active_fill: Rgba,
    /// Idle ink.
    pub idle_ink: Rgba,
    /// Active ink.
    pub active_ink: Rgba,
    /// Disabled ink.
    pub disabled_ink: Rgba,
}

impl ToolbarStyle {
    /// Derives toolbar colours from `theme`.
    pub fn from_theme(theme: &ThemePalette) -> Self {
        Self {
            button_size: 36.0,
            icon_size: 20.0,
            state_tint: rgba(theme.on_surface, 1.0),
            active_fill: rgba(theme.secondary_container, 1.0),
            idle_ink: rgba(theme.on_surface_variant, 1.0),
            active_ink: rgba(theme.on_secondary_container, 1.0),
            disabled_ink: rgba(theme.on_surface_variant, 0.38),
        }
    }
}

/// Paints a toolbar action button inside `rect`.
pub fn paint_toolbar_button(
    scene: &mut Scene,
    rect: Rect,
    button: &ToolbarButton<'_>,
    hovered: bool,
    pressed: bool,
    style: &ToolbarStyle,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let radius = rect.h * 0.5;
    if button.active {
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, style.active_fill);
    } else if hovered || pressed {
        let a = if pressed {
            crate::design::STATE_PRESSED
        } else {
            crate::design::STATE_HOVER
        };
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            [
                style.state_tint[0],
                style.state_tint[1],
                style.state_tint[2],
                a,
            ],
        );
    }
    let ink = if button.disabled {
        style.disabled_ink
    } else if button.active {
        style.active_ink
    } else {
        style.idle_ink
    };
    scene.text_anchored(
        rect.cx(),
        icon_vcenter(rect.cy(), style.icon_size),
        button.icon,
        style.icon_size,
        400,
        ink,
        FontFamily::Icons,
        TextAnchor::Center,
    );
}

/// Paints a toolbar button with explicit animated hover/press progress
/// (0..=1), preserving host spring animation.
pub fn paint_toolbar_button_progress(
    scene: &mut Scene,
    rect: Rect,
    button: &ToolbarButton<'_>,
    hover_t: f32,
    press_t: f32,
    style: &ToolbarStyle,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let radius = rect.h * 0.5;
    let hover = if hover_t.is_finite() {
        hover_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let press = if press_t.is_finite() {
        press_t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if button.active {
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, style.active_fill);
    } else {
        let a = (crate::design::STATE_HOVER * hover).max(crate::design::STATE_PRESSED * press);
        if a > 0.001 {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                radius,
                [
                    style.state_tint[0],
                    style.state_tint[1],
                    style.state_tint[2],
                    a,
                ],
            );
        }
    }
    let ink = if button.disabled {
        style.disabled_ink
    } else if button.active {
        style.active_ink
    } else {
        style.idle_ink
    };
    // Grow in place under the pointer and fill in with it; active (toggled)
    // buttons stay filled.
    let icon_size = hover_grown_icon_size(style.icon_size, hover, press);
    scene.text_anchored(
        rect.cx(),
        icon_vcenter(rect.cy(), icon_size),
        button.icon,
        icon_size,
        400,
        ink,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let fill = hover.max(if button.active { 1.0 } else { 0.0 });
    scene.icon_fill((fill * 8.0).round() / 8.0);
}

/// Horizontally packs toolbar button rects from the left edge of `area`.
pub fn toolbar_button_rects(area: Rect, count: usize, button_size: f32, gap: f32) -> Vec<Rect> {
    (0..count)
        .map(|index| {
            Rect::new(
                area.x + index as f32 * (button_size + gap),
                area.cy() - button_size * 0.5,
                button_size,
                button_size,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_widths_rects_and_paint_work() {
        let theme = ThemePalette::default();
        let style = TabStyle::from_theme(&theme, 14.0, 20.0);
        let item = TabItem {
            label: "Apps",
            icon: Some("apps"),
        };
        let w = tab_item_width(&item, true, &style);
        assert!(w > 40.0);
        let rects = equal_tab_rects(Rect::new(0.0, 0.0, 300.0, 40.0), 3);
        assert!((rects[2].x - 200.0).abs() < 0.01);
        let mut scene = Scene::new([0.0; 4]);
        paint_tab_item(
            &mut scene, rects[0], &item, 1.0, true, false, false, 1.0, &style,
        );
        assert!(scene.texts.iter().any(|t| t.text == "Apps"));
    }

    #[test]
    fn hover_grown_icon_size_is_quantized_and_monotonic() {
        let mut prev = 0.0;
        for step in 0..=20 {
            let t = step as f32 / 20.0;
            let size = hover_grown_icon_size(22.0, t, 0.0);
            assert!(
                (size * 2.0).fract().abs() < 1e-4,
                "size {size} not half-pixel"
            );
            assert!(size >= prev, "size shrank at t={t}");
            prev = size;
        }
        assert_eq!(hover_grown_icon_size(22.0, 0.0, 1.0), 20.0);
        assert_eq!(quantize_icon_size(22.24), 22.0);
        assert_eq!(quantize_icon_size(22.26), 22.5);
    }

    #[test]
    fn nav_item_rail_sidebar_header_toolbar_emit_expected() {
        let theme = ThemePalette::default();
        let mut scene = Scene::new([0.0; 4]);
        let item = NavItem {
            label: "Display",
            icon: "monitor",
            badge: Some("2"),
            selected: true,
            filled: false,
        };
        paint_nav_item(
            &mut scene,
            Rect::new(0.0, 0.0, 220.0, 44.0),
            &item,
            1.0,
            false,
            false,
            &NavRailStyle::from_theme(&theme),
        );
        assert!(scene.texts.iter().any(|t| t.text == "Display"));
        assert!(scene.texts.iter().any(|t| t.text == "2"));
        paint_section_header(
            &mut scene,
            Rect::new(0.0, 50.0, 220.0, 26.0),
            "Places",
            &SectionHeaderStyle {
                font_size: 12.0,
                weight: 600,
                ink: [1.0; 4],
                disclosure: Some("expand_more"),
                disclosure_size: 16.0,
            },
        );
        paint_app_bar_title(
            &mut scene,
            Rect::new(0.0, 80.0, 400.0, 60.0),
            Some("settings"),
            "Settings",
            "Configure",
            &AppBarStyle {
                title_size: 20.0,
                title_weight: 700,
                subtitle_size: 13.0,
                subtitle_weight: 400,
                title_ink: [1.0; 4],
                subtitle_ink: [1.0, 1.0, 1.0, 0.7],
            },
        );
        let style = ToolbarStyle::from_theme(&theme);
        paint_toolbar_button(
            &mut scene,
            Rect::new(0.0, 150.0, 36.0, 36.0),
            &ToolbarButton {
                icon: "add",
                label: "New",
                active: false,
                disabled: false,
            },
            true,
            false,
            &style,
        );
        assert!(scene.texts.iter().any(|t| t.text == "Settings"));
        assert!(scene.texts.iter().any(|t| t.text == "add"));
    }
}
