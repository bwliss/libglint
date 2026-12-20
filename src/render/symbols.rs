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

use crate::icons::IconVariant;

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

/// Identifies one cached icon mask, including all supported variation axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct SymbolKey {
    pub codepoint: u32,
    pub variant: IconVariant,
    /// FILL axis in 0..=1000 normalized thousandths (0 = outlined, 1000 = filled).
    pub fill: u16,
    pub weight: u16,
    pub size: u32,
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
        self.builder.quad_to(cx, self.height - cy, x, self.height - y);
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
    let fill = f32::from(key.fill) / 1000.0;
    let opsz = (key.size as f32).clamp(20.0, 48.0);
    let weight = f32::from(key.weight);
    let location = font.axes().location([
        ("FILL", fill),
        ("GRAD", 0.0),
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

    fn render(name: &str, variant: IconVariant, fill: f32, weight: u16, size: u32) -> Vec<u8> {
        let cp = codepoint(name).expect("known Material Symbol");
        mask(SymbolKey {
            codepoint: cp,
            variant,
            fill: (fill.clamp(0.0, 1.0) * 1000.0).round() as u16,
            weight,
            size,
        })
        .expect("glyph mask")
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

}
