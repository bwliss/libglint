//! Glint — Material 3 Expressive UI and graphics for Rust (wgpu +.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod a11y;
pub mod auth_field;
pub mod auth_widgets;
pub mod backdrop;
pub mod bento;
pub mod checkbox;
pub mod context_menu;
pub mod controls;
pub mod design;
pub mod desktop_widgets;
pub mod dropdown;
pub mod effects;
pub mod feedback;
pub mod ffi;
pub mod field;
pub mod files_ui;
pub mod harness;
pub mod icons;
pub mod input;
pub mod layout;
#[cfg(feature = "client")]
pub mod loader;
pub mod loading;
pub mod marquee;
pub mod mask;
pub mod menu;
pub mod modal;
pub mod motion;
pub mod motion_editors;
pub mod navigation;
pub mod render;
pub mod scroll;
pub mod sdf;
pub mod shaders;
pub mod shapes;
pub mod shared_vk;
pub mod slide;
pub mod sliders;
pub mod style;
pub mod text_input;

pub mod theme;
pub mod thumbnails;
pub mod titlebar;
pub mod typography;
pub mod views;
#[cfg(feature = "compositor")]
pub mod vulkan;
pub mod widgets;

pub use atomical::logging;
pub use backdrop::ImageTone;
pub use context_menu::{
    ContextMenu, ContextMenuEntry, ContextMenuItem, ContextMenuKey, ContextMenuKeyOutcome,
    ContextMenuMetrics, DesktopContextMenu,
};
pub use dropdown::{DropdownChevron, DropdownMenu};
#[cfg(feature = "client")]
pub use loader::{Error as LoaderError, Library};
pub use mask::{Mask, ShadowMask};
pub use menu::{Menu, MenuEntry, MenuItem, MenuKey, MenuKeyOutcome, MenuMetrics};
pub use sdf::{border_coverage, rounded_rect_coverage, rounded_rect_sdf};
pub use slide::{SlideAxis, SlideView};
pub use style::{BlurStyle, BorderStyle, CornerRadius, ShadowStyle, SurfaceStyle};

pub const VERSION: u32 = (0 << 16) | (1 << 8) | 0;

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
