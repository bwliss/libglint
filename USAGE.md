# Using Glint

Glint is a Rust UI and graphics library for fast Material 3 Expressive
interfaces on wgpu/Vulkan. It bundles the drawing primitives, typography,
icon and theme loaders, motion springs, shapes, widgets, layout helpers,
hit testing, focus handling and accessibility tree used by Bwliss. The same
crate builds as an rlib (embed it in your app) and as `libglint.so` with a
small C ABI for effect geometry.

## Add Glint to a project

```toml
[dependencies]
glint = { path = "../libglint", default-features = false, features = ["client"] }
```

- `client` (default) enables the safe `libglint.so` loader and shared
  effects-geometry path.
- `compositor` adds Smithay/Vulkan compositor integration (`glint::vulkan`).
  Desktop UI apps should leave it off.
- Minimum Rust version: 1.89.

Glint bundles Google Sans Flex, Google Sans Code, Fredoka and Figtree plus
the three official Google Material Symbols variable fonts (Outlined, Rounded
and Sharp) and their authoritative `.codepoints` metadata. System fonts and
freedesktop icons are additionally discovered at runtime. See
`assets/fonts/MaterialSymbols-ATTRIBUTION.md` for upstream commit, checksums
and Apache-2.0 attribution.

## Draw a surface

A `Scene` is a list of primitives drawn in painter order: rounded rects,
tessellated Material shapes and morphs, images, marks, then text.

```rust
use glint::render::{hex, FontFamily, Rect, Renderer, Scene, TextAnchor};
use glint::theme::ThemePalette;
use glint::widgets::{self, ButtonVariant, ControlState};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let theme = ThemePalette::default();
    let mut scene = Scene::new(hex(0xFBF8FD, 1.0));
    scene.text(48.0, 40.0, "Hello Glint", 32.0, 600, hex(0x1D1B20, 1.0), FontFamily::Display);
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
    image.save_png("hello.png")?;
    Ok(())
}
```

`Renderer::new_embedded()` fits radii in process and needs no installed
shared object. `Renderer::new()` keeps the Bwliss shell startup contract: it
loads an absolute `libglint.so` from `BWLISS_GLINT_LIBRARY` (default
`/usr/local/lib/libglint.so`) and verifies ABI revision 1.

Run the minimal example:

```sh
cargo run --example minimal -- hello.png
```

### Rendering to a Wayland surface

```rust
let surface = renderer.create_surface(display_handle, window_handle)?;
let mut target = renderer.create_target(surface, true, 1180, 800, 1.0)?;
renderer.render(&mut target, &scene)?;
```

Text, icons, shapes, clipping and backdrop blur work the same as in the
offscreen path. `set_font_family`, `set_mono_family` and `set_type_scale`
update shaping for all subsequent frames.

## Fonts, icons and themes

- Typography roles: `glint::typography::TypeRole` provides the 15 Material
  roles, authored sizes, weights, Flex axes and LText tracking. Scale with
  `look`-style `type_scale` or `font_size = authored_px * type_scale`.
- Fonts: bundled families are available immediately; configure the sans and
  mono faces with `Renderer::set_font_family` / `set_mono_family`.
- Icons: `glint::icons::IconCache` resolves freedesktop icons from themes
  (SVG and PNG) and returns cached `Arc<IconAsset>` values for
  `Scene::image` / `Scene::image_rounded`. Material Symbols glyphs such as
  `"wifi"`, `"volume_up"` and `"battery_full"` draw through
  `FontFamily::Icons` in `Scene::text`. Icons are rendered from the bundled
  variable TTFs via Skrifa outlines, using the authoritative name → codepoint
  table and all four variable axes. The inspected Google font ranges and
  defaults (identical for Outlined, Rounded and Sharp) are `FILL` 0–1
  (default 0), `GRAD` -50–200 (default 0), `opsz` 20–48 (default 24),
  `wght` 100–700 (default 400); all inputs are clamped. Existing `Scene::text`
  callsites default to `IconVariant::Rounded`, FILL from `symbol_filled`,
  GRAD 0, automatic `opsz` from the rendered pixel size (rounded up and
  clamped 20–48) and `wght` from the text item weight.
  `glint::icons::IconVariant::{Outlined, Rounded, Sharp}` selects a face;
  `IconAxes { fill, grad, opsz, weight }` and `Scene::icon_variant`,
  `Scene::icon_fill`, `Scene::icon_grad`, `Scene::icon_opsz`,
  `Scene::icon_weight`, `Scene::icon_axes`, `Scene::text_icon` and
  `Scene::text_icon_axes` expose explicit selection while
  `TextItem::symbol_filled` remains supported as the boolean fill shortcut.
  `opsz: None` and `weight: None` preserve automatic/existing behavior.
```rust
use glint::icons::{IconAxes, IconVariant};
use glint::render::{hex, FontFamily, Scene, TextAnchor};

scene.text_icon_axes(
    24.0, 24.0, "wifi", 24.0, 500, hex(0xffffff, 1.0),
    IconVariant::Sharp,
    IconAxes { fill: 1.0, grad: 100.0, opsz: Some(32.0), weight: Some(650) },
    TextAnchor::Start,
);
// Existing callsites stay valid and use the rounded face + default axes:
// (y is the top of the icon em box; see the placement convention below.)
scene.text(24.0, icon_vcenter(72.0, 24.0), "folder", 24.0, 500, hex(0xffffff, 1.0), FontFamily::Icons);
```

  **Vertical placement convention:** text families use `TextItem.y` as the
  top of the text line box (`text_vcenter(center, size)`), while
  `FontFamily::Icons` follows the em-box convention: `TextItem.y` is the top
  of the square em box and the Material Symbols glyph is centred inside that
  em (all three bundled fonts have UPEM 960, ascender +1056, descender -96;
  their midpoint is 480 = UPEM/2, and nearly every icon's outline is centred
  there). Centre icons with `glint::render::icon_vcenter(center, size)` or
  `glint::layout::centered_icon_y(center, size)` (= `center - size / 2`),
  including when `size` already includes font/UI scale. Do not pass the text
  line-box top to an Icons item. `Scene::mirrored_y` mirrors icon boxes using
  `size` and text line boxes using the 1.32 line height. `glint-render` and
  the built-in widgets follow this convention, and
  `examples/icon_alignment.rs` renders a side-by-side alignment sheet for
  all three faces.

  Glyph masks are cached in a bounded LRU (`ICON_CACHE_CAPACITY = 512`)
  keyed by codepoint, face, effective FILL/GRAD/opsz/wght bits and pixel size.
  `Renderer::icon_render_stats()` reports requests, hits, misses,
  rasterizations, evictions, cache clears, current entries/capacity and hit
  rate; `Renderer::reset_icon_render_stats()` clears counters while keeping
  the cache warm.
- Themes: `ThemePalette` carries the Material color roles and loads/merges
  matugen role files (`ThemePalette::load`, `overlay`, `from_roles` style
  overlays). `glint::design` exposes shape radii, state-layer opacities,
  Expressive/Standard spring specs and `lerp_theme`.

## Content-aware backdrop dimming and large wallpapers

`glint::backdrop::ImageTone::from_asset(&asset)` samples an image's
premultiplied pixels (at most ~4096 samples) for perceived luminance and
chroma. `ImageTone::dim_alpha()` returns a content-aware scrim alpha
(`0.62..=0.90`) that dims bright or vivid art more than dark art, and
`ImageTone::dim_color(surface_rgb)` returns that scrim as an `Rgba` colour.
The media dialog backdrop and the lock-screen wallpaper scrim share this
rule.

For full-resolution wallpaper/backdrop files, `glint::icons::decode_backdrop_asset(bytes, max_dim)`
accepts larger inputs than the icon decoder (up to 8192 px per side, 40 MP
source pixels and 64 MiB encoded, output clamped to `8..=2048` px). Use it
for wallpapers that need a bounded blurred backdrop rather than the
512 px icon cap.

## Motion, shapes and custom drawing

```rust
use glint::design::spatial;
use glint::motion::MotionRole;
use glint::shapes::MaterialShape;

let mut spring = spatial(0.0, MotionRole::DefaultSpatial);
spring.retarget(1.0);

// Each frame (dt in seconds) for lively spec-aligned motion:
let progress = spring.step(dt);

// Custom drawing beyond the widgets:
scene.shape_morph(
    100.0, 100.0, 120.0, 120.0,
    MaterialShape::Cookie9Sided,
    MaterialShape::Sunny,
    progress,
    [0.82, 0.74, 0.91, 1.0],
);
```

- `glint::motion::Spring` implements spatial and effects springs; use
  `design::spatial` / `design::effects` for the Expressive scheme and
  `MotionRole::{Fast,Default,Slow}{Spatial,Effects}`.
- `glint::shapes` includes all 35 Material shapes, cubic geometry, and
  feature-matched morphs. `Scene::shape`, `shape_morph`,
  `shape_morph_rotated` and `shape_outline` render through tessellation with
  4× MSAA when available.
- `Scene::round_rect`, `round_rect_radii`, `outlined_round_rect`, `circle`,
  `text`, `text_anchored`, `paragraph`, `image`, `blur_foreground`, `clip`
  and `append_transformed` cover custom interfaces without locking you into
  a widget kit.
- `glint::layout` provides `Insets`, `column`, `row`, `flex_row`,
  `flex_column`, `grid` and `align_rect` helpers.
- `glint::layout::Constraints`, `estimate_text_width`,
  `responsive_columns`, `space_between_column` and `wrap_row` support
  intrinsic sizing, responsive reflow and equal vertical distribution.
- `glint::widgets` offers optional Material 3 Expressive building blocks:
  `button`, `icon_button`, `chip`, `card_with_elevation`, `card`, `switch`
  and `slider`. The slider is a thick rounded track split around a tall
  vertical rounded handle with a clear gap, end-stop dot, hover/press swell,
  disabled opacity and keyboard focus ring. `Elevation::{Flat,Low,Medium,High}`
  combine tonal surface roles with layered soft shadows via `widgets::shadow`.

## Slide views (pagers)

`glint::SlideView` (also re-exported as `glint::widgets::SlideView`) is a
built-in horizontal or vertical paged view. It owns the target page, the
continuous painted position, the transition tween and pointer drag state, so
pagers do not have to reimplement page math and easing.

```rust
use glint::render::Rect;
use glint::{SlideAxis, SlideView};

// Horizontal pages (media dialog, galleries), or vertical pages/sheets.
let mut slides = SlideView::horizontal(3).with_duration(0.32);
let viewport = Rect::new(40.0, 40.0, 360.0, 240.0);

// Programmatic navigation; reduced motion snaps instead of animating.
slides.reduced_motion = reduced_motion;
slides.set_page(1);
slides.next();
slides.previous();

// Pointer paging along the slide axis: start, follow, release.
slides.begin_drag_at(x, y, viewport);
let moved = slides.update_drag_at(x, y);
if released {
    slides.end_drag(48.0); // px threshold; returns true when page changed
}

// Per frame: returns true while a transition is active, including the
// frame it settles. Keep repainting while true (or while is_animating()).
if slides.advance(dt) {
    // request repaint
}

// Paint visible pages into a clipped scene. The callback receives the page
// index and its offset rect (shifted along the slide axis).
let content = slides.paint(viewport, |page, page_rect, scene| {
    // paint page into `scene` using `page_rect.x` / `page_rect.y`
});

// For layered/custom rendering, ask for offsets directly:
let offset = slides.offset(1, viewport.w); // horizontal stride
let rect = slides.page_rect(1, viewport);  // handles both axes
let visible = slides.visible_range();      // current floor/ceil pages
```

For a vertical sheet, use `SlideView::vertical(2)` where page 0 is closed and
page 1 is open (or `SlideView::with_axis(count, SlideAxis::Vertical)`), and
use `position()` / `offset(1, viewport.h)` to drive any custom cover/wipe
painting. Set `duration` from the app's motion scale and `reduced_motion`
from the user's preference; `seek(position)` jumps to a continuous position
without animation, and `set_page_count(count)` clamps and snaps when a
dynamic list changes length.

## Input, focus, hit testing and accessibility

`glint::input::InteractionState` owns registered `HitTarget`s and dispatches
`UiInput` values (`PointerMove`, `PointerDown`, `PointerUp`, `Scroll`, `Key`,
`Text`, `Tick`), returning semantic `UiEvent`s.

```rust
use glint::a11y::Role;
use glint::input::{HitTarget, InteractionState, PointerButton, UiInput};
use glint::render::Rect;

let mut input = InteractionState::new();
input.register(
    HitTarget::new("save", Rect::new(20.0, 20.0, 120.0, 44.0))
        .role(Role::Button)
        .label("Save changes"),
);
let events = input.handle(UiInput::PointerMove { x: 40.0, y: 40.0 });
let events = input.handle(UiInput::PointerDown {
    x: 40.0, y: 40.0, button: PointerButton::Primary,
});
let events = input.handle(UiInput::PointerUp {
    x: 40.0, y: 40.0, button: PointerButton::Primary,
});
assert!(events.iter().any(|e| matches!(e, glint::input::UiEvent::Clicked(_))));
```

- Hit testing prefers higher `z`, then later registration; disabled targets
  are skipped.
- `Tab` / `Shift+Tab` cycle focusable targets and set `focus_visible = true`;
  pointer focus sets it false so widgets can show a keyboard-only focus ring.
- `Enter` / `Space` activate the focused target. Text inputs accept
  `UiInput::Text` and `Backspace`; sliders accept arrow keys, Home and End.
- `accessibility_tree()` returns an `AccessibilityTree` of `Node`s with role,
  label, value, bounds and focused/hovered/pressed/disabled state. Use
  `dump()` for readable snapshots or query nodes by id.

## Drive and capture interaction/animation states

`glint::harness::Harness` wraps the interaction state, animation clock and
semantic event log, and can render any scene built from that state:

```rust
let mut harness = Harness::new(960, 640);
harness.interaction.register(HitTarget::new("switch", switch_rect).role(Role::Switch));
harness.handle(UiInput::PointerDown { x: 800.0, y: 260.0, button: PointerButton::Primary });
harness.handle(UiInput::PointerUp { x: 800.0, y: 260.0, button: PointerButton::Primary });
harness.tick(120.0);
harness.capture_png(&mut renderer, |interaction| build_scene(interaction), "state.png")?;
```

A complete runnable surface is in `src/bin/glint-render.rs`. It renders a
real card with typography, Material icon glyphs from all three faces
(Outlined, Rounded, Sharp), a freedesktop icon, a spring-driven shape morph,
switch, slider, chips and buttons. Replay inputs
from the command line and capture PNG snapshots:

```sh
# Default settled surface
cargo run --bin glint-render -- --out card.png

# Hover a button after a short animation tick
cargo run --bin glint-render -- --out hover.png \
  --events "move:330,510;tick:16"

# Focus with the keyboard, activate, toggle the switch, wait for the spring
cargo run --bin glint-render -- --out toggled.png \
  --events "key:tab;key:tab;key:enter;move:808,262;down:808,262;up:808,262;tick:160" \
  --dump-a11y
```

Event syntax (separate with `;`):

| Event | Meaning |
|---|---|
| `move:x,y` | pointer move |
| `down:x,y` / `up:x,y` | primary press/release |
| `rightdown:x,y` / `rightup:x,y` | secondary press/release |
| `scroll:x,y,dx,dy` | wheel/scroll at position |
| `key:tab`, `key:shift+tab`, `key:enter`, `key:space`, `key:left`, `key:right`, `key:home`, `key:end`, `key:escape`, `key:backspace` | keyboard input |
| `text:a` | insert a character into focused text input |
| `tick:ms` | advance animation time |

`--bench-icons N` renders the showcase once cold, resets counters, then
repeats the same render `N` times and prints wall-clock timings plus icon
cache hit/miss/rasterization/eviction statistics. Timings are measurements,
not a guarantee of constant frame cost; cold renders include shader/atlas
setup while repeated renders exercise the warm symbol cache.

`--width N --height N` set the PNG size and `--type-scale F` changes the
demo typography scale (default `0.95`). The showcase is solved from
minimum column constraints, intrinsic chip/button widths and flexible vertical
distribution, so it reflows to a single column on narrow canvases and drops
optional content in compact layouts. `--dump-a11y` prints the accessibility
tree after replay. Output is deterministic for a fixed scene, input script and
font set.

Reference captures at 960×640, 800×520 and 1280×800 live in
`docs/screenshots/` (`glint-demo.png`, `glint-demo-800x520.png`,
`glint-demo-1280x800.png`). Example matrix useful for visual checks:

```sh
cargo run --bin glint-render -- --out out/default.png
cargo run --bin glint-render -- --out out/small.png --width 800 --height 520
cargo run --bin glint-render -- --out out/wide.png --width 1280 --height 800
cargo run --bin glint-render -- --out out/large-font.png --width 960 --height 640 --type-scale 1.15
```

## Shared library and C ABI

```sh
cargo build --release
```

This produces `target/release/libglint.so` exporting:

- `glint_version`, `glint_version_string`, `glint_abi_version`
- `glint_fit_radii`
- `glint_rounded_mask`, `glint_rounded_sample`

The header is `include/glint.h`; ABI revision is 1. The loader
(`glint::loader::Library`) requires an explicit absolute path, checks the
ABI once, never searches system paths and never silently falls back. The
same geometry rules are available in process through
`glint::style::CornerRadius::fitted`, `glint::effects::EffectsGeometry::in_process`,
and the CPU mask/sample helpers.

## Testing

```sh
cargo test --lib
cargo build --bin glint-render
```

Unit tests cover shapes and morphs, scene building, typography, theme
loading, icons, motion springs, layout, hit testing/focus/input, the
accessibility tree, the harness, widgets and the shared-library loader. The
GPU snapshot path is exercised by `glint-render` and requires a hardware
Vulkan adapter.
