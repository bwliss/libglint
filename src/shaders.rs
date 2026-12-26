//! GPU shader sources for the Glint renderer.

pub const ROUNDING_ALPHA: &str = include_str!("shaders/rounding_alpha.frag");

pub const SHADOW: &str = include_str!("shaders/shadow.frag");

pub const BORDER: &str = include_str!("shaders/border.frag");

pub const BLUR_DOWN: &str = include_str!("shaders/blur_down.frag");

pub const BLUR_UP: &str = include_str!("shaders/blur_up.frag");

pub const TEXTURE_VERTEX: &str = include_str!("shaders/texture.vert");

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
