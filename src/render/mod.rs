// SPDX-License-Identifier: Apache-2.0
//! Hardware-Vulkan wgpu UI renderer shared by the bar and Configure System.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use bytemuck::{Pod, Zeroable};
use cosmic_text::{
    Attrs, Buffer, CacheKeyFlags, Color as CosmicColor, Fallback, Family, FeatureTag, FontFeatures,
    FontSystem, LayoutGlyph, Metrics, PlatformFallback, Shaping, SwashCache, SwashContent, Weight,
    Wrap,
};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

use crate::icons::{IconAsset, IconAxes, IconKey, IconVariant};
use crate::shapes::{self, MaterialShape, ShapeGeometry, ShapeStyle};

use crate::effects::{EffectsError, EffectsGeometry};

pub mod slider;
mod symbols;

/// Text line-height multiplier.
pub const LINE_HEIGHT_FACTOR: f32 = 1.32;

const ATLAS_SIZE: u32 = 2048;
/// Icons and overview workspace thumbnails share a 2048² RGBA8 atlas
/// (16 MiB on the GPU) so >6 480×270 workspace previews fit in one pass.
const IMAGE_ATLAS_SIZE: u32 = 2048;
/// RGBA atlas for colour (emoji) glyphs, rasterized by swash as
/// `SwashContent::Color` bitmaps. Sized at 2048² so dense emoji picker
/// grids fit in one pass even with large CBDT strikes (e.g. 109px Noto).
const COLOR_ATLAS_SIZE: u32 = 2048;
const RECT_INSTANCE_BYTES: usize = std::mem::size_of::<RectInstance>();
const GLYPH_INSTANCE_BYTES: usize = std::mem::size_of::<GlyphInstance>();
const IMAGE_INSTANCE_BYTES: usize = std::mem::size_of::<ImageInstance>();

const BUNDLED_SANS: &[u8] = include_bytes!("../../assets/fonts/GoogleSansFlex.ttf");
const BUNDLED_DISPLAY: &[u8] = include_bytes!("../../assets/fonts/Fredoka.ttf");
const BUNDLED_UI: &[u8] = include_bytes!("../../assets/fonts/Figtree.ttf");
const BUNDLED_MONO: &[u8] = include_bytes!("../../assets/fonts/GoogleSansCode.ttf");
/// The single source of truth for every Bwliss mark drawn by the shell.
const MARK_SVG: &[u8] = include_bytes!("../../assets/branding/bwliss-mark.svg");
const COMPACT_SVG: &[u8] = include_bytes!("../../assets/branding/bwliss-compact.svg");
const MARK_TEX_SIZE: u32 = 512;
const COMPACT_TEX_W: u32 = 440;
const COMPACT_TEX_H: u32 = 520;
const COMPACT_ASPECT: f32 = 220.0 / 260.0;

#[derive(Debug, Clone)]
/// Error returned when renderer setup or rendering fails.
pub struct RenderError(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Result of presenting a scene to a surface.
pub enum RenderOutcome {
    /// The scene was presented.
    Presented,
    /// Presentation was deferred.
    Deferred,
}

impl RenderError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RenderError {}

/// Instrumentation for Material Symbols mask rendering and the bounded cache.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IconRenderStats {
    /// Icon glyph requests processed while preparing frames.
    pub requests: u64,
    /// Requests served from the rasterized-mask cache.
    pub hits: u64,
    /// Requests that needed a cache lookup + rasterization attempt.
    pub misses: u64,
    /// Masks successfully rasterized and inserted into the cache.
    pub rasterized: u64,
    /// Cached masks evicted to keep the cache bounded.
    pub evictions: u64,
    /// Atlas resets that cleared the symbol cache.
    pub clears: u64,
    /// Current number of cached masks.
    pub cache_entries: usize,
    /// Maximum number of cached masks retained.
    pub cache_capacity: usize,
}

impl IconRenderStats {
    /// Share of requests served from cache, in `0.0..=1.0`.
    pub fn hit_rate(&self) -> f32 {
        if self.requests == 0 {
            0.0
        } else {
            (self.hits as f64 / self.requests as f64) as f32
        }
    }
}

/// RGBA color with floating-point red, green, blue, and alpha channels.
pub type Rgba = [f32; 4];

/// A straight-alpha sRGB colour from `0xRRGGBB` plus an alpha in `0..=1`.
pub fn hex(hex: u32, alpha: f32) -> Rgba {
    [
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
        alpha,
    ]
}

/// Builds an RGBA color from 8-bit RGB channels and alpha.
pub fn rgb(color: [u8; 3], alpha: f32) -> Rgba {
    [
        color[0] as f32 / 255.0,
        color[1] as f32 / 255.0,
        color[2] as f32 / 255.0,
        alpha,
    ]
}

/// Returns `color` with the supplied alpha channel.
pub fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    [color[0], color[1], color[2], alpha]
}

/// Interpolates between two colors by `t`.
pub fn mix_rgb(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn linear_channel(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_linear(color: Rgba) -> Rgba {
    [
        linear_channel(color[0]),
        linear_channel(color[1]),
        linear_channel(color[2]),
        color[3],
    ]
}

/// Returns the text line height for the supplied font size.
pub fn line_height(size: f32) -> f32 {
    size * LINE_HEIGHT_FACTOR
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// Text face selected for a scene text item.
pub enum FontFamily {
    /// Sans-serif text face.
    Sans,
    /// Display text face.
    Display,
    /// Monospaced text face.
    Mono,
    /// Material Symbols icon face.
    Icons,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// Horizontal alignment used when drawing text.
pub enum TextAnchor {
    /// Align text at the leading edge.
    Start,
    /// Center text on the anchor point.
    Center,
    /// Align text at the trailing edge.
    End,
}

#[derive(Clone, Debug)]
/// Filled rectangle and its optional border.
pub struct RectItem {
    /// Horizontal coordinate in logical pixels.
    pub x: f32,
    /// Vertical coordinate in logical pixels.
    pub y: f32,
    /// Width in logical pixels.
    pub w: f32,
    /// Height in logical pixels.
    pub h: f32,
    /// Corner radii in top-left, top-right, bottom-right, bottom-left order.
    pub radii: [f32; 4],
    /// Fill color in RGBA order.
    pub fill: Rgba,
    /// Optional border width and RGBA color.
    pub border: Option<(f32, Rgba)>,
    /// Shape mask applied while drawing the rectangle.
    pub mask: RectMask,
}

#[derive(Clone, Copy, Debug, Default)]
/// Mask applied while drawing a rectangle.
pub enum RectMask {
    #[default]
    /// Draw the rectangle without a mask.
    None,
    /// Reveal the rectangle from its bottom edge by the given fraction.
    FillFromBottom(f32),
    /// Keep pixels inside an analytic circular mask.
    Circle {
        /// Circle center in logical coordinates.
        center: (f32, f32),
        /// Circle radius in logical pixels.
        radius: f32,
    },
    /// Apply three vertical alpha stops.
    VerticalAlpha([f32; 3]),
    /// Analytic Gaussian-blurred silhouette of the rect itself: fragment
    /// coverage is `0.5 * erfc(sdf / (sigma * sqrt(2)))` instead of the
    /// hard 1px edge, where `sigma` is in logical pixels. The rect's own
    /// geometry (position, size, radii) plus its fill color define the
    /// shadow; callers shift/expand the rect and lower the fill alpha per
    /// layer instead of stacking solid silhouettes.
    SoftShadow(f32),
    /// Smooth vignette inside the rounded rect, strongest at the edge and
    /// fading over `reach` logical pixels toward the centre.
    EdgeVignette(f32),
    /// Analytic circular arc with round caps inside the rect's inscribed
    /// circle. `start` and `sweep` are radians clockwise from +x (screen
    /// coordinates, so `-FRAC_PI_2` is 12 o'clock); the stroke thickness is
    /// carried by the rect's border width (see [`Scene::ring_arc`]).
    RingArc {
        /// Start angle in radians clockwise from the positive x axis.
        start: f32,
        /// Arc sweep in radians.
        sweep: f32,
    },
    /// Aspect-matched elliptical radial vignette (GNOME-style scrim): alpha
    /// is `fill.a * center_ratio` at the center and smoothly ramps to `fill.a`
    /// toward the edges/corners using a quintic smootherstep + IGN dither.
    RadialVignette {
        /// Center alpha as a fraction of the rectangle's fill alpha.
        center_ratio: f32,
    },
    /// Analytic SDF round-cap Material checkmark drawn progressively from
    /// `0.0` (hidden) to `1.0` (fully written). Stroke thickness rides in
    /// the rect's border width.
    /// Reveal an analytic round-cap checkmark by progress from `0.0` to `1.0`.
    CheckMark(f32),
}

impl RectMask {
    fn shader_values(self, w: f32, h: f32, scale: f32) -> [f32; 3] {
        match self {
            Self::None => [0.0; 3],
            Self::FillFromBottom(fraction) => [(0.5 - fraction) * h * scale, 0.0, -1.0],
            Self::Circle {
                center: (x, y),
                radius,
            } => [(x - w * 0.5) * scale, (y - h * 0.5) * scale, radius * scale],
            Self::VerticalAlpha([top, middle, bottom]) => [top, middle, -2.0 - bottom],
            // sigma (physical px) in x; sentinel -10 in z selects the
            // shadow falloff in fs_rect and the expanded pad in vs_rect.
            // VerticalAlpha encodes z in [-2, -3] for bottom in [0, 1], so
            // -10 cannot collide with another mode.
            Self::SoftShadow(sigma) => [sigma * scale, 0.0, -10.0],
            Self::EdgeVignette(reach) => [reach * scale, 0.0, -20.0],
            // start and sweep (radians) in x/y; sentinel -30 in z. The
            // stroke thickness rides in border_width (physical px).
            Self::RingArc { start, sweep } => [start, sweep, -30.0],
            Self::RadialVignette { center_ratio } => [center_ratio.clamp(0.0, 1.0), 0.0, -40.0],
            Self::CheckMark(progress) => [progress.clamp(0.0, 1.0), 0.0, -50.0],
        }
    }
}

/// Axis-aligned logical-pixel rectangle used by hit testing and layout.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// Horizontal coordinate in logical pixels.
    pub x: f32,
    /// Vertical coordinate in logical pixels.
    pub y: f32,
    /// Width in logical pixels.
    pub w: f32,
    /// Height in logical pixels.
    pub h: f32,
}

impl Rect {
    /// Creates a rectangle in logical coordinates.
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    /// Returns the x coordinate of the right edge.
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    /// Returns the y coordinate of the bottom edge.
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    /// Returns the horizontal center coordinate.
    pub fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }
    /// Returns the vertical center coordinate.
    pub fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }
    /// Returns whether the rectangle contains `(px, py)`.
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

/// Timing source used by interactive state-layer animations such as ripples.
pub trait RippleTiming {
    /// Converts an authored Material duration (milliseconds) to effective ms.
    fn ms(&self, duration_ms: f32) -> f32;
}

#[derive(Clone, Copy, Debug)]
/// State and geometry for a Material press ripple.
pub struct MaterialRipple {
    bounds: Rect,
    origin: (f32, f32),
    radius: f32,
    started: std::time::Instant,
}

impl MaterialRipple {
    /// Creates a ripple centered at `point` within `bounds`.
    pub fn new(bounds: Rect, point: (f32, f32), radius: f32) -> Self {
        Self {
            bounds,
            origin: (point.0 - bounds.x, point.1 - bounds.y),
            radius,
            started: std::time::Instant::now(),
        }
    }

    /// Adds the ripple to the scene and reports whether it remains active.
    pub fn draw<T: RippleTiming + ?Sized>(self, scene: &mut Scene, tint: Rgba, timing: &T) -> bool {
        let elapsed = self.started.elapsed().as_secs_f32() * 1000.0;
        let fade = ((elapsed - timing.ms(160.0)) / timing.ms(300.0).max(1.0)).clamp(0.0, 1.0);
        if fade >= 1.0 {
            return false;
        }
        let progress = (elapsed / timing.ms(420.0).max(1.0)).clamp(0.0, 1.0);
        let grow = 1.0 - 0.9 * (1.0 - progress).powi(3);
        let rect = self.bounds;
        let first = scene.rects.len();
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            self.radius,
            with_alpha(tint, 0.12 * (1.0 - fade)),
        );
        if let Some(item) = scene.rects.get_mut(first) {
            item.mask = RectMask::Circle {
                center: self.origin,
                radius: rect.w.hypot(rect.h) * grow,
            };
        }
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Color and spread of a text glow pass.
pub struct TextGlow {
    /// Color in RGBA order.
    pub color: Rgba,
    /// Blur radius in logical pixels.
    pub radius: f32,
    /// Glow opacity.
    pub intensity: f32,
}

#[derive(Clone, Debug)]
/// Text content and layout stored in a scene.
pub struct TextItem {
    /// Left edge, or the anchor point for centred/end-aligned text.
    pub x: f32,
    /// Top of the first line box. For [`FontFamily::Icons`] items this is
    /// instead the top of the em box: Material Symbols glyphs are centred
    /// in the em, and the symbol path places the em box at y with no
    /// line-height inset (so icon callers pass centre − size/2, not a
    /// text-vcentred line-box top).
    pub y: f32,
    /// Text content.
    pub text: String,
    /// Dimensions of the item.
    pub size: f32,
    /// Font weight for the text item.
    pub weight: u16,
    /// Color in RGBA order.
    pub color: Rgba,
    /// Text face used for this item.
    pub family: FontFamily,
    /// Anchor point in logical coordinates.
    pub anchor: TextAnchor,
    /// When set, the text wraps at this width (logical pixels).
    pub max_width: Option<f32>,
    /// Whether the symbol uses its filled design.
    pub symbol_filled: bool,
    /// Material Symbols face for [`FontFamily::Icons`] items.
    pub icon_variant: IconVariant,
    /// Optional Material Symbols FILL axis value in `0..=1` (overrides `symbol_filled`).
    pub icon_fill: Option<f32>,
    /// Material Symbols GRAD axis value in `-50..=200` (default 0).
    pub icon_grad: f32,
    /// Optional explicit Material Symbols opsz override in `20..=48`; `None`
    /// follows the rendered pixel size clamped to the font range.
    pub icon_opsz: Option<f32>,
    /// Optional explicit Material Symbols wght override in `100..=700`;
    /// `None` uses [`TextItem::weight`].
    pub icon_weight: Option<u16>,
    /// Lucid `LText.tabular`: enable `tnum` on the sans family.
    pub tabular: bool,
    /// Explicit Lucid letter spacing (em); `None` uses the role-size
    /// heuristic in [`crate::typography::tracking_em`].
    pub tracking_em: Option<f32>,
    /// Horizontal fade interval relative to the text anchor.
    pub fade_right: Option<(f32, f32)>,
    /// Mirror of `fade_right` on the left edge (marquee clipping).
    pub fade_left: Option<(f32, f32)>,
    /// Flex `ROND` axis in `0..=100`; 0 keeps the default outline. Fonts
    /// without a `ROND` axis silently drop it.
    pub rond: f32,
    /// GPU quad scale factor around the run center (1.0 = unscaled).
    /// Avoids re-rasterizing or hinting jumps during smooth animations.
    pub scale: f32,
    /// Pin glyph raster subpixel bins to `Zero` so smooth continuous
    /// translation (e.g. lyric word lift) glides without bitmap-swap shimmer.
    pub pin_subpixel: bool,
    /// Optional per-glyph vertical wave lift (and synced glow) evaluated
    /// directly on the shaped `cosmic_text` run so letter spacing never shifts.
    pub glyph_wave: Option<TextGlyphWave>,
    /// Optional glow drawn behind the text.
    pub glow: Option<TextGlow>,
}

/// Parameters for a per-glyph vertical wave lift applied inside the renderer
/// on a single shaped text run (preserving exact kerning and advances).
#[derive(Clone, Copy, Debug)]
pub struct TextGlyphWave {
    /// Progress across the word (`0.0..=1.0`).
    pub frac: f32,
    /// Peak vertical lift in logical pixels (positive lifts upward).
    pub amp: f32,
    /// Peak glow envelope weight multiplied into [`TextGlow::intensity`].
    pub glow_weight: f32,
}

/// A perspective-projected 3D card drawn via exact ray-plane intersection in
/// `CARD3D_WGSL` (zero slicing, true perspective UVs, analytical rounded SDF,
/// isotropic blur, directional gradient dim, drop shadow, rim glow, and border).
#[derive(Clone, Debug)]
pub struct Card3dItem {
    /// Card center `[x, y, z]` in logical pixels (`+z` recedes into the screen).
    pub center: [f32; 3],
    /// Card logical size `[width, height]`.
    pub size: [f32; 2],
    /// Perspective camera vanishing point `[x, y]` in logical pixels.
    pub camera: [f32; 2],
    /// Camera distance from the `z = 0` plane in logical pixels.
    pub focal: f32,
    /// Rotation around the X axis in radians (positive = top tilts toward viewer).
    pub rot_x: f32,
    /// Rotation around the Y axis in radians (positive = left tilts toward viewer, normal faces `+X`).
    pub rot_y: f32,
    /// Corner radius in logical pixels.
    pub radius: f32,
    /// Source raster image.
    pub asset: Arc<IconAsset>,
    /// Optional normalized UV crop `[u0, v0, u1, v1]` inside the asset.
    pub crop: Option<[f32; 4]>,
    /// Overall card opacity (`0.0..=1.0`).
    pub alpha: f32,
    /// Isotropic Gaussian disc blur radius in logical pixels (`0.0` = sharp).
    pub blur: f32,
    /// Dim factor at the edge facing the center (`0.0..=1.0`).
    pub dim_near: f32,
    /// Dim factor at the far outer edge (`0.0..=1.0`).
    pub dim_far: f32,
    /// Directional gradient orientation: `0` none, `-1` left card (near `+X`),
    /// `1` right card (near `-X`), `-2` top card (near `+Y`), `2` bottom card (near `-Y`).
    pub grad_dir: f32,
    /// Atmospheric desaturation toward the far edge (`0.0..=1.0`).
    pub desat: f32,
    /// Specular glass sheen and inner light-spill rim strength (`0.0..=1.0`).
    pub sheen: f32,
    /// Soft drop shadow opacity (`0.0..=1.0`).
    pub shadow_alpha: f32,
    /// Soft drop shadow blur width in logical pixels.
    pub shadow_blur: f32,
    /// Vertical offset of the drop shadow in logical pixels.
    pub shadow_offset_y: f32,
    /// Analytical border width in logical pixels (`0.0` = none).
    pub border_width: f32,
    /// Analytical border color (RGBA).
    pub border_color: Rgba,
    /// Directional rim glow color (RGB; alpha unused).
    pub rim_color: [f32; 3],
    /// Optional hover/press tint overlay composited over the card face.
    pub overlay: Rgba,
    /// Optional logical-pixel viewport clip `[x, y, w, h]`.
    pub clip: Option<[f32; 4]>,
}

impl Card3dItem {
    /// Returns the orthonormal 3D card basis `(right, down, normal)` where
    /// unrotated cards face `-Z` toward the viewer.
    pub fn basis(&self) -> ([f32; 3], [f32; 3], [f32; 3]) {
        let (sx, cx) = self.rot_x.sin_cos();
        let (sy, cy) = self.rot_y.sin_cos();
        let right = [cy, 0.0, sy];
        let down = [-sy * sx, cx, cy * sx];
        let normal = [sy * cx, sx, -cy * cx];
        (right, down, normal)
    }

    /// Computes the screen-space AABB `[x, y, w, h]` containing the projected
    /// card, border, and soft drop shadow, intersected with `self.clip`.
    pub fn projected_bounds(&self) -> Option<[f32; 4]> {
        let focal = self.focal.max(1.0);
        let [cx, cy, cz] = self.center;
        let [cam_x, cam_y] = self.camera;
        let hw = self.size[0] * 0.5;
        let hh = self.size[1] * 0.5;
        if hw <= 0.0 || hh <= 0.0 {
            return None;
        }
        let (right, down, _) = self.basis();
        let pad = self.border_width.max(0.0) + self.shadow_blur.max(0.0) * 2.4 + 4.0;
        let sh_y = self.shadow_offset_y;
        let sh_z = if self.shadow_alpha > 0.001 { 16.0 } else { 0.0 };
        let mut x0 = f32::INFINITY;
        let mut y0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        for sx_sign in [-1.0f32, 1.0] {
            for sy_sign in [-1.0f32, 1.0] {
                let lx = sx_sign * (hw + pad);
                let ly = sy_sign * (hh + pad);
                let px = cx + right[0] * lx + down[0] * ly;
                let py = cy + right[1] * lx + down[1] * ly;
                let pz = cz + right[2] * lx + down[2] * ly;
                let d = (focal + pz).max(1.0);
                let sx = cam_x + (px - cam_x) * focal / d;
                let sy = cam_y + (py - cam_y) * focal / d;
                x0 = x0.min(sx);
                y0 = y0.min(sy);
                x1 = x1.max(sx);
                y1 = y1.max(sy);
                if sh_z > 0.0 || sh_y.abs() > 0.01 {
                    let sd = (focal + pz + sh_z).max(1.0);
                    let ssx = cam_x + (px - cam_x) * focal / sd;
                    let ssy = cam_y + (py + sh_y - cam_y) * focal / sd;
                    x0 = x0.min(ssx);
                    y0 = y0.min(ssy);
                    x1 = x1.max(ssx);
                    y1 = y1.max(ssy);
                }
            }
        }
        if let Some([cx0, cy0, cw, ch]) = self.clip {
            x0 = x0.max(cx0);
            y0 = y0.max(cy0);
            x1 = x1.min(cx0 + cw);
            y1 = y1.min(cy0 + ch);
        }
        if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
            return None;
        }
        let w = x1 - x0;
        let h = y1 - y0;
        (w > 0.5 && h > 0.5).then_some([x0, y0, w, h])
    }
}

/// A native desktop icon drawn from a cached premultiplied RGBA asset. The
/// scene rectangle is the target box; the asset's pixels are sampled directly.
#[derive(Clone, Debug)]
pub struct ImageItem {
    /// Horizontal coordinate in logical pixels.
    pub x: f32,
    /// Vertical coordinate in logical pixels.
    pub y: f32,
    /// Width in logical pixels.
    pub w: f32,
    /// Height in logical pixels.
    pub h: f32,
    /// Decoded icon image.
    pub asset: Arc<IconAsset>,
    /// Opacity from `0.0` (transparent) to `1.0` (opaque).
    pub alpha: f32,
    /// Corner radius in logical pixels (0 = square corners).
    pub radius: f32,
    /// Rotation in radians about the image center.
    pub rotation: f32,
    tint: [f32; 4],
    monochrome: bool,
    /// Optional normalized sub-rect `[u0, v0, u1, v1]` of the asset to
    /// sample (cover-crop), intersected with the atlas entry at draw
    /// time. `None` samples the whole asset.
    crop: Option<[f32; 4]>,
    /// Optional inverted rounded-rect alpha cutout `[cx, cy, half_w, half_h, radius]`
    /// in local logical pixels relative to image center.
    cutout: Option<[f32; 5]>,
}

/// The brand mark rendered from the embedded SVG. `tint` is a flat sRGB color
/// applied through the SVG's original alpha mask (keeping cut-outs); `None`
/// draws the exact gradient artwork.
#[derive(Clone, Debug)]
pub struct MarkItem {
    /// Horizontal coordinate in logical pixels.
    pub x: f32,
    /// Vertical coordinate in logical pixels.
    pub y: f32,
    /// Dimensions of the item.
    pub size: f32,
    /// Optional RGBA tint for the application mark.
    pub tint: Option<[u8; 3]>,
    /// Opacity from `0.0` (transparent) to `1.0` (opaque).
    pub alpha: f32,
}

/// Monochrome compact Bwliss glyph from the supplied `bwliss-white.svg`.
#[derive(Clone, Debug)]
pub struct CompactMarkItem {
    /// Horizontal coordinate in logical pixels.
    pub x: f32,
    /// Vertical coordinate in logical pixels.
    pub y: f32,
    /// Height in logical pixels.
    pub height: f32,
    /// Optional RGBA tint for the compact mark.
    pub tint: [u8; 3],
    /// Opacity from `0.0` (transparent) to `1.0` (opaque).
    pub alpha: f32,
}

/// How a [`ShapeItem`] obtains its normalized `(0..1)²` cubic outline.
#[derive(Clone, Debug)]
pub enum ShapeSource {
    /// One of the 35 Material 3 Expressive shapes (exact AndroidX outline).
    Shape(MaterialShape),
    /// Real AndroidX feature-matching morph from `from` at progress 0 to `to`
    /// at progress 1. Progress may extrapolate slightly for spring overshoot.
    Morph {
        /// Starting Material shape for the morph.
        from: MaterialShape,
        /// Target Material shape for the morph.
        to: MaterialShape,
        /// Transition progress from `0.0` to `1.0`.
        progress: f32,
    },
    /// A caller-supplied normalized cubic outline.
    Outline(Arc<ShapeGeometry>),
}

impl ShapeSource {
    /// Resolves the normalized outline for this source.
    pub fn geometry(&self) -> ShapeGeometry {
        match self {
            ShapeSource::Shape(shape) => shape.outline(),
            ShapeSource::Morph { from, to, progress } => {
                shapes::Morph::new(*from, *to).outline(*progress)
            }
            ShapeSource::Outline(outline) => (**outline).clone(),
        }
    }
}

/// A Material shape or morph rendered through CPU tessellation.
#[derive(Clone, Debug)]
pub struct ShapeItem {
    /// Horizontal coordinate in logical pixels.
    pub x: f32,
    /// Vertical coordinate in logical pixels.
    pub y: f32,
    /// Width in logical pixels.
    pub w: f32,
    /// Height in logical pixels.
    pub h: f32,
    /// Shape geometry to draw.
    pub source: ShapeSource,
    /// Fill color in RGBA order.
    pub fill: Rgba,
    /// Border `(width, color)` drawn as a centered stroke after the fill.
    pub border: Option<(f32, Rgba)>,
    /// Rotation in degrees around the outline centroid, applied before the
    /// normalized outline is mapped into `(x, y, w, h)` (like AndroidX
    /// `ToPath(startAngle)`).
    pub rotation: f32,
}

/// Rounded-rectangle clip for a foreground-blur composite: the blurred
/// result is masked to this shape so Gaussian spread cannot halo
/// outside the panel it backs (logical px: `x, y, w, h` + corner radius).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlurClip {
    /// Bounds in logical coordinates.
    pub rect: [f32; 4],
    /// Corner radius in logical pixels.
    pub radius: f32,
    /// Feather width in logical pixels: the masked composite fades
    /// across this band centred on the clip edge instead of cutting
    /// off crisply. `0` keeps the hard antialiased edge.
    pub feather: f32,
}

/// Painter's-ordered-friendly scene: rounded rectangles paint first, then
/// Material shapes/morphs, then images, then the brand marks, then text.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// `(content, radius, clip, frost_strength)`: when `frost_strength > 0.0`,
    /// composites the blurred copy as frost over the scene's own sharp pixels
    /// inside the clip (see `Scene::frosted_clipped`) scaled by that alpha
    /// instead of replacing the scene with the (possibly translucent) blurred result.
    foreground_blur: Option<(Box<Scene>, f32, Option<BlurClip>, f32)>,
    /// Scene background color in RGBA order.
    pub clear: Rgba,
    /// Optional clipping rectangle in logical coordinates.
    pub clip: Option<[f32; 4]>,
    /// Rectangle items in draw order.
    pub rects: Vec<RectItem>,
    /// Shape items in draw order.
    pub shapes: Vec<ShapeItem>,
    /// Image items in draw order.
    pub images: Vec<ImageItem>,
    /// Perspective 3D card items in painter draw order (drawn after `images`, before `marks`/`texts`).
    pub card3ds: Vec<Card3dItem>,
    /// Mark items in draw order.
    pub marks: Vec<MarkItem>,
    /// Compact mark items in draw order.
    pub compact_marks: Vec<CompactMarkItem>,
    /// Text items in draw order.
    pub texts: Vec<TextItem>,
}

fn valid_shape_box(x: f32, y: f32, w: f32, h: f32) -> bool {
    x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0
}

fn shape_item_visible(fill: Rgba, border: Option<(f32, Rgba)>) -> bool {
    let fill_visible = fill[3].is_finite() && fill[3] > 0.0;
    let border_visible = border.is_some_and(|(width, color)| {
        width.is_finite() && width > 0.0 && color[3].is_finite() && color[3] > 0.0
    });
    fill_visible || border_visible
}

/// Top-left y for a single line of text vertically centred on `center_y`.
/// Delegates to [`crate::layout::centered_text_y`] so layout and widgets share
/// one alignment rule.
pub fn text_vcenter(center_y: f32, size: f32) -> f32 {
    crate::layout::centered_text_y(center_y, size)
}

/// Top-left y for a Material Symbols icon box centred on `center_y`.
///
/// [`FontFamily::Icons`] items use the em-box convention: `TextItem.y` is the
/// top of the square em box, and the material symbol font's outlines are
/// centred inside its em (Material Symbols has UPEM 960 with symmetric
/// typographic metrics around the em centre). Icon callers therefore pass
/// `center_y - size / 2` — including when `size` already includes UI/font
/// scale — rather than the line-box top returned by [`text_vcenter`].
pub fn icon_vcenter(center_y: f32, size: f32) -> f32 {
    crate::layout::centered_icon_y(center_y, size)
}

/// CPU-tessellates every shape item in scene order into triangle vertices for
/// the dynamic shape pipeline. Fill comes first, then optional centered
/// border stroke, matching the shape's painter position between rects and
/// images. Colours are linearized for sRGB surface formats like the other
/// GPU primitives.
fn append_aa_fringe(
    vertices: &mut Vec<ShapeVertex>,
    pixel: &ShapeGeometry,
    color: Rgba,
    fringe: f32,
) {
    let pts = pixel.flatten(0.01);
    if pts.len() < 3 || fringe <= 0.0 {
        return;
    }
    let n = pts.len();
    let mut area = 0.0_f32;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        area += a[0] * b[1] - b[0] * a[1];
    }
    if area.abs() <= 1e-4 {
        return;
    }
    let sign = if area > 0.0 { 1.0 } else { -1.0 };
    let outer = [color[0], color[1], color[2], 0.0];
    let mut normals = Vec::with_capacity(n);
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = (dx * dx + dy * dy).sqrt();
        if len <= 1e-5 {
            normals.push(None);
        } else {
            normals.push(Some([sign * dy / len, -sign * dx / len]));
        }
    }
    for i in 0..n {
        let Some(ni) = normals[i] else {
            continue;
        };
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let ao = [a[0] + ni[0] * fringe, a[1] + ni[1] * fringe];
        let bo = [b[0] + ni[0] * fringe, b[1] + ni[1] * fringe];
        vertices.push(ShapeVertex { pos: a, color });
        vertices.push(ShapeVertex { pos: b, color });
        vertices.push(ShapeVertex {
            pos: bo,
            color: outer,
        });
        vertices.push(ShapeVertex { pos: a, color });
        vertices.push(ShapeVertex {
            pos: bo,
            color: outer,
        });
        vertices.push(ShapeVertex {
            pos: ao,
            color: outer,
        });
    }
    for i in 0..n {
        let (Some(np), Some(nn)) = (normals[(i + n - 1) % n], normals[i]) else {
            continue;
        };
        if (np[0] * nn[1] - np[1] * nn[0]) * sign > 1e-4 {
            let p = pts[i];
            vertices.push(ShapeVertex { pos: p, color });
            vertices.push(ShapeVertex {
                pos: [p[0] + np[0] * fringe, p[1] + np[1] * fringe],
                color: outer,
            });
            vertices.push(ShapeVertex {
                pos: [p[0] + nn[0] * fringe, p[1] + nn[1] * fringe],
                color: outer,
            });
        }
    }
}

fn append_stroke_aa_fringe(
    vertices: &mut Vec<ShapeVertex>,
    pixel: &ShapeGeometry,
    stroke_width: f32,
    color: Rgba,
    fringe: f32,
) {
    let pts = pixel.flatten(0.01);
    if pts.len() < 3 || fringe <= 0.0 || stroke_width <= 0.0 {
        return;
    }
    let n = pts.len();
    let half = stroke_width * 0.5;
    let outer = [color[0], color[1], color[2], 0.0];
    let mut normals = Vec::with_capacity(n);
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = (dx * dx + dy * dy).sqrt();
        if len <= 1e-5 {
            normals.push(None);
        } else {
            normals.push(Some([dy / len, -dx / len]));
        }
    }
    for i in 0..n {
        let Some(ni) = normals[i] else {
            continue;
        };
        let a = pts[i];
        let b = pts[(i + 1) % n];
        for side in [-1.0_f32, 1.0_f32] {
            let nx = ni[0] * side;
            let ny = ni[1] * side;
            let a0 = [a[0] + nx * half, a[1] + ny * half];
            let b0 = [b[0] + nx * half, b[1] + ny * half];
            let a1 = [a[0] + nx * (half + fringe), a[1] + ny * (half + fringe)];
            let b1 = [b[0] + nx * (half + fringe), b[1] + ny * (half + fringe)];
            vertices.push(ShapeVertex { pos: a0, color });
            vertices.push(ShapeVertex { pos: b0, color });
            vertices.push(ShapeVertex {
                pos: b1,
                color: outer,
            });
            vertices.push(ShapeVertex { pos: a0, color });
            vertices.push(ShapeVertex {
                pos: b1,
                color: outer,
            });
            vertices.push(ShapeVertex {
                pos: a1,
                color: outer,
            });
        }
    }
}

fn build_shape_vertices(items: &[ShapeItem], scale: f32, linear: bool) -> Vec<ShapeVertex> {
    let transform = |color: Rgba| if linear { to_linear(color) } else { color };
    let style = ShapeStyle { tolerance: 0.01 };
    let mut vertices = Vec::new();
    for item in items {
        if !valid_shape_box(item.x, item.y, item.w, item.h)
            || !item.rotation.is_finite()
            || !shape_item_visible(item.fill, item.border)
        {
            continue;
        }
        let mut outline = item.source.geometry();
        if item.rotation != 0.0 {
            outline = outline.rotated(item.rotation);
        }
        let pixel = outline.mapped(
            item.x * scale,
            item.y * scale,
            item.w * scale,
            item.h * scale,
        );
        if item.fill[3].is_finite() && item.fill[3] > 0.0 {
            let mesh = shapes::tessellate(&pixel, style);
            let color = transform(item.fill);
            for &index in &mesh.indices {
                if let Some(&pos) = mesh.vertices.get(index as usize) {
                    vertices.push(ShapeVertex { pos, color });
                }
            }
            if item.border.is_none() {
                append_aa_fringe(&mut vertices, &pixel, color, 0.75);
            }
        }
        if let Some((border_width, border_color)) = item.border {
            if border_width.is_finite()
                && border_width > 0.0
                && border_color[3].is_finite()
                && border_color[3] > 0.0
            {
                let width_px = border_width * scale;
                let mesh = shapes::stroke_outline(&pixel, width_px, style);
                let color = transform(border_color);
                for &index in &mesh.indices {
                    if let Some(&pos) = mesh.vertices.get(index as usize) {
                        vertices.push(ShapeVertex { pos, color });
                    }
                }
                append_stroke_aa_fringe(&mut vertices, &pixel, width_px, color, 0.75);
            }
        }
    }
    vertices
}

#[derive(Clone, Debug)]
/// Name and driver details for the selected GPU adapter.
pub struct AdapterSummary {
    /// Human-readable name.
    pub name: String,
    /// Adapter hardware category.
    pub device_type: wgpu::DeviceType,
    /// GPU driver name.
    pub driver: String,
    /// Version details reported by the GPU driver.
    pub driver_info: String,
}

impl fmt::Display for AdapterSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "adapter: {} ({:?}, driver: {} {}, backend: Vulkan)",
            self.name, self.device_type, self.driver, self.driver_info
        )
    }
}

impl From<EffectsError> for RenderError {
    fn from(value: EffectsError) -> Self {
        Self::new(value.to_string())
    }
}

type TextWarmupPayload = (Fonts, Vec<(String, ShapeParams, Arc<[ShapedRun]>)>);

/// GPU-backed renderer for Glint scenes and surfaces.
pub struct Renderer {
    instance: wgpu::Instance,
    gpu: Gpu,
    fonts: Option<Fonts>,
    warmup_rx: Option<std::sync::mpsc::Receiver<TextWarmupPayload>>,
    warmup_pending: Option<(Vec<TextItem>, f32)>,
    geometry: EffectsGeometry,
}

const KNOWN_EMOJI_FAMILIES: &[&str] = &[
    "Noto Color Emoji",
    "Noto Sans Emoji",
    "Apple Color Emoji",
    "Twemoji",
    "Twemoji Mozilla",
    "Twitter Color Emoji",
    "JoyPixels",
    "OpenMoji",
    "Segoe UI Emoji",
    "Blobmoji",
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct FontconfigMatch {
    family: String,
    file: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct EmojiFontConfig {
    preferred_families: Vec<String>,
    preferred_files: Vec<PathBuf>,
    rejected_families: HashSet<String>,
    family_aliases: HashMap<String, String>,
}

fn is_emoji_family_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower.contains("emoji") || lower == "twemoji" || lower == "joypixels" || lower == "openmoji"
}

fn push_unique_ci(list: &mut Vec<String>, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    if !list
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(trimmed))
    {
        list.push(trimmed.to_owned());
    }
}

fn resolve_emoji_fontconfig_with<M, L>(mut fc_match: M, mut fc_list_present: L) -> EmojiFontConfig
where
    M: FnMut(&str) -> Option<FontconfigMatch>,
    L: FnMut(&str) -> bool,
{
    let mut cfg = EmojiFontConfig::default();

    if let Some(matched) = fc_match("emoji") {
        if is_emoji_family_name(&matched.family) {
            push_unique_ci(&mut cfg.preferred_families, &matched.family);
            cfg.family_aliases
                .insert("emoji".to_owned(), matched.family.clone());
            if let Some(file) = matched.file.filter(|f| !f.trim().is_empty()) {
                let path = PathBuf::from(file);
                if !cfg.preferred_files.contains(&path) {
                    cfg.preferred_files.push(path);
                }
            }
        }
    }

    for &candidate in KNOWN_EMOJI_FAMILIES {
        let lower = candidate.to_ascii_lowercase();
        let present = fc_list_present(candidate);
        let matched = fc_match(candidate);
        let substituted_to_emoji = matched.as_ref().is_some_and(|m| {
            !m.family.eq_ignore_ascii_case(candidate) && is_emoji_family_name(&m.family)
        });
        if let Some(m) = matched {
            if substituted_to_emoji {
                cfg.family_aliases.insert(lower.clone(), m.family.clone());
                push_unique_ci(&mut cfg.preferred_families, &m.family);
                if let Some(file) = m.file.filter(|f| !f.trim().is_empty()) {
                    let path = PathBuf::from(file);
                    if !cfg.preferred_files.contains(&path) {
                        cfg.preferred_files.push(path);
                    }
                }
            }
        }
        // Only reject real font families when fontconfig explicitly hides them
        // (fc-list empty). Avoid marking a substituted alias target rejected.
        if !present && candidate != "Noto Sans Emoji" {
            cfg.rejected_families.insert(lower);
        }
    }

    // Never keep a rejected family in the preferred fallback list.
    cfg.preferred_families
        .retain(|family| !cfg.rejected_families.contains(&family.to_ascii_lowercase()));

    cfg
}

#[cfg(unix)]
fn query_fc_match(pattern: &str) -> Option<FontconfigMatch> {
    let output = std::process::Command::new("fc-match")
        .args(["--format=%{family[0]}\n%{file}\n", pattern])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    let family = lines.next()?.trim().to_owned();
    if family.is_empty() {
        return None;
    }
    let file = lines
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Some(FontconfigMatch { family, file })
}

#[cfg(unix)]
fn query_fc_list_present(family: &str) -> bool {
    let Ok(output) = std::process::Command::new("fc-list")
        .args(["--format=%{family[0]}\n", family])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return true;
    };
    if !output.status.success() {
        return true;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case(family))
}

#[cfg(unix)]
fn system_emoji_fontconfig() -> EmojiFontConfig {
    static FC_AVAILABLE: OnceLock<bool> = OnceLock::new();
    let available = *FC_AVAILABLE.get_or_init(|| {
        std::process::Command::new("fc-match")
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    });
    if !available {
        return EmojiFontConfig::default();
    }
    resolve_emoji_fontconfig_with(query_fc_match, query_fc_list_present)
}

#[cfg(not(unix))]
fn system_emoji_fontconfig() -> EmojiFontConfig {
    EmojiFontConfig::default()
}

fn build_emoji_fallback_names(cfg: &EmojiFontConfig) -> Vec<String> {
    let mut out = Vec::new();
    push_unique_ci(&mut out, "Noto Sans");
    for family in &cfg.preferred_families {
        push_unique_ci(&mut out, family);
    }
    for default_emoji in ["Noto Color Emoji", "Apple Color Emoji"] {
        if !cfg
            .rejected_families
            .contains(&default_emoji.to_ascii_lowercase())
        {
            push_unique_ci(&mut out, default_emoji);
        }
    }
    for tail in [
        "DejaVu Sans",
        "FreeSans",
        "Noto Sans Mono",
        "DejaVu Sans Mono",
        "FreeMono",
        "Noto Sans Symbols",
        "Noto Sans Symbols2",
    ] {
        push_unique_ci(&mut out, tail);
    }
    out
}

fn apply_emoji_fontconfig_to_db(db: &mut fontdb::Database, cfg: &EmojiFontConfig) {
    if !cfg.rejected_families.is_empty() {
        let to_remove: Vec<fontdb::ID> = db
            .faces()
            .filter(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| cfg.rejected_families.contains(&name.to_ascii_lowercase()))
            })
            .map(|face| face.id)
            .collect();
        for id in to_remove {
            db.remove_face(id);
        }
    }

    for file in &cfg.preferred_files {
        if !file.is_file() {
            continue;
        }
        let target_canon = std::fs::canonicalize(file).unwrap_or_else(|_| file.clone());
        let already_loaded = db.faces().any(|face| {
            if let fontdb::Source::File(existing) = &face.source {
                let canon = std::fs::canonicalize(existing).unwrap_or_else(|_| existing.clone());
                canon == target_canon
            } else {
                false
            }
        });
        if already_loaded {
            continue;
        }
        // Skip loading a duplicate 100MB emoji file when the preferred family
        // is already available in fontdb from another system font directory.
        let family_already_present = cfg.preferred_families.iter().any(|pref| {
            db.faces().any(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(pref))
            })
        });
        if family_already_present {
            continue;
        }
        let _ = db.load_font_file(file);
    }
}

/// Platform fallback with the system fontconfig-resolved color emoji fonts
/// promoted ahead of generic sans fallbacks (DejaVu Sans carries monochrome
/// emoji outlines). Script and forbidden lists delegate unchanged.
struct EmojiFirstFallback(PlatformFallback);

fn system_emoji_fallback_list() -> &'static [&'static str] {
    static FALLBACK: OnceLock<&'static [&'static str]> = OnceLock::new();
    FALLBACK.get_or_init(|| {
        let cfg = system_emoji_fontconfig();
        let leaked: Vec<&'static str> = build_emoji_fallback_names(&cfg)
            .into_iter()
            .map(|s| &*Box::leak(s.into_boxed_str()))
            .collect();
        Box::leak(leaked.into_boxed_slice())
    })
}

impl Fallback for EmojiFirstFallback {
    fn common_fallback(&self) -> &'static [&'static str] {
        #[cfg(unix)]
        {
            system_emoji_fallback_list()
        }
        #[cfg(not(unix))]
        {
            static PLATFORM: PlatformFallback = PlatformFallback;
            PLATFORM.common_fallback()
        }
    }

    fn forbidden_fallback(&self) -> &'static [&'static str] {
        static PLATFORM: PlatformFallback = PlatformFallback;
        PLATFORM.forbidden_fallback()
    }

    fn script_fallback(
        &self,
        script: unicode_script::Script,
        locale: &str,
    ) -> &'static [&'static str] {
        static PLATFORM: PlatformFallback = PlatformFallback;
        PLATFORM.script_fallback(script, locale)
    }
}

struct Fonts {
    system: FontSystem,
    swash: SwashCache,
    rond_scale: swash::scale::ScaleContext,
    has_sans: bool,
    has_display: bool,
    has_ui: bool,
    has_mono: bool,
    has_icons: bool,
    sans_family: Option<String>,
    mono_family: Option<String>,
    /// Lower-cased emoji family aliases resolved from system fontconfig
    /// (e.g. `noto color emoji` / `noto sans emoji` -> `Apple Color Emoji`).
    emoji_aliases: HashMap<String, String>,
    /// Lower-cased family names whose faces carry a `wght` axis.
    /// Variable families take exact (25-snapped) weights in shaping,
    /// like the Flex brand, instead of Qt named-weight quantization.
    variable_families: HashSet<String>,
    /// Lucid `Theme.fontScale` (`font_scale * 0.9 * ui_scale`), pushed
    /// by the shell via `Renderer::set_type_scale`; used to recover
    /// authored role sizes for LText tracking. Defaults to the 0.9
    /// type baseline at 1.0x scales.
    type_scale: f32,
}

impl Fonts {
    fn new() -> Self {
        let mut sources = Vec::with_capacity(4 + IconVariant::ALL.len());
        for bytes in [BUNDLED_UI, BUNDLED_DISPLAY, BUNDLED_MONO, BUNDLED_SANS] {
            sources.push(fontdb::Source::Binary(std::sync::Arc::new(bytes.to_vec())));
        }
        for variant in IconVariant::ALL {
            sources.push(fontdb::Source::Binary(std::sync::Arc::new(
                variant.font_bytes().to_vec(),
            )));
        }
        // Built manually so emoji fallback follows system fontconfig
        // (including substitutions and <rejectfont>) and stays ahead of
        // DejaVu Sans monochrome outlines.
        let emoji_cfg = system_emoji_fontconfig();
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        apply_emoji_fontconfig_to_db(&mut db, &emoji_cfg);
        for source in sources {
            db.load_font_source(source);
        }
        let variable_families = register_variable_weights(&mut db);
        db.set_monospace_family("Noto Sans Mono");
        db.set_sans_serif_family("Open Sans");
        db.set_serif_family("DejaVu Serif");
        let locale = std::env::var("LC_ALL")
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| std::env::var("LANG").ok().filter(|v| !v.is_empty()))
            .map(|v| v.split('.').next().unwrap_or("en-US").replace('_', "-"))
            .unwrap_or_else(|| "en-US".to_owned());
        let system = FontSystem::new_with_locale_and_db_and_fallback(
            locale,
            db,
            EmojiFirstFallback(PlatformFallback),
        );

        let mut has_sans = false;
        let mut has_display = false;
        let mut has_ui = false;
        let mut has_mono = false;
        let mut has_icons = false;
        for face in system.db().faces() {
            for (name, _) in &face.families {
                if name.eq_ignore_ascii_case("Google Sans Flex") {
                    has_sans = true;
                }
                if name.eq_ignore_ascii_case("Fredoka") {
                    has_display = true;
                }
                if name.eq_ignore_ascii_case("Figtree") {
                    has_ui = true;
                }
                if name.eq_ignore_ascii_case("Google Sans Code") {
                    has_mono = true;
                }
                if IconVariant::ALL
                    .iter()
                    .any(|variant| name.eq_ignore_ascii_case(variant.family_name()))
                {
                    has_icons = true;
                }
            }
        }

        Self {
            system,
            swash: SwashCache::new(),
            rond_scale: swash::scale::ScaleContext::new(),
            has_sans,
            has_display,
            has_ui,
            has_mono,
            has_icons,
            // Lucid's default fontFamily resolves ""/"Google Sans" to
            // the bundled Flex brand, so that is the pre-config state.
            sans_family: if has_sans {
                Some(crate::typography::BRAND_FAMILY.to_owned())
            } else {
                None
            },
            mono_family: None,
            emoji_aliases: emoji_cfg.family_aliases,
            variable_families,
            type_scale: 0.9,
        }
    }
}

// cosmic-text 0.18 requires an exact metadata weight match before it tries
// the requested family. fontdb exposes variable fonts as a single face,
// typically weight 400, so bold text otherwise silently falls back to an
// unrelated static font. Register aliases for the weights we request; the
// underlying variable face and its actual wght axis remain unchanged.
fn register_variable_weights(db: &mut fontdb::Database) -> HashSet<String> {
    use cosmic_text::skrifa::{FontRef, MetadataProvider, Tag};
    let mut variable_families = HashSet::new();
    let faces: Vec<_> = db.faces().cloned().collect();
    for face in faces {
        let range = db
            .with_face_data(face.id, |data, index| {
                let font = FontRef::from_index(data, index).ok()?;
                let axis = font.axes().get_by_tag(Tag::new(b"wght"))?;
                Some((axis.min_value(), axis.max_value()))
            })
            .flatten();
        let Some((min, max)) = range else { continue };
        for (name, _) in &face.families {
            variable_families.insert(name.trim().to_ascii_lowercase());
        }
        let flex = face
            .families
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("Google Sans Flex"));
        // Every variable face (not just the Flex brand) gets step-25
        // aliases: shaping paths that pass raw weights (450/560/640…)
        // must still land on the requested family instead of falling
        // back to an unrelated static font.
        let _ = flex;
        let weights: Vec<u16> = (1..=40).map(|n| n * 25).collect();
        for weight in weights {
            if weight == face.weight.0 || (weight as f32) < min || (weight as f32) > max {
                continue;
            }
            let mut alias = face.clone();
            alias.weight = fontdb::Weight(weight);
            db.push_face_info(alias);
        }
    }
    variable_families
}

/// Returns None for software and CPU adapters so they can never be selected.
fn hardware_rank(info: &wgpu::AdapterInfo) -> Option<u8> {
    if info.backend != wgpu::Backend::Vulkan {
        return None;
    }
    let name = info.name.to_ascii_lowercase();
    if ["llvmpipe", "lavapipe", "swiftshader", "softpipe"]
        .iter()
        .any(|marker| name.contains(marker))
    {
        return None;
    }
    match info.device_type {
        wgpu::DeviceType::Cpu => None,
        wgpu::DeviceType::DiscreteGpu => Some(0),
        wgpu::DeviceType::IntegratedGpu => Some(1),
        wgpu::DeviceType::VirtualGpu => Some(2),
        wgpu::DeviceType::Other => Some(3),
    }
}

fn pick_adapter(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'static>>,
) -> Result<wgpu::Adapter, RenderError> {
    let preferred_pci = atomical::SharedStateReader::open_default()
        .map(|reader| reader.read())
        .filter(|snap| snap.is_compositor_alive() && snap.gpu_vendor != 0 && snap.gpu_device != 0)
        .map(|snap| (snap.gpu_vendor, snap.gpu_device));
    let mut best: Option<(u8, wgpu::Adapter)> = None;
    for adapter in instance.enumerate_adapters(wgpu::Backends::VULKAN) {
        let info = adapter.get_info();
        let Some(mut rank) = hardware_rank(&info) else {
            continue;
        };
        if let Some(surface) = surface {
            if !adapter.is_surface_supported(surface) {
                continue;
            }
        }
        // Match the compositor's active GPU so hybrid laptops avoid cross-GPU PRIME copies.
        if preferred_pci == Some((info.vendor, info.device)) {
            rank = 0;
        } else if preferred_pci.is_some() {
            rank = rank.saturating_add(10);
        }
        if best.as_ref().is_none_or(|(best_rank, _)| rank < *best_rank) {
            best = Some((rank, adapter));
        }
    }
    best.map(|(_, adapter)| adapter).ok_or_else(|| {
        RenderError::new(
            "no hardware Vulkan adapter can present to this surface; refusing CPU/software rendering",
        )
    })
}

fn log_adapter(info: &wgpu::AdapterInfo) {
    let summary = AdapterSummary {
        name: info.name.clone(),
        device_type: info.device_type,
        driver: info.driver.clone(),
        driver_info: info.driver_info.clone(),
    };
    eprintln!("Bwliss renderer: Vulkan — {summary}");
}

fn physical_dim(logical: u32, scale: f64) -> u32 {
    ((logical.max(1) as f64) * scale).round().max(1.0) as u32
}

/// Physical draw rect + corner radius for the backdrop instance. Without a
/// placement the texture covers the whole target; with one it is scaled
/// into that logical rect at the target's output scale.
fn backdrop_draw_rect(
    config_w: u32,
    config_h: u32,
    scale: f64,
    placement: Option<([f32; 4], f32)>,
) -> ([f32; 4], f32) {
    let scale = scale as f32;
    match placement {
        Some(([x, y, w, h], radius)) if w > 0.0 && h > 0.0 => (
            [x * scale, y * scale, w * scale, h * scale],
            (radius * scale).clamp(0.0, w.min(h) * scale * 0.5),
        ),
        _ => ([0.0, 0.0, config_w as f32, config_h as f32], 0.0),
    }
}

/// An offscreen RGBA8 sRGB image returned by [`Renderer::render_to_image`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedImage {
    /// Width in logical pixels.
    pub width: u32,
    /// Height in logical pixels.
    pub height: u32,
    /// Row-major, tightly packed RGBA8 pixels.
    pub rgba: Vec<u8>,
}

impl RenderedImage {
    /// Encodes the image as PNG and returns the bytes.
    pub fn to_png(&self) -> Result<Vec<u8>, RenderError> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .map_err(|err| RenderError::new(format!("PNG header failed: {err}")))?;
            writer
                .write_image_data(&self.rgba)
                .map_err(|err| RenderError::new(format!("PNG encode failed: {err}")))?;
        }
        Ok(out)
    }

    /// Writes the image to `path` as a PNG file.
    pub fn save_png(&self, path: impl AsRef<std::path::Path>) -> Result<(), RenderError> {
        let bytes = self.to_png()?;
        std::fs::write(path.as_ref(), bytes)
            .map_err(|err| RenderError::new(format!("PNG write failed: {err}")))
    }

    /// Returns the pixel at `(x, y)` as `[r, g, b, a]`.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = ((y * self.width + x) * 4) as usize;
        self.rgba
            .get(index..index + 4)
            .map(|p| [p[0], p[1], p[2], p[3]])
    }
}

/// A configured Wayland surface presentation target.
pub struct SurfaceTarget {
    blur: Option<BlurLayer>,
    backdrop: Option<wgpu::BindGroup>,
    /// Logical `[x, y, w, h]` + corner radius for the backdrop texture;
    /// `None` stretches it over the whole target.
    backdrop_rect: Option<([f32; 4], f32)>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    multisampled: Option<wgpu::TextureView>,
    /// Logical width of the surface.
    pub logical_w: u32,
    /// Logical height of the surface.
    pub logical_h: u32,
    /// Scale factor.
    pub scale: f64,
}

struct BlurLayer {
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    raw_view: wgpu::TextureView,
    raw_binding: wgpu::BindGroup,
    h_view: wgpu::TextureView,
    h_binding: wgpu::BindGroup,
}

impl SurfaceTarget {
    /// Physical pixel dimensions `(width, height)` of the configured surface.
    pub fn physical_size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Updates logical size and/or scale, reconfiguring only when needed.
    pub fn resize(&mut self, device: &wgpu::Device, logical_w: u32, logical_h: u32, scale: f64) {
        if physical_dim(logical_w, scale) != self.config.width
            || physical_dim(logical_h, scale) != self.config.height
        {
            self.blur = None;
        }
        let logical_w = logical_w.max(1);
        let logical_h = logical_h.max(1);
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let physical_w = physical_dim(logical_w, scale);
        let physical_h = physical_dim(logical_h, scale);
        self.logical_w = logical_w;
        self.logical_h = logical_h;
        self.scale = scale;
        if self.config.width != physical_w || self.config.height != physical_h {
            self.multisampled = None;
            self.config.width = physical_w;
            self.config.height = physical_h;
            self.surface.configure(device, &self.config);
        }
    }

    /// Re-applies the current configuration, e.g. after switching devices.
    pub fn reapply(&mut self, device: &wgpu::Device) {
        self.multisampled = None;
        self.blur = None;
        self.surface.configure(device, &self.config);
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ViewportUniform {
    size: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RectInstance {
    rect: [f32; 4],
    radii: [f32; 4],
    color: [f32; 4],
    border_color: [f32; 4],
    border_width: f32,
    mask: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlyphInstance {
    rect: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    /// (left_start, left_end, right_start, right_end) in physical px;
    /// a zero-width pair disables that side.
    fade: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlowGlyphInstance {
    rect: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    params: [f32; 4],
    fade: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ImageInstance {
    rect: [f32; 4],
    uv: [f32; 4],
    alpha: f32,
    radius: f32,
    monochrome: f32,
    tint: [f32; 4],
    cutout_rect: [f32; 4],
    cutout_radius: f32,
    rotation: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Card3dInstance {
    bounds: [f32; 4],
    center_focal: [f32; 4],
    cam_radius_border: [f32; 4],
    right_halfw: [f32; 4],
    down_halfh: [f32; 4],
    normal_alpha: [f32; 4],
    uv: [f32; 4],
    fx: [f32; 4],
    fx2: [f32; 4],
    border_color: [f32; 4],
    rim_shadowy: [f32; 4],
    overlay: [f32; 4],
}

const CARD3D_INSTANCE_BYTES: usize = std::mem::size_of::<Card3dInstance>();

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MarkInstance {
    rect: [f32; 4],
    color: [f32; 4],
    /// 0.0 = flat tint through the alpha mask, 1.0 = original gradient.
    mode: f32,
    _pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShapeVertex {
    pos: [f32; 2],
    color: [f32; 4],
}

const SHAPE_VERTEX_BYTES: usize = std::mem::size_of::<ShapeVertex>();

#[derive(Default)]
struct FrameData {
    clip: Option<[u32; 4]>,
    rects: Vec<RectInstance>,
    shape_vertices: Vec<ShapeVertex>,
    images: Vec<ImageInstance>,
    card3ds: Vec<Card3dInstance>,
    marks: Vec<MarkInstance>,
    compact_marks: Vec<MarkInstance>,
    glyphs: Vec<GlyphInstance>,
    /// Colour-emoji glyph instances, appended after `glyphs` in the
    /// shared glyph instance buffer and drawn with the colour pipeline.
    color_glyphs: Vec<GlyphInstance>,
    glow_glyphs: Vec<GlowGlyphInstance>,
}

const MARK_INSTANCE_BYTES: usize = std::mem::size_of::<MarkInstance>();
const GLOW_GLYPH_INSTANCE_BYTES: usize = std::mem::size_of::<GlowGlyphInstance>();

#[derive(Clone, Copy)]
struct AtlasGlyph {
    uv: [f32; 4],
    left: i32,
    top: i32,
    w: f32,
    h: f32,
    /// True for colour-emoji glyphs: `uv` addresses the RGBA colour
    /// atlas and the entry is drawn with the colour text pipeline
    /// instead of sampling the mask atlas.
    color: bool,
}

#[derive(Clone, Copy)]
struct AtlasImage {
    uv: [f32; 4],
    _w: u32,
    _h: u32,
}

struct AtlasAlloc {
    size: u32,
    next_x: u32,
    next_y: u32,
    row_h: u32,
}

impl AtlasAlloc {
    fn new(size: u32) -> Self {
        Self {
            size,
            next_x: 0,
            next_y: 0,
            row_h: 0,
        }
    }

    fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let pw = w.saturating_add(1);
        let ph = h.saturating_add(1);
        if pw > self.size || ph > self.size {
            return None;
        }
        if self.next_x.saturating_add(pw) > self.size {
            self.next_x = 0;
            self.next_y = self.next_y.saturating_add(self.row_h);
            self.row_h = 0;
        }
        if self.next_y.saturating_add(ph) > self.size {
            return None;
        }
        let at = (self.next_x, self.next_y);
        self.next_x += pw;
        self.row_h = self.row_h.max(ph);
        Some(at)
    }
}

const SHAPED_CACHE_MAX_ENTRIES: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ShapeParams {
    size_bits: u32,
    scale_bits: u32,
    weight: u16,
    family: FontFamily,
    anchor: TextAnchor,
    wrap_width_bits: Option<u32>,
    tabular: bool,
    tracking_bits: Option<u32>,
}

#[derive(Clone, Debug)]
struct ShapedRun {
    line_w: f32,
    line_y: f32,
    glyphs: Vec<LayoutGlyph>,
}

#[derive(Default)]
struct TextShapeCache {
    by_text: HashMap<String, Vec<(ShapeParams, Arc<[ShapedRun]>)>>,
    entries: usize,
}

impl TextShapeCache {
    fn get(&self, text: &str, params: &ShapeParams) -> Option<Arc<[ShapedRun]>> {
        self.by_text
            .get(text)?
            .iter()
            .find(|(candidate, _)| candidate == params)
            .map(|(_, runs)| Arc::clone(runs))
    }

    fn insert(&mut self, text: String, params: ShapeParams, runs: Arc<[ShapedRun]>) {
        if self.entries >= SHAPED_CACHE_MAX_ENTRIES {
            self.by_text.clear();
            self.entries = 0;
        }
        let bucket = self.by_text.entry(text).or_default();
        if let Some((_, existing)) = bucket
            .iter_mut()
            .find(|(candidate, _)| *candidate == params)
        {
            *existing = runs;
        } else {
            bucket.push((params, runs));
            self.entries += 1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn shape_text(
    fonts: &mut Fonts,
    text: &str,
    size: f32,
    weight: u16,
    role: FontFamily,
    family: Family<'_>,
    scale: f32,
    wrap_width: Option<f32>,
    tabular: bool,
    tracking_override: Option<f32>,
) -> Vec<ShapedRun> {
    let metrics = Metrics::new(size, size * LINE_HEIGHT_FACTOR);
    let mut buffer = Buffer::new(&mut fonts.system, metrics);
    match wrap_width {
        Some(width) => {
            buffer.set_wrap(&mut fonts.system, Wrap::Word);
            buffer.set_size(&mut fonts.system, Some(width), None);
        }
        None => {
            buffer.set_wrap(&mut fonts.system, Wrap::None);
            buffer.set_size(&mut fonts.system, None, None);
        }
    }
    let logical_size = size / scale.max(0.1);
    // Lucid shaping (LText.qml + Theme.axes): the bundled Flex brand
    // keeps its exact role weight snapped to 25-step `wght` values;
    // every other family quantizes to Qt's named weights, which
    // cosmic-text then applies as the variable `wght` (Allo Variable
    // live). Icons keep their raw weight. Tracking follows the
    // label/display authored-size rules, converted px -> em.
    let flex = match &family {
        Family::Name(name) => {
            // Flex brand keeps exact weights; so does any family with
            // a real `wght` axis (Allo Variable, Inter Variable, …):
            // cosmic/swash applies the exact variation, and Qt-style
            // quantization only ever rounds those weights down to a
            // named instance the font does not need.
            crate::typography::is_flex_family(name, fonts.has_sans)
                || fonts
                    .variable_families
                    .contains(&name.trim().to_ascii_lowercase())
        }
        _ => false,
    };
    let effective_weight = if role == FontFamily::Icons {
        weight
    } else {
        crate::typography::effective_weight(weight, flex)
    };
    // An explicit Lucid letterSpacing (e.g. the stack clock's
    // `-round(unit * 0.03)` px) wins over the role-size heuristic.
    let tracking = tracking_override.unwrap_or_else(|| {
        crate::typography::tracking_em(
            role == FontFamily::Icons,
            weight,
            logical_size,
            fonts.type_scale,
        )
    });
    let family = match family {
        Family::Name(name) => fonts
            .emoji_aliases
            .get(&name.trim().to_ascii_lowercase())
            .map(|resolved| Family::Name(resolved.as_str()))
            .unwrap_or(family),
        other => other,
    };
    let mut attrs = Attrs::new()
        .family(family)
        .weight(Weight(effective_weight))
        // No TrueType hinting: it is defined for integer ppem, but our
        // sizes are frequently fractional (13.5px at the live type
        // scale). Measured on Allo Variable, swash hinting moved ink
        // heights by up to 2px non-monotonically (caps stuck at 9px
        // for 12-13px, jumping to 11px at 13.5px, curved glyphs
        // dropping to 11px at 15px where the outline is 13px), so
        // neighbouring glyphs in one line rendered at visibly
        // different heights. Unhinted AA raster keeps ink
        // proportional to the outline at every size.
        .cache_key_flags(CacheKeyFlags::DISABLE_HINTING)
        .color(CosmicColor::rgba(255, 255, 255, 255));
    if tracking.abs() > 1e-4 {
        attrs = attrs.letter_spacing(tracking);
    }
    // Lucid `LText.tabular` puts `tnum` on the sans family. Mono text
    // keeps its tabular figures as before.
    if tabular || role == FontFamily::Mono {
        let mut features = FontFeatures::new();
        features.enable(FeatureTag::new(b"tnum"));
        attrs = attrs.font_features(features);
    }
    buffer.set_text(&mut fonts.system, text, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut fonts.system, true);

    let mut runs = Vec::new();
    for run in buffer.layout_runs() {
        let glyphs: Vec<LayoutGlyph> = run
            .glyphs
            .iter()
            .filter(|glyph| glyph.glyph_id != 0)
            .cloned()
            .collect();
        if !glyphs.is_empty() {
            runs.push(ShapedRun {
                line_w: run.line_w,
                line_y: run.line_y,
                glyphs,
            });
        }
    }
    runs
}

#[derive(Clone, Copy)]
enum GlyphRaster {
    Ready(AtlasGlyph),
    Skip,
    AtlasFull,
}

mod gpu;
mod renderer_impl;
mod reveal;
mod scene_impl;
mod shaders;
use gpu::Gpu;
pub use reveal::{
    DesktopReveal, RevealBlurConfig, RevealFrame, RevealLayerFrame, RevealLayerSpec,
    RevealWallFrame, RevealWindowFrame, RevealWindowSpec,
};

#[cfg(test)]
mod tests;
