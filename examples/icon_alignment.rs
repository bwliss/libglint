// SPDX-License-Identifier: Apache-2.0
//! Side-by-side vertical alignment sheet for the three Material Symbols faces.
//!
//! Run with `cargo run --example icon_alignment -- icon-alignment.png`.

use glint::icons::IconVariant;
use glint::layout::{column, flex_row, Insets};
use glint::render::{
    hex, icon_vcenter, text_vcenter, FontFamily, Rect, Renderer, Scene, TextAnchor,
};
use glint::theme::ThemePalette;
use glint::typography::TypeRole;
use glint::widgets::{self, ControlState, Elevation};

const WIDTH: u32 = 1152;
const HEIGHT: u32 = 760;

fn draw_pill(
    scene: &mut Scene,
    rect: Rect,
    icon: &str,
    label: &str,
    variant: IconVariant,
    theme: &ThemePalette,
) {
    scene.round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        rect.h * 0.5,
        widgets::rgba(theme.secondary_container, 1.0),
    );
    let icon_size = 20.0;
    let label_size = TypeRole::LabelLarge.authored_px() * 0.95;
    let text_w = label.chars().count() as f32 * label_size * 0.56;
    let content_w = icon_size + 10.0 + text_w;
    let start_x = rect.cx() - content_w * 0.5;
    scene.text_icon(
        start_x + icon_size * 0.5,
        icon_vcenter(rect.cy(), icon_size),
        icon,
        icon_size,
        500,
        widgets::rgba(theme.on_secondary_container, 1.0),
        variant,
        0.0,
        TextAnchor::Center,
    );
    scene.text(
        start_x + icon_size + 10.0,
        text_vcenter(rect.cy(), label_size),
        label,
        label_size,
        TypeRole::LabelLarge.weight(),
        widgets::rgba(theme.on_secondary_container, 1.0),
        FontFamily::Sans,
    );
}

fn build_scene(theme: &ThemePalette) -> Scene {
    let mut scene = Scene::new(widgets::rgba(theme.surface_dim, 1.0));
    scene.text(
        48.0,
        34.0,
        "Material Symbols vertical alignment",
        30.0,
        600,
        widgets::rgba(theme.on_surface, 1.0),
        FontFamily::Display,
    );
    scene.text(
        48.0,
        78.0,
        "Outlined · Rounded · Sharp — em box top = TextItem.y; centre via icon_vcenter(center, size)",
        14.5,
        420,
        widgets::rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
    );

    let grid = Rect::new(48.0, 118.0, WIDTH as f32 - 96.0, 594.0);
    let columns = flex_row(grid, 3, 20.0);
    for (variant, card) in IconVariant::ALL.into_iter().zip(columns.iter()) {
        widgets::card_with_elevation(&mut scene, *card, theme, Elevation::Medium);
        let inner = Insets::all(22.0).inset(*card);
        scene.text(
            inner.x,
            inner.y,
            variant.family_name(),
            TypeRole::TitleLarge.authored_px() * 0.95,
            TypeRole::TitleLarge.weight(),
            widgets::rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
        );
        scene.text(
            inner.x,
            inner.y + 32.0,
            format!("{} · variable axes", variant.file_name()),
            TypeRole::BodySmall.authored_px() * 0.95,
            TypeRole::BodySmall.weight(),
            widgets::rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
        );

        // Row 1: icon-only tiles on a shared horizontal centre guide.
        let row1 = Rect::new(inner.x, inner.y + 78.0, inner.w, 96.0);
        scene.rect(
            row1.x,
            row1.cy() - 1.0,
            row1.w,
            2.0,
            widgets::rgba(theme.primary, 0.18),
        );
        let tiles = flex_row(Rect::new(row1.x, row1.y, row1.w, row1.h), 4, 10.0);
        for (tile, icon) in tiles.iter().zip(["save", "close", "check", "draw"]) {
            scene.round_rect(
                tile.x + 7.0,
                tile.y + 16.0,
                tile.w - 14.0,
                tile.h - 32.0,
                18.0,
                widgets::rgba(theme.surface_container_low, 1.0),
            );
            scene.outlined_round_rect(
                tile.x + 7.0,
                tile.y + 16.0,
                tile.w - 14.0,
                tile.h - 32.0,
                18.0,
                1.0,
                widgets::rgba(theme.surface_container_low, 0.0),
                widgets::rgba(theme.outline_variant, 0.5),
            );
            let size = 24.0;
            scene.text_icon(
                tile.cx(),
                icon_vcenter(row1.cy(), size),
                icon,
                size,
                500,
                widgets::rgba(theme.primary, 1.0),
                variant,
                0.0,
                TextAnchor::Center,
            );
        }

        // Row 2: mixed sizes each individually centred on its own guide.
        let row2 = Rect::new(inner.x, row1.bottom() + 26.0, inner.w, 78.0);
        let slots = flex_row(row2, 4, 8.0);
        for (slot, (icon, size)) in slots.iter().zip([
            ("folder", 18.0_f32),
            ("palette", 24.0),
            ("battery_full", 32.0),
            ("settings", 40.0),
        ]) {
            scene.rect(
                slot.x,
                slot.cy() - 0.5,
                slot.w,
                1.0,
                widgets::rgba(theme.outline_variant, 0.45),
            );
            scene.text_icon(
                slot.cx(),
                icon_vcenter(slot.cy(), size),
                icon,
                size,
                400,
                widgets::rgba(theme.on_surface, 1.0),
                variant,
                0.0,
                TextAnchor::Center,
            );
            scene.text_anchored(
                slot.cx(),
                slot.bottom() - 14.0,
                format!("{size:.0}"),
                TypeRole::LabelSmall.authored_px() * 0.95,
                TypeRole::LabelSmall.weight(),
                widgets::rgba(theme.on_surface_variant, 1.0),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }

        // Row 3: icon + text pills at two scales.
        let pill_rows = column(
            Rect::new(inner.x, row2.bottom() + 36.0, inner.w, 132.0),
            &[48.0, 54.0],
            14.0,
        );
        draw_pill(&mut scene, pill_rows[0], "save", "Save", variant, theme);
        let mut large = pill_rows[1];
        large.h = 54.0;
        draw_pill(
            &mut scene,
            large,
            "content_copy",
            "Copy image",
            variant,
            theme,
        );

        // Row 4: fill / weight / grade sample strip, each centred.
        let strip = Rect::new(inner.x, inner.bottom() - 44.0, inner.w, 36.0);
        scene.round_rect(
            strip.x,
            strip.y,
            strip.w,
            strip.h,
            18.0,
            widgets::rgba(theme.surface_container_low, 1.0),
        );
        let icons = flex_row(strip, 3, 0.0);
        let samples = [
            ("wifi", 0.0, 400, 0.0),
            ("wifi", 1.0, 500, 100.0),
            ("wifi", 0.0, 700, 200.0),
        ];
        for (slot, (icon, fill, weight, grad)) in icons.iter().zip(samples) {
            let size = 22.0;
            scene.text_icon(
                slot.cx(),
                icon_vcenter(slot.cy(), size),
                icon,
                size,
                weight,
                widgets::rgba(theme.primary, 1.0),
                variant,
                fill,
                TextAnchor::Center,
            );
            scene.texts.last_mut().unwrap().icon_grad = grad;
        }
    }

    scene.text(
        48.0,
        HEIGHT as f32 - 34.0,
        "All icons use the bundled variable fonts; text uses the 1.32em line-box convention via text_vcenter.",
        12.5,
        420,
        widgets::rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
    );
    let _ = hex;
    let _ = ControlState::default();
    scene
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "icon-alignment.png".into());
    let theme = ThemePalette::default();
    let scene = build_scene(&theme);
    let mut renderer = Renderer::new_embedded().expect("hardware Vulkan renderer");
    let image = renderer
        .render_to_image(&scene, WIDTH, HEIGHT)
        .expect("render alignment sheet");
    image.save_png(&out).expect("save PNG");
    println!("wrote {out} ({WIDTH}x{HEIGHT})");
}
