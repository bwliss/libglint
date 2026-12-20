# libglint

A very handy UI/Graphics Rust library utilizing a mix of wgpu and Vulkan.
Glint provides fast Material 3 Expressive drawing, typography, icons,
layout, themes, spec-aligned motion, focus/input/hit testing, accessibility
nodes and custom shape/image rendering, plus the shared effect-geometry C
ABI used by KitWM and Bwliss.

```sh
cargo test --lib
cargo build --release
cargo run --bin glint-render -- --out card.png
```

See [USAGE.md](USAGE.md) for rendering to images and Wayland surfaces,
driving interactions and animation states, the widget/layout APIs, and the
`libglint.so` C ABI.

## Features

- `client` (default): safe explicit loader for `libglint.so` and the shared
  effects-geometry path.
- `compositor`: optional Smithay/Vulkan compositor integration
  (`glint::vulkan`). Requires the pinned Smithay revision in `Cargo.toml`.

## Host windowing

The renderer is windowing-system agnostic: apps supply Wayland/X11 raw window
handles (for example SDL3 host windows), or use the headless offscreen path.
The `compositor` feature no longer depends on winit.

## Credits

Effect shaders and geometry in this repository are original Glint
implementations (Apache-2.0); they historically derive from Kit/Copland
work adapted from niri (GPL-3.0-or-later) and scenefx (MIT), which has
been replaced — see `NOTICE` for what remains third-party and GPL.
Material shape geometry is ported from AndroidX
`androidx.graphics.shapes` (Apache-2.0). Bundled fonts are under the SIL
Open Font License (see `assets/fonts/`). Material Symbols path data is
from Google Material Symbols (Apache-2.0; see `assets/symbols/NOTICE`).
