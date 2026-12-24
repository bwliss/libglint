// SPDX-License-Identifier: Apache-2.0
//! Reusable desktop-widget presentation primitives.
//!
//! This module owns the *generic* half of Lucid-style desktop widgets:
//! the display-list commands painters emit, the M3 colour derivations
//! (`Theme.toneOf`/`atTone`/`containerFill`/…), and the text-advance
//! estimates used to lay text out beside figures. It has no knowledge
//! of any app's data model, board, configuration or live services —
//! shell or compositor apps (Bwliss, aquaFX) supply their own data and
//! keep their own composition, targets and scene adapters, while
//! sharing these paint primitives and colour science.
//!
//! Everything here is deterministic and allocation-light: painters
//! build a [`DrawItem`] list which the host converts to a scene.

use crate::render::{Rgba, TextGlow};
use crate::theme::ThemePalette;

// ---------------------------------------------------------------------------
// Display-list commands
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Horizontal alignment used when drawing text.
pub enum TextAnchor {
    /// Align text at the leading edge.
    Start,
    /// Center text on the anchor point.
    Center,
    /// Align text at the trailing edge.
    End,
}

#[derive(Clone, Debug, PartialEq)]
/// One primitive in a widget draw list.
pub enum DrawItem {
    /// Rounded rectangle; radii are `[top_left, top_right, bottom_right, bottom_left]`.
    Rect {
        /// Horizontal coordinate in logical pixels.
        x: f32,
        /// Vertical coordinate in logical pixels.
        y: f32,
        /// Width in logical pixels.
        w: f32,
        /// Height in logical pixels.
        h: f32,
        /// Corner radii in top-left, top-right, bottom-right, bottom-left order.
        radii: [f32; 4],
        /// Fill color in RGBA order.
        fill: Rgba,
        /// Optional border width and RGBA color.
        border: Option<(f32, Rgba)>,
    },
    /// Filled portion of a tile indicator.
    TileFill {
        /// Bounds in logical coordinates.
        bounds: WidgetBounds,
        /// Corner radius in logical pixels.
        radius: f32,
        /// Filled portion of the tile, from `0.0` to `1.0`.
        fraction: f32,
        /// Fill color in RGBA order.
        fill: Rgba,
    },
    /// Material 3 shape-morph loading indicator (Lucid LoadingIndicator).
    LoadingIndicator {
        /// Horizontal center in logical pixels.
        cx: f32,
        /// Vertical center in logical pixels.
        cy: f32,
        /// Dimensions of the item.
        size: f32,
        /// Interpolation progress.
        t: f32,
        /// Color in RGBA order.
        color: Rgba,
        /// Container color.
        container: Option<Rgba>,
    },
    /// Native Material 3 Expressive checkbox with organic fill/shape morph and
    /// analytic SDF stroke-drawn checkmark.
    Checkbox {
        /// Horizontal center in logical pixels.
        cx: f32,
        /// Vertical center in logical pixels.
        cy: f32,
        /// Dimensions of the item.
        size: f32,
        /// Checkbox state to draw.
        state: crate::checkbox::CheckboxState,
        /// Accent color in RGBA order.
        accent: Rgba,
        /// Foreground color for the accent role.
        on_accent: Rgba,
        /// Outline color in RGBA order.
        outline: Rgba,
    },
    /// Single line of sans text. `x` is the left edge, centre or right edge
    /// according to `anchor`; `y` is the top of the line box.
    Text {
        /// Horizontal coordinate in logical pixels.
        x: f32,
        /// Vertical coordinate in logical pixels.
        y: f32,
        /// Text content.
        text: String,
        /// Dimensions of the item.
        size: f32,
        /// Font weight for the text item.
        weight: u16,
        /// Color in RGBA order.
        color: Rgba,
        /// Anchor point in logical coordinates.
        anchor: TextAnchor,
        /// Maximum width in logical pixels.
        max_width: Option<f32>,
        /// Lucid `ShadowText` origin: the scene conversion must use the
        /// sans family (`Theme.fontFamily`), not the mono/display
        /// heuristics applied to plain widget text.
        shadow_text: bool,
        /// Lucid `LText.tabular`: enable the `tnum` OpenType feature on
        /// the sans family (clock figures, metric values, GitHub totals).
        tabular: bool,
        /// Lucid `font.letterSpacing` in em, when a painter sets it
        /// explicitly (stack clock: `-round(unit * 0.03)` px). `None`
        /// keeps the renderer's role-size heuristic tracking.
        tracking_em: Option<f32>,
        /// Optional glow drawn behind the text.
        glow: Option<TextGlow>,
    },
    /// Material Symbols glyph name, top-left anchored square.
    Icon {
        /// Material Symbols glyph name.
        name: &'static str,
        /// Horizontal coordinate in logical pixels.
        x: f32,
        /// Vertical coordinate in logical pixels.
        y: f32,
        /// Dimensions of the item.
        size: f32,
        /// Color in RGBA order.
        color: Rgba,
        /// Opacity from `0.0` (transparent) to `1.0` (opaque).
        alpha: f32,
    },
    /// Album art or other image. `source` is whatever the data model supplied
    /// (a local path, `file://` URI or cached file); `shape` is the Lucid
    /// expressive mask (`cookie9`, …) when known.
    Image {
        /// Horizontal coordinate in logical pixels.
        x: f32,
        /// Vertical coordinate in logical pixels.
        y: f32,
        /// Width in logical pixels.
        w: f32,
        /// Height in logical pixels.
        h: f32,
        /// Image path or URI supplied by the caller.
        source: String,
        /// Shape used for drawing.
        shape: Option<String>,
        /// Corner radius in logical pixels.
        corner: f32,
        /// Opacity from `0.0` (transparent) to `1.0` (opaque).
        alpha: f32,
    },
    /// Album art clipped to a Material shape that is mid-transition. `morph`
    /// runs from 0 (`shape_from`) to 1 (`shape_to`).
    MorphImage {
        /// Horizontal coordinate in logical pixels.
        x: f32,
        /// Vertical coordinate in logical pixels.
        y: f32,
        /// Width in logical pixels.
        w: f32,
        /// Height in logical pixels.
        h: f32,
        /// Image path or URI supplied by the caller.
        source: String,
        /// Starting shape.
        shape_from: String,
        /// Target shape.
        shape_to: String,
        /// Shape transition state.
        morph: f32,
        /// Opacity from `0.0` (transparent) to `1.0` (opaque).
        alpha: f32,
    },
    /// Convex/concave filled polygon. `fallback` is a non-polygon command with
    /// the same visual role for adapters that only support rounded rects.
    Polygon {
        /// Control points in drawing order.
        points: Vec<(f32, f32)>,
        /// Fill color in RGBA order.
        fill: Rgba,
        /// Optional draw item used when polygon drawing is unavailable.
        fallback: Option<Box<DrawItem>>,
    },
    /// Open or filled polyline (visualiser wave).
    Polyline {
        /// Control points in drawing order.
        points: Vec<(f32, f32)>,
        /// Width in logical pixels.
        width: f32,
        /// Color in RGBA order.
        color: Rgba,
        /// Whether the transition has finished.
        closed: bool,
        /// Fill color in RGBA order.
        fill: Option<Rgba>,
        /// Optional draw item used when polygon drawing is unavailable.
        fallback: Option<Box<DrawItem>>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Position and size of a widget in logical coordinates.
pub struct WidgetBounds {
    /// Horizontal coordinate in logical pixels.
    pub x: f32,
    /// Vertical coordinate in logical pixels.
    pub y: f32,
    /// Widget width in logical pixels.
    pub w: f32,
    /// Widget height in logical pixels.
    pub h: f32,
}

impl WidgetBounds {
    /// Returns whether `(px, py)` lies inside the widget bounds.
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

// ---------------------------------------------------------------------------
// Colour derivations (Lucid `Theme.qml` ports)
// ---------------------------------------------------------------------------

fn lin_channel(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn gam_channel(c: f32) -> f32 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn y_at_tone(t: f32) -> f32 {
    let t = t.clamp(0.0, 100.0);
    if t <= 8.0 {
        t / 903.2963
    } else {
        ((t + 16.0) / 116.0).powi(3)
    }
}

/// Lucid `Theme.toneOf`: HCT-style lightness of an sRGB colour.
pub fn lucid_tone_of(rgb: [u8; 3]) -> f32 {
    let y = {
        let [r, g, b] = rgb.map(|c| lin_channel(c as f32 / 255.0));
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    if y <= 0.008856 {
        y * 903.2963
    } else {
        116.0 * y.powf(1.0 / 3.0) - 16.0
    }
}

/// Lucid `Theme.atTone`: the colour rescaled to the given tone, hue kept.
pub fn lucid_at_tone(rgb: [u8; 3], tone: f32) -> [u8; 3] {
    let [r, g, b] = rgb.map(|c| lin_channel(c as f32 / 255.0));
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let target = y_at_tone(tone);
    let to_u8 = |c: f32| (gam_channel(c).clamp(0.0, 1.0) * 255.0).round() as u8;
    if y <= 1e-9 {
        let grey = to_u8(target);
        return [grey, grey, grey];
    }
    let k = target / y;
    let (mut lr, mut lg, mut lb) = (r * k, g * k, b * k);
    let peak = lr.max(lg).max(lb);
    if peak > 1.0 {
        lr /= peak;
        lg /= peak;
        lb /= peak;
        let yb = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
        let w = if yb >= 1.0 {
            0.0
        } else {
            ((target - yb) / (1.0 - yb)).clamp(0.0, 1.0)
        };
        lr += (1.0 - lr) * w;
        lg += (1.0 - lg) * w;
        lb += (1.0 - lb) * w;
    }
    [to_u8(lr), to_u8(lg), to_u8(lb)]
}

/// HSL of an sRGB colour as (hue in turns, saturation, lightness); hue is
/// `None` for an achromatic colour (Qt reports hslHue -1 there).
pub fn hsl_of(rgb: [u8; 3]) -> (Option<f32>, f32, f32) {
    let [r, g, b] = rgb.map(|c| c as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let lightness = (max + min) * 0.5;
    let d = max - min;
    if d <= 1e-6 {
        return (None, 0.0, lightness);
    }
    let sat = d / (1.0 - (2.0 * lightness - 1.0).abs()).max(1e-6);
    let hue = if (max - r).abs() < 1e-6 {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if (max - g).abs() < 1e-6 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (Some(hue), sat, lightness)
}

/// Converts HSL components to 8-bit RGB channels.
pub fn rgb_of_hsl(hue: f32, sat: f32, lightness: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * lightness - 1.0).abs()) * sat;
    let hp = hue.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r1, g1, b1) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = lightness - c * 0.5;
    let to_u8 = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    [to_u8(r1), to_u8(g1), to_u8(b1)]
}

/// Lucid `Theme.containerFill(c, tone, floor)`: hue rebuilt at the floored
/// saturation and dropped to `tone`.
pub fn lucid_container_fill(seed: [u8; 3], tone: f32, sat_floor: f32) -> [u8; 3] {
    match hsl_of(seed) {
        (Some(hue), sat, _) => {
            let rebuilt = rgb_of_hsl(hue, sat.max(sat_floor), 0.5);
            lucid_at_tone(rebuilt, tone)
        }
        (None, _, _) => lucid_at_tone(seed, tone),
    }
}

/// Lucid `Theme.withHue(c, deg)`: hue spun, tone and chroma held.
pub fn lucid_with_hue(rgb: [u8; 3], deg: f32) -> [u8; 3] {
    match hsl_of(rgb) {
        (Some(hue), sat, lightness) if deg != 0.0 => lucid_at_tone(
            rgb_of_hsl(hue + deg / 360.0, sat, lightness),
            lucid_tone_of(rgb),
        ),
        _ => rgb,
    }
}

/// Lucid `Theme.tint(c, k)`: pull a colour toward the accent hue until it
/// carries `k` of the target chroma, tone held.
pub fn lucid_tint(theme: &ThemePalette, rgb: [u8; 3], k: f32) -> [u8; 3] {
    if k <= 0.0 {
        return rgb;
    }
    let Some(hue) = hsl_of(theme.primary).0 else {
        return rgb;
    };
    let tone = lucid_tone_of(rgb);
    let pure = lucid_at_tone(
        rgb_of_hsl(hue, hsl_of(theme.primary).1.clamp(0.55, 1.0), 0.55),
        tone,
    );
    let head = (pure.iter().max().unwrap() - pure.iter().min().unwrap()) as f32 / 255.0;
    if head <= 0.001 {
        return rgb;
    }
    let f = (k * 0.13 / head).min(1.0);
    let mixed = std::array::from_fn(|i| {
        ((rgb[i] as f32 / 255.0) * (1.0 - f) + (pure[i] as f32 / 255.0) * f) * 255.0
    });
    lucid_at_tone(mixed.map(|c| c.round() as u8), tone)
}

/// Lucid `Theme.surface(c, tones)`: one rung of the (tinted) surface ramp.
/// `surf_tint` is the resolved preference (see `Style::resolve`).
pub fn lucid_surface_rung(
    theme: &ThemePalette,
    raw: [u8; 3],
    tone_shift: f32,
    surf_tint: f32,
    is_light: bool,
) -> [u8; 3] {
    let ramp_shift = if surf_tint <= 0.0 {
        0.0
    } else if is_light {
        (lucid_tone_of(theme.surface_container_lowest) - (100.0 - surf_tint * 10.0)).max(0.0)
    } else {
        -(surf_tint * 10.0)
    };
    let shaded = lucid_at_tone(raw, lucid_tone_of(raw) - (tone_shift + ramp_shift));
    lucid_tint(theme, shaded, surf_tint)
}

/// Lucid `Theme.secondary`: the primary hue walked -20 degrees, at the
/// secondary role's own tone.
pub fn lucid_secondary(theme: &ThemePalette) -> [u8; 3] {
    lucid_container_fill(
        lucid_with_hue(theme.primary, -20.0),
        lucid_tone_of(theme.secondary),
        0.22,
    )
}

/// Lucid `Theme.tertiary`: +14 degrees at tone 80 (42 in light schemes).
pub fn lucid_tertiary(theme: &ThemePalette, is_light: bool) -> [u8; 3] {
    lucid_container_fill(
        lucid_with_hue(theme.primary, 14.0),
        if is_light { 42.0 } else { 80.0 },
        0.22,
    )
}

/// Lucid `Theme.warning` (`statusHue(45)`): amber at the accent's saturation,
/// clamped to the status band.
pub fn lucid_warning(theme: &ThemePalette, is_light: bool) -> [u8; 3] {
    let sat = hsl_of(theme.primary).1.clamp(0.35, 0.75);
    lucid_at_tone(
        rgb_of_hsl(45.0 / 360.0, sat, 0.55),
        if is_light { 40.0 } else { 80.0 },
    )
}

// ---------------------------------------------------------------------------
// Text advance estimates
// ---------------------------------------------------------------------------

/// Returns the logical width assigned to a glyph.
pub fn glyph_width(ch: char) -> f32 {
    match ch {
        ' ' => 0.23,
        '.' | ',' | ':' | ';' | '\'' | '`' => 0.29,
        '!' | '|' => 0.33,
        'i' | 'l' | 'I' | 'j' => 0.28,
        'f' | 't' | 'r' => 0.42,
        'm' => 0.98,
        'w' => 0.84,
        'M' | 'W' => 0.98,
        '1' => 0.42,
        '0' => 0.68,
        '0'..='9' => 0.60,
        'A'..='Z' => 0.70,
        'a'..='z' => 0.61,
        '-' => 0.36,
        '?' => 0.53,
        '·' => 0.30,
        '/' => 0.38,
        '°' => 0.36,
        '…' => 0.79,
        _ => 0.60,
    }
}

/// Approximate advance width of Google Sans Flex text. The optical-size and
/// weight adjustments keep adjacent elements (divider, year, tags) in place.
/// The optical shrink is floored at `0.95`: measured against the live
/// Flex face, shaping applies no `opsz` variation, so display-size text
/// (clock times at 58-96dp) renders within a few percent of its full-em
/// advances — the old 0.9 floor under-measured a `H:MM` at 74dp by ~6% and
/// let side-by-side columns sit on top of the digits.
pub fn text_width(text: &str, size: f32, weight: u16) -> f32 {
    let optical = (1.0 + (14.0 - size) * 0.0035).clamp(0.95, 1.06);
    let weight_factor = (1.0 + (f32::from(weight) - 500.0) * 0.00025).clamp(0.92, 1.06);
    let base: f32 = text.chars().map(glyph_width).sum();
    0.975 * base * size * optical * weight_factor
}

/// Tabular-figure advances measured from Google Sans Flex at 24/48/74dp
/// (all three sizes agree in em: shaping applies no optical size, so the
/// `tnum` advances are size-linear): every digit — including `1` — takes
/// `0.658em` and the colon `0.329em`.
const TABULAR_DIGIT_EM: f32 = 0.658;
const TABULAR_COLON_EM: f32 = 0.329;

fn tabular_glyph_width(ch: char) -> f32 {
    match ch {
        '0'..='9' => TABULAR_DIGIT_EM,
        ':' => TABULAR_COLON_EM,
        other => glyph_width(other),
    }
}

/// Width estimate for tabular (`tnum`) text: every digit takes the wide
/// tabular advance (the proportional table's `'1'` is much narrower), plus
/// any explicit letter spacing. Used where painters lay out beside figures
/// (the digital clock's seconds/AM-PM column), so it must not run under the
/// rendered advance — the optical floor is held at `0.98` for that reason.
pub fn tabular_text_width(text: &str, size: f32, weight: u16, tracking_em: f32) -> f32 {
    let base: f32 = text.chars().map(tabular_glyph_width).sum();
    let optical = (1.0 + (14.0 - size) * 0.0035).clamp(0.98, 1.06);
    let weight_factor = (1.0 + (f32::from(weight) - 500.0) * 0.00025).clamp(0.92, 1.06);
    0.975 * base * size * optical * weight_factor + tracking_em * size * text.chars().count() as f32
}

/// Truncate `text` to `max_width` by clipping (no ellipsis): Lucid's
/// scrolling `Marquee` clips the resting start of an overflowing title
/// instead of eliding it.
pub fn fit_text_clip(text: &str, size: f32, weight: u16, max_width: f32) -> String {
    if max_width <= 0.0 || size <= 0.0 {
        return String::new();
    }
    if text_width(text, size, weight) <= max_width {
        return text.to_string();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut trial = out.clone();
        trial.push(ch);
        if text_width(&trial, size, weight) > max_width {
            break;
        }
        out = trial;
    }
    out
}

/// Word-wrap `text` to at most `max_width`, returning at most `max_lines`
/// lines (the last line is elided with `…` when it overflows). Existing
/// newlines are honoured. Empty text yields no lines.
pub fn wrap_text(
    text: &str,
    size: f32,
    weight: u16,
    max_width: f32,
    max_lines: usize,
) -> Vec<String> {
    if max_width <= 0.0 || size <= 0.0 || max_lines == 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            if current.is_empty() {
                current = fit_text(word, size, weight, max_width);
                continue;
            }
            let candidate = format!("{current} {word}");
            if text_width(&candidate, size, weight) <= max_width {
                current = candidate;
            } else {
                lines.push(std::mem::take(&mut current));
                current = fit_text(word, size, weight, max_width);
                if lines.len() >= max_lines {
                    break;
                }
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
        if lines.len() >= max_lines {
            break;
        }
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
    }
    if let Some(last) = lines.last_mut() {
        if text_width(last, size, weight) > max_width {
            *last = fit_text(last, size, weight, max_width);
        }
    }
    lines
}

/// Shortens text until it fits within `max_width`.
pub fn fit_text(text: &str, size: f32, weight: u16, max_width: f32) -> String {
    if max_width <= 0.0 || size <= 0.0 {
        return String::new();
    }
    if text_width(text, size, weight) <= max_width {
        return text.to_string();
    }
    let ellipsis = '…';
    let mut out = String::new();
    for ch in text.chars() {
        let mut trial = out.clone();
        trial.push(ch);
        let projected =
            text_width(&trial, size, weight) + text_width(&ellipsis.to_string(), size, weight);
        if projected > max_width {
            break;
        }
        out = trial;
    }
    out.push(ellipsis);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Anchors the estimates to real Google Sans Flex advances measured at
    /// 24/48/74dp with the same shaping the renderer uses (tnum on for the
    /// tabular rows). A regression here re-introduces the AM/PM badge
    /// sitting on the digital clock's digits.
    #[test]
    fn width_estimates_track_measured_flex_advances() {
        // "5:25" at 74dp/625 tabular: 170.4px real.
        let est = tabular_text_width("5:25", 74.0, 620, 0.0);
        assert!(
            (est - 170.4).abs() / 170.4 < 0.04,
            "tabular estimate {est} drifted from 170.4"
        );
        // "12:34" at 74dp/625 tabular: 219.1px real (widest ordinary run).
        let est = tabular_text_width("12:34", 74.0, 620, 0.0);
        assert!(
            (est - 219.1).abs() / 219.1 < 0.04,
            "tabular estimate {est} drifted from 219.1"
        );
        // "5:25" at 58dp/600 proportional: 114.8px real.
        let est = text_width("5:25", 58.0, 600);
        assert!(
            (est - 114.8).abs() / 114.8 < 0.06,
            "proportional estimate {est} drifted from 114.8"
        );
    }

    #[test]
    fn tone_roundtrip_keeps_hue_family() {
        // atTone to the colour's own tone is near-identity.
        let rgb = [240u8, 80, 120];
        let back = lucid_at_tone(rgb, lucid_tone_of(rgb));
        for i in 0..3 {
            assert!(
                (back[i] as i32 - rgb[i] as i32).abs() <= 3,
                "{back:?} vs {rgb:?}"
            );
        }
    }

    #[test]
    fn fit_text_elides_and_clips() {
        assert_eq!(fit_text("hello world", 14.0, 520, 500.0), "hello world");
        let elided = fit_text("hello world", 14.0, 520, 40.0);
        assert!(elided.ends_with('…'), "{elided:?}");
        assert!(text_width(&elided, 14.0, 520) <= 40.0);
        let clipped = fit_text_clip("hello world", 14.0, 520, 40.0);
        assert!(!clipped.contains('…'));
        assert!(text_width(&clipped, 14.0, 520) <= 40.0);
    }

    #[test]
    fn bounds_contains_edges() {
        let b = WidgetBounds {
            x: 10.0,
            y: 20.0,
            w: 30.0,
            h: 40.0,
        };
        assert!(b.contains(10.0, 20.0));
        assert!(b.contains(40.0, 60.0));
        assert!(!b.contains(41.0, 30.0));
    }
}
