// SPDX-License-Identifier: LicenseRef-Unknown
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type Rgb = [u8; 3];

const MAX_PALETTE_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LogoColor {
    #[default]
    Accent,
    Secondary,
    Tertiary,
    OnSurface,
    Original,
}

impl LogoColor {
    pub const ALL: [Self; 5] = [
        Self::Accent,
        Self::Secondary,
        Self::Tertiary,
        Self::OnSurface,
        Self::Original,
    ];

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
pub struct ThemePalette {
    pub source_color: Rgb,
    pub primary: Rgb,
    pub on_primary: Rgb,
    pub primary_container: Rgb,
    pub on_primary_container: Rgb,
    pub inverse_primary: Rgb,
    pub secondary: Rgb,
    pub on_secondary: Rgb,
    pub secondary_container: Rgb,
    pub on_secondary_container: Rgb,
    pub tertiary: Rgb,
    pub on_tertiary: Rgb,
    pub tertiary_container: Rgb,
    pub on_tertiary_container: Rgb,
    pub error: Rgb,
    pub on_error: Rgb,
    pub error_container: Rgb,
    pub on_error_container: Rgb,
    pub surface: Rgb,
    pub on_surface: Rgb,
    pub surface_variant: Rgb,
    pub on_surface_variant: Rgb,
    pub surface_dim: Rgb,
    pub surface_bright: Rgb,
    pub surface_tint: Rgb,
    pub surface_container_lowest: Rgb,
    pub surface_container_low: Rgb,
    pub surface_container: Rgb,
    pub surface_container_high: Rgb,
    pub surface_container_highest: Rgb,
    pub outline: Rgb,
    pub outline_variant: Rgb,
    pub inverse_surface: Rgb,
    pub inverse_on_surface: Rgb,
    pub shadow: Rgb,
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

impl ThemePalette {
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
        if let Some((stamp, colors)) =
            read_palette_stamped(&cache.join("quickshell/matugen.json"))
        {
            files.push((stamp, 0u8, colors));
        }
        if let Some((stamp, colors)) = read_palette_stamped(&cache.join("bwliss/matugen.json"))
        {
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
        files.sort_by(|a, b| {
            a.0.modified
                .cmp(&b.0.modified)
                .then_with(|| a.1.cmp(&b.1))
        });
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
            on_secondary_container: rgb(
                "on_secondary_container",
                self.on_secondary_container,
            ),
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

    pub const fn logo_tint(&self, choice: LogoColor) -> Option<Rgb> {
        match choice {
            LogoColor::Accent => Some(self.primary),
            LogoColor::Secondary => Some(self.secondary),
            LogoColor::Tertiary => Some(self.tertiary),
            LogoColor::OnSurface => Some(self.on_surface),
            LogoColor::Original => None,
        }
    }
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

fn linear_channel(channel: u8) -> f32 {
    let c = f32::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.929
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(rgb: Rgb) -> f32 {
    0.2126 * linear_channel(rgb[0])
        + 0.7152 * linear_channel(rgb[1])
        + 0.0722 * linear_channel(rgb[2])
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
        [index as u8, (index as u8).wrapping_add(40), (index as u8).wrapping_add(80)]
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
}
