//! Copland — Kit's rendering and effects library.
//!
//! Copland is the replacement for the scenefx layer that the C mango fork used.
//! It owns the effect model (rounded corners, borders, shadows, blur and dim),
//! the CPU masks used for hit-testing and tests, and the GPU shader sources.
//! The compositor links the `rlib`; external consumers can load
//! `libcopland.so` through the C ABI in [`ffi`].
//!
//! The effect geometry follows the same rules as the C implementation:
//! per-corner radii fitted to the rectangle, a one-pixel anti-aliased edge by
//! default, and shadows expressed as a blurred rounded rectangle.
//!
//! Shader sources in [`shaders`] are adapted from niri's render helpers
//! (GPL-3.0-or-later) and scenefx's blur pipeline (MIT). See `NOTICE`.

#![deny(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]

pub mod ffi;
pub mod mask;
pub mod sdf;
pub mod shaders;
pub mod style;
pub mod vulkan;

pub use mask::{Mask, ShadowMask};
pub use sdf::{border_coverage, rounded_rect_coverage, rounded_rect_sdf};
pub use style::{BlurStyle, BorderStyle, CornerRadius, ShadowStyle, SurfaceStyle};

/// Crate version encoded as `major << 16 | minor << 8 | patch`.
pub const VERSION: u32 = (0 << 16) | (1 << 8) | 0;

/// Human-readable version.
pub const VERSION_STR: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_encoded() {
        assert_eq!(VERSION, 0x0001_00);
        assert_eq!(VERSION_STR, "0.1.0");
    }
}
