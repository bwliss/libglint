// SPDX-License-Identifier: Apache-2.0
//! Hardware-Vulkan wgpu UI renderer shared by the bar and.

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

pub const LINE_HEIGHT_FACTOR: f32 = 1.32;

const ATLAS_SIZE: u32 = 1024;

const IMAGE_ATLAS_SIZE: u32 = 2048;

const COLOR_ATLAS_SIZE: u32 = 1024;
const RECT_INSTANCE_BYTES: usize = std::mem::size_of::<RectInstance>();
const GLYPH_INSTANCE_BYTES: usize = std::mem::size_of::<GlyphInstance>();
const IMAGE_INSTANCE_BYTES: usize = std::mem::size_of::<ImageInstance>();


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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IconRenderStats {

    pub requests: u64,

    pub hits: u64,

    pub misses: u64,

    pub rasterized: u64,

    pub evictions: u64,

    pub clears: u64,

    pub cache_entries: usize,

    pub cache_capacity: usize,
}

impl IconRenderStats {

    pub fn hit_rate(&self) -> f32 {
        if self.requests == 0 {
            0.0
        } else {
            (self.hits as f64 / self.requests as f64) as f32
        }
    }
}

pub type Rgba = [f32; 4];

pub fn hex(hex: u32, alpha: f32) -> Rgba {
    [
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
        alpha,
    ]
}

pub fn rgb(color: [u8; 3], alpha: f32) -> Rgba {
    [
        color[0] as f32 / 255.0,
        color[1] as f32 / 255.0,
        color[2] as f32 / 255.0,
        alpha,
    ]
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

    Circle {

        center: (f32, f32),

        radius: f32,
    },

    VerticalAlpha([f32; 3]),

    SoftShadow(f32),

    EdgeVignette(f32),

    RingArc {

        start: f32,

        sweep: f32,
    },

    RadialVignette {

        center_ratio: f32,
    },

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

            Self::SoftShadow(sigma) => [sigma * scale, 0.0, -10.0],
            Self::EdgeVignette(reach) => [reach * scale, 0.0, -20.0],

            Self::RingArc { start, sweep } => [start, sweep, -30.0],
            Self::RadialVignette { center_ratio } => [center_ratio.clamp(0.0, 1.0), 0.0, -40.0],
            Self::CheckMark(progress) => [progress.clamp(0.0, 1.0), 0.0, -50.0],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {

    pub x: f32,

    pub y: f32,

    pub w: f32,

    pub h: f32,
}

impl Rect {

    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

pub trait RippleTiming {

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

pub struct TextGlow {

    pub color: Rgba,

    pub radius: f32,

    pub intensity: f32,
}

#[derive(Clone, Debug)]

pub struct TextItem {

    pub x: f32,

    pub y: f32,

    pub text: String,

    pub size: f32,

    pub weight: u16,

    pub color: Rgba,

    pub family: FontFamily,

    pub anchor: TextAnchor,

    pub max_width: Option<f32>,

    pub symbol_filled: bool,

    pub icon_variant: IconVariant,

    pub icon_fill: Option<f32>,

    pub icon_grad: f32,

    pub icon_opsz: Option<f32>,

    pub icon_weight: Option<u16>,

    pub tabular: bool,

    pub tracking_em: Option<f32>,

    pub fade_right: Option<(f32, f32)>,

    pub fade_left: Option<(f32, f32)>,

    pub rond: f32,

    pub scale: f32,

    pub pin_subpixel: bool,

    pub glyph_wave: Option<TextGlyphWave>,

    pub glow: Option<TextGlow>,
}

#[derive(Clone, Copy, Debug)]
pub struct TextGlyphWave {

    pub frac: f32,

    pub amp: f32,

    pub glow_weight: f32,
}

#[derive(Clone, Debug)]
pub struct Card3dItem {

    pub center: [f32; 3],

    pub size: [f32; 2],

    pub camera: [f32; 2],

    pub focal: f32,

    pub rot_x: f32,

    pub rot_y: f32,

    pub radius: f32,

    pub asset: Arc<IconAsset>,

    pub crop: Option<[f32; 4]>,

    pub alpha: f32,

    pub blur: f32,

    pub dim_near: f32,

    pub dim_far: f32,

    pub grad_dir: f32,

    pub desat: f32,

    pub sheen: f32,

    pub shadow_alpha: f32,

    pub shadow_blur: f32,

    pub shadow_offset_y: f32,

    pub border_width: f32,

    pub border_color: Rgba,

    pub rim_color: [f32; 3],

    pub overlay: Rgba,

    pub clip: Option<[f32; 4]>,
}

impl Card3dItem {

    pub fn basis(&self) -> ([f32; 3], [f32; 3], [f32; 3]) {
        let (sx, cx) = self.rot_x.sin_cos();
        let (sy, cy) = self.rot_y.sin_cos();
        let right = [cy, 0.0, sy];
        let down = [-sy * sx, cx, cy * sx];
        let normal = [sy * cx, sx, -cy * cx];
        (right, down, normal)
    }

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

#[derive(Clone, Debug)]
pub struct ImageItem {

    pub x: f32,

    pub y: f32,

    pub w: f32,

    pub h: f32,

    pub asset: Arc<IconAsset>,

    pub alpha: f32,

    pub radius: f32,

    pub rotation: f32,
    tint: [f32; 4],
    monochrome: bool,

    crop: Option<[f32; 4]>,

    cutout: Option<[f32; 5]>,
}

#[derive(Clone, Debug)]
pub struct MarkItem {

    pub x: f32,

    pub y: f32,

    pub size: f32,

    pub tint: Option<[u8; 3]>,

    pub alpha: f32,
}

#[derive(Clone, Debug)]
pub struct CompactMarkItem {

    pub x: f32,

    pub y: f32,

    pub height: f32,

    pub tint: [u8; 3],

    pub alpha: f32,
}

#[derive(Clone, Debug)]
pub enum ShapeSource {

    Shape(MaterialShape),

    Morph {

        from: MaterialShape,

        to: MaterialShape,

        progress: f32,
    },

    Outline(Arc<ShapeGeometry>),
}

impl ShapeSource {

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

#[derive(Clone, Debug)]
pub struct ShapeItem {

    pub x: f32,

    pub y: f32,

    pub w: f32,

    pub h: f32,

    pub source: ShapeSource,

    pub fill: Rgba,

    pub border: Option<(f32, Rgba)>,

    pub rotation: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlurClip {

    pub rect: [f32; 4],

    pub radius: f32,

    pub feather: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Scene {

    foreground_blur: Option<(Box<Scene>, f32, Option<BlurClip>, f32)>,

    pub clear: Rgba,

    pub clip: Option<[f32; 4]>,

    pub rects: Vec<RectItem>,

    pub shapes: Vec<ShapeItem>,

    pub images: Vec<ImageItem>,

    pub card3ds: Vec<Card3dItem>,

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

pub fn text_vcenter(center_y: f32, size: f32) -> f32 {
    crate::layout::centered_text_y(center_y, size)
}

pub fn icon_vcenter(center_y: f32, size: f32) -> f32 {
    crate::layout::centered_icon_y(center_y, size)
}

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

type TextWarmupPayload = (Fonts, Vec<(String, ShapeParams, Arc<[ShapedRun]>)>);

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

        if !present && candidate != "Noto Sans Emoji" {
            cfg.rejected_families.insert(lower);
        }
    }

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
#[cfg(unix)]
fn system_emoji_fontconfig() -> EmojiFontConfig {
    let (emoji_match, probes): (Option<FontconfigMatch>, Vec<(bool, Option<FontconfigMatch>)>) =
        std::thread::scope(|scope| {
            let emoji_handle = scope.spawn(|| query_fc_match("emoji"));
            let handles: Vec<_> = KNOWN_EMOJI_FAMILIES
                .iter()
                .map(|&candidate| {
                    scope.spawn(move || {
                        (query_fc_list_present(candidate), query_fc_match(candidate))
                    })
                })
                .collect();
            let emoji_match = emoji_handle.join().ok().flatten();
            let probes = handles
                .into_iter()
                .map(|h| h.join().unwrap_or((true, None)))
                .collect();
            (emoji_match, probes)
        });
    let mut probe_idx = 0usize;
    let mut match_idx = 0usize;
    resolve_emoji_fontconfig_with(
        |pattern| {
            if pattern == "emoji" {
                emoji_match.clone()
            } else {
                let out = probes.get(match_idx).and_then(|(_, m)| m.clone());
                match_idx += 1;
                out
            }
        },
        |_family| {
            let present = probes.get(probe_idx).map_or(true, |(p, _)| *p);
            probe_idx += 1;
            present
        },
    )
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

#[cfg(unix)]
pub(super) fn query_fc_match_file(pattern: &str) -> Option<PathBuf> {
    let m = query_fc_match(pattern)?;
    let path = PathBuf::from(m.file?);
    path.is_file().then_some(path)
}

#[cfg(not(unix))]
pub(super) fn query_fc_match_file(_pattern: &str) -> Option<PathBuf> {
    None
}

#[cfg(unix)]
pub(super) fn query_fc_list_files(family: &str) -> Vec<(String, PathBuf)> {
    let Ok(output) = std::process::Command::new("fc-list")
        .args(["--format=%{family[0]}\n%{file}\n", family])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    let mut out = Vec::new();
    while let (Some(fam), Some(file)) = (lines.next(), lines.next()) {
        let fam = fam.trim();
        let file = file.trim();
        if !fam.is_empty() && !file.is_empty() {
            let path = PathBuf::from(file);
            if path.is_file() {
                out.push((fam.to_owned(), path));
            }
        }
    }
    out
}

#[cfg(not(unix))]
pub(super) fn query_fc_list_files(_family: &str) -> Vec<(String, PathBuf)> {
    Vec::new()
}

fn script_fallback_bucket(ch: char) -> Option<u32> {
    let cp = ch as u32;
    if cp <= 0x024F {
        return None;
    }
    Some(match cp {
        0x0370..=0x052F => 0x0370,
        0x0590..=0x08FF => 0x0590,
        0x0900..=0x1FFF => 0x0900,
        0x2000..=0x2BFF => 0x2000,
        0x2E80..=0x9FFF | 0xF900..=0xFAFF => 0x4E00,
        0xAC00..=0xD7AF => 0xAC00,
        0xE000..=0xF8FF | 0xF0000..=0x10FFFF => 0xE000,
        _ => cp / 0x1000 * 0x1000,
    })
}

fn load_font_file_once(db: &mut fontdb::Database, loaded: &mut HashSet<PathBuf>, path: &PathBuf) {
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
    if loaded.insert(canon) {
        let _ = db.load_font_file(path);
    }
}

fn load_core_fallback_fonts(
    db: &mut fontdb::Database,
    emoji_cfg: &EmojiFontConfig,
    loaded: &mut HashSet<PathBuf>,
) {
    for file in &emoji_cfg.preferred_files {
        if file.is_file() {
            load_font_file_once(db, loaded, file);
        }
    }
    const PATTERNS: [&str; 6] = [
        "Noto Sans",
        "DejaVu Sans",
        "Noto Sans Mono",
        "DejaVu Sans Mono",
        "Noto Sans Symbols",
        "Noto Sans Symbols2",
    ];
    let paths: Vec<PathBuf> = std::thread::scope(|scope| {
        let handles: Vec<_> = PATTERNS
            .into_iter()
            .map(|pattern| scope.spawn(move || query_fc_match_file(pattern)))
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok().flatten())
            .collect()
    });
    for path in &paths {
        load_font_file_once(db, loaded, path);
    }
}

fn ensure_script_fallback(fonts: &mut Fonts, text: &str) {
    if text.is_ascii() {
        return;
    }
    for ch in text.chars() {
        let Some(bucket) = script_fallback_bucket(ch) else {
            continue;
        };
        if !fonts.loaded_script_buckets.insert(bucket) {
            continue;
        }
        let pattern = format!(":charset={:x}", ch as u32);
        if let Some(path) = query_fc_match_file(&pattern) {
            let db = fonts.system.db_mut();
            load_font_file_once(db, &mut fonts.loaded_font_files, &path);
        }
    }
}

struct Fonts {
    system: FontSystem,
    swash: SwashCache,
    rond_scale: swash::scale::ScaleContext,
    has_sans: bool,
    has_ui: bool,
    has_icons: bool,
    sans_family: Option<String>,
    mono_family: Option<String>,

    emoji_aliases: HashMap<String, String>,

    variable_families: HashSet<String>,
    checked_variable_families: HashSet<String>,
    loaded_font_files: HashSet<PathBuf>,
    loaded_script_buckets: HashSet<u32>,
    loaded_icon_variants: u8,

    type_scale: f32,
}

struct StaticFontBytes(&'static [u8]);

impl AsRef<[u8]> for StaticFontBytes {
    fn as_ref(&self) -> &[u8] {
        self.0
    }
}

impl Fonts {
    fn new() -> Self {
        let mut sources = Vec::with_capacity(4);
        use crate::typography::{
            BRAND_FAMILY, DOCUMENT_FAMILY, DOCUMENT_FONT, INTERFACE_FONT, MONOSPACE_FONT,
            MONOSPACE_ITALIC_FONT, MONO_FAMILY,
        };

        for bytes in [DOCUMENT_FONT, INTERFACE_FONT, MONOSPACE_FONT, MONOSPACE_ITALIC_FONT] {
            sources.push(fontdb::Source::Binary(std::sync::Arc::new(StaticFontBytes(bytes))));
        }

        let emoji_cfg = system_emoji_fontconfig();
        let mut db = fontdb::Database::new();
        let mut loaded_font_files = HashSet::new();
        // load embedded fonts plus a handful of core fallbacks instead of mapping every system font file
        load_core_fallback_fonts(&mut db, &emoji_cfg, &mut loaded_font_files);
        apply_emoji_fontconfig_to_db(&mut db, &emoji_cfg);
        for source in sources {
            db.load_font_source(source);
        }
        let variable_families = register_variable_weights(&mut db);
        db.set_monospace_family(MONO_FAMILY);
        db.set_sans_serif_family(BRAND_FAMILY);
        db.set_serif_family(DOCUMENT_FAMILY);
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
        let mut has_ui = false;
        let has_icons = IconVariant::ALL.iter().any(|variant| variant.font_path().is_some());
        for face in system.db().faces() {
            for (name, _) in &face.families {
                if name.eq_ignore_ascii_case("Allo Variable") {
                    has_sans = true;
                }
                if name.eq_ignore_ascii_case("Figtree") {
                    has_ui = true;
                }
            }
        }

        Self {
            system,
            swash: SwashCache::new(),
            rond_scale: swash::scale::ScaleContext::new(),
            has_sans,
            has_ui,
            has_icons,

            sans_family: if has_sans {
                Some(crate::typography::BRAND_FAMILY.to_owned())
            } else {
                None
            },
            mono_family: None,
            emoji_aliases: emoji_cfg.family_aliases,
            variable_families,
            checked_variable_families: HashSet::new(),
            loaded_font_files,
            loaded_script_buckets: HashSet::new(),
            loaded_icon_variants: 0,
            type_scale: 0.9,
        }
    }

    fn ensure_icon_variant_loaded(&mut self, variant: IconVariant) -> bool {
        let bit = 1u8 << (variant as u8);
        if self.loaded_icon_variants & bit != 0 {
            return true;
        }
        self.loaded_icon_variants |= bit;
        let Some(path) = variant.font_path() else {
            return false;
        };
        let db = self.system.db_mut();
        load_font_file_once(db, &mut self.loaded_font_files, &path);
        true
    }
}

fn register_variable_weights(db: &mut fontdb::Database) -> HashSet<String> {
    use cosmic_text::skrifa::{FontRef, MetadataProvider, Tag};
    let mut variable_families = HashSet::new();
    // only inspect embedded non-icon fonts; touching every system file faults hundreds of MB into RSS
    let faces: Vec<_> = db
        .faces()
        .filter(|face| {
            matches!(face.source, fontdb::Source::Binary(_))
                && !face.families.iter().any(|(name, _)| {
                    crate::icons::IconVariant::ALL
                        .iter()
                        .any(|variant| name.eq_ignore_ascii_case(variant.family_name()))
                })
        })
        .cloned()
        .collect();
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
        let step = 25;
        let mut weight = step;
        while weight <= 1000 {
            if weight != face.weight.0 && (weight as f32) >= min && (weight as f32) <= max {
                let mut alias = face.clone();
                alias.weight = fontdb::Weight(weight);
                db.push_face_info(alias);
            }
            weight += step;
        }
    }
    variable_families
}

fn register_variable_weights_for_family(fonts: &mut Fonts, family_name: &str) {
    use cosmic_text::skrifa::{FontRef, MetadataProvider, Tag};
    let key = family_name.trim().to_ascii_lowercase();
    if key.is_empty() || !fonts.checked_variable_families.insert(key.clone()) {
        return;
    }
    let db = fonts.system.db_mut();
    let faces: Vec<_> = db
        .faces()
        .filter(|face| {
            !matches!(face.source, fontdb::Source::Binary(_))
                && face
                    .families
                    .iter()
                    .any(|(name, _)| name.trim().to_ascii_lowercase() == key)
        })
        .cloned()
        .collect();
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
            fonts
                .variable_families
                .insert(name.trim().to_ascii_lowercase());
        }
        let mut weight = 100;
        while weight <= 1000 {
            if weight != face.weight.0 && (weight as f32) >= min && (weight as f32) <= max {
                let mut alias = face.clone();
                alias.weight = fontdb::Weight(weight);
                db.push_face_info(alias);
            }
            weight += 100;
        }
    }
}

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

/// Vendor and device id of the graphics card KitWM draws with. A picture made on another card
/// would have to be fetched through system memory again for every frame.
#[must_use]
fn compositor_gpu() -> Option<(u32, u32)> {
    atomical::SharedStateReader::open_default()
        .map(|reader| reader.read())
        .filter(|snap| snap.is_compositor_alive() && snap.gpu_vendor != 0 && snap.gpu_device != 0)
        .map(|snap| (snap.gpu_vendor, snap.gpu_device))
}

/// The graphics card to draw with: KitWM's own, or else the fastest one.
///
/// # Errors
///
/// When no hardware adapter can present to `surface`.
pub fn pick_adapter(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'static>>,
) -> Result<wgpu::Adapter, RenderError> {
    let preferred_pci = compositor_gpu();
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
    atomical::log_prod!("glint: vulkan — {summary}");
}

fn physical_dim(logical: u32, scale: f64) -> u32 {
    ((logical.max(1) as f64) * scale).round().max(1.0) as u32
}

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedImage {

    pub width: u32,

    pub height: u32,

    pub rgba: Vec<u8>,
}

pub struct OffscreenTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    blur: Option<BlurLayer>,
    readback: wgpu::Buffer,
    padded_bytes_per_row: u32,
    pub width: u32,
    pub height: u32,
    format: wgpu::TextureFormat,
}

impl RenderedImage {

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

    pub fn save_png(&self, path: impl AsRef<std::path::Path>) -> Result<(), RenderError> {
        let bytes = self.to_png()?;
        std::fs::write(path.as_ref(), bytes)
            .map_err(|err| RenderError::new(format!("PNG write failed: {err}")))
    }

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

pub struct SurfaceTarget {
    blur: Option<BlurLayer>,
    backdrop: Option<wgpu::BindGroup>,

    backdrop_rect: Option<([f32; 4], f32)>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    multisampled: Option<wgpu::TextureView>,

    pub logical_w: u32,

    pub logical_h: u32,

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

    pub fn physical_size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn release_transient_buffers(&mut self) {
        self.multisampled = None;
        self.blur = None;
    }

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

    let flex = match &family {
        Family::Name(name) => {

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

        .cache_key_flags(CacheKeyFlags::DISABLE_HINTING)
        .color(CosmicColor::rgba(255, 255, 255, 255));
    if tracking.abs() > 1e-4 {
        attrs = attrs.letter_spacing(tracking);
    }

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
