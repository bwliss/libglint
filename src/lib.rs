//! Glint: Material 3 Expressive UI and graphics for Rust (wgpu + Vulkan).
//!
//! For typical apps and shell surfaces, start with `use glint::prelude::*;`.
//!
//! Module groups:
//! - rendering & layout: [`render`], [`layout`], [`shapes`], [`sdf`], [`mask`], [`effects`], [`shaders`]
//! - motion: [`motion`], [`motion_editors`], [`slide`]
//! - tokens & theme: [`design`], [`style`], [`theme`], [`typography`], [`icons`], [`backdrop`]
//! - widgets & controls: [`widgets`], [`controls`], [`checkbox`], [`sliders`], [`field`], [`text_input`], [`marquee`], [`loading`], [`bento`], [`auth_field`], [`auth_widgets`]
//! - overlays & menus: [`menu`], [`context_menu`], [`dropdown`], [`modal`], [`feedback`], [`navigation`], [`views`], [`titlebar`], [`scroll`], [`files_ui`]
//! - platform & tooling: [`a11y`], [`ffi`], [`harness`], [`input`], [`shared_vk`], [`thumbnails`], [`desktop_widgets`]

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
pub use widgets::{
    icon_button, icon_button_animated, icon_button_tinted, ButtonVariant, ControlState,
    IconButtonStyle, SwitchStyle,
};

pub mod prelude {
    pub use crate::checkbox::ExpressiveCheckbox;
    pub use crate::context_menu::{ContextMenu, ContextMenuEntry, ContextMenuItem};
    pub use crate::dropdown::{DropdownChevron, DropdownMenu};
    pub use crate::menu::{Menu, MenuEntry, MenuItem};
    pub use crate::motion::{
        active_style, set_active_style, AnimationStyle, MotionRole, Spring, SpringSpec,
    };
    pub use crate::render::{
        icon_vcenter, text_vcenter, BlurClip, FontFamily, Rect, Rgba, Scene, TextAnchor,
    };
    pub use crate::slide::{SlideAxis, SlideView};
    pub use crate::style::{BlurStyle, BorderStyle, CornerRadius, ShadowStyle, SurfaceStyle};
    pub use crate::theme::ThemePalette;
    pub use crate::widgets::{
        button, icon_button, icon_button_animated, icon_button_tinted, label_button,
        press_corner_radius, rgba, state_layer_color, switch_styled, ButtonVariant, CaretBlink,
        ControlState, Elevation, IconButtonStyle, RippleTween, ScrollbarMotion, SwitchStyle,
        TooltipTracker,
    };
}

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
