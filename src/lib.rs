//! Copland — Kit's rendering and effects library.
//!
//! Copland is the replacement for the scenefx layer that the C mango fork used.
//! It owns the effect model (rounded corners, borders, shadows, blur and dim),
//! the CPU masks used for hit-testing and tests, and the GPU shader sources.
//! The compositor links the `rlib`; external consumers can load
//! `libcopland.so` through the C ABI in [`ffi`].
//!
//! # Features
//!
//! - `default` = `["compositor"]`: native compositor integration (Smithay,
//!   vendored Vulkan renderer, and the [`vulkan`] module).
//! - `compositor`: Smithay/Vulkan producer dependencies only. Requires
//!   default features or can be selected explicitly.
//! - `client`: additive safe loader ([`loader::Library`]); only pulls in
//!   `libloading` and does not enable Smithay.
//!
//! Native Bwliss/client consumers must depend on Copland with default features
//! disabled so no compositor or renderer crates are linked:
//!
//! ```toml
//! copland = { path = "../path/to/kit/crates/copland", default-features = false, features = ["client"] }
//! ```
//!
//! # Client shared-library loader
//!
//! Enable the `client` feature to use [`loader::Library`], a safe wrapper
//! around the C ABI (`libloading` is only pulled in for that feature):
//!
//! ```ignore
//! use copland::loader::Library;
//! use copland::CornerRadius;
//!
//! let lib = Library::load("/absolute/path/to/libcopland.so")?;
//! assert_eq!(lib.abi_version(), 1);
//! let fitted = lib.fit_radii(CornerRadius::uniform(40.0), 100.0, 50.0)?;
//! ```
//!
//! The loader requires an explicit absolute path, validates ABI revision `1`
//! once at load time, keeps the dynamic object alive, and never falls back to
//! another library or scans system paths.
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
#[cfg(feature = "client")]
pub mod loader;
pub mod mask;
pub mod sdf;
pub mod shaders;
pub mod style;
#[cfg(feature = "compositor")]
pub mod vulkan;

#[cfg(feature = "client")]
pub use loader::{Error as LoaderError, Library};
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
