//! Rasterizes Lucid's Material Symbols into glyph atlas masks.
// SPDX-License-Identifier: LicenseRef-Unknown

use std::collections::HashMap;
use std::sync::OnceLock;

use resvg::{tiny_skia, usvg};

type Paths = HashMap<String, [String; 2]>;
static PATHS: OnceLock<Paths> = OnceLock::new();

pub(super) fn path(name: &str) -> Option<&'static [String; 2]> {
    PATHS.get_or_init(|| {
        serde_json::from_str(include_str!("../../assets/symbols/lucid-paths.json"))
            .expect("bundled Material Symbol paths must be valid")
    }).get(name)
}

pub(super) fn mask(path: &str, size: u32) -> Option<Vec<u8>> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="{path}"/></svg>"#,
    );
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let scale = size as f32 / 24.0;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Some(pixmap.data().chunks_exact(4).map(|rgba| rgba[3]).collect())
}
