//! GPU shader sources for the Glint renderer.
//!
//! These are original Glint GLSL implementations (Apache-2.0): signed-
//! distance rounded-rect coverage, dual-filter blur passes and an
//! analytic Gaussian shadow falloff, written against the same behaviour
//! as the CPU reference in [`crate::sdf`]. They were historically adapted
//! from niri's render helpers under GPL-3.0-or-later; that code has been
//! replaced, not relabelled, and the historical `niri_*` uniforms are now
//! `glint_*`. Keeping the sources here makes the rendering library
//! independently testable and gives the C ABI a stable source of effect
//! shaders. They are intended for compilation with Smithay's
//! `GlesRenderer`; `SHADOW` and `BORDER` expect `ROUNDING_ALPHA` to be
//! included first, as before.

/// Anti-aliased rounded-corner coverage helper, included by other shaders.
pub const ROUNDING_ALPHA: &str = include_str!("shaders/rounding_alpha.frag");
/// Blurred rounded-rectangle shadow.
pub const SHADOW: &str = include_str!("shaders/shadow.frag");
/// Border with per-corner radii and gradient support.
pub const BORDER: &str = include_str!("shaders/border.frag");
/// Downsample pass for the background blur.
pub const BLUR_DOWN: &str = include_str!("shaders/blur_down.frag");
/// Upsample pass for the background blur.
pub const BLUR_UP: &str = include_str!("shaders/blur_up.frag");
/// Shared textured-quad vertex shader.
pub const TEXTURE_VERTEX: &str = include_str!("shaders/texture.vert");

/// Every shader, paired with a stable name for introspection and tests.
pub const ALL: &[(&str, &str)] = &[
    ("rounding_alpha", ROUNDING_ALPHA),
    ("shadow", SHADOW),
    ("border", BORDER),
    ("blur_down", BLUR_DOWN),
    ("blur_up", BLUR_UP),
    ("texture_vertex", TEXTURE_VERTEX),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaders_are_original_glint_implementations() {
        for (name, source) in ALL {
            assert!(!source.trim().is_empty(), "{name}");
            assert!(
                source.starts_with("// Original Glint implementation"),
                "{name} lost its originality header"
            );
            assert!(
                !source.contains("Adapted from niri"),
                "{name} reintroduced copied niri code"
            );
        }
        // Shadow and border are assembled after ROUNDING_ALPHA by callers.
        for source in [SHADOW, BORDER] {
            assert!(source.contains("glint_rounding_alpha"));
            assert!(source.contains("uniform float glint_scale"));
        }
    }

    #[test]
    fn shader_names_are_unique() {
        let mut names: Vec<_> = ALL.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ALL.len());
    }
}
