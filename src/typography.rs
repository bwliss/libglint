// SPDX-License-Identifier: Apache-2.0
//! Lucid typography parity: the `Theme.qml` type-role scale and the
//! `lucidui/LText.qml` shaping rules, as pure functions shared by the
//! renderer (bin crate) and `look` (this library crate).
//!
//! Source of truth, transcribed from the live Lucid shell:
//! - `Theme.qml` `typeRoles`: role -> [px at 1.0x, weight, rounded].
//! - `Theme.qml` `fontFamily`: `""` or `"Google Sans"` -> the bundled
//!   Google Sans Flex brand family; anything else is used verbatim.
//! - `Theme.qml` `axes()`: variable axes are only requested while the
//!   brand (Flex) family is active; `opsz` snaps to a ladder and
//!   `wght`/`ROND` snap to 25/10 steps.
//! - `LText.qml`: non-Flex weights quantize to Qt's named weights
//!   (>=650 Bold, >=540 DemiBold, >=470 Medium, else Normal);
//!   `label*` roles get +0.2 letter spacing, `display*` roles -0.4,
//!   everything else 0; `tabular` enables `tnum`.
//!
//! cosmic-text 0.18 can only apply the `wght` variation (shaping and
//! raster both read it from the attrs weight); `opsz`/`ROND` have no
//! attrs channel. [`flex_axes`] still reproduces Lucid's
//! `Theme.axes` values exactly for when a renderer gains those axes.

fn js_round(value: f32) -> f32 {
    if value.is_finite() {
        (value + 0.5).floor()
    } else {
        0.0
    }
}

/// The bundled brand family (`assets/fonts/GoogleSansFlex.ttf` in Lucid,
/// loaded by `Theme.qml`'s `flexLoader`).
pub const BRAND_FAMILY: &str = "Google Sans Flex";
/// The legacy shipped default name that aliases to [`BRAND_FAMILY`].
pub const LEGACY_GOOGLE_SANS: &str = "Google Sans";

/// M3 type roles exactly as authored in `Theme.qml`'s `typeRoles` table:
/// (name, px at 1.0x, weight, rounded).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypeRole {
    /// Largest display text style.
    DisplayLarge,
    /// Medium display text style.
    DisplayMedium,
    /// Small display text style.
    DisplaySmall,
    /// Largest headline text style.
    HeadlineLarge,
    /// Medium headline text style.
    HeadlineMedium,
    /// Small headline text style.
    HeadlineSmall,
    /// Largest title text style.
    TitleLarge,
    /// Medium title text style.
    TitleMedium,
    /// Small title text style.
    TitleSmall,
    /// Large body text style.
    BodyLarge,
    /// Default body text style.
    BodyMedium,
    /// Small body text style.
    BodySmall,
    /// Large label text style.
    LabelLarge,
    /// Medium label text style.
    LabelMedium,
    /// Small label text style.
    LabelSmall,
}

impl TypeRole {
    /// All supported type role values.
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

    /// `Theme.typeRoles[role]` lookup by the Lucid role name.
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

    /// `LText` falls back to `bodyMedium` for an unknown role.
    pub fn from_name_or_default(name: &str) -> Self {
        Self::from_name(name).unwrap_or(Self::BodyMedium)
    }

    /// Returns the stable name of this text role.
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

    /// Authored pixel size at a 1.0x type scale (`typeRoles[role][0]`).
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

    /// Role weight (`typeRoles[role][1]`), before Flex/Qt quantization.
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

    /// Flex `ROND` axis value (`typeRoles[role][2]`).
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

    /// `LText.qml` letter spacing in logical pixels: labels +0.2,
    /// display roles -0.4, everything else 0.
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

/// Lucid `Theme.fs(role)`: an authored role size through the effective type
/// scale (`fontScale * typeBaseline * uiScale`), rounded like QML's
/// `Math.round`. Scenes that do not thread a scale through use the 0.9
/// baseline so their text still matches a default Lucid shell.
pub fn role_size(role: TypeRole, type_scale: f32) -> f32 {
    let scale = if type_scale.is_finite() && type_scale > 0.0 {
        type_scale
    } else {
        0.9
    };
    js_round(role.authored_px() * scale)
}

/// Resolves a configured family name the way `Theme.qml` does:
/// `""` or `"Google Sans"` select the bundled brand family (falling back
/// to the literal `"Google Sans"` when the bundle did not load); any
/// other name is used verbatim, so a live `Allo Variable` preference
/// stays `Allo Variable`. Bwliss additionally treats its own `"Default"`
/// sentinel as the brand, matching the old renderer behaviour.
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

/// Whether `family` is the active bundled Flex brand family (Lucid's
/// `flexActive`): the Flex variable axes only apply then.
pub fn is_flex_family(family: &str, brand_loaded: bool) -> bool {
    brand_loaded && family.trim().eq_ignore_ascii_case(BRAND_FAMILY)
}

/// `LText.qml` weight quantization for non-Flex families: the role
/// weight becomes a Qt named weight (Bold at 650 and up, DemiBold at
/// 540 and up, Medium at 470 and up, else Normal). cosmic-text then
/// applies that weight as the font's `wght` variation, exactly as
/// Qt/fontconfig would pick the named instance of a variable font
/// such as Allo Variable.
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

/// `Theme.axes()` `wght` snapping for the Flex family: nearest
/// multiple of 25 (JS rounding), clamped to the axis range the
/// bundled file declares (1..1000).
pub fn flex_weight(weight: u16) -> u16 {
    let snapped = js_round(f32::from(weight) / 25.0) * 25.0;
    if snapped.is_finite() {
        (snapped.round() as i64).clamp(1, 1000) as u16
    } else {
        400
    }
}

/// The effective shaping weight for a family kind: Flex roles keep
/// their snapped exact weight, everything else quantizes like Qt.
pub fn effective_weight(weight: u16, flex: bool) -> u16 {
    if flex {
        flex_weight(weight)
    } else {
        qt_weight(weight)
    }
}

/// `Theme._opszStops`: the optical-size ladder Flex text snaps to.
pub const OPSZ_STOPS: [f32; 6] = [9.0, 13.0, 18.0, 28.0, 48.0, 96.0];

/// `Theme._snap(px)`: clamp to 6..144, then the nearest ladder stop
/// (ties keep the earlier stop, as the QML loop does).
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

/// The variable axes `Theme.axes(px, wght, rond)` requests for Flex
/// text. cosmic-text consumes only `wght` today (see module docs);
/// `opsz`/`rond` are the values Lucid would render with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlexAxes {
    /// Variable font weight axis.
    pub wght: u16,
    /// Variable font optical size axis in points.
    pub opsz: f32,
    /// Variable font roundness axis.
    pub rond: f32,
}

/// Returns variable font axes for the requested size, weight, and roundness.
pub fn flex_axes(px: f32, weight: u16, rounded: u16) -> FlexAxes {
    FlexAxes {
        wght: flex_weight(weight),
        opsz: snap_opsz(px),
        rond: js_round(f32::from(rounded) / 10.0) * 10.0,
    }
}

/// Letter spacing (logical px) for text whose authored size and weight
/// are known but whose Lucid role is not threaded through the scene:
/// display-sized text (>=32 authored px, the `displaySmall` floor)
/// tracks like a display role, and small emphasized text (<=13.5 px at
/// a label weight, the `labelLarge` ceiling) tracks like a label.
/// Titles (14-16px at 560) and body text (420) get Lucid's 0.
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

/// cosmic-text letter spacing is in em, so convert Lucid's logical-px
/// tracking by the rendered logical size. `type_scale` is Lucid's
/// `fontScale * typeBaseline * uiScale` (see `LookConfig::type_scale`),
/// used to recover the authored size the role rules were written in.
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

/// Family-name candidates for a configured name, exact first, then with
/// trailing style words stripped one at a time. Fontconfig accepts
/// values like `Geist Mono Medium` (family + style) and Lucid's
/// `envMonoFont` uses exactly that form; fontdb only knows family
/// names, so the renderer walks these candidates until one resolves.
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
        // Live prefs: 1.05 * 0.9 * 0.85 = 0.80325.
        let live = 1.05_f32 * 0.9 * 0.85;
        assert_eq!(role_size(TypeRole::BodyLarge, live), 12.0);
        assert_eq!(role_size(TypeRole::BodyMedium, live), 10.0);
        assert_eq!(role_size(TypeRole::LabelLarge, live), 10.0);
        assert_eq!(role_size(TypeRole::BodyLarge, f32::NAN), 14.0);
    }

    #[test]
    fn google_sans_alias_resolves_to_the_flex_brand() {
        // Theme.qml: fontFamily "" or "Google Sans" -> brandFamily.
        assert_eq!(resolve_sans_family("", true), "Google Sans Flex");
        assert_eq!(resolve_sans_family("Google Sans", true), "Google Sans Flex");
        assert_eq!(resolve_sans_family("google sans", true), "Google Sans Flex");
        assert_eq!(resolve_sans_family("Default", true), "Google Sans Flex");
        // Without the bundle, Lucid keeps the literal legacy name.
        assert_eq!(resolve_sans_family("Google Sans", false), "Google Sans");
        assert_eq!(resolve_sans_family("", false), "Google Sans");
        // Any other configured family is used verbatim (the live
        // Allo Variable preference must not be rewritten to the brand).
        assert_eq!(resolve_sans_family("Allo Variable", true), "Allo Variable");
        assert_eq!(resolve_sans_family("  Inter ", true), "Inter");
        assert_eq!(
            resolve_sans_family("Google Sans Flex", true),
            "Google Sans Flex"
        );
        assert!(is_flex_family("Google Sans Flex", true));
        assert!(is_flex_family("google sans flex", true));
        assert!(!is_flex_family("Google Sans Flex", false));
        assert!(!is_flex_family("Allo Variable", true));
    }

    #[test]
    fn non_flex_weights_quantize_like_ltext() {
        // LText.qml: >=650 Bold, >=540 DemiBold, >=470 Medium, else Normal.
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
        // Theme.axes(): round(wght/25)*25.
        assert_eq!(flex_weight(420), 425);
        assert_eq!(flex_weight(500), 500);
        assert_eq!(flex_weight(560), 550);
        assert_eq!(flex_weight(0), 1);
        assert_eq!(effective_weight(560, true), 550);
        // Theme._snap(): clamp 6..144, nearest stop, ties keep earlier.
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
        // Live Lucid prefs: fontScale 1.05, uiScale 0.85, barContent 0.95.
        let type_scale: f32 = 1.05 * 0.9 * 0.85;
        assert!((type_scale - 0.80325).abs() < 1e-6, "{type_scale}");

        // Label tracking converts from px to em at the rendered size.
        let label_em = tracking_em(false, 560, 9.0, type_scale);
        assert!((label_em - 0.2 / 9.0).abs() < 1e-6, "{label_em}");
        let display_em = tracking_em(false, 500, 42.0, type_scale);
        assert!((display_em - (-0.4 / 42.0)).abs() < 1e-6, "{display_em}");
        // Body text and icons are untracked, as in LText.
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
