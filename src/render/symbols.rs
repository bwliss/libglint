// SPDX-License-Identifier: Apache-2.0
//! Material Symbols codepoint mapping and real variable-font glyph masks.
//!
//! The authoritative Google `.codepoints` metadata maps icon names to Unicode
//! scalar values; the bundled `MaterialSymbols{Outlined,Rounded,Sharp}.ttf`
//! variable fonts are outlined through Skrifa with all four design axes
//! (FILL, GRAD, opsz, wght) and rasterized into anti-aliased alpha masks.

use std::collections::HashMap;
use std::sync::OnceLock;

use cosmic_text::skrifa::{
    instance::Size as SkSize,
    outline::{DrawSettings, OutlinePen},
    FontRef, MetadataProvider,
};
use resvg::tiny_skia;

use crate::icons::{IconVariant, ResolvedIconAxes};

const CODE_POINTS: &str = include_str!("../../assets/symbols/MaterialSymbolsRounded.codepoints");

type Codepoints = HashMap<&'static str, u32>;
static CODE_POINT_MAP: OnceLock<Codepoints> = OnceLock::new();

fn code_points() -> &'static Codepoints {
    CODE_POINT_MAP.get_or_init(|| {
        let mut map = HashMap::with_capacity(4304);
        for line in CODE_POINTS.lines() {
            let mut parts = line.split_whitespace();
            let (Some(name), Some(hex)) = (parts.next(), parts.next()) else {
                continue;
            };
            if let Ok(codepoint) = u32::from_str_radix(hex, 16) {
                map.insert(name, codepoint);
            }
        }
        map
    })
}

/// Resolves a Material Symbols icon name to its authoritative codepoint.
pub(super) fn codepoint(name: &str) -> Option<u32> {
    code_points().get(name).copied()
}

/// Identifies one cached icon mask, including every effective variation axis.
///
/// Axis values are the already-clamped effective values stored as exact f32
/// bits so distinct axis values cannot alias in the cache. Canonical zeros are
/// normalized by [`crate::icons::IconAxes::resolve`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct SymbolKey {
    pub codepoint: u32,
    pub variant: IconVariant,
    pub fill_bits: u32,
    pub grad_bits: u32,
    pub opsz_bits: u32,
    pub weight: u16,
    pub size: u32,
}

impl SymbolKey {
    pub(super) fn new(
        codepoint: u32,
        variant: IconVariant,
        axes: ResolvedIconAxes,
        size: u32,
    ) -> Self {
        Self {
            codepoint,
            variant,
            fill_bits: axes.fill.to_bits(),
            grad_bits: axes.grad.to_bits(),
            opsz_bits: axes.opsz.to_bits(),
            weight: axes.weight,
            size,
        }
    }
}

struct TinyPen {
    builder: tiny_skia::PathBuilder,
    height: f32,
}

impl OutlinePen for TinyPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.builder.move_to(x, self.height - y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.builder.line_to(x, self.height - y);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.builder
            .quad_to(cx, self.height - cy, x, self.height - y);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.builder.cubic_to(
            cx0,
            self.height - cy0,
            cx1,
            self.height - cy1,
            x,
            self.height - y,
        );
    }

    fn close(&mut self) {
        self.builder.close();
    }
}

/// Rasterizes the requested icon glyph from the bundled variable font.
pub(super) fn mask(key: SymbolKey) -> Option<Vec<u8>> {
    if key.size == 0 || key.size > 512 {
        return None;
    }
    let bytes = key.variant.font_bytes();
    let font = FontRef::from_index(bytes, 0).ok()?;
    let fill = f32::from_bits(key.fill_bits);
    let grad = f32::from_bits(key.grad_bits);
    let opsz = f32::from_bits(key.opsz_bits);
    let weight = f32::from(key.weight);
    let location = font.axes().location([
        ("FILL", fill),
        ("GRAD", grad),
        ("opsz", opsz),
        ("wght", weight),
    ]);
    let glyph_id = font.charmap().map(key.codepoint)?;
    let glyph = font.outline_glyphs().get(glyph_id)?;
    let settings = DrawSettings::unhinted(SkSize::new(key.size as f32), &location);
    let mut pen = TinyPen {
        builder: tiny_skia::PathBuilder::new(),
        height: key.size as f32,
    };
    glyph.draw(settings, &mut pen).ok()?;
    let path = pen.builder.finish()?;
    let mut pixmap = tiny_skia::Pixmap::new(key.size, key.size)?;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    paint.anti_alias = true;
    pixmap.fill_path(
        &path,
        &paint,
        tiny_skia::FillRule::Winding,
        tiny_skia::Transform::identity(),
        None,
    );
    Some(pixmap.data().chunks_exact(4).map(|rgba| rgba[3]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons::{
        IconAxes, ICON_FILL_MAX, ICON_FILL_MIN, ICON_GRAD_MAX, ICON_GRAD_MIN, ICON_OPSZ_MAX,
        ICON_OPSZ_MIN, ICON_WEIGHT_MAX, ICON_WEIGHT_MIN,
    };
    use cosmic_text::skrifa::{MetadataProvider, Tag};

    fn key(name: &str, variant: IconVariant, axes: IconAxes, size: u32) -> SymbolKey {
        let cp = codepoint(name).expect("known Material Symbol");
        SymbolKey::new(cp, variant, axes.resolve(size as f32, 400), size)
    }

    fn render_axes(name: &str, variant: IconVariant, axes: IconAxes, size: u32) -> Vec<u8> {
        mask(key(name, variant, axes, size)).expect("glyph mask")
    }

    fn render(name: &str, variant: IconVariant, fill: f32, weight: u16, size: u32) -> Vec<u8> {
        render_axes(
            name,
            variant,
            IconAxes {
                fill,
                weight: Some(weight),
                ..IconAxes::default()
            },
            size,
        )
    }

    fn coverage_sum(mask: &[u8]) -> u64 {
        mask.iter().map(|&alpha| u64::from(alpha)).sum()
    }

    #[test]
    fn metadata_maps_the_lucid_icon_set_and_known_names() {
        assert_eq!(codepoint("home"), Some(0xe9b2));
        assert_eq!(codepoint("wifi"), Some(0xe63e));
        assert_eq!(codepoint("volume_up"), Some(0xe050));
        assert!(codepoint("definitely_not_a_material_symbol").is_none());
        assert!(code_points().len() >= 4304);
    }

    #[test]
    fn codepoint_metadata_files_match_across_all_variants() {
        let outlined = include_str!("../../assets/symbols/MaterialSymbolsOutlined.codepoints");
        let rounded = include_str!("../../assets/symbols/MaterialSymbolsRounded.codepoints");
        let sharp = include_str!("../../assets/symbols/MaterialSymbolsSharp.codepoints");
        assert_eq!(outlined, rounded);
        assert_eq!(rounded, sharp);
    }

    #[test]
    fn bundled_font_axis_ranges_match_public_constants() {
        for variant in IconVariant::ALL {
            let font = FontRef::from_index(variant.font_bytes(), 0).expect("font");
            let axes = font.axes();
            let expected = [
                (*b"FILL", ICON_FILL_MIN, 0.0, ICON_FILL_MAX),
                (*b"GRAD", ICON_GRAD_MIN, 0.0, ICON_GRAD_MAX),
                (*b"opsz", ICON_OPSZ_MIN, 24.0, ICON_OPSZ_MAX),
                (
                    *b"wght",
                    ICON_WEIGHT_MIN as f32,
                    400.0,
                    ICON_WEIGHT_MAX as f32,
                ),
            ];
            for (tag, min, default, max) in expected {
                let axis = axes.get_by_tag(Tag::new(&tag)).unwrap_or_else(|| {
                    panic!("{variant:?} missing {}", String::from_utf8_lossy(&tag))
                });
                assert!(
                    (axis.min_value() - min).abs() < 1e-4,
                    "{variant:?} {tag:?} min"
                );
                assert!(
                    (axis.default_value() - default).abs() < 1e-4,
                    "{variant:?} {tag:?} default"
                );
                assert!(
                    (axis.max_value() - max).abs() < 1e-4,
                    "{variant:?} {tag:?} max"
                );
            }
        }
    }

    #[test]
    fn all_three_variable_font_faces_render_distinct_icons() {
        let mut masks = Vec::new();
        for variant in IconVariant::ALL {
            let mask = render("wifi", variant, 0.0, 400, 48);
            assert_eq!(mask.len(), 48 * 48);
            assert!(coverage_sum(&mask) > 1000, "{variant:?} rendered empty");
            masks.push(mask);
        }
        assert_ne!(masks[0], masks[1]);
        assert_ne!(masks[1], masks[2]);
        assert_ne!(masks[0], masks[2]);
    }

    #[test]
    fn fill_and_weight_axes_change_the_rendered_glyph() {
        let outlined = render("home", IconVariant::Outlined, 0.0, 400, 64);
        let filled = render("home", IconVariant::Outlined, 1.0, 400, 64);
        assert!(
            coverage_sum(&filled) > coverage_sum(&outlined),
            "filled glyph should cover more pixels"
        );
        let thin = render("home", IconVariant::Rounded, 0.0, 100, 64);
        let bold = render("home", IconVariant::Rounded, 0.0, 700, 64);
        assert!(
            coverage_sum(&bold) > coverage_sum(&thin),
            "bold glyph should cover more pixels than thin"
        );
    }

    #[test]
    fn grad_and_opsz_axes_change_the_rendered_glyph() {
        let light = render_axes(
            "wifi",
            IconVariant::Rounded,
            IconAxes {
                grad: ICON_GRAD_MIN,
                ..IconAxes::default()
            },
            64,
        );
        let heavy = render_axes(
            "wifi",
            IconVariant::Rounded,
            IconAxes {
                grad: ICON_GRAD_MAX,
                ..IconAxes::default()
            },
            64,
        );
        assert_ne!(light, heavy, "GRAD axis did not change the glyph mask");
        assert!(
            coverage_sum(&heavy) > coverage_sum(&light),
            "positive GRAD should thicken"
        );

        let small = render_axes(
            "wifi",
            IconVariant::Rounded,
            IconAxes {
                opsz: Some(ICON_OPSZ_MIN),
                ..IconAxes::default()
            },
            64,
        );
        let large = render_axes(
            "wifi",
            IconVariant::Rounded,
            IconAxes {
                opsz: Some(ICON_OPSZ_MAX),
                ..IconAxes::default()
            },
            64,
        );
        assert_ne!(small, large, "opsz axis did not change the glyph mask");
    }

    #[test]
    fn cache_key_includes_every_axis_face_size_and_codepoint() {
        let base = key("wifi", IconVariant::Rounded, IconAxes::default(), 48);
        let same = key("wifi", IconVariant::Rounded, IconAxes::default(), 48);
        assert_eq!(base, same);

        let axes = |fill, grad, opsz, weight| IconAxes {
            fill,
            grad,
            opsz: Some(opsz),
            weight: Some(weight),
        };
        let variants = [
            key("wifi", IconVariant::Outlined, IconAxes::default(), 48),
            key("wifi", IconVariant::Sharp, IconAxes::default(), 48),
            key("home", IconVariant::Rounded, IconAxes::default(), 48),
            key("wifi", IconVariant::Rounded, IconAxes::default(), 49),
            key("wifi", IconVariant::Rounded, axes(0.5, 0.0, 24.0, 400), 48),
            key("wifi", IconVariant::Rounded, axes(0.0, 50.0, 24.0, 400), 48),
            key("wifi", IconVariant::Rounded, axes(0.0, 0.0, 32.0, 400), 48),
            key("wifi", IconVariant::Rounded, axes(0.0, 0.0, 24.0, 500), 48),
        ];
        for (index, other) in variants.iter().enumerate() {
            assert_ne!(base, *other, "variant {index} aliased with default key");
            for (later, candidate) in variants.iter().enumerate().skip(index + 1) {
                assert_ne!(other, candidate, "axis keys {index} and {later} aliased");
            }
        }

        // Out-of-range values resolve to the same canonical key as the clamp bound.
        let clamped = key(
            "wifi",
            IconVariant::Rounded,
            IconAxes {
                fill: 99.0,
                grad: 999.0,
                opsz: Some(999.0),
                weight: Some(9999),
            },
            48,
        );
        let bound = key(
            "wifi",
            IconVariant::Rounded,
            IconAxes {
                fill: ICON_FILL_MAX,
                grad: ICON_GRAD_MAX,
                opsz: Some(ICON_OPSZ_MAX),
                weight: Some(ICON_WEIGHT_MAX),
            },
            48,
        );
        assert_eq!(clamped, bound);
    }

    #[test]
    fn bundled_fonts_are_valid_ttf_with_expected_family() {
        let mut db = fontdb::Database::new();
        for variant in IconVariant::ALL {
            let bytes = variant.font_bytes();
            assert!(bytes.len() > 1_000_000, "{variant:?} font is truncated");
            db.load_font_data(bytes.to_vec());
            let face = db
                .faces()
                .find(|face| {
                    face.families
                        .iter()
                        .any(|(name, _)| name.eq_ignore_ascii_case(variant.family_name()))
                })
                .unwrap_or_else(|| panic!("{variant:?} family missing from bundled font"));
            assert!(face.weight.0 <= 400);
        }
    }
    fn ink_rows(mask: &[u8], size: u32) -> Option<(u32, u32)> {
        let mut min_row = None;
        let mut max_row = None;
        for row in 0..size {
            let start = (row * size) as usize;
            let end = start + size as usize;
            if mask[start..end].iter().any(|&alpha| alpha >= 128) {
                min_row.get_or_insert(row);
                max_row = Some(row);
            }
        }
        Some((min_row?, max_row?))
    }

    #[test]
    fn bundled_font_metrics_center_the_em_box_in_all_faces() {
        use cosmic_text::skrifa::instance::{LocationRef, Size as MetricSize};
        for variant in IconVariant::ALL {
            let font = FontRef::from_index(variant.font_bytes(), 0).expect("font");
            let metrics = font.metrics(MetricSize::unscaled(), LocationRef::default());
            assert_eq!(metrics.units_per_em, 960u16, "{variant:?} UPEM");
            assert!(
                (metrics.ascent - 1056.0).abs() < 1e-4,
                "{variant:?} ascent {}",
                metrics.ascent
            );
            assert!(
                (metrics.descent + 96.0).abs() < 1e-4,
                "{variant:?} descent {}",
                metrics.descent
            );
            let midpoint = (metrics.ascent + metrics.descent) * 0.5;
            let em_midpoint = f32::from(metrics.units_per_em) * 0.5;
            assert!(
                (midpoint - em_midpoint).abs() < 1e-4,
                "{variant:?} typographic midpoint {midpoint} != em midpoint {em_midpoint}"
            );
        }
    }

    #[test]
    fn symmetric_icons_rasterize_centred_in_the_em_box_for_all_faces() {
        let names = [
            "save",
            "close",
            "check",
            "folder",
            "rectangle",
            "circle",
            "palette",
            "battery_full",
        ];
        for variant in IconVariant::ALL {
            for name in names {
                for (size, axes) in [
                    (24u32, IconAxes::default()),
                    (
                        48,
                        IconAxes {
                            fill: 1.0,
                            ..IconAxes::default()
                        },
                    ),
                    (
                        64,
                        IconAxes {
                            weight: Some(700),
                            ..IconAxes::default()
                        },
                    ),
                    (
                        48,
                        IconAxes {
                            opsz: Some(ICON_OPSZ_MIN),
                            ..IconAxes::default()
                        },
                    ),
                    (
                        48,
                        IconAxes {
                            opsz: Some(ICON_OPSZ_MAX),
                            ..IconAxes::default()
                        },
                    ),
                ] {
                    let mask = render_axes(name, variant, axes, size);
                    let (top, bottom) = ink_rows(&mask, size)
                        .unwrap_or_else(|| panic!("{variant:?} {name} rendered empty"));
                    let center = (top as f32 + bottom as f32 + 1.0) * 0.5;
                    let expected = size as f32 * 0.5;
                    assert!(
                        (center - expected).abs() <= 1.0,
                        "{variant:?} {name} at {size}: ink center {center} vs em box center {expected}"
                    );
                }
            }
        }
    }
}
