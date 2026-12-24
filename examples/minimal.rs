// SPDX-License-Identifier: Apache-2.0
//! Minimal offscreen render: `cargo run --example minimal -- hello.png`.

use glint::render::{hex, FontFamily, Rect, Renderer, Scene};
use glint::theme::ThemePalette;
use glint::widgets::{self, ButtonVariant, ControlState};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "hello.png".into());
    let theme = ThemePalette::default();
    let mut scene = Scene::new(hex(0xFBF8FD, 1.0));
    scene.text(
        48.0,
        40.0,
        "Hello Glint",
        32.0,
        600,
        hex(0x1D1B20, 1.0),
        FontFamily::Display,
    );
    widgets::button(
        &mut scene,
        Rect::new(48.0, 112.0, 160.0, 48.0),
        "Continue",
        &theme,
        ButtonVariant::Filled,
        ControlState::default(),
        1.0,
    );
    let mut renderer = Renderer::new_embedded()?;
    let image = renderer.render_to_image(&scene, 720, 320)?;
    image.save_png(&out)?;
    println!("wrote {out}");
    Ok(())
}
