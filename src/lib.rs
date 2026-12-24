//! Glint — Material 3 Expressive UI and graphics for Rust (wgpu + Vulkan).
//!
//! Glint owns the scene/renderer, Material 3 Expressive shapes and motion,
//! typography, icons, themes, widgets, layout, input/focus/hit-testing and
//! accessibility nodes, along with the shared effects-geometry C ABI used by
//! KitWM and Bwliss. Desktop apps link the `rlib`; external consumers can
//! load `libglint.so` through [`loader`] or the C ABI in [`ffi`].
//!
//! # Features
//!
//! - `default` = `["compositor"]`: native compositor integration (Smithay,
//!   vendored Vulkan renderer, and the `vulkan` module).
//! - `compositor`: Smithay/Vulkan producer dependencies only. Requires
//!   default features or can be selected explicitly.
//! - `client`: additive safe loader ([`loader::Library`]); only pulls in
//!   `libloading` and does not enable Smithay.
//!
//! Native Bwliss/client consumers must depend on Glint with default features
//! disabled so no compositor or renderer crates are linked:
//!
//! ```toml
//! glint = { path = "../path/to/kit/crates/glint", default-features = false, features = ["client"] }
//! ```
//!
//! # Client shared-library loader
//!
//! Enable the `client` feature to use [`loader::Library`], a safe wrapper
//! around the C ABI (`libloading` is only pulled in for that feature):
//!
//! ```ignore
//! use glint::loader::Library;
//! use glint::CornerRadius;
//!
//! let lib = Library::load("/absolute/path/to/libglint.so")?;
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
//! Shader sources in [`shaders`] are original Glint GLSL implementations
//! (Apache-2.0), written to match the CPU reference geometry in
//! [`sdf`]. See `NOTICE` for the remaining third-party components.

#![deny(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]

pub mod effects;
pub mod context_menu;
pub mod dropdown;
pub mod menu;
pub mod modal;
pub mod a11y;
pub mod auth_field;
pub mod views;
pub mod sliders;
pub mod navigation;
pub mod marquee;
pub mod field;
pub mod files_ui;
pub mod feedback;
pub mod controls;
pub mod backdrop;
pub mod checkbox;
pub mod ffi;
pub mod harness;
pub mod input;
pub mod layout;
pub mod loading;
#[cfg(feature = "client")]
pub mod loader;
pub mod design;
pub mod desktop_widgets;
pub mod icons;
pub mod mask;
pub mod motion;
pub mod render;
pub mod sdf;
pub mod scroll;
pub mod slide;
pub mod shapes;
pub mod shaders;
pub mod style;
/// Theme palettes and color contrast helpers.
pub mod theme;
pub mod text_input;
pub mod widgets;
pub mod typography;
pub mod titlebar;
#[cfg(feature = "compositor")]
pub mod vulkan;

#[cfg(feature = "client")]
pub use loader::{Error as LoaderError, Library};
pub use backdrop::ImageTone;
pub use mask::{Mask, ShadowMask};
pub use sdf::{border_coverage, rounded_rect_coverage, rounded_rect_sdf};
pub use context_menu::{
    ContextMenu, ContextMenuEntry, ContextMenuItem, ContextMenuKey, ContextMenuKeyOutcome,
    ContextMenuMetrics, DesktopContextMenu,
};
pub use dropdown::{DropdownChevron, DropdownMenu};
pub use menu::{Menu, MenuEntry, MenuItem, MenuKey, MenuKeyOutcome, MenuMetrics};
pub use slide::{SlideAxis, SlideView};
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
