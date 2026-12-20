// SPDX-License-Identifier: Apache-2.0
//! Hardware-Vulkan wgpu UI renderer shared by the bar and Configure System.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use cosmic_text::{
    Attrs, Buffer, Color as CosmicColor, Family, FeatureTag, FontFeatures, FontSystem, LayoutGlyph,
    Metrics, Shaping, SwashCache, SwashContent, Weight, Wrap,
};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

use crate::icons::{IconAsset, IconAxes, IconKey, IconVariant};
use crate::shapes::{self, MaterialShape, ShapeGeometry, ShapeStyle};

use crate::effects::{EffectsError, EffectsGeometry};

pub mod slider;
mod symbols;

pub const LINE_HEIGHT_FACTOR: f32 = 1.32;

const ATLAS_SIZE: u32 = 2048;
/// Icons are packed into a separate 1024² RGBA8 atlas (4 MiB on the GPU).
const IMAGE_ATLAS_SIZE: u32 = 1024;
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
pub struct RenderError(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderOutcome {
    Presented,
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

pub fn rgb(color: [u8; 3], alpha: f32) -> Rgba {
    [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0, alpha]
}

pub fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    [color[0], color[1], color[2], alpha]
}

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

pub fn line_height(size: f32) -> f32 {
    size * LINE_HEIGHT_FACTOR
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontFamily {
    Sans,
    Display,
    Mono,
    Icons,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextAnchor {
    Start,
    Center,
    End,
}

#[derive(Clone, Debug)]
pub struct RectItem {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radii: [f32; 4],
    pub fill: Rgba,
    pub border: Option<(f32, Rgba)>,
    pub mask: RectMask,
}

#[derive(Clone, Copy, Debug, Default)]
pub enum RectMask {
    #[default]
    None,
    FillFromBottom(f32),
    Circle { center: (f32, f32), radius: f32 },
    VerticalAlpha([f32; 3]),
}

impl RectMask {
    fn shader_values(self, w: f32, h: f32, scale: f32) -> [f32; 3] {
        match self {
            Self::None => [0.0; 3],
            Self::FillFromBottom(fraction) => [(0.5 - fraction) * h * scale, 0.0, -1.0],
            Self::Circle { center: (x, y), radius } => [
                (x - w * 0.5) * scale,
                (y - h * 0.5) * scale,
                radius * scale,
            ],
            Self::VerticalAlpha([top, middle, bottom]) => [top, middle, -2.0 - bottom],
        }
    }
}

/// Axis-aligned logical-pixel rectangle used by hit testing and layout.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self { Self { x, y, w, h } }
    pub fn right(self) -> f32 { self.x + self.w }
    pub fn bottom(self) -> f32 { self.y + self.h }
    pub fn cx(self) -> f32 { self.x + self.w * 0.5 }
    pub fn cy(self) -> f32 { self.y + self.h * 0.5 }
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
pub struct MaterialRipple {
    bounds: Rect,
    origin: (f32, f32),
    radius: f32,
    started: std::time::Instant,
}

impl MaterialRipple {
    pub fn new(bounds: Rect, point: (f32, f32), radius: f32) -> Self {
        Self {
            bounds,
            origin: (point.0 - bounds.x, point.1 - bounds.y),
            radius,
            started: std::time::Instant::now(),
        }
    }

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
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, self.radius, with_alpha(tint, 0.12 * (1.0 - fade)));
        if let Some(item) = scene.rects.get_mut(first) {
            item.mask = RectMask::Circle { center: self.origin, radius: rect.w.hypot(rect.h) * grow };
        }
        true
    }
}

#[derive(Clone, Debug)]
pub struct TextItem {
    /// Left edge, or the anchor point for centred/end-aligned text.
    pub x: f32,
    /// Top of the first line box. For [`FontFamily::Icons`] items this is
    /// instead the top of the em box: Material Symbols glyphs are centred
    /// in the em, and the symbol path places the em box at y with no
    /// line-height inset (so icon callers pass centre − size/2, not a
    /// text-vcentred line-box top).
    pub y: f32,
    pub text: String,
    pub size: f32,
    pub weight: u16,
    pub color: Rgba,
    pub family: FontFamily,
    pub anchor: TextAnchor,
    /// When set, the text wraps at this width (logical pixels).
    pub max_width: Option<f32>,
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
}

/// A native desktop icon drawn from a cached premultiplied RGBA asset. The
/// scene rectangle is the target box; the asset's pixels are sampled directly.
#[derive(Clone, Debug)]
pub struct ImageItem {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub asset: Arc<IconAsset>,
    pub alpha: f32,
    /// Corner radius in logical pixels (0 = square corners).
    pub radius: f32,
    tint: [f32; 4],
    monochrome: bool,
    /// Optional inverted rounded-rect alpha cutout `[cx, cy, half_w, half_h, radius]`
    /// in local logical pixels relative to image center.
    cutout: Option<[f32; 5]>,
}

/// The brand mark rendered from the embedded SVG. `tint` is a flat sRGB color
/// applied through the SVG's original alpha mask (keeping cut-outs); `None`
/// draws the exact gradient artwork.
#[derive(Clone, Debug)]
pub struct MarkItem {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub tint: Option<[u8; 3]>,
    pub alpha: f32,
}

/// Monochrome compact Bwliss glyph from the supplied `bwliss-white.svg`.
#[derive(Clone, Debug)]
pub struct CompactMarkItem {
    pub x: f32,
    pub y: f32,
    pub height: f32,
    pub tint: [u8; 3],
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
        from: MaterialShape,
        to: MaterialShape,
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
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub source: ShapeSource,
    pub fill: Rgba,
    /// Border `(width, color)` drawn as a centered stroke after the fill.
    pub border: Option<(f32, Rgba)>,
    /// Rotation in degrees around the outline centroid, applied before the
    /// normalized outline is mapped into `(x, y, w, h)` (like AndroidX
    /// `ToPath(startAngle)`).
    pub rotation: f32,
}

/// Painter's-ordered-friendly scene: rounded rectangles paint first, then
/// Material shapes/morphs, then images, then the brand marks, then text.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    foreground_blur: Option<(Box<Scene>, f32)>,
    pub clear: Rgba,
    pub clip: Option<[f32; 4]>,
    pub rects: Vec<RectItem>,
    pub shapes: Vec<ShapeItem>,
    pub images: Vec<ImageItem>,
    pub marks: Vec<MarkItem>,
    pub compact_marks: Vec<CompactMarkItem>,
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
                let mesh = shapes::stroke_outline(&pixel, border_width * scale, style);
                let color = transform(border_color);
                for &index in &mesh.indices {
                    if let Some(&pos) = mesh.vertices.get(index as usize) {
                        vertices.push(ShapeVertex { pos, color });
                    }
                }
            }
        }
    }
    vertices
}

#[derive(Clone, Debug)]
pub struct AdapterSummary {
    pub name: String,
    pub device_type: wgpu::DeviceType,
    pub driver: String,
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

pub struct Renderer {
    instance: wgpu::Instance,
    gpu: Gpu,
    fonts: Fonts,
    geometry: EffectsGeometry,
}

struct Fonts {
    system: FontSystem,
    swash: SwashCache,
    has_sans: bool,
    has_display: bool,
    has_ui: bool,
    has_mono: bool,
    has_icons: bool,
    sans_family: Option<String>,
    mono_family: Option<String>,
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
        let mut system = FontSystem::new_with_fonts(sources);
        system.db_mut().load_system_fonts();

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
            type_scale: 0.9,
        }
    }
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
    let mut best: Option<(u8, wgpu::Adapter)> = None;
    for adapter in instance.enumerate_adapters(wgpu::Backends::VULKAN) {
        let info = adapter.get_info();
        let Some(rank) = hardware_rank(&info) else {
            continue;
        };
        if let Some(surface) = surface {
            if !adapter.is_surface_supported(surface) {
                continue;
            }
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
    pub width: u32,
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
        self.rgba.get(index..index + 4).map(|p| [p[0], p[1], p[2], p[3]])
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
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
}

struct BlurLayer {
    raw_view: wgpu::TextureView,
    raw_binding: wgpu::BindGroup,
    h_view: wgpu::TextureView,
    h_binding: wgpu::BindGroup,
}

impl SurfaceTarget {
    /// Updates logical size and/or scale, reconfiguring only when needed.
    pub fn resize(&mut self, device: &wgpu::Device, logical_w: u32, logical_h: u32, scale: f64) {
        if physical_dim(logical_w, scale) != self.config.width
            || physical_dim(logical_h, scale) != self.config.height
        {
            self.blur = None;
        }
        let logical_w = logical_w.max(1);
        let logical_h = logical_h.max(1);
        let scale = if scale.is_finite() && scale >= 1.0 {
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
}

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
    marks: Vec<MarkInstance>,
    compact_marks: Vec<MarkInstance>,
    glyphs: Vec<GlyphInstance>,
}

const MARK_INSTANCE_BYTES: usize = std::mem::size_of::<MarkInstance>();

#[derive(Clone, Copy)]
struct AtlasGlyph {
    uv: [f32; 4],
    left: i32,
    top: i32,
    w: f32,
    h: f32,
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
            crate::typography::is_flex_family(name, fonts.has_sans)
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
    let mut attrs = Attrs::new()
        .family(family)
        .weight(Weight(effective_weight))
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
mod scene_impl;
mod shaders;
use gpu::Gpu;

#[cfg(test)]
mod tests;

