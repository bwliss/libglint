// SPDX-License-Identifier: Apache-2.0
//! Headless snapshot/event tool for Glint surfaces.
//!
//! Renders a polished Material 3 Expressive showcase to PNG after replaying a
//! scripted sequence of pointer, keyboard and animation ticks. Layout is solved
//! from explicit constraints and reflows/reflows sections across canvas sizes.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use glint::a11y::Role;
use glint::design::spatial;
use glint::harness::Harness;
use glint::icons::{IconAsset, IconCache, IconVariant};
use glint::input::{HitTarget, Key, Modifiers, PointerButton, UiEvent, UiInput};
use glint::layout::{
    centered_icon_y, centered_text_y, column, estimate_text_width, row, space_between_column,
    wrap_row, Constraints, Insets,
};
use glint::motion::{MotionRole, Spring};
use glint::render::{FontFamily, Rect, Scene, TextAnchor};
use glint::shapes::MaterialShape;
use glint::theme::ThemePalette;
use glint::typography::TypeRole;
use glint::widgets::{self, ButtonVariant, ControlState, Elevation};

use glint::render::IconRenderStats;

const DEFAULT_W: u32 = 960;
const DEFAULT_H: u32 = 640;
const DEFAULT_TYPE_SCALE: f32 = 0.95;

#[derive(Clone, Debug)]
struct DemoLayout {
    stacked: bool,
    compact: bool,
    header: Rect,
    title: Rect,
    badge: Rect,
    left_card: Rect,
    right_card: Rect,
    bottom_bar: Rect,
    stage: Rect,
    icon_row: Rect,
    switch_row: Rect,
    switch_rect: Rect,
    slider_label: Rect,
    slider_rect: Rect,
    chips_label: Rect,
    chip_1: Rect,
    chip_2: Rect,
    callout: Option<Rect>,
    button_continue: Rect,
    button_details: Rect,
    button_skip: Rect,
    tile_wifi: Rect,
    tile_sound: Rect,
    tile_files: Rect,
    type_scale: f32,
}

fn line_height(role: TypeRole, type_scale: f32) -> f32 {
    role.authored_px() * type_scale * 1.32
}

fn role_size(role: TypeRole, type_scale: f32) -> f32 {
    role.authored_px() * type_scale
}

impl DemoLayout {
    fn compute(width: f32, height: f32, type_scale: f32) -> Self {
        let type_scale = if type_scale.is_finite() {
            type_scale.clamp(0.75, 1.35)
        } else {
            DEFAULT_TYPE_SCALE
        };
        let sf = type_scale / DEFAULT_TYPE_SCALE;
        let margin = (width * 0.042).clamp(20.0, 48.0);
        let top = (height * 0.045).clamp(16.0, 36.0);
        let content_w = (width - margin * 2.0).max(0.0);
        let content_h = (height - top * 2.0).max(0.0);

        let header_h = (62.0 * sf).clamp(54.0, 78.0);
        let header = Rect::new(margin, top, content_w, header_h);
        let badge_h = (34.0 * sf).clamp(32.0, 42.0);
        let badge_w = (206.0 * sf).min(content_w * 0.36);
        let badge = Rect::new(
            header.right() - badge_w,
            header.cy() - badge_h * 0.5,
            badge_w,
            badge_h,
        );
        let title = Rect::new(
            header.x,
            header.y,
            (header.w - badge_w - 16.0).max(0.0),
            header_h,
        );

        let gap = (16.0 * sf).clamp(12.0, 22.0);
        let bottom_h = (82.0 * sf).clamp(68.0, 98.0).min(content_h * 0.24);
        let bottom_bar = Rect::new(margin, top + content_h - bottom_h, content_w, bottom_h);
        let main_y = header.bottom() + gap;
        let main_h = (bottom_bar.y - gap - main_y).max(0.0);
        let main_area = Rect::new(margin, main_y, content_w, main_h);

        let min_left = 360.0 * sf;
        let min_right = 292.0 * sf;
        let constraints = Constraints::new(content_w, content_w, main_h, main_h);
        let (cols, stacked) = if constraints.fits_two_columns(min_left, min_right, gap) {
            let (cols, _) =
                glint::layout::responsive_columns(main_area, 0.57, min_left, min_right, gap);
            (cols, false)
        } else {
            // Single-column reflow: hero card above controls card.
            let left_h = (main_h * 0.46).max(120.0);
            let right_h = (main_h - left_h - gap).max(120.0);
            let rows = column(main_area, &[left_h, right_h], gap);
            (rows, true)
        };
        let (left_card, right_card) = if stacked {
            (cols[0], cols[1])
        } else {
            (cols[0], cols[1])
        };
        let compact = main_h < 380.0 * sf || stacked && main_h < 520.0 * sf;

        let card_inset = if compact { 18.0 * sf } else { 24.0 * sf };
        let left_inner = Insets::all(card_inset).inset(left_card);
        let right_inner = Insets::all(card_inset).inset(right_card);

        // Left hero card: title block, expanding stage, icon footer.
        let title_lh = line_height(TypeRole::TitleLarge, type_scale);
        let subtitle_lh = line_height(TypeRole::BodyMedium, type_scale);
        let icon_size = (26.0 * sf).clamp(20.0, 32.0);
        let icon_row_h = icon_size.max(line_height(TypeRole::LabelMedium, type_scale));
        let icon_row = Rect::new(
            left_inner.x,
            left_inner.bottom() - icon_row_h,
            left_inner.w,
            icon_row_h,
        );
        let stage_top = left_inner.y + title_lh + 4.0 * sf + subtitle_lh + (22.0 * sf);
        let stage_bottom = icon_row.y - (12.0 * sf);
        let stage = Rect::new(
            left_inner.x,
            stage_top,
            left_inner.w,
            (stage_bottom - stage_top).max(76.0 * sf),
        );

        // Right controls card: intrinsic chip widths and flexible vertical
        // distribution with a callout that drops out in compact layouts.
        let chip_h = (36.0 * sf).clamp(32.0, 44.0);
        let label_size = role_size(TypeRole::LabelLarge, type_scale);
        let chip_icon_size = label_size * 1.25;
        let chip_width = |label: &str| {
            let text_w = estimate_text_width(label, label_size);
            (14.0 * sf + chip_icon_size + 8.0 * sf + text_w + 16.0 * sf + 10.0 * sf)
                .min(right_inner.w)
        };
        let chip_widths = [chip_width("Connected"), chip_width("Battery 82%")];
        let chip_gap = 10.0 * sf;
        let chips_wrap = chip_widths[0] + chip_widths[1] + chip_gap > right_inner.w;
        let chips_row_h = if chips_wrap {
            chip_h * 2.0 + 8.0 * sf
        } else {
            chip_h
        };
        let chips_section_h =
            line_height(TypeRole::LabelMedium, type_scale) + 6.0 * sf + chips_row_h;

        let switch_h = (line_height(TypeRole::TitleSmall, type_scale)
            + 3.0 * sf
            + line_height(TypeRole::BodySmall, type_scale))
        .max(30.0 * sf);
        let slider_section_h =
            line_height(TypeRole::LabelLarge, type_scale) + 4.0 * sf + (46.0 * sf);
        let callout_h = (64.0 * sf).clamp(56.0, 78.0);
        let right_title_h = line_height(TypeRole::TitleLarge, type_scale);

        let mut heights = vec![right_title_h, switch_h, slider_section_h, chips_section_h];
        let base_total: f32 = heights.iter().sum();
        let min_gaps = 4.0 * sf * (heights.len().saturating_sub(1) as f32);
        let show_callout =
            !compact && base_total + callout_h + min_gaps + 12.0 * sf <= right_inner.h;
        if show_callout {
            heights.push(callout_h);
        }
        let controls = space_between_column(right_inner, &heights, 74.0 * sf);
        let switch_row = controls[1];
        let slider_section = controls[2];
        let chips_section = controls[3];
        let callout = show_callout.then(|| controls[4]);

        let switch_w = (52.0 * sf).clamp(48.0, 60.0);
        let switch_rect = Rect::new(
            switch_row.right() - switch_w,
            switch_row.y + (switch_h - 30.0 * sf).max(0.0) * 0.5,
            switch_w,
            (30.0 * sf).clamp(28.0, 36.0),
        );
        let slider_label = Rect::new(
            slider_section.x,
            slider_section.y,
            slider_section.w,
            line_height(TypeRole::LabelLarge, type_scale),
        );
        let slider_rect = Rect::new(
            slider_section.x,
            slider_section.y + line_height(TypeRole::LabelLarge, type_scale) + 4.0 * sf,
            slider_section.w,
            (46.0 * sf).clamp(42.0, 52.0),
        );
        let chips_label = Rect::new(
            chips_section.x,
            chips_section.y,
            chips_section.w,
            line_height(TypeRole::LabelMedium, type_scale),
        );
        let chip_rows = wrap_row(
            Rect::new(
                chips_section.x,
                chips_label.bottom() + 6.0 * sf,
                chips_section.w,
                chips_row_h + chip_h,
            ),
            &chip_widths,
            chip_gap,
            chip_h,
            8.0 * sf,
        );
        let chip_1 = chip_rows[0];
        let chip_2 = chip_rows[1];

        // Bottom action/status bar: actions left, labelled icon tiles right.
        let bar_inset = Insets::symmetric(20.0 * sf, 12.0 * sf).inset(bottom_bar);
        let button_h = ((46.0 * sf).clamp(40.0, 52.0)).min(bar_inset.h);
        let button_y = bar_inset.y + (bar_inset.h - button_h) * 0.5;
        let btn_w = |label: &str, min_w: f32| {
            (estimate_text_width(label, label_size) + 44.0 * sf).max(min_w * sf)
        };
        let continue_w = btn_w("Continue", 120.0);
        let details_w = btn_w("Details", 100.0);
        let skip_w = btn_w("Skip", 72.0);
        let button_continue = Rect::new(bar_inset.x, button_y, continue_w, button_h);
        let button_details = Rect::new(
            button_continue.right() + 10.0 * sf,
            button_y,
            details_w,
            button_h,
        );
        let button_skip = Rect::new(
            button_details.right() + 10.0 * sf,
            button_y,
            skip_w,
            button_h,
        );
        let tile_w = (68.0 * sf).clamp(62.0, 80.0);
        let tile_gap = 8.0 * sf;
        let tiles_w = tile_w * 3.0 + tile_gap * 2.0;
        let tiles_x = (bar_inset.right() - tiles_w).max(button_skip.right() + 12.0);
        let tiles = row(
            Rect::new(
                tiles_x,
                bar_inset.y,
                tiles_w.min(bar_inset.right() - tiles_x),
                bar_inset.h,
            ),
            &[tile_w; 3],
            tile_gap,
        );

        Self {
            stacked,
            compact,
            header,
            title,
            badge,
            left_card,
            right_card,
            bottom_bar,
            stage,
            icon_row,
            switch_row,
            switch_rect,
            slider_label,
            slider_rect,
            chips_label,
            chip_1,
            chip_2,
            callout,
            button_continue,
            button_details,
            button_skip,
            tile_wifi: tiles[0],
            tile_sound: tiles[1],
            tile_files: tiles[2],
            type_scale,
        }
    }
}

struct Demo {
    toggle: bool,
    toggle_progress: f32,
    toggle_spring: Spring,
    slider: f32,
    icon_cache: IconCache,
}

impl Demo {
    fn new() -> Self {
        Self {
            toggle: true,
            toggle_progress: 1.0,
            toggle_spring: spatial(1.0, MotionRole::DefaultSpatial),
            slider: 0.62,
            icon_cache: IconCache::new(vec!["hicolor".into(), "Adwaita".into()]),
        }
    }

    fn apply(&mut self, events: &[UiEvent]) {
        for event in events {
            match event {
                UiEvent::Clicked(id) => match id.as_str() {
                    "switch" | "chip-connected" => {
                        self.toggle = !self.toggle;
                        self.toggle_spring
                            .retarget(if self.toggle { 1.0 } else { 0.0 });
                    }
                    _ => {}
                },
                UiEvent::ValueChanged { id, value } if id == "volume" => self.slider = *value,
                _ => {}
            }
        }
    }

    fn advance(&mut self, dt_ms: f32) {
        self.toggle_progress = self.toggle_spring.step(dt_ms / 1000.0);
    }

    fn draw(
        &mut self,
        layout: &DemoLayout,
        interaction: &glint::input::InteractionState,
        theme: &ThemePalette,
        type_scale: f32,
    ) -> Scene {
        let on_surface = theme.on_surface;
        let on_surface_variant = theme.on_surface_variant;
        let stage_bg = theme.surface_container_lowest;
        let outline = theme.outline_variant;
        let sf = type_scale / DEFAULT_TYPE_SCALE;
        let mut scene = Scene::new(widgets::rgba(theme.surface_dim, 1.0));

        // Header.
        let title_size = 36.0 * type_scale;
        scene.text(
            layout.title.x,
            centered_text_y(layout.title.y + 19.0 * sf, title_size),
            "Glint",
            title_size,
            620,
            widgets::rgba(on_surface, 1.0),
            FontFamily::Display,
        );
        let subtitle_size = 14.0 * type_scale;
        scene.text(
            layout.title.x,
            centered_text_y(layout.title.y + 48.0 * sf, subtitle_size),
            "Material 3 Expressive controls · native wgpu/Vulkan",
            subtitle_size,
            420,
            widgets::rgba(on_surface_variant, 1.0),
            FontFamily::Sans,
        );
        widgets::chip(
            &mut scene,
            layout.badge,
            "Expressive",
            Some("auto_awesome"),
            true,
            theme,
            state_for(interaction, "badge"),
            type_scale,
        );

        // Left hero card (Medium elevation) with a shape-morph stage.
        widgets::card_with_elevation(&mut scene, layout.left_card, theme, Elevation::Medium);
        let card_inset = if layout.compact { 18.0 * sf } else { 24.0 * sf };
        let left_inner = Insets::all(card_inset).inset(layout.left_card);
        scene.text(
            left_inner.x,
            left_inner.y,
            "Motion playground",
            role_size(TypeRole::TitleLarge, type_scale),
            TypeRole::TitleLarge.weight(),
            widgets::rgba(on_surface, 1.0),
            FontFamily::Sans,
        );
        scene.text(
            left_inner.x,
            left_inner.y + line_height(TypeRole::TitleLarge, type_scale) + 4.0 * sf,
            "Shape morph driven by an Expressive spring",
            role_size(TypeRole::BodyMedium, type_scale),
            TypeRole::BodyMedium.weight(),
            widgets::rgba(on_surface_variant, 1.0),
            FontFamily::Sans,
        );

        scene.round_rect(
            layout.stage.x,
            layout.stage.y,
            layout.stage.w,
            layout.stage.h,
            24.0 * sf,
            widgets::rgba(stage_bg, 1.0),
        );
        scene.outlined_round_rect(
            layout.stage.x,
            layout.stage.y,
            layout.stage.w,
            layout.stage.h,
            24.0 * sf,
            1.0,
            widgets::rgba(stage_bg, 0.0),
            widgets::rgba(outline, 0.55),
        );

        let caption_size = role_size(TypeRole::LabelMedium, type_scale);
        let caption_zone =
            (36.0 * sf).max(line_height(TypeRole::LabelMedium, type_scale) + 10.0 * sf);
        let usable_h = (layout.stage.h - caption_zone).max(24.0);
        let shape_size = (usable_h * 0.78).clamp(40.0, 232.0 * sf);
        let center_x = layout.stage.cx();
        let center_y = layout.stage.y + usable_h * 0.5;
        let p = self.toggle_progress.clamp(0.0, 1.0);
        scene.circle(
            center_x,
            center_y,
            shape_size * 0.68,
            widgets::rgba(theme.surface_container_high, 0.9),
        );
        scene.circle(
            center_x,
            center_y,
            shape_size * 0.54,
            widgets::rgba(theme.surface_container_highest, 0.7),
        );
        scene.shape_morph(
            center_x - shape_size * 0.5,
            center_y - shape_size * 0.5,
            shape_size,
            shape_size,
            MaterialShape::Cookie9Sided,
            MaterialShape::Sunny,
            p,
            widgets::rgba(theme.primary, 1.0),
        );
        let accent = (shape_size * 0.12).clamp(12.0, 26.0);
        let accent_size = accent;
        scene.shape_morph(
            layout.stage.right() - 28.0 * sf - accent_size,
            layout.stage.y + 22.0 * sf,
            accent_size,
            accent_size,
            MaterialShape::Circle,
            MaterialShape::Diamond,
            p,
            widgets::rgba(theme.tertiary, 0.95),
        );
        scene.text_anchored(
            center_x,
            centered_text_y(layout.stage.bottom() - caption_zone * 0.5, caption_size),
            if self.toggle {
                "Cookie 9 → Sunny"
            } else {
                "Sunny → Cookie 9"
            },
            caption_size,
            TypeRole::LabelMedium.weight(),
            widgets::rgba(on_surface_variant, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );

        // Theme icon footer grouped in one row.
        let icon_size = (26.0 * sf).clamp(20.0, 32.0);
        let icon_center_y = layout.icon_row.cy();
        if let Some(asset) = self.icon_cache.load("folder", 64) {
            scene.image(
                layout.icon_row.x,
                icon_center_y - icon_size * 0.5,
                icon_size,
                icon_size,
                asset,
                1.0,
            );
        } else {
            scene.text(
                layout.icon_row.x,
                centered_icon_y(icon_center_y, icon_size),
                "folder",
                icon_size,
                500,
                widgets::rgba(theme.primary, 1.0),
                FontFamily::Icons,
            );
        }
        let icon_label_size = role_size(TypeRole::LabelMedium, type_scale);
        scene.text(
            layout.icon_row.x + icon_size + 10.0 * sf,
            centered_text_y(icon_center_y, icon_label_size),
            "Theme icon · 28 px",
            icon_label_size,
            TypeRole::LabelMedium.weight(),
            widgets::rgba(on_surface_variant, 1.0),
            FontFamily::Sans,
        );

        // Right controls card (Low elevation).
        widgets::card_with_elevation(&mut scene, layout.right_card, theme, Elevation::Low);
        let right_inner = Insets::all(card_inset).inset(layout.right_card);
        scene.text(
            right_inner.x,
            right_inner.y,
            "Quick controls",
            role_size(TypeRole::TitleLarge, type_scale),
            TypeRole::TitleLarge.weight(),
            widgets::rgba(on_surface, 1.0),
            FontFamily::Sans,
        );

        // Switch row.
        scene.text(
            layout.switch_row.x,
            layout.switch_row.y,
            "Lively motion",
            role_size(TypeRole::TitleSmall, type_scale),
            TypeRole::TitleSmall.weight(),
            widgets::rgba(on_surface, 1.0),
            FontFamily::Sans,
        );
        scene.text(
            layout.switch_row.x,
            layout.switch_row.y + line_height(TypeRole::TitleSmall, type_scale) + 3.0 * sf,
            "Spring-animated shapes & controls",
            role_size(TypeRole::BodySmall, type_scale),
            TypeRole::BodySmall.weight(),
            widgets::rgba(on_surface_variant, 1.0),
            FontFamily::Sans,
        );
        widgets::switch(
            &mut scene,
            layout.switch_rect,
            self.toggle,
            self.toggle_progress,
            theme,
            state_for(interaction, "switch"),
        );
        scene.rect(
            right_inner.x,
            layout.switch_row.cy() + 36.0 * sf,
            right_inner.w,
            1.0,
            widgets::rgba(outline, 0.42),
        );

        // Expressive slider row with value readout.
        scene.text(
            layout.slider_label.x,
            layout.slider_label.y,
            "Volume",
            role_size(TypeRole::LabelLarge, type_scale),
            TypeRole::LabelLarge.weight(),
            widgets::rgba(on_surface, 1.0),
            FontFamily::Sans,
        );
        scene.text_anchored(
            layout.slider_label.right(),
            layout.slider_label.y,
            format!("{:.0}%", self.slider * 100.0),
            role_size(TypeRole::LabelLarge, type_scale),
            TypeRole::LabelLarge.weight(),
            widgets::rgba(theme.primary, 1.0),
            FontFamily::Sans,
            TextAnchor::End,
        );
        widgets::slider(
            &mut scene,
            layout.slider_rect,
            self.slider,
            theme,
            state_for(interaction, "volume"),
        );
        scene.rect(
            right_inner.x,
            layout.slider_rect.cy() + 38.0 * sf,
            right_inner.w,
            1.0,
            widgets::rgba(outline, 0.42),
        );

        // Chips section.
        scene.text(
            layout.chips_label.x,
            layout.chips_label.y,
            "Status",
            role_size(TypeRole::LabelMedium, type_scale),
            TypeRole::LabelMedium.weight(),
            widgets::rgba(on_surface_variant, 1.0),
            FontFamily::Sans,
        );
        widgets::chip(
            &mut scene,
            layout.chip_1,
            "Connected",
            Some("wifi"),
            self.toggle,
            theme,
            state_for(interaction, "chip-connected"),
            type_scale,
        );
        widgets::chip(
            &mut scene,
            layout.chip_2,
            "Battery 82%",
            Some("battery_full"),
            false,
            theme,
            state_for(interaction, "chip-battery"),
            type_scale,
        );

        if let Some(callout) = layout.callout {
            scene.round_rect(
                callout.x,
                callout.y,
                callout.w,
                callout.h,
                16.0 * sf,
                widgets::rgba(theme.secondary_container, 1.0),
            );
            let icon = (24.0 * sf).clamp(20.0, 28.0);
            scene.text(
                callout.x + 14.0 * sf,
                centered_icon_y(callout.cy(), icon),
                "palette",
                icon,
                500,
                widgets::rgba(theme.on_secondary_container, 1.0),
                FontFamily::Icons,
            );
            scene
                .icon_variant(IconVariant::Sharp)
                .icon_fill(1.0)
                .icon_grad(100.0)
                .icon_opsz(32.0);
            let text_x = callout.x + 14.0 * sf + icon + 10.0 * sf;
            scene.text(
                text_x,
                callout.y + 12.0 * sf,
                "Tonal surfaces & state layers",
                role_size(TypeRole::LabelLarge, type_scale),
                TypeRole::LabelLarge.weight(),
                widgets::rgba(theme.on_secondary_container, 1.0),
                FontFamily::Sans,
            );
            scene.text(
                text_x,
                callout.y + 12.0 * sf + line_height(TypeRole::LabelLarge, type_scale) + 2.0 * sf,
                "Accessible contrast at every elevation",
                role_size(TypeRole::BodySmall, type_scale),
                TypeRole::BodySmall.weight(),
                widgets::rgba(theme.on_secondary_container, 0.82),
                FontFamily::Sans,
            );
        }

        // Bottom action/status bar (High elevation).
        widgets::card_with_elevation(&mut scene, layout.bottom_bar, theme, Elevation::High);
        widgets::button(
            &mut scene,
            layout.button_continue,
            "Continue",
            theme,
            ButtonVariant::Filled,
            state_for(interaction, "continue"),
            type_scale,
        );
        widgets::button(
            &mut scene,
            layout.button_details,
            "Details",
            theme,
            ButtonVariant::Tonal,
            state_for(interaction, "details"),
            type_scale,
        );
        widgets::button(
            &mut scene,
            layout.button_skip,
            "Skip",
            theme,
            ButtonVariant::Text,
            state_for(interaction, "skip"),
            type_scale,
        );

        let folder_asset = self.icon_cache.load("folder", 64);
        self.draw_icon_tile(
            &mut scene,
            layout.tile_wifi,
            "wifi",
            None,
            "Wi-Fi",
            theme,
            state_for(interaction, "tile-wifi"),
            type_scale,
            IconVariant::Outlined,
        );
        self.draw_icon_tile(
            &mut scene,
            layout.tile_sound,
            "volume_up",
            None,
            "Sound",
            theme,
            state_for(interaction, "tile-sound"),
            type_scale,
            IconVariant::Sharp,
        );
        self.draw_icon_tile(
            &mut scene,
            layout.tile_files,
            "folder",
            folder_asset,
            "Files",
            theme,
            state_for(interaction, "tile-files"),
            type_scale,
            IconVariant::Rounded,
        );

        scene
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_icon_tile(
        &self,
        scene: &mut Scene,
        tile: Rect,
        symbol: &str,
        asset: Option<Arc<IconAsset>>,
        label: &str,
        theme: &ThemePalette,
        state: ControlState,
        type_scale: f32,
        variant: IconVariant,
    ) {
        let sf = type_scale / DEFAULT_TYPE_SCALE;
        let background = if state.pressed {
            theme.surface_container_highest
        } else if state.hovered {
            theme.surface_container
        } else {
            theme.surface_container_high
        };
        scene.round_rect(
            tile.x,
            tile.y,
            tile.w,
            tile.h,
            16.0 * sf,
            widgets::rgba(background, 1.0),
        );
        if state.focused {
            scene.outlined_round_rect(
                tile.x,
                tile.y,
                tile.w,
                tile.h,
                16.0 * sf,
                2.0,
                widgets::rgba(background, 0.0),
                widgets::rgba(theme.primary, 0.9),
            );
        }
        let icon_size = (22.0 * sf).clamp(18.0, 28.0);
        let label_size = role_size(TypeRole::LabelSmall, type_scale);
        let label_h = line_height(TypeRole::LabelSmall, type_scale);
        let block_h = icon_size + 4.0 * sf + label_h;
        let block_top = tile.y + (tile.h - block_h) * 0.5;
        let icon_center_y = block_top + icon_size * 0.5;
        if let Some(asset) = asset {
            scene.image(
                tile.cx() - icon_size * 0.5,
                icon_center_y - icon_size * 0.5,
                icon_size,
                icon_size,
                asset,
                1.0,
            );
        } else {
            scene.text_anchored(
                tile.cx(),
                centered_icon_y(icon_center_y, icon_size),
                symbol,
                icon_size,
                500,
                widgets::rgba(theme.on_surface, 1.0),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            scene.icon_variant(variant);
        }
        scene.text_anchored(
            tile.cx(),
            centered_text_y(block_top + icon_size + 4.0 * sf + label_h * 0.5, label_size),
            label,
            label_size,
            TypeRole::LabelSmall.weight(),
            widgets::rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    fn register(&self, harness: &mut Harness, layout: &DemoLayout) {
        harness
            .interaction
            .values
            .insert("volume".to_owned(), self.slider);
        harness
            .interaction
            .register(HitTarget::new("continue", layout.button_continue).label("Continue"));
        harness
            .interaction
            .register(HitTarget::new("details", layout.button_details).label("Details"));
        harness
            .interaction
            .register(HitTarget::new("skip", layout.button_skip).label("Skip"));
        harness.interaction.register(
            HitTarget::new("switch", layout.switch_rect)
                .role(Role::Switch)
                .label("Lively motion"),
        );
        harness.interaction.register(
            HitTarget::new("volume", layout.slider_rect)
                .role(Role::Slider)
                .label("Volume"),
        );
        harness.interaction.register(
            HitTarget::new("chip-connected", layout.chip_1)
                .role(Role::Checkbox)
                .label("Connected"),
        );
        harness.interaction.register(
            HitTarget::new("chip-battery", layout.chip_2)
                .role(Role::Button)
                .label("Battery 82%"),
        );
        harness
            .interaction
            .register(HitTarget::new("tile-wifi", layout.tile_wifi).label("Wi-Fi"));
        harness
            .interaction
            .register(HitTarget::new("tile-sound", layout.tile_sound).label("Sound"));
        harness
            .interaction
            .register(HitTarget::new("tile-files", layout.tile_files).label("Files"));
    }
}

fn state_for(interaction: &glint::input::InteractionState, id: &str) -> ControlState {
    let target = interaction.target(id);
    ControlState {
        hovered: interaction.hovered.as_deref() == Some(id),
        pressed: interaction.pressed.as_deref() == Some(id),
        focused: interaction.focused.as_deref() == Some(id) && interaction.focus_visible,
        disabled: target.is_some_and(|t| !t.enabled),
    }
}

struct Args {
    out: PathBuf,
    width: u32,
    height: u32,
    type_scale: f32,
    events: Vec<String>,
    dump_a11y: bool,
    bench_icons: Option<usize>,
}

fn parse_args() -> Result<Args, String> {
    let mut out = None;
    let mut width = DEFAULT_W;
    let mut height = DEFAULT_H;
    let mut type_scale = DEFAULT_TYPE_SCALE;
    let mut events = Vec::new();
    let mut dump_a11y = false;
    let mut bench_icons = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("usage: glint-render --out FILE [--width N] [--height N] [--type-scale F] [--events \"move:100,200;down:100,200;up:100,200;tick:200\"] [--dump-a11y] [--bench-icons N]");
                std::process::exit(0);
            }
            "--out" => out = Some(PathBuf::from(args.next().ok_or("--out needs a path")?)),
            "--width" => {
                width = args
                    .next()
                    .ok_or("--width needs a number")?
                    .parse()
                    .map_err(|_| "invalid width")?
            }
            "--height" => {
                height = args
                    .next()
                    .ok_or("--height needs a number")?
                    .parse()
                    .map_err(|_| "invalid height")?
            }
            "--type-scale" => {
                type_scale = args
                    .next()
                    .ok_or("--type-scale needs a number")?
                    .parse()
                    .map_err(|_| "invalid type scale")?
            }
            "--events" => events.push(args.next().ok_or("--events needs a script")?),
            "--dump-a11y" => dump_a11y = true,
            "--bench-icons" => {
                let count = args
                    .next()
                    .ok_or("--bench-icons needs a repeat count")?
                    .parse::<usize>()
                    .map_err(|_| "invalid --bench-icons count")?;
                bench_icons = Some(count.max(1));
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(Args {
        out: out.ok_or("missing --out FILE")?,
        width,
        height,
        type_scale,
        events,
        dump_a11y,
        bench_icons,
    })
}

fn parse_script(script: &str) -> Result<Vec<UiInput>, String> {
    let mut out = Vec::new();
    for raw in script.split(';') {
        let item = raw.trim();
        if item.is_empty() {
            continue;
        }
        let (name, value) = item.split_once(':').unwrap_or((item, ""));
        let input = match name {
            "move" | "down" | "up" | "rightdown" | "rightup" => {
                let mut parts = value.split(',').map(|v| {
                    v.trim()
                        .parse::<f32>()
                        .map_err(|_| format!("bad coordinate in `{item}`"))
                });
                let x = parts
                    .next()
                    .ok_or_else(|| format!("missing x in `{item}`"))??;
                let y = parts
                    .next()
                    .ok_or_else(|| format!("missing y in `{item}`"))??;
                match name {
                    "move" => UiInput::PointerMove { x, y },
                    "down" => UiInput::PointerDown {
                        x,
                        y,
                        button: PointerButton::Primary,
                    },
                    "up" => UiInput::PointerUp {
                        x,
                        y,
                        button: PointerButton::Primary,
                    },
                    "rightdown" => UiInput::PointerDown {
                        x,
                        y,
                        button: PointerButton::Secondary,
                    },
                    _ => UiInput::PointerUp {
                        x,
                        y,
                        button: PointerButton::Secondary,
                    },
                }
            }
            "scroll" => {
                let parts: Vec<f32> = value
                    .split(',')
                    .map(|v| {
                        v.trim()
                            .parse::<f32>()
                            .map_err(|_| format!("bad scroll in `{item}`"))
                    })
                    .collect::<Result<_, _>>()?;
                if parts.len() != 4 {
                    return Err(format!("scroll needs x,y,dx,dy in `{item}`"));
                }
                UiInput::Scroll {
                    x: parts[0],
                    y: parts[1],
                    delta_x: parts[2],
                    delta_y: parts[3],
                }
            }
            "key" => {
                let mut modifiers = Modifiers::default();
                let mut key = value.trim();
                loop {
                    if let Some(rest) = key.strip_prefix("shift+") {
                        modifiers.shift = true;
                        key = rest;
                    } else if let Some(rest) = key.strip_prefix("ctrl+") {
                        modifiers.ctrl = true;
                        key = rest;
                    } else {
                        break;
                    }
                }
                let key = match key.to_ascii_lowercase().as_str() {
                    "tab" => Key::Tab,
                    "enter" => Key::Enter,
                    "space" => Key::Space,
                    "escape" | "esc" => Key::Escape,
                    "backspace" => Key::Backspace,
                    "left" => Key::ArrowLeft,
                    "right" => Key::ArrowRight,
                    "up" => Key::ArrowUp,
                    "down" => Key::ArrowDown,
                    "home" => Key::Home,
                    "end" => Key::End,
                    other => return Err(format!("unknown key `{other}` in `{item}`")),
                };
                UiInput::Key { key, modifiers }
            }
            "text" => {
                let ch = value
                    .chars()
                    .next()
                    .ok_or_else(|| format!("empty text in `{item}`"))?;
                UiInput::Text(ch)
            }
            "tick" => {
                let dt_ms = value
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| format!("bad tick in `{item}`"))?;
                UiInput::Tick { dt_ms }
            }
            other => return Err(format!("unknown event `{other}`")),
        };
        out.push(input);
    }
    Ok(out)
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let layout = DemoLayout::compute(args.width as f32, args.height as f32, args.type_scale);
    let mut demo = Demo::new();
    let mut harness = Harness::new(args.width, args.height);
    demo.register(&mut harness, &layout);
    for script in &args.events {
        for input in parse_script(script)? {
            let events = harness.handle(input).to_vec();
            demo.apply(&events);
            if let UiInput::Tick { dt_ms } = input {
                demo.advance(dt_ms);
            }
        }
    }
    let theme = ThemePalette::default();
    let interaction = harness.interaction.clone();
    let mut renderer = glint::render::Renderer::new_embedded().map_err(|e| e.to_string())?;
    let scene = demo.draw(&layout, &interaction, &theme, layout.type_scale);
    let image = if let Some(iterations) = args.bench_icons {
        let cold_start = std::time::Instant::now();
        let mut image = renderer
            .render_to_image(&scene, args.width, args.height)
            .map_err(|e| e.to_string())?;
        let cold_ms = cold_start.elapsed().as_secs_f64() * 1000.0;
        let cold_stats = renderer.icon_render_stats();

        renderer.reset_icon_render_stats();
        let warm_start = std::time::Instant::now();
        for _ in 0..iterations {
            image = renderer
                .render_to_image(&scene, args.width, args.height)
                .map_err(|e| e.to_string())?;
        }
        let warm_total_ms = warm_start.elapsed().as_secs_f64() * 1000.0;
        let warm_stats = renderer.icon_render_stats();

        println!(
            "icon cache cold:  {:.3} ms | {}",
            cold_ms,
            format_stats(cold_stats)
        );
        println!(
            "icon cache repeated x{}: total {:.3} ms, avg {:.3} ms | {}",
            iterations,
            warm_total_ms,
            warm_total_ms / iterations as f64,
            format_stats(warm_stats)
        );
        image
    } else {
        renderer
            .render_to_image(&scene, args.width, args.height)
            .map_err(|e| e.to_string())?
    };
    image.save_png(&args.out).map_err(|e| e.to_string())?;
    if args.dump_a11y {
        println!("{}", interaction.accessibility_tree().dump());
    }
    println!(
        "rendered {}x{} (type scale {:.2}) to {} ({} events, {} items, stacked={}, compact={})",
        args.width,
        args.height,
        layout.type_scale,
        args.out.display(),
        harness.events.len(),
        scene.rects.len() + scene.texts.len() + scene.shapes.len() + scene.images.len(),
        layout.stacked,
        layout.compact,
    );
    let _ = layout.header;
    Ok(())
}

fn format_stats(stats: IconRenderStats) -> String {
    format!(
        "requests={} hits={} misses={} rasterized={} evictions={} clears={} entries={}/{} hit_rate={:.1}%",
        stats.requests,
        stats.hits,
        stats.misses,
        stats.rasterized,
        stats.evictions,
        stats.clears,
        stats.cache_entries,
        stats.cache_capacity,
        stats.hit_rate() * 100.0,
    )
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            atomical::log_error!("glint-render: {err}");
            ExitCode::FAILURE
        }
    }
}
