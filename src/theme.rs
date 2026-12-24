// SPDX-License-Identifier: Apache-2.0
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// RGB color with 8-bit red, green, and blue channels.
pub type Rgb = [u8; 3];

const MAX_PALETTE_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
/// Theme role used to tint the application mark.
pub enum LogoColor {
    #[default]
    /// Primary accent role.
    Accent,
    /// Secondary role.
    Secondary,
    /// Tertiary role.
    Tertiary,
    /// Foreground role for a surface.
    OnSurface,
    /// Use the mark’s source colors.
    Original,
}

impl LogoColor {
    /// All supported logo color values.
    pub const ALL: [Self; 5] = [
        Self::Accent,
        Self::Secondary,
        Self::Tertiary,
        Self::OnSurface,
        Self::Original,
    ];

    /// Returns the display label for this logo color role.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Accent => "Accent",
            Self::Secondary => "Secondary",
            Self::Tertiary => "Tertiary",
            Self::OnSurface => "On surface",
            Self::Original => "Original",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// Material color roles derived from a source color.
pub struct ThemePalette {
    /// Color used to derive the palette.
    pub source_color: Rgb,
    /// Primary accent color.
    pub primary: Rgb,
    /// Foreground color for the primary role.
    pub on_primary: Rgb,
    /// Container color for the primary role.
    pub primary_container: Rgb,
    /// Foreground color for the primary container.
    pub on_primary_container: Rgb,
    /// Primary role used on inverse surfaces.
    pub inverse_primary: Rgb,
    /// Secondary accent color.
    pub secondary: Rgb,
    /// Foreground color for the secondary role.
    pub on_secondary: Rgb,
    /// Container color for the secondary role.
    pub secondary_container: Rgb,
    /// Foreground color for the secondary container.
    pub on_secondary_container: Rgb,
    /// Tertiary accent color.
    pub tertiary: Rgb,
    /// Foreground color for the tertiary role.
    pub on_tertiary: Rgb,
    /// Container color for the tertiary role.
    pub tertiary_container: Rgb,
    /// Foreground color for the tertiary container.
    pub on_tertiary_container: Rgb,
    /// Error color.
    pub error: Rgb,
    /// Foreground color for the error role.
    pub on_error: Rgb,
    /// Container color for error states.
    pub error_container: Rgb,
    /// Foreground color for the error container.
    pub on_error_container: Rgb,
    /// Base surface color.
    pub surface: Rgb,
    /// Foreground color for surfaces.
    pub on_surface: Rgb,
    /// Alternate surface color.
    pub surface_variant: Rgb,
    /// Foreground color for alternate surfaces.
    pub on_surface_variant: Rgb,
    /// Dimmed surface color.
    pub surface_dim: Rgb,
    /// Bright surface color.
    pub surface_bright: Rgb,
    /// Tint applied to elevated surfaces.
    pub surface_tint: Rgb,
    /// Lowest surface container tone.
    pub surface_container_lowest: Rgb,
    /// Low surface container tone.
    pub surface_container_low: Rgb,
    /// Default surface container tone.
    pub surface_container: Rgb,
    /// High surface container tone.
    pub surface_container_high: Rgb,
    /// Highest surface container tone.
    pub surface_container_highest: Rgb,
    /// Outline color in RGBA order.
    pub outline: Rgb,
    /// Subtle outline color.
    pub outline_variant: Rgb,
    /// Surface color for inverse content.
    pub inverse_surface: Rgb,
    /// Foreground color for inverse surfaces.
    pub inverse_on_surface: Rgb,
    /// Shadow color.
    pub shadow: Rgb,
    /// Color used behind modal content.
    pub scrim: Rgb,
}

impl Default for ThemePalette {
    fn default() -> Self {
        let primary = [0xff, 0xb8, 0x94];
        Self {
            source_color: primary,
            primary,
            on_primary: [0x4a, 0x24, 0x14],
            primary_container: [0x63, 0x3a, 0x25],
            on_primary_container: [0xff, 0xdc, 0xcb],
            inverse_primary: [0x8d, 0x4f, 0x31],
            secondary: [0xe6, 0xbf, 0xad],
            on_secondary: [0x44, 0x28, 0x1c],
            secondary_container: [0x5d, 0x3c, 0x2c],
            on_secondary_container: [0xff, 0xdb, 0xcb],
            tertiary: [0xcd, 0xca, 0x96],
            on_tertiary: [0x33, 0x31, 0x0c],
            tertiary_container: [0x4a, 0x48, 0x20],
            on_tertiary_container: [0xea, 0xe7, 0xac],
            error: [0xff, 0xb4, 0xab],
            on_error: [0x69, 0x00, 0x03],
            error_container: [0x93, 0x00, 0x0a],
            on_error_container: [0xff, 0xda, 0xd6],
            surface: [0x14, 0x11, 0x18],
            on_surface: [0xe9, 0xe0, 0xe8],
            surface_variant: [0x4a, 0x43, 0x4f],
            on_surface_variant: [0xcd, 0xc3, 0xcd],
            surface_dim: [0x14, 0x11, 0x18],
            surface_bright: [0x3b, 0x35, 0x40],
            surface_tint: primary,
            surface_container_lowest: [0x0f, 0x0c, 0x12],
            surface_container_low: [0x1d, 0x19, 0x24],
            surface_container: [0x21, 0x1c, 0x28],
            surface_container_high: [0x2b, 0x25, 0x32],
            surface_container_highest: [0x36, 0x30, 0x3d],
            outline: [0x97, 0x8e, 0x99],
            outline_variant: [0x4a, 0x43, 0x4f],
            inverse_surface: [0xe9, 0xe0, 0xe8],
            inverse_on_surface: [0x30, 0x2a, 0x33],
            shadow: [0x00, 0x00, 0x00],
            scrim: [0x07, 0x06, 0x0b],
        }
    }
}

/// Anchor tone for palette-nearest lookups: Lucid's tooltip/backdrop
/// brown-black. The rendered colour always comes from the active
/// palette (see [`ThemePalette::nearest_role_to`]), never this value.
pub const ANCHOR_BROWN: Rgb = [0x45, 0x42, 0x36];

impl ThemePalette {
    /// All palette role colours (source colour excluded: it duplicates
    /// `primary` in generated palettes and would shadow it).
    pub fn role_colors(&self) -> [Rgb; 34] {
        [
            self.primary,
            self.on_primary,
            self.primary_container,
            self.on_primary_container,
            self.inverse_primary,
            self.secondary,
            self.on_secondary,
            self.secondary_container,
            self.on_secondary_container,
            self.tertiary,
            self.on_tertiary,
            self.tertiary_container,
            self.on_tertiary_container,
            self.error,
            self.on_error,
            self.error_container,
            self.on_error_container,
            self.surface,
            self.on_surface,
            self.surface_variant,
            self.on_surface_variant,
            self.surface_dim,
            self.surface_bright,
            self.surface_tint,
            self.surface_container_lowest,
            self.surface_container_low,
            self.surface_container,
            self.surface_container_high,
            self.surface_container_highest,
            self.outline,
            self.outline_variant,
            self.inverse_surface,
            self.inverse_on_surface,
            self.scrim,
        ]
    }

    /// The palette role colour nearest to `target` (sRGB euclidean).
    /// Used where Lucid hardcodes a tone but Bwliss must follow the
    /// active palette (tooltips, media backdrop vignette).
    pub fn nearest_role_to(&self, target: Rgb) -> Rgb {
        let mut best = self.surface_container_high;
        let mut best_dist = u32::MAX;
        for role in self.role_colors() {
            let dist: u32 = role
                .iter()
                .zip(target.iter())
                .map(|(a, b)| {
                    let d = i32::from(*a) - i32::from(*b);
                    (d * d) as u32
                })
                .sum();
            if dist < best_dist {
                best_dist = dist;
                best = role;
            }
        }
        best
    }

    /// Palette colour nearest to Lucid's tooltip/backdrop anchor tone.
    pub fn tooltip_anchor_color(&self) -> Rgb {
        self.nearest_role_to(ANCHOR_BROWN)
    }

    /// Loads the theme palette from its configured source.
    pub fn load() -> Self {
        Self::default().refresh()
    }

    /// Re-reads palette roles without discarding the last valid palette when
    /// a generator is halfway through rewriting its files.
    #[must_use]
    pub fn refresh(self) -> Self {
        let cache = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME").map(|home| {
                    let home = PathBuf::from(home);
                    if home.is_absolute() {
                        home.join(".cache")
                    } else {
                        PathBuf::new()
                    }
                })
            })
            .filter(|path| path.is_absolute());
        cache
            .as_deref()
            .map_or(self, |cache| self.from_cache(cache))
    }

    fn from_cache(self, cache: &Path) -> Self {
        let mut files = Vec::with_capacity(2);
        if let Some((stamp, colors)) = read_palette_stamped(&cache.join("quickshell/matugen.json"))
        {
            files.push((stamp, 0u8, colors));
        }
        if let Some((stamp, colors)) = read_palette_stamped(&cache.join("bwliss/matugen.json")) {
            files.push((stamp, 1u8, colors));
        }
        if files.is_empty() {
            // Both cache files are missing or mid-rewrite: keep the last valid
            // palette instead of flashing the warm baseline.
            return self;
        }
        // Apply the older file first so a freshly regenerated full palette
        // overrides an older partial override; if timestamps tie, bwliss keeps
        // its existing priority as the manual override.
        files.sort_by(|a, b| a.0.modified.cmp(&b.0.modified).then_with(|| a.1.cmp(&b.1)));
        let mut palette = ThemePalette::default();
        for (_, _, colors) in files {
            palette = palette.overlay(&colors);
        }
        palette
    }

    /// Applies every valid role from a matugen JSON object, keeping the current
    /// value for roles that are missing or malformed.
    pub fn overlay(self, colors: &Value) -> Self {
        let rgb = |role: &str, fallback: Rgb| {
            colors
                .get(role)
                .and_then(Value::as_str)
                .and_then(parse_rgb)
                .unwrap_or(fallback)
        };
        Self {
            source_color: rgb("source_color", self.source_color),
            primary: rgb("primary", self.primary),
            on_primary: rgb("on_primary", self.on_primary),
            primary_container: rgb("primary_container", self.primary_container),
            on_primary_container: rgb("on_primary_container", self.on_primary_container),
            inverse_primary: rgb("inverse_primary", self.inverse_primary),
            secondary: rgb("secondary", self.secondary),
            on_secondary: rgb("on_secondary", self.on_secondary),
            secondary_container: rgb("secondary_container", self.secondary_container),
            on_secondary_container: rgb("on_secondary_container", self.on_secondary_container),
            tertiary: rgb("tertiary", self.tertiary),
            on_tertiary: rgb("on_tertiary", self.on_tertiary),
            tertiary_container: rgb("tertiary_container", self.tertiary_container),
            on_tertiary_container: rgb("on_tertiary_container", self.on_tertiary_container),
            error: rgb("error", self.error),
            on_error: rgb("on_error", self.on_error),
            error_container: rgb("error_container", self.error_container),
            on_error_container: rgb("on_error_container", self.on_error_container),
            surface: rgb("surface", self.surface),
            on_surface: rgb("on_surface", self.on_surface),
            surface_variant: rgb("surface_variant", self.surface_variant),
            on_surface_variant: rgb("on_surface_variant", self.on_surface_variant),
            surface_dim: rgb("surface_dim", self.surface_dim),
            surface_bright: rgb("surface_bright", self.surface_bright),
            surface_tint: rgb("surface_tint", self.surface_tint),
            surface_container_lowest: rgb(
                "surface_container_lowest",
                self.surface_container_lowest,
            ),
            surface_container_low: rgb("surface_container_low", self.surface_container_low),
            surface_container: rgb("surface_container", self.surface_container),
            surface_container_high: rgb("surface_container_high", self.surface_container_high),
            surface_container_highest: rgb(
                "surface_container_highest",
                self.surface_container_highest,
            ),
            outline: rgb("outline", self.outline),
            outline_variant: rgb("outline_variant", self.outline_variant),
            inverse_surface: rgb("inverse_surface", self.inverse_surface),
            inverse_on_surface: rgb("inverse_on_surface", self.inverse_on_surface),
            shadow: rgb("shadow", self.shadow),
            scrim: rgb("scrim", self.scrim),
        }
    }

    /// Lucid's accent punch: shift the primary's tone by
    /// `dir * (punch - 1) * 9`, where dir is +1 in dark schemes and -1 in
    /// light ones (read off the surface tone, as in Lucid's Theme.qml).
    /// A punch of 1 is the identity.
    pub fn with_accent_punch(&self, punch: f32) -> Self {
        if !punch.is_finite() || (punch - 1.0).abs() < 1e-6 {
            return *self;
        }
        let is_light = tone_of(self.surface) > 50.0;
        let dir = if is_light { -1.0 } else { 1.0 };
        let target = (tone_of(self.primary) + dir * (punch - 1.0) * 9.0).clamp(0.0, 100.0);
        let mut next = *self;
        next.primary = at_tone(self.primary, target);
        next
    }

    /// Resolved surface tint for a raw `surfaceTint` preference, mirroring
    /// Lucid's `Theme.qml` (and widget `Style::resolve`): an explicit
    /// preference (≥ 0) wins; unset (-1) follows the scheme — 0.7 in light,
    /// 0 in dark. Non-finite input counts as unset.
    pub fn resolved_surface_tint(&self, pref: f32) -> f32 {
        if pref.is_finite() && pref >= 0.0 {
            pref.clamp(0.0, 1.0)
        } else if self.is_light() {
            0.7
        } else {
            0.0
        }
    }

    /// Accent tint for shell surfaces: rebuild every surface rung through
    /// Lucid's `Theme.surface(c, tones)` at the resolved tint (hue pulled
    /// toward the accent, tone shifted by the ramp rule), exactly as the
    /// desktop widgets already do via `Style::resolve`. A resolved tint of
    /// 0 is the identity. Chain after [`Self::with_accent_punch`] so the
    /// tint follows the punched accent.
    pub fn with_surface_tint(&self, pref: f32) -> Self {
        self.with_surface_tint_and_darkness(pref, -1.0)
    }

    /// [`Self::with_surface_tint`] plus the Surface darkness preference
    /// (Lucid's `pill_darkness`: tone shift ×3, unset = no shift), which
    /// had the same shell-side wiring gap as the tint.
    pub fn with_surface_tint_and_darkness(&self, tint_pref: f32, darkness_pref: f32) -> Self {
        let tint = self.resolved_surface_tint(tint_pref);
        let tone_shift = if darkness_pref.is_finite() && darkness_pref >= 0.0 {
            darkness_pref.clamp(0.0, 1.0) * 3.0
        } else {
            0.0
        };
        if tint <= 0.0 && tone_shift <= 0.0 {
            return *self;
        }
        let is_light = self.is_light();
        let rung = |raw: Rgb| {
            crate::desktop_widgets::lucid_surface_rung(self, raw, tone_shift, tint, is_light)
        };
        let mut next = *self;
        next.surface = rung(self.surface);
        next.surface_dim = rung(self.surface_dim);
        next.surface_bright = rung(self.surface_bright);
        next.surface_variant = rung(self.surface_variant);
        next.surface_container_lowest = rung(self.surface_container_lowest);
        next.surface_container_low = rung(self.surface_container_low);
        next.surface_container = rung(self.surface_container);
        next.surface_container_high = rung(self.surface_container_high);
        next.surface_container_highest = rung(self.surface_container_highest);
        next
    }

    /// Returns the color for the selected logo role, if available.
    pub const fn logo_tint(&self, choice: LogoColor) -> Option<Rgb> {
        match choice {
            LogoColor::Accent => Some(self.primary),
            LogoColor::Secondary => Some(self.secondary),
            LogoColor::Tertiary => Some(self.tertiary),
            LogoColor::OnSurface => Some(self.on_surface),
            LogoColor::Original => None,
        }
    }

    /// Lucid's `Theme.isLight`: read off the palette, never off a preference,
    /// so a half-regenerated light palette never light-rules a dark surface.
    pub fn is_light(&self) -> bool {
        tone_of(self.surface) > 50.0
    }

    /// Ink for text drawn on an accent-filled surface. Lucid's `fgOnFill`
    /// rebuilds the container seed at tone 98 in light schemes and tone 20
    /// in dark ones: a light scheme's accent is itself dark, so the dark
    /// fallback from a matugen container is unreadable on it.
    pub fn on_fill_ink(&self) -> Rgb {
        let seed = if self.primary_container == [0, 0, 0] {
            self.primary
        } else {
            self.primary_container
        };
        container_fill(seed, if self.is_light() { 98.0 } else { 20.0 }, 0.22)
    }
}

/// Lucid `Theme.containerFill(c, tone, floor)`: rebuild the seed's hue at a
/// minimum chroma, then scale its linear channels to the target L* tone.
fn container_fill(seed: Rgb, tone: f32, floor: f32) -> Rgb {
    let to01 = |v: u8| v as f32 / 255.0;
    let (r, g, b) = (to01(seed[0]), to01(seed[1]), to01(seed[2]));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    let s = if d <= 1e-6 {
        0.0
    } else {
        d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6)
    };
    let hue = if d <= 1e-6 {
        None
    } else if (max - r).abs() < 1e-6 {
        Some(((g - b) / d).rem_euclid(6.0) / 6.0)
    } else if (max - g).abs() < 1e-6 {
        Some(((b - r) / d + 2.0) / 6.0)
    } else {
        Some(((r - g) / d + 4.0) / 6.0)
    };
    let Some(hue) = hue else {
        return at_tone(seed, tone);
    };
    let sat = s.max(floor);
    let hp = hue * 6.0;
    let x = sat * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r1, g1, b1) = match hp as i32 {
        0 => (sat, x, 0.0),
        1 => (x, sat, 0.0),
        2 => (0.0, sat, x),
        3 => (0.0, x, sat),
        4 => (x, 0.0, sat),
        _ => (sat, 0.0, x),
    };
    let m = 0.5 - sat * 0.5;
    let mut lr = linear_channel_f32(r1 + m);
    let mut lg = linear_channel_f32(g1 + m);
    let mut lb = linear_channel_f32(b1 + m);
    let y = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
    if y <= 1e-9 {
        return [0, 0, 0];
    }
    let target_y = if tone <= 8.0 {
        tone / 903.2963
    } else {
        ((tone + 16.0) / 116.0).powi(3)
    };
    let k = target_y / y;
    lr *= k;
    lg *= k;
    lb *= k;
    let peak = lr.max(lg).max(lb);
    if peak > 1.0 {
        lr /= peak;
        lg /= peak;
        lb /= peak;
        let yb = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
        let w = if yb >= 1.0 {
            0.0
        } else {
            ((target_y - yb) / (1.0 - yb)).clamp(0.0, 1.0)
        };
        lr += (1.0 - lr) * w;
        lg += (1.0 - lg) * w;
        lb += (1.0 - lb) * w;
    }
    [srgb_channel(lr), srgb_channel(lg), srgb_channel(lb)]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PaletteStamp {
    modified: Option<SystemTime>,
    len: u64,
}

fn read_palette_stamped(path: &Path) -> Option<(PaletteStamp, Value)> {
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_PALETTE_BYTES {
        return None;
    }

    let mut bytes = Vec::new();
    file.take(MAX_PALETTE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_PALETTE_BYTES {
        return None;
    }
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    if !value.is_object() {
        return None;
    }
    Some((
        PaletteStamp {
            modified: metadata.modified().ok(),
            len: metadata.len(),
        },
        value,
    ))
}

fn linear_channel_f32(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_channel(channel: u8) -> f32 {
    let c = f32::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.929
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG relative luminance, 0..=1.
pub fn relative_luminance(rgb: Rgb) -> f32 {
    0.2126 * linear_channel(rgb[0])
        + 0.7152 * linear_channel(rgb[1])
        + 0.0722 * linear_channel(rgb[2])
}

fn luminance(rgb: Rgb) -> f32 {
    relative_luminance(rgb)
}

/// CIE L* tone of a colour, matching Lucid Theme.qml's `toneOf`.
pub fn tone_of(rgb: Rgb) -> f32 {
    let y = luminance(rgb);
    if y <= 0.008856 {
        y * 903.2963
    } else {
        116.0 * y.cbrt() - 16.0
    }
}

/// WCAG contrast ratio between two opaque colours, 1..=21.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Picks an ink that clears `min_ratio` against `fill`, preferring the
/// requested colour when it already does. The fallbacks are tone 98 and
/// tone 20 of the fill's own hue, which are the two extremes every M3
/// scheme can reach.
pub fn readable_on(fill: Rgb, preferred: Rgb, min_ratio: f32) -> Rgb {
    if contrast_ratio(fill, preferred) >= min_ratio {
        return preferred;
    }
    let light = at_tone(fill, 98.0);
    let dark = at_tone(fill, 20.0);
    if contrast_ratio(fill, light) >= contrast_ratio(fill, dark) {
        light
    } else {
        dark
    }
}

fn srgb_channel(linear: f32) -> u8 {
    let c = linear.clamp(0.0, 1.0);
    let srgb = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Scales a colour's linear channels to a target tone, as Lucid's `atTone`.
pub fn at_tone(rgb: Rgb, target: f32) -> Rgb {
    let y = luminance(rgb);
    if y <= 1e-9 {
        return rgb;
    }
    let target = target.clamp(0.0, 100.0);
    let target_y = if target <= 903.2963 * 0.008856 {
        target / 903.2963
    } else {
        ((target + 16.0) / 116.0).powi(3)
    };
    let k = target_y / y;
    [
        srgb_channel(linear_channel(rgb[0]) * k),
        srgb_channel(linear_channel(rgb[1]) * k),
        srgb_channel(linear_channel(rgb[2]) * k),
    ]
}

fn parse_rgb(value: &str) -> Option<Rgb> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let packed = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some([packed[1], packed[2], packed[3]])
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    use serde_json::json;

    use super::*;

    const ALL_ROLES: [&str; 36] = [
        "source_color",
        "primary",
        "on_primary",
        "primary_container",
        "on_primary_container",
        "inverse_primary",
        "secondary",
        "on_secondary",
        "secondary_container",
        "on_secondary_container",
        "tertiary",
        "on_tertiary",
        "tertiary_container",
        "on_tertiary_container",
        "error",
        "on_error",
        "error_container",
        "on_error_container",
        "surface",
        "on_surface",
        "surface_variant",
        "on_surface_variant",
        "surface_dim",
        "surface_bright",
        "surface_tint",
        "surface_container_lowest",
        "surface_container_low",
        "surface_container",
        "surface_container_high",
        "surface_container_highest",
        "outline",
        "outline_variant",
        "inverse_surface",
        "inverse_on_surface",
        "shadow",
        "scrim",
    ];

    fn role_value(index: usize) -> Rgb {
        [
            index as u8,
            (index as u8).wrapping_add(40),
            (index as u8).wrapping_add(80),
        ]
    }

    fn full_role_json() -> Value {
        let mut map = serde_json::Map::new();
        for (index, role) in ALL_ROLES.iter().enumerate() {
            let [r, g, b] = role_value(index);
            map.insert(
                (*role).to_owned(),
                Value::String(format!("#{r:02x}{g:02x}{b:02x}")),
            );
        }
        Value::Object(map)
    }

    fn palette_role(palette: &ThemePalette, role: &str) -> Rgb {
        match role {
            "source_color" => palette.source_color,
            "primary" => palette.primary,
            "on_primary" => palette.on_primary,
            "primary_container" => palette.primary_container,
            "on_primary_container" => palette.on_primary_container,
            "inverse_primary" => palette.inverse_primary,
            "secondary" => palette.secondary,
            "on_secondary" => palette.on_secondary,
            "secondary_container" => palette.secondary_container,
            "on_secondary_container" => palette.on_secondary_container,
            "tertiary" => palette.tertiary,
            "on_tertiary" => palette.on_tertiary,
            "tertiary_container" => palette.tertiary_container,
            "on_tertiary_container" => palette.on_tertiary_container,
            "error" => palette.error,
            "on_error" => palette.on_error,
            "error_container" => palette.error_container,
            "on_error_container" => palette.on_error_container,
            "surface" => palette.surface,
            "on_surface" => palette.on_surface,
            "surface_variant" => palette.surface_variant,
            "on_surface_variant" => palette.on_surface_variant,
            "surface_dim" => palette.surface_dim,
            "surface_bright" => palette.surface_bright,
            "surface_tint" => palette.surface_tint,
            "surface_container_lowest" => palette.surface_container_lowest,
            "surface_container_low" => palette.surface_container_low,
            "surface_container" => palette.surface_container,
            "surface_container_high" => palette.surface_container_high,
            "surface_container_highest" => palette.surface_container_highest,
            "outline" => palette.outline,
            "outline_variant" => palette.outline_variant,
            "inverse_surface" => palette.inverse_surface,
            "inverse_on_surface" => palette.inverse_on_surface,
            "shadow" => palette.shadow,
            "scrim" => palette.scrim,
            other => panic!("unknown role {other}"),
        }
    }

    #[test]
    fn logo_defaults_to_the_active_accent() {
        let palette = ThemePalette::default().overlay(&json!({ "primary": "#bBC8d2" }));
        assert_eq!(LogoColor::default(), LogoColor::Accent);
        assert_eq!(
            palette.logo_tint(LogoColor::default()),
            Some([187, 200, 210])
        );
        assert_eq!(palette.logo_tint(LogoColor::Original), None);
    }

    #[test]
    fn logo_roles_use_their_own_colors() {
        let palette = ThemePalette::default().overlay(&json!({
            "secondary": "#010203",
            "tertiary": "#040506",
            "on_surface": "#070809",
        }));
        assert_eq!(palette.logo_tint(LogoColor::Secondary), Some([1, 2, 3]));
        assert_eq!(palette.logo_tint(LogoColor::Tertiary), Some([4, 5, 6]));
        assert_eq!(palette.logo_tint(LogoColor::OnSurface), Some([7, 8, 9]));
    }

    #[test]
    fn full_matugen_overlay_applies_every_role() {
        let palette = ThemePalette::default().overlay(&full_role_json());
        for (index, role) in ALL_ROLES.iter().enumerate() {
            assert_eq!(
                palette_role(&palette, role),
                role_value(index),
                "role {role} did not overlay"
            );
        }
    }

    #[test]
    fn partial_overlay_preserves_every_untouched_role() {
        let custom = ThemePalette::default().overlay(&full_role_json());
        let refreshed = custom.overlay(&json!({ "primary": "#caffee" }));
        assert_eq!(refreshed.primary, [0xca, 0xff, 0xee]);
        for (index, role) in ALL_ROLES.iter().enumerate() {
            if *role == "primary" {
                continue;
            }
            assert_eq!(
                palette_role(&refreshed, role),
                role_value(index),
                "role {role} was lost while overlaying a partial palette"
            );
        }
    }

    #[test]
    fn invalid_or_missing_roles_keep_the_previous_palette() {
        let palette = ThemePalette::default().overlay(&json!({ "primary": "#caffee" }));
        assert_eq!(
            palette.overlay(&json!({
                "primary": "#+12345",
                "tertiary": 450,
                "surface": "#12345",
                "on_surface": "e9e0e8",
                "outline": "#12345678",
                "scrim": "#gggggg",
                "surface_container": "#abcdef",
            })),
            palette.overlay(&json!({ "surface_container": "#abcdef" }))
        );
    }

    #[test]
    fn malformed_or_missing_cache_files_keep_the_last_valid_palette() {
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT_DIR: AtomicU64 = AtomicU64::new(0);
        let cache = std::env::temp_dir().join(format!(
            "bwliss-theme-test-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        let quickshell = cache.join("quickshell");
        let bwliss = cache.join("bwliss");
        fs::create_dir_all(&quickshell).unwrap();
        fs::create_dir_all(&bwliss).unwrap();

        let custom = ThemePalette::default().overlay(&json!({
            "primary": "#caffee",
            "surface": "#102030",
        }));
        fs::write(quickshell.join("matugen.json"), "{not-json").unwrap();
        // A missing bwliss override keeps the whole previous palette.
        assert_eq!(custom.from_cache(&cache), custom);

        // A partial valid file rebuilds from the default baseline rather
        // than retaining stale roles from an earlier custom palette.
        fs::write(bwliss.join("matugen.json"), r##"{"surface":"#405060"}"##).unwrap();
        let refreshed = custom.from_cache(&cache);
        assert_eq!(refreshed.primary, ThemePalette::default().primary);
        assert_eq!(refreshed.surface, [0x40, 0x50, 0x60]);

        // An incomplete rewrite when neither file parses keeps the last valid
        // palette visible.
        fs::write(bwliss.join("matugen.json"), r##"{"surface":"#4050"##).unwrap();
        assert_eq!(refreshed.from_cache(&cache), refreshed);

        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn newer_full_palette_overrides_older_partial_and_newer_override_wins() {
        use std::fs::File;
        use std::time::{Duration, UNIX_EPOCH};

        static NEXT_DIR: AtomicU64 = AtomicU64::new(0);
        let cache = std::env::temp_dir().join(format!(
            "bwliss-theme-order-test-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        let quickshell = cache.join("quickshell");
        let bwliss = cache.join("bwliss");
        fs::create_dir_all(&quickshell).unwrap();
        fs::create_dir_all(&bwliss).unwrap();
        let quickshell_file = quickshell.join("matugen.json");
        let bwliss_file = bwliss.join("matugen.json");

        let full = full_role_json();
        fs::write(&bwliss_file, r##"{"primary":"#aa0000"}"##).unwrap();
        File::options()
            .write(true)
            .open(&bwliss_file)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(100))
            .unwrap();
        fs::write(&quickshell_file, serde_json::to_vec(&full).unwrap()).unwrap();
        File::options()
            .write(true)
            .open(&quickshell_file)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(200))
            .unwrap();

        let regenerated = ThemePalette::default().from_cache(&cache);
        assert_eq!(regenerated.primary, role_value(1));
        assert_eq!(regenerated.secondary, role_value(6));

        fs::write(&bwliss_file, r##"{"primary":"#aa0000"}"##).unwrap();
        File::options()
            .write(true)
            .open(&bwliss_file)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(300))
            .unwrap();
        let overridden = regenerated.from_cache(&cache);
        assert_eq!(overridden.primary, [0xaa, 0x00, 0x00]);
        assert_eq!(overridden.secondary, role_value(6));

        // A newer empty override leaves the older full palette intact.
        fs::write(&bwliss_file, b"{}").unwrap();
        let empty_override = overridden.from_cache(&cache);
        assert_eq!(empty_override.primary, role_value(1));
        assert_eq!(empty_override.secondary, role_value(6));
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn nearest_role_picks_surface_bright_for_anchor_brown() {
        let palette = ThemePalette::default();
        // #454236 anchor: default palette winner is surface_bright.
        assert_eq!(palette.tooltip_anchor_color(), palette.surface_bright);
        assert_eq!(palette.tooltip_anchor_color(), [0x3b, 0x35, 0x40]);
        // A palette containing the anchor itself returns it exactly.
        let mut themed = palette;
        themed.surface_container_high = ANCHOR_BROWN;
        assert_eq!(themed.tooltip_anchor_color(), ANCHOR_BROWN);
    }

    #[test]
    fn default_palette_matches_the_warm_dark_fallback() {
        let palette = ThemePalette::default();
        assert_eq!(palette.primary, [0xff, 0xb8, 0x94]);
        assert_eq!(palette.secondary, [0xe6, 0xbf, 0xad]);
        assert_eq!(palette.tertiary, [0xcd, 0xca, 0x96]);
        assert_eq!(palette.surface, [0x14, 0x11, 0x18]);
        assert_eq!(palette.on_surface, [0xe9, 0xe0, 0xe8]);
        assert_eq!(palette.on_surface_variant, [0xcd, 0xc3, 0xcd]);
        assert_eq!(palette.surface_container_lowest, [0x0f, 0x0c, 0x12]);
        assert_eq!(palette.surface_container_low, [0x1d, 0x19, 0x24]);
        assert_eq!(palette.surface_container, [0x21, 0x1c, 0x28]);
        assert_eq!(palette.surface_container_high, [0x2b, 0x25, 0x32]);
        assert_eq!(palette.surface_container_highest, [0x36, 0x30, 0x3d]);
        assert_eq!(palette.outline, [0x97, 0x8e, 0x99]);
        assert_eq!(palette.outline_variant, [0x4a, 0x43, 0x4f]);
        assert_eq!(palette.on_primary, [0x4a, 0x24, 0x14]);
        assert_eq!(palette.primary_container, [0x63, 0x3a, 0x25]);
        assert_eq!(palette.on_primary_container, [0xff, 0xdc, 0xcb]);
        assert_eq!(palette.scrim, [0x07, 0x06, 0x0b]);
    }

    fn light_palette() -> ThemePalette {
        ThemePalette::default().overlay(&serde_json::json!({
            "primary": "#415b46",
            "on_primary": "#ffffff",
            "primary_container": "#c1d6c2",
            "on_primary_container": "#001b0c",
            "surface": "#fdfcff",
            "on_surface": "#1a1c1b",
            "surface_variant": "#dfe3e1",
            "on_surface_variant": "#414743",
            "surface_container": "#eff1ee",
            "surface_container_high": "#e4e8e3",
            "outline_variant": "#c4c9c4"
        }))
    }

    #[test]
    fn contrast_ratio_follows_wcag_and_is_symmetric() {
        assert!((contrast_ratio([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 0.01);
        assert!((contrast_ratio([255, 255, 255], [0, 0, 0]) - 21.0).abs() < 0.01);
        assert!((contrast_ratio([255, 255, 255], [255, 255, 255]) - 1.0).abs() < 1e-6);
        let dark = ThemePalette::default();
        assert!(contrast_ratio(dark.surface, dark.on_surface) >= 4.5);
        assert!(contrast_ratio(dark.primary, dark.on_primary) >= 4.5);
        assert!(contrast_ratio(dark.surface_container, dark.on_surface_variant) >= 4.5);
    }

    #[test]
    fn light_palette_tokens_keep_readable_on_colors() {
        let light = light_palette();
        assert!(light.is_light());
        assert!(!ThemePalette::default().is_light());
        assert!(contrast_ratio(light.surface, light.on_surface) >= 4.5);
        assert!(contrast_ratio(light.surface_container_high, light.on_surface_variant) >= 4.5);
        assert!(contrast_ratio(light.primary, light.on_primary) >= 4.5);
        assert!(contrast_ratio(light.primary_container, light.on_primary_container) >= 4.5);
        // A light accent fill is dark, so its ink must be the pale extreme,
        // not the dark tone a matugen container would suggest.
        assert!(tone_of(light.on_fill_ink()) > 90.0);
        assert!(contrast_ratio(light.primary, light.on_fill_ink()) >= 4.5);
        assert!(tone_of(ThemePalette::default().on_fill_ink()) < 30.0);
    }

    #[test]
    fn surface_tint_resolves_like_lucid_and_only_moves_surfaces() {
        let dark = ThemePalette::default();
        assert!(!dark.is_light());
        // Unset in a dark scheme resolves to no tint: identity.
        assert_eq!(dark.with_surface_tint(-1.0), dark);
        assert_eq!(dark.with_surface_tint(0.0), dark);
        // Explicit tint pulls surface rungs toward the accent hue.
        let tinted = dark.with_surface_tint(0.7);
        assert_ne!(tinted.surface_container, dark.surface_container);
        assert_ne!(
            tinted.surface_container_highest,
            dark.surface_container_highest
        );
        assert_eq!(tinted.primary, dark.primary);
        assert_eq!(tinted.on_surface, dark.on_surface);
        assert_eq!(tinted.resolved_surface_tint(-1.0), 0.0);
        assert_eq!(tinted.resolved_surface_tint(0.35), 0.35);
        let light = light_palette();
        assert_eq!(light.resolved_surface_tint(-1.0), 0.7);
        assert_ne!(
            light.with_surface_tint(-1.0).surface_container,
            light.surface_container
        );
        // Darkness alone shifts surface tones down, accent untouched.
        let darker = dark.with_surface_tint_and_darkness(0.0, 0.8);
        assert!(tone_of(darker.surface_container) < tone_of(dark.surface_container));
        assert_eq!(darker.primary, dark.primary);
        assert_eq!(dark.with_surface_tint_and_darkness(-1.0, -1.0), dark);
    }

    #[test]
    fn readable_on_fixes_an_unreadable_preferred_ink() {
        let light = light_palette();
        let bad = readable_on(light.primary, [0, 0, 0], 4.5);
        assert!(contrast_ratio(light.primary, bad) >= 4.5);
        let good = readable_on(light.primary, light.on_primary, 4.5);
        assert_eq!(good, light.on_primary);
    }
}
