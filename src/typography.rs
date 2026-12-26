// SPDX-License-Identifier: Apache-2.0
//! Lucid typography parity: the `Theme.

fn js_round(value: f32) -> f32 {
    if value.is_finite() {
        (value + 0.5).floor()
    } else {
        0.0
    }
}

pub const BRAND_FAMILY: &str = "Allo Variable";

pub const DOCUMENT_FAMILY: &str = "Figtree";
pub const MONO_FAMILY: &str = "Google Sans Code";

pub const INTERFACE_FONT: &[u8] = include_bytes!("../assets/fonts/AlloVariable.ttf");
pub const DOCUMENT_FONT: &[u8] = include_bytes!("../assets/fonts/Figtree.ttf");
pub const MONOSPACE_FONT: &[u8] = include_bytes!("../assets/fonts/GoogleSansCode-VF.ttf");
pub const MONOSPACE_ITALIC_FONT: &[u8] = include_bytes!("../assets/fonts/GoogleSansCode-Italic-VF.ttf");
pub const LEGACY_GOOGLE_SANS: &str = "Google Sans";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypeRole {

    DisplayLarge,

    DisplayMedium,

    DisplaySmall,

    HeadlineLarge,

    HeadlineMedium,

    HeadlineSmall,

    TitleLarge,

    TitleMedium,

    TitleSmall,

    BodyLarge,

    BodyMedium,

    BodySmall,

    LabelLarge,

    LabelMedium,

    LabelSmall,
}

impl TypeRole {

    pub const ALL: [Self; 15] = [
        Self::DisplayLarge,
        Self::DisplayMedium,
        Self::DisplaySmall,
        Self::HeadlineLarge,
        Self::HeadlineMedium,
        Self::HeadlineSmall,
        Self::TitleLarge,
        Self::TitleMedium,
        Self::TitleSmall,
        Self::BodyLarge,
        Self::BodyMedium,
        Self::BodySmall,
        Self::LabelLarge,
        Self::LabelMedium,
        Self::LabelSmall,
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "displayLarge" => Self::DisplayLarge,
            "displayMedium" => Self::DisplayMedium,
            "displaySmall" => Self::DisplaySmall,
            "headlineLarge" => Self::HeadlineLarge,
            "headlineMedium" => Self::HeadlineMedium,
            "headlineSmall" => Self::HeadlineSmall,
            "titleLarge" => Self::TitleLarge,
            "titleMedium" => Self::TitleMedium,
            "titleSmall" => Self::TitleSmall,
            "bodyLarge" => Self::BodyLarge,
            "bodyMedium" => Self::BodyMedium,
            "bodySmall" => Self::BodySmall,
            "labelLarge" => Self::LabelLarge,
            "labelMedium" => Self::LabelMedium,
            "labelSmall" => Self::LabelSmall,
            _ => return None,
        })
    }

    pub fn from_name_or_default(name: &str) -> Self {
        Self::from_name(name).unwrap_or(Self::BodyMedium)
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::DisplayLarge => "displayLarge",
            Self::DisplayMedium => "displayMedium",
            Self::DisplaySmall => "displaySmall",
            Self::HeadlineLarge => "headlineLarge",
            Self::HeadlineMedium => "headlineMedium",
            Self::HeadlineSmall => "headlineSmall",
            Self::TitleLarge => "titleLarge",
            Self::TitleMedium => "titleMedium",
            Self::TitleSmall => "titleSmall",
            Self::BodyLarge => "bodyLarge",
            Self::BodyMedium => "bodyMedium",
            Self::BodySmall => "bodySmall",
            Self::LabelLarge => "labelLarge",
            Self::LabelMedium => "labelMedium",
            Self::LabelSmall => "labelSmall",
        }
    }

    pub const fn authored_px(self) -> f32 {
        match self {
            Self::DisplayLarge => 52.0,
            Self::DisplayMedium => 42.0,
            Self::DisplaySmall => 32.0,
            Self::HeadlineLarge => 30.0,
            Self::HeadlineMedium => 26.0,
            Self::HeadlineSmall => 22.0,
            Self::TitleLarge => 19.0,
            Self::TitleMedium => 16.0,
            Self::TitleSmall => 14.0,
            Self::BodyLarge => 15.0,
            Self::BodyMedium => 13.0,
            Self::BodySmall => 12.0,
            Self::LabelLarge => 13.0,
            Self::LabelMedium => 12.0,
            Self::LabelSmall => 11.0,
        }
    }

    pub const fn weight(self) -> u16 {
        match self {
            Self::DisplayLarge
            | Self::DisplayMedium
            | Self::DisplaySmall
            | Self::HeadlineLarge
            | Self::HeadlineMedium
            | Self::HeadlineSmall
            | Self::TitleLarge => 500,
            Self::TitleMedium
            | Self::TitleSmall
            | Self::LabelLarge
            | Self::LabelMedium
            | Self::LabelSmall => 560,
            Self::BodyLarge | Self::BodyMedium | Self::BodySmall => 420,
        }
    }

    pub const fn rounded(self) -> u16 {
        match self {
            Self::DisplayLarge | Self::DisplayMedium => 100,
            Self::DisplaySmall => 60,
            Self::HeadlineLarge => 40,
            Self::HeadlineMedium => 30,
            Self::HeadlineSmall => 20,
            _ => 0,
        }
    }

    pub fn letter_spacing_px(self) -> f32 {
        let name = self.name();
        if name.starts_with("label") {
            0.2
        } else if name.starts_with("display") {
            -0.4
        } else {
            0.0
        }
    }
}

pub fn role_size(role: TypeRole, type_scale: f32) -> f32 {
    let scale = if type_scale.is_finite() && type_scale > 0.0 {
        type_scale
    } else {
        0.9
    };
    js_round(role.authored_px() * scale)
}

pub fn resolve_sans_family(configured: &str, brand_loaded: bool) -> String {
    let name = configured.trim();
    if name.is_empty()
        || name.eq_ignore_ascii_case(LEGACY_GOOGLE_SANS)
        || name.eq_ignore_ascii_case("Default")
    {
        if brand_loaded {
            BRAND_FAMILY.to_owned()
        } else {
            LEGACY_GOOGLE_SANS.to_owned()
        }
    } else {
        name.to_owned()
    }
}

pub fn is_flex_family(family: &str, brand_loaded: bool) -> bool {
    brand_loaded && family.trim().eq_ignore_ascii_case(BRAND_FAMILY)
}

pub const fn qt_weight(weight: u16) -> u16 {
    if weight >= 650 {
        700
    } else if weight >= 540 {
        600
    } else if weight >= 470 {
        500
    } else {
        400
    }
}

pub fn flex_weight(weight: u16) -> u16 {
    let snapped = js_round(f32::from(weight) / 25.0) * 25.0;
    if snapped.is_finite() {
        (snapped.round() as i64).clamp(1, 1000) as u16
    } else {
        400
    }
}

pub fn effective_weight(weight: u16, flex: bool) -> u16 {
    if flex {
        flex_weight(weight)
    } else {
        qt_weight(weight)
    }
}

pub const OPSZ_STOPS: [f32; 6] = [9.0, 13.0, 18.0, 28.0, 48.0, 96.0];

pub fn snap_opsz(px: f32) -> f32 {
    let value = if px.is_finite() {
        px.clamp(6.0, 144.0)
    } else {
        6.0
    };
    let mut best = OPSZ_STOPS[0];
    for stop in &OPSZ_STOPS[1..] {
        if (stop - value).abs() < (best - value).abs() {
            best = *stop;
        }
    }
    best
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlexAxes {

    pub wght: u16,

    pub opsz: f32,

    pub rond: f32,
}

pub fn flex_axes(px: f32, weight: u16, rounded: u16) -> FlexAxes {
    FlexAxes {
        wght: flex_weight(weight),
        opsz: snap_opsz(px),
        rond: js_round(f32::from(rounded) / 10.0) * 10.0,
    }
}

pub fn letter_spacing_px_for_authored(authored_px: f32, weight: u16) -> f32 {
    if !authored_px.is_finite() {
        0.0
    } else if authored_px >= 32.0 {
        -0.4
    } else if authored_px <= 13.5 && weight >= 540 {
        0.2
    } else {
        0.0
    }
}

pub fn tracking_em(is_icons: bool, weight: u16, logical_size: f32, type_scale: f32) -> f32 {
    if is_icons || !logical_size.is_finite() || logical_size <= 0.0 {
        return 0.0;
    }
    let scale = if type_scale.is_finite() && type_scale >= 0.1 {
        type_scale
    } else {
        0.9
    };
    let authored_px = logical_size / scale;
    letter_spacing_px_for_authored(authored_px, weight) / logical_size
}

const STYLE_WORDS: &[&str] = &[
    "thin",
    "extralight",
    "ultralight",
    "light",
    "regular",
    "medium",
    "semibold",
    "demibold",
    "bold",
    "extrabold",
    "black",
    "heavy",
    "italic",
    "oblique",
];

pub fn family_candidates(name: &str) -> Vec<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut candidates = vec![trimmed.to_owned()];
    let mut current = trimmed.to_owned();
    while let Some(split) = current.rfind(char::is_whitespace) {
        let (head, tail) = current.split_at(split);
        let tail = tail.trim();
        if !STYLE_WORDS
            .iter()
            .any(|word| word.eq_ignore_ascii_case(tail))
        {
            break;
        }
        let head = head.trim_end().to_owned();
        if head.is_empty() {
            break;
        }
        candidates.push(head.clone());
        current = head;
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_table_matches_theme_qml() {
        let expected: [(TypeRole, f32, u16, u16); 15] = [
            (TypeRole::DisplayLarge, 52.0, 500, 100),
            (TypeRole::DisplayMedium, 42.0, 500, 100),
            (TypeRole::DisplaySmall, 32.0, 500, 60),
            (TypeRole::HeadlineLarge, 30.0, 500, 40),
            (TypeRole::HeadlineMedium, 26.0, 500, 30),
            (TypeRole::HeadlineSmall, 22.0, 500, 20),
            (TypeRole::TitleLarge, 19.0, 500, 0),
            (TypeRole::TitleMedium, 16.0, 560, 0),
            (TypeRole::TitleSmall, 14.0, 560, 0),
            (TypeRole::BodyLarge, 15.0, 420, 0),
            (TypeRole::BodyMedium, 13.0, 420, 0),
            (TypeRole::BodySmall, 12.0, 420, 0),
            (TypeRole::LabelLarge, 13.0, 560, 0),
            (TypeRole::LabelMedium, 12.0, 560, 0),
            (TypeRole::LabelSmall, 11.0, 560, 0),
        ];
        assert_eq!(TypeRole::ALL.len(), expected.len());
        for (role, px, weight, rounded) in expected {
            assert_eq!(role.authored_px(), px, "{} px", role.name());
            assert_eq!(role.weight(), weight, "{} weight", role.name());
            assert_eq!(role.rounded(), rounded, "{} rounded", role.name());
            assert_eq!(TypeRole::from_name(role.name()), Some(role));
        }
        assert_eq!(TypeRole::from_name("nope"), None);
        assert_eq!(TypeRole::from_name_or_default("nope"), TypeRole::BodyMedium);
    }

    #[test]
    fn role_size_applies_lucid_font_scale_and_rounding() {
        assert_eq!(role_size(TypeRole::BodyLarge, 1.0), 15.0);
        assert_eq!(role_size(TypeRole::BodyMedium, 1.0), 13.0);
        assert_eq!(role_size(TypeRole::BodyLarge, 0.9), 14.0);

        let live = 1.05_f32 * 0.9 * 0.85;
        assert_eq!(role_size(TypeRole::BodyLarge, live), 12.0);
        assert_eq!(role_size(TypeRole::BodyMedium, live), 10.0);
        assert_eq!(role_size(TypeRole::LabelLarge, live), 10.0);
        assert_eq!(role_size(TypeRole::BodyLarge, f32::NAN), 14.0);
    }

    #[test]
    fn google_sans_alias_resolves_to_the_brand_family() {

        assert_eq!(resolve_sans_family("", true), "Allo Variable");
        assert_eq!(resolve_sans_family("Google Sans", true), "Allo Variable");
        assert_eq!(resolve_sans_family("google sans", true), "Allo Variable");
        assert_eq!(resolve_sans_family("Default", true), "Allo Variable");

        assert_eq!(resolve_sans_family("Google Sans", false), "Google Sans");
        assert_eq!(resolve_sans_family("", false), "Google Sans");

        assert_eq!(resolve_sans_family("Allo Variable", true), "Allo Variable");
        assert_eq!(resolve_sans_family("  Inter ", true), "Inter");
        assert_eq!(resolve_sans_family("Figtree", true), "Figtree");
        assert!(is_flex_family("Allo Variable", true));
        assert!(is_flex_family("allo variable", true));
        assert!(!is_flex_family("Allo Variable", false));
        assert!(!is_flex_family("Figtree", true));
    }

    #[test]
    fn non_flex_weights_quantize_like_ltext() {

        assert_eq!(qt_weight(420), 400);
        assert_eq!(qt_weight(469), 400);
        assert_eq!(qt_weight(470), 500);
        assert_eq!(qt_weight(500), 500);
        assert_eq!(qt_weight(539), 500);
        assert_eq!(qt_weight(540), 600);
        assert_eq!(qt_weight(560), 600);
        assert_eq!(qt_weight(649), 600);
        assert_eq!(qt_weight(650), 700);
        assert_eq!(qt_weight(900), 700);
        assert_eq!(effective_weight(560, false), 600);
        assert_eq!(effective_weight(450, false), 400);
    }

    #[test]
    fn flex_weights_snap_to_25_and_opsz_to_the_ladder() {

        assert_eq!(flex_weight(420), 425);
        assert_eq!(flex_weight(500), 500);
        assert_eq!(flex_weight(560), 550);
        assert_eq!(flex_weight(0), 1);
        assert_eq!(effective_weight(560, true), 550);

        assert_eq!(snap_opsz(6.0), 9.0);
        assert_eq!(snap_opsz(11.0), 9.0);
        assert_eq!(snap_opsz(12.0), 13.0);
        assert_eq!(snap_opsz(30.0), 28.0);
        assert_eq!(snap_opsz(52.0), 48.0);
        assert_eq!(snap_opsz(500.0), 96.0);
        assert_eq!(
            flex_axes(52.0, 500, 100),
            FlexAxes {
                wght: 500,
                opsz: 48.0,
                rond: 100.0
            }
        );
        assert_eq!(
            flex_axes(13.0, 560, 0),
            FlexAxes {
                wght: 550,
                opsz: 13.0,
                rond: 0.0
            }
        );
    }

    #[test]
    fn letter_spacing_matches_ltext_roles_and_authored_fallback() {
        assert_eq!(TypeRole::LabelLarge.letter_spacing_px(), 0.2);
        assert_eq!(TypeRole::LabelMedium.letter_spacing_px(), 0.2);
        assert_eq!(TypeRole::LabelSmall.letter_spacing_px(), 0.2);
        assert_eq!(TypeRole::DisplayLarge.letter_spacing_px(), -0.4);
        assert_eq!(TypeRole::DisplaySmall.letter_spacing_px(), -0.4);
        assert_eq!(TypeRole::BodyMedium.letter_spacing_px(), 0.0);
        assert_eq!(TypeRole::TitleMedium.letter_spacing_px(), 0.0);
        assert_eq!(TypeRole::HeadlineLarge.letter_spacing_px(), 0.0);

        assert_eq!(letter_spacing_px_for_authored(11.0, 560), 0.2);
        assert_eq!(letter_spacing_px_for_authored(13.0, 560), 0.2);
        assert_eq!(letter_spacing_px_for_authored(13.0, 420), 0.0);
        assert_eq!(letter_spacing_px_for_authored(14.0, 560), 0.0);
        assert_eq!(letter_spacing_px_for_authored(32.0, 500), -0.4);
        assert_eq!(letter_spacing_px_for_authored(30.0, 500), 0.0);
    }

    #[test]
    fn live_scale_tracking_and_role_sizes() {

        let type_scale: f32 = 1.05 * 0.9 * 0.85;
        assert!((type_scale - 0.80325).abs() < 1e-6, "{type_scale}");

        let label_em = tracking_em(false, 560, 9.0, type_scale);
        assert!((label_em - 0.2 / 9.0).abs() < 1e-6, "{label_em}");
        let display_em = tracking_em(false, 500, 42.0, type_scale);
        assert!((display_em - (-0.4 / 42.0)).abs() < 1e-6, "{display_em}");

        assert_eq!(tracking_em(false, 420, 10.0, type_scale), 0.0);
        assert_eq!(tracking_em(true, 560, 9.0, type_scale), 0.0);
    }

    #[test]
    fn family_candidates_strip_style_words() {
        assert_eq!(family_candidates(""), Vec::<String>::new());
        assert_eq!(family_candidates("Allo Variable"), vec!["Allo Variable"]);
        assert_eq!(
            family_candidates("Geist Mono Medium"),
            vec!["Geist Mono Medium", "Geist Mono"]
        );
        assert_eq!(
            family_candidates("Geist Mono Medium Italic"),
            vec![
                "Geist Mono Medium Italic",
                "Geist Mono Medium",
                "Geist Mono"
            ]
        );
        assert_eq!(family_candidates("Google Sans"), vec!["Google Sans"]);
    }
}
