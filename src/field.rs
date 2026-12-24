// SPDX-License-Identifier: Apache-2.0
//! Text, search, number and password field painting helpers.
//!
//! [`crate::text_input::TextEdit`] owns the editing model (text, selection,
//! undo/redo, keyboard commands). This module owns the matching visual
//! contract: the pill/track surface, leading and trailing icons, selection
//! highlight, placeholder, ellipsis scrolling when the caret outgrows the
//! field, and the blinking caret. Hosts should not hand-paint editable text.

use crate::render::{icon_vcenter, text_vcenter, FontFamily, Rect, Rgba, Scene, TextAnchor};
use crate::widgets::text_caret;

/// Colours used while painting an editable text line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextFieldColors {
    /// Text ink.
    pub text: Rgba,
    /// Placeholder ink when the field is empty.
    pub placeholder: Rgba,
    /// Selection highlight behind selected text.
    pub selection: Rgba,
    /// Caret bar ink.
    pub caret: Rgba,
    /// Leading icon ink.
    pub leading: Rgba,
    /// Trailing icon ink.
    pub trailing: Rgba,
}

impl TextFieldColors {
    /// Derives field colours from a Material theme palette.
    pub fn from_theme(theme: &crate::theme::ThemePalette, enabled: bool) -> Self {
        let alpha = if enabled { 1.0 } else { 0.6 };
        let rgba = |rgb: [u8; 3], a: f32| {
            [
                f32::from(rgb[0]) / 255.0,
                f32::from(rgb[1]) / 255.0,
                f32::from(rgb[2]) / 255.0,
                a.clamp(0.0, 1.0),
            ]
        };
        Self {
            text: rgba(theme.on_surface, alpha),
            placeholder: rgba(theme.on_surface_variant, 0.85 * alpha),
            selection: rgba(theme.primary, 0.34),
            caret: rgba(theme.primary, alpha),
            leading: rgba(theme.on_surface_variant, alpha),
            trailing: rgba(theme.on_surface_variant, alpha),
        }
    }
}

/// Visual style for a single-line field surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextFieldStyle {
    /// Background fill; use alpha `0.0` to skip painting a surface.
    pub background: Rgba,
    /// Outline colour.
    pub border: Rgba,
    /// Outline width in logical pixels; `0.0` disables the outline.
    pub border_width: f32,
    /// Corner radius in logical pixels.
    pub radius: f32,
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Font weight.
    pub weight: u16,
    /// Horizontal padding from the field edge to text/icons.
    pub pad_x: f32,
    /// Optional leading Material symbol glyph.
    pub leading_icon: Option<&'static str>,
    /// Optional trailing Material symbol glyph.
    pub trailing_icon: Option<&'static str>,
    /// Icon box size in logical pixels.
    pub icon_size: f32,
    /// Gap between an icon and the text line.
    pub icon_gap: f32,
    /// Whether the field is enabled.
    pub enabled: bool,
}

impl TextFieldStyle {
    /// A plain Material 3 filled field style with sensible defaults.
    pub fn filled(size: f32, weight: u16, background: Rgba, border: Rgba, radius: f32) -> Self {
        Self {
            background,
            border,
            border_width: 1.0,
            radius,
            font_size: size,
            weight,
            pad_x: 16.0,
            leading_icon: None,
            trailing_icon: None,
            icon_size: size * 1.25,
            icon_gap: 8.0,
            enabled: true,
        }
    }

    /// Draws the field surface, optional icons and returns the inner text box.
    pub fn inner_rect(&self, rect: Rect) -> Rect {
        let mut left = rect.x + self.pad_x;
        let mut right = rect.right() - self.pad_x;
        let mut has_leading = false;
        let mut has_trailing = false;
        if self.leading_icon.is_some() {
            left += self.icon_size + self.icon_gap;
            has_leading = true;
        }
        if self.trailing_icon.is_some() {
            right -= self.icon_size + self.icon_gap;
            has_trailing = true;
        }
        let _ = (has_leading, has_trailing);
        Rect::new(left, rect.y, (right - left).max(1.0), rect.h)
    }
}

/// State passed to [`paint_inline_edit`] and [`paint_text_field`].
#[derive(Clone, Debug, PartialEq)]
pub struct TextFieldSpec<'a> {
    /// Text content.
    pub text: &'a str,
    /// Caret byte index.
    pub cursor: usize,
    /// Selection anchor byte index.
    pub anchor: usize,
    /// Placeholder shown when text is empty.
    pub placeholder: &'a str,
    /// Whether the caret is currently visible.
    pub caret_visible: bool,
}

/// Legacy-single-line advance estimate tuned to Google Sans Flex at UI sizes.
///
/// Kept identical to the shell's long-standing estimate so migrated fields do
/// not shift their caret or selection positions.
pub fn advance_width(text: &str, size: f32) -> f32 {
    let mut width = 0.0;
    for ch in text.chars() {
        let factor = match ch {
            ' ' => 0.28,
            'i' | 'l' | 'I' | '!' | '.' | ',' | ':' | ';' | '|' | '\'' => 0.28,
            'm' | 'w' | 'M' | 'W' => 0.82,
            'f' | 't' | 'r' | 'j' => 0.36,
            '°' => 0.36,
            c if c.is_ascii_digit() => 0.62,
            c if c.is_uppercase() => 0.67,
            _ => 0.54,
        };
        width += factor;
    }
    (width * size).max(0.0)
}

/// Truncates `text` with an ellipsis so its estimated width fits `max_w`.
pub fn fit_inline_text(text: &str, max_w: f32, size: f32) -> String {
    if max_w <= 0.0 || advance_width(text, size) <= max_w {
        return text.to_owned();
    }
    let ellipsis_w = advance_width("…", size);
    let mut out = String::new();
    for ch in text.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        if advance_width(&probe, size) + ellipsis_w > max_w {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

/// Paints one editable single-line text run with selection, placeholder,
/// left-elision scroll-follow, and caret.
#[allow(clippy::too_many_arguments)]
pub fn paint_inline_edit(
    scene: &mut Scene,
    text_x: f32,
    center_y: f32,
    size: f32,
    weight: u16,
    max_w: f32,
    spec: &TextFieldSpec<'_>,
    colors: &TextFieldColors,
) {
    paint_inline_edit_with_caret(
        scene,
        text_x,
        center_y,
        size,
        weight,
        max_w,
        spec,
        colors,
        size * 1.4,
        1.5,
        size * 1.5,
    );
}

/// Same as [`paint_inline_edit`] with explicit caret height/width (for hosts
/// whose caret size is a type-role token rather than a font-size multiple).
#[allow(clippy::too_many_arguments)]
pub fn paint_inline_edit_with_caret(
    scene: &mut Scene,
    text_x: f32,
    center_y: f32,
    size: f32,
    weight: u16,
    max_w: f32,
    spec: &TextFieldSpec<'_>,
    colors: &TextFieldColors,
    caret_height: f32,
    caret_width: f32,
    selection_height: f32,
) {
    let clamp = |idx: usize| {
        let mut i = idx.min(spec.text.len());
        while i > 0 && !spec.text.is_char_boundary(i) {
            i -= 1;
        }
        i
    };
    let cursor = clamp(spec.cursor);
    let anchor = clamp(spec.anchor);
    let sel_start = anchor.min(cursor);
    let sel_end = anchor.max(cursor);

    // Scroll-follow window: when the text outgrows the box, elide from the
    // left far enough that the caret's prefix still fits.
    let total_w = advance_width(spec.text, size);
    let mut start = 0usize;
    if total_w > max_w && !spec.text.is_empty() {
        let ellipsis_w = advance_width("…", size);
        let budget = (max_w - ellipsis_w).max(0.0);
        if advance_width(&spec.text[..cursor], size) > budget {
            let mut s = 0usize;
            while s < cursor && advance_width(&spec.text[s..cursor], size) > budget {
                let next = spec.text[s..]
                    .chars()
                    .next()
                    .map_or(spec.text.len(), |ch| s + ch.len_utf8());
                if next >= cursor {
                    break;
                }
                s = next;
            }
            start = s;
        }
    }
    let shown_full = if start > 0 {
        format!("…{}", &spec.text[start..])
    } else {
        spec.text.to_owned()
    };
    let shown = fit_inline_text(&shown_full, max_w, size);
    let shown_pos = |idx: usize| -> usize {
        let pos = if start > 0 {
            if idx <= start {
                "…".len()
            } else {
                "…".len() + (idx - start)
            }
        } else {
            idx
        };
        let mut pos = pos.min(shown.len());
        while pos > 0 && !shown.is_char_boundary(pos) {
            pos -= 1;
        }
        pos
    };

    if sel_end > sel_start && !spec.text.is_empty() {
        let sx = text_x + advance_width(&shown[..shown_pos(sel_start)], size);
        let ex = (text_x + advance_width(&shown[..shown_pos(sel_end)], size)).min(text_x + max_w);
        if ex - sx > 0.5 {
            scene.round_rect(
                sx,
                center_y - selection_height * 0.5,
                ex - sx,
                selection_height,
                4.0,
                colors.selection,
            );
        }
    }
    if spec.text.is_empty() {
        scene.text(
            text_x,
            text_vcenter(center_y, size),
            spec.placeholder,
            size,
            weight,
            colors.placeholder,
            FontFamily::Sans,
        );
    } else {
        scene.text(
            text_x,
            text_vcenter(center_y, size),
            &shown,
            size,
            weight,
            colors.text,
            FontFamily::Sans,
        );
    }
    if spec.caret_visible {
        let caret_x = (text_x + advance_width(&shown[..shown_pos(cursor)], size) + 1.0)
            .clamp(text_x, (text_x + max_w).max(text_x));
        text_caret(
            scene,
            caret_x,
            center_y,
            caret_height,
            caret_width,
            colors.caret,
            true,
        );
    }
}

/// Paints a complete single-line field surface, optional icons and editable
/// text. Returns the inner text rect so callers can share caret geometry.
pub fn paint_text_field(
    scene: &mut Scene,
    rect: Rect,
    spec: &TextFieldSpec<'_>,
    style: &TextFieldStyle,
    colors: &TextFieldColors,
) -> Rect {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return rect;
    }
    if style.background[3] > 0.0 || (style.border_width > 0.0 && style.border[3] > 0.0) {
        scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            style.radius,
            if style.border_width > 0.0 {
                style.border_width
            } else {
                0.0
            },
            style.background,
            style.border,
        );
    }
    if let Some(glyph) = style.leading_icon {
        let cx = rect.x + style.pad_x + style.icon_size * 0.5;
        scene.text_anchored(
            cx,
            icon_vcenter(rect.cy(), style.icon_size),
            glyph,
            style.icon_size,
            400,
            colors.leading,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
    if let Some(glyph) = style.trailing_icon {
        let cx = rect.right() - style.pad_x - style.icon_size * 0.5;
        scene.text_anchored(
            cx,
            icon_vcenter(rect.cy(), style.icon_size),
            glyph,
            style.icon_size,
            400,
            colors.trailing,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
    let inner = style.inner_rect(rect);
    let size = style.font_size;
    paint_inline_edit(
        scene,
        inner.x,
        inner.cy(),
        size,
        style.weight,
        inner.w,
        spec,
        colors,
    );
    inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemePalette;

    #[test]
    fn field_paints_surface_icons_text_and_caret() {
        let mut scene = Scene::new([0.0; 4]);
        let theme = ThemePalette::default();
        let style = TextFieldStyle {
            leading_icon: Some("search"),
            trailing_icon: Some("close"),
            ..TextFieldStyle::filled(14.0, 500, [0.0, 0.0, 0.0, 0.5], [1.0, 1.0, 1.0, 0.2], 20.0)
        };
        let colors = TextFieldColors::from_theme(&theme, true);
        let spec = TextFieldSpec {
            text: "Allo",
            cursor: 4,
            anchor: 0,
            placeholder: "Search",
            caret_visible: true,
        };
        let rect = Rect::new(10.0, 10.0, 220.0, 40.0);
        let inner = paint_text_field(&mut scene, rect, &spec, &style, &colors);
        assert!(inner.x > rect.x + style.pad_x);
        assert!(scene.texts.iter().any(|t| t.text == "Allo"));
        assert!(scene.texts.iter().any(|t| t.text == "search"));
        assert!(scene.texts.iter().any(|t| t.text == "close"));
        assert!(scene.rects.len() >= 3);
    }

    #[test]
    fn selection_and_placeholder_render_without_text() {
        let mut scene = Scene::new([0.0; 4]);
        let colors = TextFieldColors::from_theme(&ThemePalette::default(), true);
        let spec = TextFieldSpec {
            text: "",
            cursor: 0,
            anchor: 0,
            placeholder: "Search",
            caret_visible: false,
        };
        paint_inline_edit(&mut scene, 10.0, 20.0, 14.0, 500, 120.0, &spec, &colors);
        assert!(scene.texts.iter().any(|t| t.text == "Search"));
    }

    #[test]
    fn fit_inline_text_elides_to_width() {
        let shown = fit_inline_text("Allo Variable", 60.0, 14.0);
        assert!(shown.ends_with('…'));
        assert!(advance_width(&shown, 14.0) <= 60.0);
    }
}
