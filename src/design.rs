// SPDX-License-Identifier: Apache-2.0
//! Shared Material 3 Expressive design tokens and motion helpers.

use crate::motion::{self, MotionRole, MotionScheme, Spring};
use crate::theme::{Rgb, ThemePalette};

/// Shape scale in logical pixels (§4.1).
pub const SHAPE_NONE: f32 = 0.0;
/// Extra-small corner radius in logical pixels.
pub const SHAPE_XS: f32 = 4.0;
/// Small corner radius in logical pixels.
pub const SHAPE_S: f32 = 8.0;
/// Medium corner radius in logical pixels.
pub const SHAPE_M: f32 = 12.0;
/// Large corner radius in logical pixels.
pub const SHAPE_L: f32 = 16.0;
/// Large-increased corner radius in logical pixels.
pub const SHAPE_L_INC: f32 = 20.0;
/// Extra-large corner radius in logical pixels.
pub const SHAPE_XL: f32 = 28.0;
/// Extra-large-increased corner radius in logical pixels.
pub const SHAPE_XL_INC: f32 = 32.0;
/// Extra-extra-large corner radius in logical pixels.
pub const SHAPE_XXL: f32 = 48.0;

/// State-layer opacities (§2.4 `StateLayerTokens`).
pub const STATE_HOVER: f32 = 0.15;
/// Opacity of a focused state layer.
pub const STATE_FOCUS: f32 = 0.14;
/// Opacity of a pressed state layer.
pub const STATE_PRESSED: f32 = 0.18;
/// Opacity of a dragged state layer.
pub const STATE_DRAGGED: f32 = 0.20;
/// Opacity of a disabled state layer.
pub const STATE_DISABLED: f32 = 0.38;

/// Bwliss uses the Expressive scheme for all component motion (§5.1).
pub const SCHEME: MotionScheme = MotionScheme::Expressive;

/// A spatial spring at rest on `value`.
pub fn spatial(value: f32, role: MotionRole) -> Spring {
    Spring::spatial(value, SCHEME, role)
}

/// A critically damped effects spring at rest on `value`.
pub fn effects(value: f32, role: MotionRole) -> Spring {
    Spring::effects(value, SCHEME, role)
}

/// Returns whether the user requested reduced motion.
pub fn reduced_motion_requested() -> bool {
    motion::reduced_motion_requested()
}

/// Interpolates between two values by `t`.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Interpolates between two RGB colors.
pub fn lerp_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let channel = |from: u8, to: u8| {
        let value = f32::from(from) + (f32::from(to) - f32::from(from)) * t;
        value.round().clamp(0.0, 255.0) as u8
    };
    [
        channel(a[0], b[0]),
        channel(a[1], b[1]),
        channel(a[2], b[2]),
    ]
}

/// Interpolates all `ThemePalette` roles for matugen colour transitions.
pub fn lerp_theme(from: &ThemePalette, to: &ThemePalette, t: f32) -> ThemePalette {
    macro_rules! role {
        ($field:ident) => {
            lerp_rgb(from.$field, to.$field, t)
        };
    }
    ThemePalette {
        source_color: role!(source_color),
        primary: role!(primary),
        on_primary: role!(on_primary),
        primary_container: role!(primary_container),
        on_primary_container: role!(on_primary_container),
        inverse_primary: role!(inverse_primary),
        secondary: role!(secondary),
        on_secondary: role!(on_secondary),
        secondary_container: role!(secondary_container),
        on_secondary_container: role!(on_secondary_container),
        tertiary: role!(tertiary),
        on_tertiary: role!(on_tertiary),
        tertiary_container: role!(tertiary_container),
        on_tertiary_container: role!(on_tertiary_container),
        error: role!(error),
        on_error: role!(on_error),
        error_container: role!(error_container),
        on_error_container: role!(on_error_container),
        surface: role!(surface),
        on_surface: role!(on_surface),
        surface_variant: role!(surface_variant),
        on_surface_variant: role!(on_surface_variant),
        surface_dim: role!(surface_dim),
        surface_bright: role!(surface_bright),
        surface_tint: role!(surface_tint),
        surface_container_lowest: role!(surface_container_lowest),
        surface_container_low: role!(surface_container_low),
        surface_container: role!(surface_container),
        surface_container_high: role!(surface_container_high),
        surface_container_highest: role!(surface_container_highest),
        outline: role!(outline),
        outline_variant: role!(outline_variant),
        inverse_surface: role!(inverse_surface),
        inverse_on_surface: role!(inverse_on_surface),
        shadow: role!(shadow),
        scrim: role!(scrim),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_and_state_tokens_match_m3_scale() {
        assert_eq!(
            [
                SHAPE_NONE,
                SHAPE_XS,
                SHAPE_S,
                SHAPE_M,
                SHAPE_L,
                SHAPE_L_INC,
                SHAPE_XL,
                SHAPE_XL_INC,
                SHAPE_XXL
            ],
            [0.0, 4.0, 8.0, 12.0, 16.0, 20.0, 28.0, 32.0, 48.0]
        );
        assert_eq!(STATE_HOVER, 0.15);
        assert_eq!(STATE_FOCUS, 0.14);
        assert_eq!(STATE_PRESSED, 0.18);
        assert_eq!(STATE_DRAGGED, 0.20);
        assert_eq!(STATE_DISABLED, 0.38);
    }

    #[test]
    fn palette_interpolation_hits_both_endpoints() {
        let dark = ThemePalette::default();
        let light = ThemePalette::default().overlay(&serde_json::json!({
            "primary": "#102030",
            "surface": "#f0e0d0",
        }));
        assert_eq!(lerp_theme(&dark, &light, 0.0), dark);
        assert_eq!(lerp_theme(&dark, &light, 1.0), light);
        let mid = lerp_theme(&dark, &light, 0.5);
        for channel in 0..3 {
            let a = f32::from(dark.primary[channel]);
            let b = f32::from(light.primary[channel]);
            let expected = ((a + b) * 0.5).round() as u8;
            assert!((i16::from(mid.primary[channel]) - i16::from(expected)).abs() <= 1);
        }
    }

    #[test]
    fn motion_helpers_use_expressive_roles() {
        let spring = spatial(0.0, MotionRole::FastSpatial);
        assert_eq!(
            spring.spec(),
            motion::spec(MotionScheme::Expressive, MotionRole::FastSpatial)
        );
        let fade = effects(0.0, MotionRole::FastEffects);
        assert_eq!(
            fade.spec(),
            motion::spec(MotionScheme::Expressive, MotionRole::FastEffects)
        );
    }
}
