// SPDX-License-Identifier: Apache-2.0
//! Native freedesktop icon resolution, SVG/PNG rasterization and bounded cache.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

/// Default theme search order: the current user's GTK theme family first,
/// then hicolor and Adwaita as standard fallbacks.
pub const DEFAULT_PREFERRED_THEMES: [&str; 4] = ["MacTahoe-dark", "MacTahoe", "hicolor", "Adwaita"];

/// Minimum supported icon size.
pub const MIN_ICON_SIZE: u32 = 8;
/// Maximum supported icon size.
pub const MAX_ICON_SIZE: u32 = 512;

const MAX_ICON_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_THEME_INDEX_BYTES: u64 = 1024 * 1024;
const MAX_PNG_DIMENSION: u32 = 1024;
const MAX_PNG_PIXELS: u32 = 1024 * 1024;
/// Maximum accepted encoded raster payload size for the generic decoder.
pub const MAX_RASTER_INPUT_BYTES: usize = 16 * 1024 * 1024;
/// Maximum accepted source width or height for a generic raster decode.
pub const MAX_RASTER_DIMENSION: u32 = 4096;
/// Maximum accepted source pixel count (16M pixels, 64 MiB as RGBA8).
pub const MAX_RASTER_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_CACHE_ASSETS: usize = 256;
const MAX_CACHE_BYTES: usize = 16 * 1024 * 1024;
const MAX_CACHED_REQUESTS: usize = 512;
const MAX_THEME_CACHE: usize = 64;
const MAX_THEME_DEPTH: usize = 32;
const MAX_THEME_DIRECTORIES: usize = 2048;
const MAX_NAME_LEN: usize = 1024;

/// Material Symbols font face used for [`crate::render::FontFamily::Icons`].
///
/// All three official Google Material Symbols variable fonts are bundled;
/// weight (`wght`), fill (`FILL`), grade (`GRAD`) and optical size (`opsz`)
/// axes are applied when rendering icon glyphs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IconVariant {
    /// Outlined symbol design.
    Outlined,
    #[default]
    /// Rounded symbol design.
    Rounded,
    /// Sharp-cornered symbol design.
    Sharp,
}

impl IconVariant {
    /// All bundled Material Symbols faces.
    pub const ALL: [Self; 3] = [Self::Outlined, Self::Rounded, Self::Sharp];

    /// Stable lowercase variant name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Outlined => "outlined",
            Self::Rounded => "rounded",
            Self::Sharp => "sharp",
        }
    }

    /// Font family name inside the bundled Material Symbols variable font.
    pub const fn family_name(self) -> &'static str {
        match self {
            Self::Outlined => "Material Symbols Outlined",
            Self::Rounded => "Material Symbols Rounded",
            Self::Sharp => "Material Symbols Sharp",
        }
    }

    /// Bundled source filename.
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Outlined => "MaterialSymbolsOutlined.ttf",
            Self::Rounded => "MaterialSymbolsRounded.ttf",
            Self::Sharp => "MaterialSymbolsSharp.ttf",
        }
    }

    /// Embedded official Google Material Symbols variable font bytes.
    pub fn font_bytes(self) -> &'static [u8] {
        match self {
            Self::Outlined => include_bytes!("../assets/fonts/MaterialSymbolsOutlined.ttf"),
            Self::Rounded => include_bytes!("../assets/fonts/MaterialSymbolsRounded.ttf"),
            Self::Sharp => include_bytes!("../assets/fonts/MaterialSymbolsSharp.ttf"),
        }
    }
}

/// Minimum Material Symbols FILL axis value.
pub const ICON_FILL_MIN: f32 = 0.0;
/// Maximum Material Symbols FILL axis value.
pub const ICON_FILL_MAX: f32 = 1.0;
/// Default Material Symbols FILL axis value.
pub const ICON_FILL_DEFAULT: f32 = 0.0;
/// Minimum Material Symbols GRAD axis value.
pub const ICON_GRAD_MIN: f32 = -50.0;
/// Maximum Material Symbols GRAD axis value.
pub const ICON_GRAD_MAX: f32 = 200.0;
/// Default Material Symbols GRAD axis value.
pub const ICON_GRAD_DEFAULT: f32 = 0.0;
/// Minimum Material Symbols opsz axis value.
pub const ICON_OPSZ_MIN: f32 = 20.0;
/// Maximum Material Symbols opsz axis value.
pub const ICON_OPSZ_MAX: f32 = 48.0;
/// Default Material Symbols opsz axis value.
pub const ICON_OPSZ_DEFAULT: f32 = 24.0;
/// Minimum Material Symbols wght axis value.
pub const ICON_WEIGHT_MIN: u16 = 100;
/// Maximum Material Symbols wght axis value.
pub const ICON_WEIGHT_MAX: u16 = 700;
/// Default Material Symbols wght axis value.
pub const ICON_WEIGHT_DEFAULT: u16 = 400;
/// Maximum number of cached rasterized Material Symbols glyph masks.
pub const ICON_CACHE_CAPACITY: usize = 512;

/// Public adjustable Material Symbols variation axes.
///
/// The field ranges match the official Google variable fonts exactly:
/// `FILL` 0..=1 (default 0), `GRAD` -50..=200 (default 0), `opsz` 20..=48
/// (default 24) and `wght` 100..=700 (default 400). Values are clamped to
/// those ranges. `opsz: None` follows the rendered pixel size (rounded up and
/// clamped to 20..=48, preserving the default icon behavior); `weight: None`
/// uses the text item's weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconAxes {
    /// FILL axis in `0..=1` (0 outlined, 1 filled).
    pub fill: f32,
    /// GRAD axis in `-50..=200` (0 default; negative thins, positive thickens).
    pub grad: f32,
    /// Explicit `opsz` override in `20..=48`; `None` follows pixel size.
    pub opsz: Option<f32>,
    /// Explicit `wght` override in `100..=700`; `None` follows the text weight.
    pub weight: Option<u16>,
}

impl Default for IconAxes {
    fn default() -> Self {
        Self {
            fill: ICON_FILL_DEFAULT,
            grad: ICON_GRAD_DEFAULT,
            opsz: None,
            weight: None,
        }
    }
}

/// Effective, clamped Material Symbols axes used for rasterization and cache keys.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedIconAxes {
    /// Fill color in RGBA order.
    pub fill: f32,
    /// Gradient definition.
    pub grad: f32,
    /// Variable font optical size axis in points.
    pub opsz: f32,
    /// Clamped Material Symbols weight axis.
    pub weight: u16,
}

fn clamp_axis(value: f32, default: f32, min: f32, max: f32) -> f32 {
    if !value.is_finite() {
        return default;
    }
    let value = value.clamp(min, max);
    if value == 0.0 {
        0.0
    } else {
        value
    }
}

impl IconAxes {
    /// Resolves and clamps all axes, deriving automatic `opsz` from the rendered
    /// pixel size and `wght` from `fallback_weight` when not overridden.
    pub fn resolve(self, pixel_size: f32, fallback_weight: u16) -> ResolvedIconAxes {
        let fill = clamp_axis(self.fill, ICON_FILL_DEFAULT, ICON_FILL_MIN, ICON_FILL_MAX);
        let grad = clamp_axis(self.grad, ICON_GRAD_DEFAULT, ICON_GRAD_MIN, ICON_GRAD_MAX);
        let auto_opsz = if pixel_size.is_finite() {
            pixel_size.ceil().clamp(ICON_OPSZ_MIN, ICON_OPSZ_MAX)
        } else {
            ICON_OPSZ_DEFAULT
        };
        let opsz = match self.opsz {
            Some(value) => clamp_axis(value, ICON_OPSZ_DEFAULT, ICON_OPSZ_MIN, ICON_OPSZ_MAX),
            None => auto_opsz,
        };
        let weight = self
            .weight
            .unwrap_or(fallback_weight)
            .clamp(ICON_WEIGHT_MIN, ICON_WEIGHT_MAX);
        ResolvedIconAxes {
            fill,
            grad,
            opsz,
            weight,
        }
    }
}

/// A normalized icon lookup: a freedesktop icon name (or absolute icon path)
/// and the desired square output size in physical pixels.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IconRequest {
    /// Human-readable name.
    pub name: String,
    /// Dimensions of the item.
    pub size: u32,
}

impl IconRequest {
    /// Creates a new icon request.
    pub fn new(name: impl Into<String>, size: u32) -> Self {
        Self {
            name: name.into(),
            size: clamp_icon_size(size),
        }
    }
}

/// Identity of a rasterized icon: the resolved file path, output size, file
/// modification time identity and a stable FNV-1a hash of all three. Equal keys
/// mean the same source pixels can be reused by the renderer atlas cache.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IconKey {
    /// Filesystem path.
    pub path: PathBuf,
    /// Dimensions of the item.
    pub size: u32,
    /// File modification time in nanoseconds.
    pub mtime_ns: u128,
    /// Content hash used to identify the asset.
    pub hash: u64,
}

/// A rasterized icon: premultiplied RGBA8 sRGB pixels in a square canvas.
#[derive(Clone, Debug)]
pub struct IconAsset {
    /// Raster width in physical pixels.
    pub width: u32,
    /// Raster height in physical pixels.
    pub height: u32,
    /// Pixel data in RGBA byte order.
    pub pixels: Arc<[u8]>,
    /// Identity used to look up this raster in the icon cache.
    pub key: IconKey,
}

impl IconAsset {
    /// Builds a rectangular icon/media-art asset from already-premultiplied
    /// RGBA8 sRGB pixels.
    ///
    /// Dimensions must be non-zero and within [`MAX_RASTER_DIMENSION`],
    /// `width * height` must not exceed [`MAX_RASTER_PIXELS`], `pixels` must
    /// have exactly `width * height * 4` bytes and every channel must satisfy
    /// `channel <= alpha`. The returned [`IconKey`] is synthetic and
    /// deterministic (path `media:<hash>`, `size = max(width, height)`,
    /// `mtime_ns = 0`), so it is stable across runs and cannot collide with
    /// absolute filesystem paths used by theme icons.
    pub fn from_premultiplied_rgba(
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    ) -> Result<IconAsset, String> {
        if width == 0 || height == 0 {
            return Err("raster dimensions must be non-zero".to_owned());
        }
        if width > MAX_RASTER_DIMENSION || height > MAX_RASTER_DIMENSION {
            return Err(format!(
                "raster dimensions {width}x{height} exceed maximum {MAX_RASTER_DIMENSION}"
            ));
        }
        let pixel_count = u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or_else(|| "raster dimensions overflow".to_owned())?;
        if pixel_count > MAX_RASTER_PIXELS {
            return Err(format!(
                "raster pixel count {pixel_count} exceeds maximum {MAX_RASTER_PIXELS}"
            ));
        }
        let expected = pixel_count
            .checked_mul(4)
            .ok_or_else(|| "raster byte length overflow".to_owned())?;
        if pixels.len() as u64 != expected {
            return Err(format!(
                "premultiplied RGBA buffer has {} bytes, expected {expected}",
                pixels.len()
            ));
        }
        if let Some((index, pixel)) = pixels
            .chunks_exact(4)
            .enumerate()
            .find(|(_, pixel)| pixel[0] > pixel[3] || pixel[1] > pixel[3] || pixel[2] > pixel[3])
        {
            return Err(format!(
                "pixel at index {index} is not premultiplied RGBA: {pixel:?}"
            ));
        }
        let hash = hash_raster_pixels(width, height, &pixels);
        let key = IconKey {
            path: PathBuf::from(format!("media:{hash:016x}")),
            size: width.max(height),
            mtime_ns: 0,
            hash,
        };
        Ok(IconAsset {
            width,
            height,
            pixels: pixels.into(),
            key,
        })
    }

    /// Decodes a PNG, JPEG, WebP, GIF, BMP, TIFF, QOI, PNM, TGA or ICO
    /// buffer (animated formats decode their first frame) into a
    /// premultiplied RGBA8 [`IconAsset`], downscaling (never upscaling)
    /// to fit `max_dim x max_dim` while preserving aspect ratio.
    ///
    /// `max_dim` is clamped to `8..=512`. Inputs larger than
    /// [`MAX_RASTER_INPUT_BYTES`], dimensions above [`MAX_RASTER_DIMENSION`],
    /// more than [`MAX_RASTER_PIXELS`] pixels, unsupported formats and
    /// malformed data are rejected with a diagnostic string.
    pub fn from_encoded_raster(bytes: &[u8], max_dim: u32) -> Result<IconAsset, String> {
        if bytes.is_empty() {
            return Err("empty raster input".to_owned());
        }
        if bytes.len() > MAX_RASTER_INPUT_BYTES {
            return Err(format!(
                "raster input {} bytes exceeds maximum {MAX_RASTER_INPUT_BYTES}",
                bytes.len()
            ));
        }
        let max_dim = clamp_icon_size(max_dim);
        let (format, width, height) = probe_raster(bytes)?;
        let pixel_count = u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or_else(|| "raster dimensions overflow".to_owned())?;
        if width == 0
            || height == 0
            || width > MAX_RASTER_DIMENSION
            || height > MAX_RASTER_DIMENSION
        {
            return Err(format!(
                "raster dimensions {width}x{height} exceed maximum {MAX_RASTER_DIMENSION}"
            ));
        }
        if pixel_count > MAX_RASTER_PIXELS {
            return Err(format!(
                "raster pixel count {pixel_count} exceeds maximum {MAX_RASTER_PIXELS}"
            ));
        }

        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes));
        reader.set_format(format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_RASTER_DIMENSION);
        limits.max_image_height = Some(MAX_RASTER_DIMENSION);
        limits.max_alloc = Some(
            MAX_RASTER_PIXELS
                .saturating_mul(4)
                .saturating_add(16 * 1024 * 1024),
        );
        reader.limits(limits);
        let image = reader
            .decode()
            .map_err(|err| format!("raster decode failed: {err}"))?;
        if image.width() != width || image.height() != height {
            return Err("raster dimensions changed during decode".to_owned());
        }
        let rgba = image.into_rgba8();
        if rgba.width() != width
            || rgba.height() != height
            || rgba.len() as u64 != pixel_count.saturating_mul(4)
        {
            return Err("decoded raster buffer size mismatch".to_owned());
        }
        let (dst_w, dst_h) = fit_raster_dimensions(width, height, max_dim);
        let pixels = rgba_to_premul_fitted(rgba.into_raw(), width, height, max_dim)?;
        Self::from_premultiplied_rgba(dst_w, dst_h, pixels)
    }
}

/// One decoded frame of an animated image (e.g. GIF) with its display delay.
#[derive(Clone, Debug)]
pub struct AnimationFrame {
    /// Premultiplied RGBA icon asset ready for `Scene::image_rounded`.
    pub asset: Arc<IconAsset>,
    /// Frame duration in milliseconds, clamped to a safe playback range.
    pub delay_ms: u32,
}

const MIN_FRAME_DELAY_MS: u32 = 20;
const MAX_FRAME_DELAY_MS: u32 = 2000;
const DEFAULT_FRAME_DELAY_MS: u32 = 100;

fn rgba_to_premul_fitted(
    mut pixels: Vec<u8>,
    width: u32,
    height: u32,
    max_dim: u32,
) -> Result<Vec<u8>, String> {
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = pixel[3];
        pixel[0] = premultiply_channel(pixel[0], alpha);
        pixel[1] = premultiply_channel(pixel[1], alpha);
        pixel[2] = premultiply_channel(pixel[2], alpha);
    }
    let (dst_w, dst_h) = fit_raster_dimensions(width, height, max_dim);
    if (dst_w, dst_h) == (width, height) {
        Ok(pixels)
    } else {
        resize_premul_rgba(&pixels, width, height, dst_w, dst_h)
    }
}

fn clamp_frame_delay_ms(raw_ms: u128) -> u32 {
    if raw_ms == 0 {
        DEFAULT_FRAME_DELAY_MS
    } else {
        raw_ms.clamp(
            u128::from(MIN_FRAME_DELAY_MS),
            u128::from(MAX_FRAME_DELAY_MS),
        ) as u32
    }
}

/// Decodes an animated GIF into bounded premultiplied RGBA frames, or falls
/// back to a single-frame result for any other supported raster format
/// (PNG, JPEG, WebP, BMP, TIFF, QOI, PNM, TGA, ICO).
///
/// Shares the same size/pixel/format validation and premultiplied resize
/// pipeline as [`IconAsset::from_encoded_raster`].
pub fn decode_animated_image(
    bytes: &[u8],
    max_dim: u32,
    max_frames: usize,
) -> Result<Vec<AnimationFrame>, String> {
    if bytes.is_empty() {
        return Err("empty raster input".to_owned());
    }
    if bytes.len() > MAX_RASTER_INPUT_BYTES {
        return Err(format!(
            "raster input {} bytes exceeds maximum {MAX_RASTER_INPUT_BYTES}",
            bytes.len()
        ));
    }
    if max_frames == 0 {
        return Err("max_frames must be at least 1".to_owned());
    }
    let max_dim = clamp_icon_size(max_dim);
    let (format, width, height) = probe_raster(bytes)?;
    let pixel_count = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or_else(|| "raster dimensions overflow".to_owned())?;
    if width == 0 || height == 0 || width > MAX_RASTER_DIMENSION || height > MAX_RASTER_DIMENSION {
        return Err(format!(
            "raster dimensions {width}x{height} exceed maximum {MAX_RASTER_DIMENSION}"
        ));
    }
    if pixel_count > MAX_RASTER_PIXELS {
        return Err(format!(
            "raster pixel count {pixel_count} exceeds maximum {MAX_RASTER_PIXELS}"
        ));
    }

    if format == image::ImageFormat::Gif {
        use image::AnimationDecoder;
        let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes))
            .map_err(|err| format!("gif decode failed: {err}"))?;
        let (dst_w, dst_h) = fit_raster_dimensions(width, height, max_dim);
        let mut out = Vec::new();
        for frame_result in decoder.into_frames().take(max_frames) {
            let frame = frame_result.map_err(|err| format!("gif frame decode failed: {err}"))?;
            let (num, denom) = frame.delay().numer_denom_ms();
            let raw_ms = if denom == 0 {
                u128::from(DEFAULT_FRAME_DELAY_MS)
            } else {
                u128::from(num) / u128::from(denom)
            };
            let buffer = frame.into_buffer();
            let (fw, fh) = (buffer.width(), buffer.height());
            let pixels = rgba_to_premul_fitted(buffer.into_raw(), fw, fh, max_dim)?;
            let (actual_w, actual_h) = fit_raster_dimensions(fw, fh, max_dim);
            let _ = (dst_w, dst_h);
            let asset = Arc::new(IconAsset::from_premultiplied_rgba(
                actual_w, actual_h, pixels,
            )?);
            out.push(AnimationFrame {
                asset,
                delay_ms: clamp_frame_delay_ms(raw_ms),
            });
        }
        if out.is_empty() {
            return Err("gif contained no decodable frames".to_owned());
        }
        return Ok(out);
    }

    let asset = Arc::new(IconAsset::from_encoded_raster(bytes, max_dim)?);
    Ok(vec![AnimationFrame {
        asset,
        delay_ms: DEFAULT_FRAME_DELAY_MS,
    }])
}

/// Free-function alias for [`IconAsset::from_encoded_raster`].
pub fn decode_raster_asset(bytes: &[u8], max_dim: u32) -> Result<IconAsset, String> {
    IconAsset::from_encoded_raster(bytes, max_dim)
}

/// Maximum encoded payload for [`decode_backdrop_asset`].
pub const MAX_BACKDROP_INPUT_BYTES: usize = 64 * 1024 * 1024;
/// Maximum source width or height for [`decode_backdrop_asset`].
pub const MAX_BACKDROP_DIMENSION: u32 = 8192;
/// Maximum source pixel count for [`decode_backdrop_asset`] (40 MP covers 8K).
pub const MAX_BACKDROP_PIXELS: u64 = 40 * 1024 * 1024;
/// Maximum output dimension for [`decode_backdrop_asset`].
pub const MAX_BACKDROP_OUTPUT_DIM: u32 = 2048;

/// Decodes a large wallpaper/backdrop image downscaled to fit `max_dim`
/// (`8..=2048`), using relaxed source limits compared with
/// [`decode_raster_asset`]: up to 8192 px per side, 40 MP source pixels and
/// a 64 MiB encoded payload. This lets full-resolution wallpapers (for
/// example 5932×3337 JPEGs) decode into a bounded blurred backdrop asset
/// instead of failing the icon-size limits.
pub fn decode_backdrop_asset(bytes: &[u8], max_dim: u32) -> Result<IconAsset, String> {
    if bytes.is_empty() {
        return Err("empty backdrop input".to_owned());
    }
    if bytes.len() > MAX_BACKDROP_INPUT_BYTES {
        return Err(format!(
            "backdrop input {} bytes exceeds maximum {MAX_BACKDROP_INPUT_BYTES}",
            bytes.len()
        ));
    }
    let max_dim = max_dim.clamp(MIN_ICON_SIZE, MAX_BACKDROP_OUTPUT_DIM);
    let (format, width, height) = probe_raster(bytes)?;
    let pixel_count = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or_else(|| "backdrop dimensions overflow".to_owned())?;
    if width == 0
        || height == 0
        || width > MAX_BACKDROP_DIMENSION
        || height > MAX_BACKDROP_DIMENSION
    {
        return Err(format!(
            "backdrop dimensions {width}x{height} exceed maximum {MAX_BACKDROP_DIMENSION}"
        ));
    }
    if pixel_count > MAX_BACKDROP_PIXELS {
        return Err(format!(
            "backdrop pixel count {pixel_count} exceeds maximum {MAX_BACKDROP_PIXELS}"
        ));
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes));
    reader.set_format(format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_BACKDROP_DIMENSION);
    limits.max_image_height = Some(MAX_BACKDROP_DIMENSION);
    limits.max_alloc = Some(
        MAX_BACKDROP_PIXELS
            .saturating_mul(4)
            .saturating_add(16 * 1024 * 1024),
    );
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|err| format!("backdrop decode failed: {err}"))?;
    if image.width() != width || image.height() != height {
        return Err("backdrop dimensions changed during decode".to_owned());
    }
    let rgba = image.into_rgba8();
    if rgba.width() != width
        || rgba.height() != height
        || rgba.len() as u64 != pixel_count.saturating_mul(4)
    {
        return Err("decoded backdrop buffer size mismatch".to_owned());
    }
    let (dst_w, dst_h) = fit_raster_dimensions(width, height, max_dim);
    let pixels = rgba_to_premul_fitted(rgba.into_raw(), width, height, max_dim)?;
    IconAsset::from_premultiplied_rgba(dst_w, dst_h, pixels)
}

fn hash_raster_pixels(width: u32, height: u32, pixels: &[u8]) -> u64 {
    // Deterministic 64-bit FNV-1a followed by a full avalanche mix, seeded
    // with the format tag and dimensions so identical pixels at different
    // sizes still get distinct keys.
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut update = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    update(b"bwliss-media-art-v1");
    update(&width.to_le_bytes());
    update(&height.to_le_bytes());
    update(&(pixels.len() as u64).to_le_bytes());
    update(pixels);
    let mut z = hash;
    z = (z ^ (z >> 33)).wrapping_mul(0xff51_afd7_ed55_8ccd);
    z = (z ^ (z >> 33)).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    z ^ (z >> 33)
}

fn probe_raster(bytes: &[u8]) -> Result<(image::ImageFormat, u32, u32), String> {
    let probe = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| format!("raster format probe failed: {err}"))?;
    let Some(format) = probe.format() else {
        return Err("unrecognized raster format".to_owned());
    };
    if !matches!(
        format,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::WebP
            | image::ImageFormat::Gif
            | image::ImageFormat::Bmp
            | image::ImageFormat::Tiff
            | image::ImageFormat::Qoi
            | image::ImageFormat::Pnm
            | image::ImageFormat::Tga
            | image::ImageFormat::Ico
    ) {
        return Err("unsupported raster format".to_owned());
    }
    let (width, height) = probe
        .into_dimensions()
        .map_err(|err| format!("raster header decode failed: {err}"))?;
    Ok((format, width, height))
}

fn fit_raster_dimensions(width: u32, height: u32, max_dim: u32) -> (u32, u32) {
    if width <= max_dim && height <= max_dim {
        return (width.max(1), height.max(1));
    }
    let scale = (f64::from(max_dim) / f64::from(width)).min(f64::from(max_dim) / f64::from(height));
    if !scale.is_finite() || scale <= 0.0 {
        return (width.min(max_dim).max(1), height.min(max_dim).max(1));
    }
    let dst_w = (f64::from(width) * scale)
        .round()
        .clamp(1.0, f64::from(max_dim)) as u32;
    let dst_h = (f64::from(height) * scale)
        .round()
        .clamp(1.0, f64::from(max_dim)) as u32;
    (dst_w.max(1), dst_h.max(1))
}

pub(crate) fn resize_premul_rgba(
    source: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Result<Vec<u8>, String> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Err("invalid resize dimensions".to_owned());
    }
    let src_len = (src_w as usize)
        .checked_mul(src_h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "source raster size overflow".to_owned())?;
    if source.len() != src_len {
        return Err("source raster buffer size mismatch".to_owned());
    }
    let dst_len = (dst_w as usize)
        .checked_mul(dst_h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "destination raster size overflow".to_owned())?;
    let mut output = vec![0u8; dst_len];
    let src_w_f = src_w as f32;
    let src_h_f = src_h as f32;
    let scale_x = src_w_f / dst_w as f32;
    let scale_y = src_h_f / dst_h as f32;
    let max_x = (src_w - 1) as f32;
    let max_y = (src_h - 1) as f32;

    // Use exact area-averaging when downscaling so shrinking photos or album
    // art past 2x never aliases or stipples from skipped source pixels.
    if scale_x > 1.0 || scale_y > 1.0 {
        for dy in 0..dst_h {
            let sy0 = dy as f32 * scale_y;
            let sy1 = ((dy + 1) as f32 * scale_y).min(src_h_f);
            let iy0 = sy0.floor() as u32;
            let iy1 = sy1.ceil().min(src_h_f) as u32;
            for dx in 0..dst_w {
                let sx0 = dx as f32 * scale_x;
                let sx1 = ((dx + 1) as f32 * scale_x).min(src_w_f);
                let ix0 = sx0.floor() as u32;
                let ix1 = sx1.ceil().min(src_w_f) as u32;
                let mut acc = [0.0_f32; 4];
                let mut weight_sum = 0.0_f32;
                for sy in iy0..iy1 {
                    let wy = (sy1.min((sy + 1) as f32) - sy0.max(sy as f32)).max(0.0);
                    let row = sy as usize * src_w as usize;
                    for sx in ix0..ix1 {
                        let wx = (sx1.min((sx + 1) as f32) - sx0.max(sx as f32)).max(0.0);
                        let w = wx * wy;
                        if w <= 0.0 {
                            continue;
                        }
                        let idx = (row + sx as usize) * 4;
                        acc[0] += f32::from(source[idx]) * w;
                        acc[1] += f32::from(source[idx + 1]) * w;
                        acc[2] += f32::from(source[idx + 2]) * w;
                        acc[3] += f32::from(source[idx + 3]) * w;
                        weight_sum += w;
                    }
                }
                let inv = if weight_sum > 0.0 { 1.0 / weight_sum } else { 0.0 };
                let alpha = (acc[3] * inv).round().clamp(0.0, 255.0) as u8;
                let r = ((acc[0] * inv).round().clamp(0.0, 255.0) as u8).min(alpha);
                let g = ((acc[1] * inv).round().clamp(0.0, 255.0) as u8).min(alpha);
                let b = ((acc[2] * inv).round().clamp(0.0, 255.0) as u8).min(alpha);
                let out_index = ((dy as usize) * dst_w as usize + dx as usize) * 4;
                output[out_index..out_index + 4].copy_from_slice(&[r, g, b, alpha]);
            }
        }
        return Ok(output);
    }

    let sample = |x: i32, y: i32, channel: usize| -> f32 {
        let x = x.clamp(0, src_w as i32 - 1) as usize;
        let y = y.clamp(0, src_h as i32 - 1) as usize;
        f32::from(source[(y * src_w as usize + x) * 4 + channel])
    };

    for dy in 0..dst_h {
        let sy = ((dy as f32 + 0.5) * scale_y - 0.5).clamp(0.0, max_y);
        let y0 = sy.floor() as i32;
        let fy = sy - y0 as f32;
        let y1 = y0 + 1;
        for dx in 0..dst_w {
            let sx = ((dx as f32 + 0.5) * scale_x - 0.5).clamp(0.0, max_x);
            let x0 = sx.floor() as i32;
            let fx = sx - x0 as f32;
            let x1 = x0 + 1;
            let out_index = ((dy as usize) * dst_w as usize + dx as usize) * 4;
            let mut channels = [0u8; 4];
            for channel in 0..4 {
                let top = sample(x0, y0, channel) * (1.0 - fx) + sample(x1, y0, channel) * fx;
                let bottom = sample(x0, y1, channel) * (1.0 - fx) + sample(x1, y1, channel) * fx;
                let value = top * (1.0 - fy) + bottom * fy;
                channels[channel] = value.round().clamp(0.0, 255.0) as u8;
            }
            let alpha = channels[3];
            channels[0] = channels[0].min(alpha);
            channels[1] = channels[1].min(alpha);
            channels[2] = channels[2].min(alpha);
            output[out_index..out_index + 4].copy_from_slice(&channels);
        }
    }
    Ok(output)
}

/// Lightweight public description of an icon theme's inheritance metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconTheme {
    /// Human-readable name.
    pub name: String,
    /// Parent icon themes searched after this theme.
    pub inherits: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IconFormat {
    Svg,
    Png,
}

impl IconFormat {
    fn from_filename(filename: &str) -> Option<Self> {
        let lower = filename.to_ascii_lowercase();
        if lower.ends_with(".svg") {
            Some(Self::Svg)
        } else if lower.ends_with(".png") {
            Some(Self::Png)
        } else {
            None
        }
    }

    fn from_path(path: &Path) -> Option<Self> {
        Self::from_filename(path.file_name()?.to_str()?)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DirKind {
    Scalable,
    Fixed,
    Threshold,
}

impl DirKind {
    fn rank(self) -> u8 {
        match self {
            Self::Scalable => 0,
            Self::Fixed => 1,
            Self::Threshold => 2,
        }
    }
}

#[derive(Clone, Debug)]
struct ThemeDir {
    /// Absolute-ish path to the directory entry, e.g. `<root>/<theme>/apps/48x48`.
    path: PathBuf,
    size: u32,
    scale: u32,
    kind: DirKind,
}

#[derive(Clone, Debug, Default)]
struct ThemeIndex {
    found: bool,
    inherits: Vec<String>,
    dirs: Vec<ThemeDir>,
}

#[derive(Clone, Debug)]
struct ResolvedIcon {
    key: IconKey,
    path: PathBuf,
    format: IconFormat,
}

/// Bounded, single-owner icon resolver and decoded-asset cache.
pub struct IconCache {
    preferred: Vec<String>,
    search_paths: Vec<PathBuf>,
    themes: HashMap<String, ThemeIndex>,
    resolved: HashMap<IconRequest, ResolvedIcon>,
    failed: HashMap<IconRequest, ()>,
    assets: HashMap<IconKey, Arc<IconAsset>>,
    lru: VecDeque<IconKey>,
    bytes: usize,
    max_assets: usize,
    max_bytes: usize,
}

impl IconCache {
    /// Creates a new icon cache.
    pub fn new(preferred: Vec<String>) -> Self {
        Self::with_search_paths(preferred, default_search_paths())
    }

    /// Testable constructor: `search_paths` are the icon roots (each holding
    /// `<theme>/index.theme` directories) followed by any unthemed fallback
    /// directories such as `/usr/share/pixmaps`.
    pub fn with_search_paths(preferred: Vec<String>, search_paths: Vec<PathBuf>) -> Self {
        let preferred = if preferred.is_empty() {
            DEFAULT_PREFERRED_THEMES
                .iter()
                .map(|name| (*name).to_owned())
                .collect()
        } else {
            preferred
        };
        Self {
            preferred,
            search_paths,
            themes: HashMap::new(),
            resolved: HashMap::new(),
            failed: HashMap::new(),
            assets: HashMap::new(),
            lru: VecDeque::new(),
            bytes: 0,
            max_assets: MAX_CACHE_ASSETS,
            max_bytes: MAX_CACHE_BYTES,
        }
    }

    /// Loads a full-colour Places icon, preferring scalable artwork over
    /// the small toolbar variants that some themes ship under the same name.
    pub fn load_place(&mut self, names: &[&str], size: u32) -> Option<Arc<IconAsset>> {
        for theme in self.theme_chain() {
            for name in names.iter().copied().filter(|name| safe_icon_name(name)) {
                for ext in ["svg", "png"] {
                    let filename = format!("{name}.{ext}");
                    let candidates: Vec<_> = self
                        .search_paths
                        .iter()
                        .map(|root| root.join(&theme).join("places/scalable").join(&filename))
                        .filter(|path| path.is_file())
                        .collect();
                    for path in candidates {
                        if let Some(asset) = path.to_str().and_then(|path| self.load(path, size)) {
                            return Some(asset);
                        }
                    }
                }
            }
        }
        names.iter().find_map(|name| self.load(name, size))
    }

    /// Resolves and rasterizes `name` at `size` (clamped to `8..=512`),
    /// returning a cached `Arc` when available. Invalid/traversal names,
    /// unreadable files, oversized files and malformed images return `None`
    /// and are remembered in the bounded failure cache.
    pub fn load(&mut self, name: &str, size: u32) -> Option<Arc<IconAsset>> {
        let request = IconRequest {
            name: name.to_owned(),
            size: clamp_icon_size(size),
        };
        if self.failed.contains_key(&request) {
            return None;
        }

        if let Some(resolved) = self.resolved.get(&request).cloned() {
            if let Some(asset) = self.assets.get(&resolved.key).cloned() {
                self.touch(&resolved.key);
                return Some(asset);
            }
            // The asset was evicted; only trust the remembered resolution if
            // the file still has the exact same identity.
            if let Some(fresh) = inspect_icon_file(&resolved.path, request.size, resolved.format) {
                if fresh.key == resolved.key {
                    if let Some(asset) = self.decode_and_cache(request.clone(), &fresh) {
                        return Some(asset);
                    }
                }
            }
            self.resolved.remove(&request);
        }

        let resolved = match self.resolve(&request) {
            Some(resolved) => resolved,
            None => {
                self.remember_failure(request);
                return None;
            }
        };
        match self.decode_and_cache(request.clone(), &resolved) {
            Some(asset) => Some(asset),
            None => {
                self.remember_failure(request);
                None
            }
        }
    }

    /// Number of decoded assets currently held.
    pub fn cached_assets(&self) -> usize {
        self.assets.len()
    }

    /// Approximate decoded pixel memory currently held, in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.bytes
    }

    /// Explicitly removes one asset from the asset cache and forgets any
    /// remembered resolutions (including the failure cache) so subsequent
    /// lookups hit the filesystem again.
    pub fn evict(&mut self, key: &IconKey) -> bool {
        let removed = self.assets.remove(key);
        if let Some(asset) = &removed {
            self.bytes = self.bytes.saturating_sub(asset.pixels.len());
            self.lru.retain(|candidate| candidate != key);
            self.resolved.retain(|_, resolved| &resolved.key != key);
        }
        // Explicit eviction is also the way a caller says "re-check misses".
        self.failed.clear();
        removed.is_some()
    }

    /// Clears the failure cache so previously rejected names can be retried.
    pub fn clear_failures(&mut self) {
        self.failed.clear();
    }

    /// Clears all cached assets, resolved lookups, failures and theme indices,
    /// keeping the configured preferred themes and search paths.
    pub fn clear(&mut self) {
        self.themes.clear();
        self.resolved.clear();
        self.failed.clear();
        self.assets.clear();
        self.lru.clear();
        self.bytes = 0;
    }

    fn touch(&mut self, key: &IconKey) {
        if self.lru.back() == Some(key) {
            return;
        }
        self.lru.retain(|candidate| candidate != key);
        self.lru.push_back(key.clone());
    }

    fn remember_failure(&mut self, request: IconRequest) {
        if self.failed.len() >= MAX_CACHED_REQUESTS {
            self.failed.clear();
        }
        self.failed.insert(request, ());
    }

    fn remember_resolved(&mut self, request: IconRequest, resolved: ResolvedIcon) {
        if self.resolved.len() >= MAX_CACHED_REQUESTS && !self.resolved.contains_key(&request) {
            self.resolved.clear();
        }
        self.failed.remove(&request);
        self.resolved.insert(request, resolved);
    }

    fn decode_and_cache(
        &mut self,
        request: IconRequest,
        resolved: &ResolvedIcon,
    ) -> Option<Arc<IconAsset>> {
        if let Some(asset) = self.assets.get(&resolved.key).cloned() {
            self.remember_resolved(request, resolved.clone());
            self.touch(&resolved.key);
            return Some(asset);
        }

        let bytes = read_bounded(&resolved.path, MAX_ICON_FILE_BYTES)?;
        let pixels = decode_asset(&bytes, resolved.format, resolved.key.size)?;
        let pixels: Arc<[u8]> = pixels.into();
        let asset = Arc::new(IconAsset {
            width: resolved.key.size,
            height: resolved.key.size,
            pixels,
            key: resolved.key.clone(),
        });
        self.bytes = self.bytes.saturating_add(asset.pixels.len());
        self.assets.insert(resolved.key.clone(), Arc::clone(&asset));
        self.remember_resolved(request, resolved.clone());
        self.touch(&resolved.key);
        self.enforce_limits();
        Some(asset)
    }

    fn enforce_limits(&mut self) {
        while self.assets.len() > self.max_assets || self.bytes > self.max_bytes {
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            if let Some(asset) = self.assets.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(asset.pixels.len());
            }
            self.resolved.retain(|_, resolved| resolved.key != oldest);
        }
    }

    fn theme_found(&mut self, name: &str) -> bool {
        if !safe_theme_name(name) {
            return false;
        }
        if let Some(index) = self.themes.get(name) {
            return index.found;
        }
        if self.themes.len() >= MAX_THEME_CACHE {
            self.themes.clear();
        }
        let index = load_theme(&self.search_paths, name);
        let found = index.found;
        self.themes.insert(name.to_owned(), index);
        found
    }

    fn visit_theme(
        &mut self,
        name: &str,
        chain: &mut Vec<String>,
        visited: &mut HashSet<String>,
        depth: usize,
    ) {
        if depth >= MAX_THEME_DEPTH || !visited.insert(name.to_owned()) {
            return;
        }
        if !self.theme_found(name) {
            return;
        }
        chain.push(name.to_owned());
        let inherits = self
            .themes
            .get(name)
            .map(|index| index.inherits.clone())
            .unwrap_or_default();
        for parent in inherits {
            self.visit_theme(&parent, chain, visited, depth + 1);
        }
    }

    fn theme_chain(&mut self) -> Vec<String> {
        let mut roots = self.preferred.clone();
        if !roots.iter().any(|name| name == "hicolor") {
            roots.push("hicolor".to_owned());
        }
        let mut chain = Vec::new();
        let mut visited = HashSet::new();
        for root in roots {
            self.visit_theme(&root, &mut chain, &mut visited, 0);
        }
        chain
    }

    fn resolve(&mut self, request: &IconRequest) -> Option<ResolvedIcon> {
        let name = request.name.as_str();
        let size = request.size;

        if name.is_empty() {
            return None;
        }
        let path = Path::new(name);
        if path.is_absolute() {
            let format = IconFormat::from_path(path)?;
            return inspect_icon_file(path, size, format);
        }
        if !safe_icon_name(name) {
            return None;
        }

        let explicit_extension = IconFormat::from_filename(name).is_some();
        let filenames: Vec<String> = if explicit_extension {
            vec![name.to_owned()]
        } else {
            vec![format!("{name}.svg"), format!("{name}.png")]
        };

        let chain = self.theme_chain();
        for theme in &chain {
            let index = if let Some(index) = self.themes.get(theme).cloned() {
                index
            } else {
                let loaded = load_theme(&self.search_paths, theme);
                self.themes.insert(theme.clone(), loaded.clone());
                loaded
            };
            let Some((_, resolved)) = find_in_theme(&index, &filenames, size) else {
                continue;
            };
            return Some(resolved);
        }

        // Some installed themes ship icon directories their index.theme
        // never lists (hicolor installs 384x384/1024x1024/apps, which its
        // Directories= omits — Qt/GTK lookups still find e.g. zeron.png
        // there). Fall back to a bounded scan of the chain's theme dirs.
        if let Some(resolved) =
            find_unlisted_in_themes(&self.search_paths, &chain, &filenames, size)
        {
            return Some(resolved);
        }

        // Unthemed fallback (typically `/usr/share/pixmaps`), preserving the
        // configured search path order.
        for root in &self.search_paths {
            for filename in &filenames {
                let Some(format) = IconFormat::from_filename(filename) else {
                    continue;
                };
                let path = root.join(filename);
                if let Some(resolved) = inspect_icon_file(&path, size, format) {
                    return Some(resolved);
                }
            }
        }
        None
    }
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

fn clamp_icon_size(size: u32) -> u32 {
    size.clamp(MIN_ICON_SIZE, MAX_ICON_SIZE)
}

fn safe_icon_name(name: &str) -> bool {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return false;
    }
    if name.contains('/') || name.contains('\\') || name.contains('\0') || name.contains("..") {
        return false;
    }
    if name == "." {
        return false;
    }
    // Named lookups with an extension need a non-empty stem before it.
    if let Some(format) = IconFormat::from_filename(name) {
        let ext_len = match format {
            IconFormat::Svg => 4,
            IconFormat::Png => 4,
        };
        if name.len() <= ext_len {
            return false;
        }
    }
    true
}

fn safe_theme_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.contains("..")
}

fn safe_relative_dir(section: &str) -> Option<PathBuf> {
    if section.is_empty() || section.len() > 512 || section.contains('\\') || section.contains('\0')
    {
        return None;
    }
    let path = Path::new(section);
    let mut out = PathBuf::new();
    let mut any = false;
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                out.push(part);
                any = true;
            }
            _ => return None,
        }
    }
    any.then_some(out)
}

fn parse_inherits(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in value.split(|ch: char| ch == ',' || ch.is_whitespace()) {
        let part = part.trim();
        if !safe_theme_name(part) {
            continue;
        }
        if !out.iter().any(|existing: &String| existing == part) {
            out.push(part.to_owned());
        }
    }
    out
}

fn parse_list(value: &str) -> Vec<String> {
    value
        .split(|ch: char| ch == ',' || ch.is_whitespace())
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| part.trim_end_matches('/').to_owned())
        .collect()
}

fn parse_theme_index(content: &str, theme_dir: &Path) -> ThemeIndex {
    let mut sections: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            sections.push((line[1..line.len() - 1].trim().to_owned(), Vec::new()));
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Some((_, entries)) = sections.last_mut() else {
            continue;
        };
        entries.push((key.trim().to_ascii_lowercase(), value.trim().to_owned()));
    }

    let mut inherits = Vec::new();
    let mut listed: Vec<String> = Vec::new();
    let mut has_listed = false;
    for (section, entries) in &sections {
        if !section.eq_ignore_ascii_case("Icon Theme") {
            continue;
        }
        for (key, value) in entries {
            match key.as_str() {
                "inherits" => {
                    for parent in parse_inherits(value) {
                        if !inherits.contains(&parent) {
                            inherits.push(parent);
                        }
                    }
                }
                "directories" | "scaleddirectories" => {
                    has_listed = true;
                    listed.extend(parse_list(value));
                }
                _ => {}
            }
        }
    }

    let mut dirs = Vec::new();
    for (section, entries) in &sections {
        if section.eq_ignore_ascii_case("Icon Theme") || dirs.len() >= MAX_THEME_DIRECTORIES {
            continue;
        }
        if has_listed && !listed.iter().any(|name| name == section) {
            continue;
        }
        let Some(rel) = safe_relative_dir(section) else {
            continue;
        };
        let mut size: Option<u32> = None;
        let mut scale: u32 = 1;
        let mut kind: Option<DirKind> = None;
        for (key, value) in entries {
            match key.as_str() {
                "size" => size = value.parse::<u32>().ok().filter(|size| *size > 0),
                "scale" => {
                    scale = value
                        .parse::<u32>()
                        .ok()
                        .filter(|scale| *scale > 0)
                        .unwrap_or(1)
                        .min(8)
                }
                "type" => {
                    kind = Some(match value.to_ascii_lowercase().as_str() {
                        "scalable" => DirKind::Scalable,
                        "fixed" => DirKind::Fixed,
                        _ => DirKind::Threshold,
                    })
                }
                _ => {}
            }
        }
        let Some(size) = size else {
            continue;
        };
        let kind = kind.unwrap_or_else(|| {
            let lower = section.to_ascii_lowercase();
            if lower.contains("scalable") {
                DirKind::Scalable
            } else if lower.chars().any(|ch| ch.is_ascii_digit()) {
                DirKind::Fixed
            } else {
                DirKind::Threshold
            }
        });
        dirs.push(ThemeDir {
            path: theme_dir.join(rel),
            size: size.min(4096),
            scale,
            kind,
        });
    }

    ThemeIndex {
        found: true,
        inherits,
        dirs,
    }
}

fn load_theme(search_paths: &[PathBuf], name: &str) -> ThemeIndex {
    let mut merged = ThemeIndex::default();
    for root in search_paths {
        let theme_dir = root.join(name);
        if !theme_dir.is_dir() {
            continue;
        }
        merged.found = true;
        let index_path = theme_dir.join("index.theme");
        let Ok(meta) = fs::metadata(&index_path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_THEME_INDEX_BYTES {
            continue;
        }
        let Some(bytes) = read_bounded(&index_path, MAX_THEME_INDEX_BYTES) else {
            continue;
        };
        let content = String::from_utf8_lossy(&bytes);
        let parsed = parse_theme_index(&content, &theme_dir);
        for parent in parsed.inherits {
            if !merged.inherits.contains(&parent) {
                merged.inherits.push(parent);
            }
        }
        merged.dirs.extend(parsed.dirs);
        if merged.dirs.len() > MAX_THEME_DIRECTORIES {
            merged.dirs.truncate(MAX_THEME_DIRECTORIES);
        }
    }
    merged
}

fn metadata_mtime_ns(meta: &fs::Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0)
}

fn make_icon_key(path: &Path, size: u32, mtime_ns: u128) -> IconKey {
    // FNV-1a 64 over the stable path bytes, requested size and mtime.
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut update = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    update(path.as_os_str().as_encoded_bytes());
    update(&size.to_le_bytes());
    update(&mtime_ns.to_le_bytes());
    IconKey {
        path: path.to_path_buf(),
        size,
        mtime_ns,
        hash,
    }
}

fn inspect_icon_file(path: &Path, size: u32, format: IconFormat) -> Option<ResolvedIcon> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ICON_FILE_BYTES {
        return None;
    }
    // Confirm readability without reading the file (icon probes may touch many
    // candidates). The actual decode uses a bounded read.
    fs::File::open(path).ok()?;
    let mtime_ns = metadata_mtime_ns(&meta);
    Some(ResolvedIcon {
        key: make_icon_key(path, size, mtime_ns),
        path: path.to_path_buf(),
        format,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct CandidateScore {
    format_rank: u8,
    size_group: u8,
    distance: u32,
    kind_rank: u8,
    dir_index: u32,
}

fn find_in_theme(
    index: &ThemeIndex,
    filenames: &[String],
    size: u32,
) -> Option<(CandidateScore, ResolvedIcon)> {
    let mut best: Option<(CandidateScore, ResolvedIcon)> = None;
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    for (dir_index, dir) in index.dirs.iter().enumerate() {
        if dir_index > u32::MAX as usize {
            break;
        }
        let effective_size = dir.size.saturating_mul(dir.scale.max(1));
        let (size_group, distance) = if effective_size >= size {
            (0u8, effective_size - size)
        } else {
            (1u8, size - effective_size)
        };
        for filename in filenames {
            let Some(format) = IconFormat::from_filename(filename) else {
                continue;
            };
            let path = dir.path.join(filename);
            if !seen_paths.insert(path.clone()) {
                continue;
            }
            let Some(resolved) = inspect_icon_file(&path, size, format) else {
                continue;
            };
            let score = CandidateScore {
                format_rank: match format {
                    IconFormat::Svg => 0,
                    IconFormat::Png => 1,
                },
                size_group,
                distance,
                kind_rank: dir.kind.rank(),
                dir_index: dir_index as u32,
            };
            if best
                .as_ref()
                .is_none_or(|(best_score, _)| score < *best_score)
            {
                best = Some((score, resolved));
            }
        }
    }
    best
}

/// Effective size from a directory name like `1024x1024`, `48x48@2` or
/// `scalable` (`None` when the name carries no size).
fn dir_effective_size(name: &str, wanted: u32) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("scalable") {
        return Some(wanted);
    }
    let (base, scale) = match lower.split_once('@') {
        Some((base, scale)) => (
            base,
            scale.parse::<u32>().ok().filter(|s| *s > 0).unwrap_or(1),
        ),
        None => (lower.as_str(), 1),
    };
    let (w, h) = base.split_once('x')?;
    let w: u32 = w.parse().ok()?;
    let h: u32 = h.parse().ok()?;
    (w > 0 && w == h).then(|| w.saturating_mul(scale))
}

/// Bounded scan for icons in theme directories the theme's index.theme
/// does not list. Theme order dominates (as in [`find_in_theme`]); within
/// a theme the closest size wins, SVG before PNG.
fn find_unlisted_in_themes(
    search_paths: &[PathBuf],
    chain: &[String],
    filenames: &[String],
    size: u32,
) -> Option<ResolvedIcon> {
    const MAX_CHECKS: usize = 8192;
    let mut checks = 0usize;
    'theme: for theme in chain {
        let mut best: Option<(CandidateScore, ResolvedIcon)> = None;
        for root in search_paths {
            let theme_dir = root.join(theme);
            let Ok(top) = fs::read_dir(&theme_dir) else {
                continue;
            };
            // Candidate parent dirs: theme root, its children, grandchildren
            // (hicolor layout is <theme>/<size>/<category>/<icon>).
            let mut parents: Vec<(PathBuf, Option<u32>)> = vec![(theme_dir.clone(), None)];
            for entry in top.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                let effective = dir_effective_size(&name, size);
                parents.push((path.clone(), effective));
                if let Ok(mid) = fs::read_dir(&path) {
                    for sub in mid.flatten() {
                        let sub_path = sub.path();
                        if sub_path.is_dir() {
                            let sub_name = sub.file_name().to_string_lossy().into_owned();
                            let eff = dir_effective_size(&sub_name, size).or(effective);
                            parents.push((sub_path, eff));
                        }
                    }
                }
                if parents.len() > 2048 {
                    break;
                }
            }
            for (dir, effective) in &parents {
                for filename in filenames {
                    if checks >= MAX_CHECKS {
                        break 'theme;
                    }
                    checks += 1;
                    let Some(format) = IconFormat::from_filename(filename) else {
                        continue;
                    };
                    let Some(resolved) = inspect_icon_file(&dir.join(filename), size, format)
                    else {
                        continue;
                    };
                    let effective = effective.unwrap_or(size);
                    let (size_group, distance) = if effective >= size {
                        (0u8, effective - size)
                    } else {
                        (1u8, size - effective)
                    };
                    let score = CandidateScore {
                        format_rank: match format {
                            IconFormat::Svg => 0,
                            IconFormat::Png => 1,
                        },
                        size_group,
                        distance,
                        kind_rank: 1,
                        dir_index: 0,
                    };
                    if best
                        .as_ref()
                        .is_none_or(|(best_score, _)| score < *best_score)
                    {
                        best = Some((score, resolved));
                    }
                }
            }
        }
        if let Some((_, resolved)) = best {
            return Some(resolved);
        }
    }
    None
}

fn read_bounded(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let opened_meta = file.metadata().ok()?;
    if !opened_meta.is_file() || opened_meta.len() > limit {
        return None;
    }
    let mut bytes = Vec::with_capacity(opened_meta.len().min(limit) as usize);
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

fn decode_asset(bytes: &[u8], format: IconFormat, size: u32) -> Option<Vec<u8>> {
    match format {
        IconFormat::Svg => rasterize_icon_svg(bytes, size),
        IconFormat::Png => decode_png_icon(bytes, size),
    }
}

/// Rasterizes an SVG byte slice into a square premultiplied RGBA `IconAsset`.
pub fn decode_svg_asset(bytes: &[u8], size: u32) -> Option<IconAsset> {
    let pixels = rasterize_icon_svg(bytes, size)?;
    let hash = fnv1a_64(bytes);
    Some(IconAsset {
        key: IconKey {
            path: PathBuf::from(format!("embedded:svg:{hash:016x}")),
            size,
            mtime_ns: 0,
            hash,
        },
        width: size,
        height: size,
        pixels: Arc::from(pixels),
    })
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn rasterize_icon_svg(bytes: &[u8], size: u32) -> Option<Vec<u8>> {
    let mut options = resvg::usvg::Options::default();
    // MacTahoe embeds PNG artwork in its full Trash SVG. Allow a
    // small raster budget, with no external or recursively embedded SVGs.
    let remaining = std::sync::Mutex::new(u64::from(MAX_PNG_PIXELS));
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    options.image_href_resolver.resolve_data = Box::new(move |mime, data, _| {
        if mime != "image/png" {
            return None;
        }
        let (format, width, height) = probe_raster(&data).ok()?;
        if format != image::ImageFormat::Png
            || width == 0
            || height == 0
            || width > MAX_PNG_DIMENSION
            || height > MAX_PNG_DIMENSION
        {
            return None;
        }
        let pixels = u64::from(width) * u64::from(height);
        let mut available = remaining.lock().ok()?;
        *available = available.checked_sub(pixels)?;
        Some(resvg::usvg::ImageKind::PNG(data))
    });
    let tree = resvg::usvg::Tree::from_data(bytes, &options).ok()?;
    let tree_size = tree.size();
    let width = tree_size.width();
    let height = tree_size.height();
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let target = size as f32;
    let scale = (target / width).min(target / height);
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let draw_w = width * scale;
    let draw_h = height * scale;
    let offset_x = (target - draw_w) * 0.5;
    let offset_y = (target - draw_h) * 0.5;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let transform =
        resvg::tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, offset_x, offset_y);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let data = pixmap.data();
    if data.len()
        != (size as usize)
            .saturating_mul(size as usize)
            .saturating_mul(4)
    {
        return None;
    }
    Some(data.to_vec())
}

#[inline]
fn premultiply_channel(channel: u8, alpha: u8) -> u8 {
    ((u16::from(channel) * u16::from(alpha) + 127) / 255) as u8
}

fn decode_png_icon(bytes: &[u8], size: u32) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = reader.info().size();
    if width == 0 || height == 0 || width > MAX_PNG_DIMENSION || height > MAX_PNG_DIMENSION {
        return None;
    }
    let pixel_count = u64::from(width).checked_mul(u64::from(height))?;
    if pixel_count > u64::from(MAX_PNG_PIXELS) {
        return None;
    }
    let (color, depth) = reader.output_color_type();
    if depth != png::BitDepth::Eight {
        return None;
    }
    let channels: usize = match color {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let pixel_count = pixel_count as usize;
    let expected = pixel_count.checked_mul(channels)?;
    let output_size = reader.output_buffer_size();
    if output_size < expected || expected > (MAX_PNG_PIXELS as usize) * 4 {
        return None;
    }
    let mut buffer = vec![0u8; output_size];
    let frame = reader.next_frame(&mut buffer).ok()?;
    if frame.width != width || frame.height != height || frame.buffer_size() < expected {
        return None;
    }
    let data = &buffer[..expected];

    // Convert to premultiplied RGBA8 before any filtering.
    let mut rgba = vec![0u8; pixel_count * 4];
    match color {
        png::ColorType::Grayscale => {
            for (src, dst) in data.chunks_exact(1).zip(rgba.chunks_exact_mut(4)) {
                let g = src[0];
                dst.copy_from_slice(&[g, g, g, 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for (src, dst) in data.chunks_exact(2).zip(rgba.chunks_exact_mut(4)) {
                let g = premultiply_channel(src[0], src[1]);
                dst.copy_from_slice(&[g, g, g, src[1]]);
            }
        }
        png::ColorType::Rgb => {
            for (src, dst) in data.chunks_exact(3).zip(rgba.chunks_exact_mut(4)) {
                dst.copy_from_slice(&[src[0], src[1], src[2], 255]);
            }
        }
        png::ColorType::Rgba => {
            for (src, dst) in data.chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
                let alpha = src[3];
                dst.copy_from_slice(&[
                    premultiply_channel(src[0], alpha),
                    premultiply_channel(src[1], alpha),
                    premultiply_channel(src[2], alpha),
                    alpha,
                ]);
            }
        }
        png::ColorType::Indexed => return None,
    }
    Some(bilinear_resize_premul(&rgba, width, height, size))
}

fn bilinear_resize_premul(source: &[u8], src_w: u32, src_h: u32, dst: u32) -> Vec<u8> {
    let dst = dst.max(1);
    let mut output = vec![0u8; (dst as usize) * (dst as usize) * 4];
    if src_w == 0 || src_h == 0 {
        return output;
    }
    let src_w_f = src_w as f32;
    let src_h_f = src_h as f32;
    let dst_f = dst as f32;
    let scale = (dst_f / src_w_f).min(dst_f / src_h_f);
    if !scale.is_finite() || scale <= 0.0 {
        return output;
    }
    let draw_w = src_w_f * scale;
    let draw_h = src_h_f * scale;
    let offset_x = (dst_f - draw_w) * 0.5;
    let offset_y = (dst_f - draw_h) * 0.5;
    let src_w_i = src_w as i32;
    let src_h_i = src_h as i32;

    let sample = |x: i32, y: i32, channel: usize| -> f32 {
        let x = x.clamp(0, src_w_i - 1) as usize;
        let y = y.clamp(0, src_h_i - 1) as usize;
        f32::from(source[(y * src_w as usize + x) * 4 + channel])
    };

    for dy in 0..dst {
        let py = dy as f32 + 0.5 - offset_y;
        if py < 0.0 || py >= draw_h {
            continue;
        }
        let sy = (py / scale - 0.5).max(-0.5).min(src_h_f - 0.5);
        let y0 = sy.floor() as i32;
        let fy = sy - y0 as f32;
        let y1 = y0 + 1;
        for dx in 0..dst {
            let px = dx as f32 + 0.5 - offset_x;
            if px < 0.0 || px >= draw_w {
                continue;
            }
            let sx = (px / scale - 0.5).max(-0.5).min(src_w_f - 0.5);
            let x0 = sx.floor() as i32;
            let fx = sx - x0 as f32;
            let x1 = x0 + 1;
            let out_index = ((dy as usize) * dst as usize + dx as usize) * 4;
            for channel in 0..4 {
                let top = sample(x0, y0, channel) * (1.0 - fx) + sample(x1, y0, channel) * fx;
                let bottom = sample(x0, y1, channel) * (1.0 - fx) + sample(x1, y1, channel) * fx;
                let value = top * (1.0 - fy) + bottom * fy;
                output[out_index + channel] = value.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    output
}

fn default_search_paths() -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut push_unique = |path: PathBuf| {
        if !paths.contains(&path) {
            paths.push(path);
        }
    };

    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());

    if let Some(data_home) = data_home {
        push_unique(data_home.join("icons"));
    }
    if let Some(home) = &home {
        push_unique(home.join(".local/share/icons"));
        push_unique(home.join(".icons"));
    }
    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    for part in data_dirs.split(':') {
        if part.is_empty() {
            continue;
        }
        let path = Path::new(part);
        if path.is_absolute() {
            push_unique(path.join("icons"));
        }
    }
    push_unique(PathBuf::from("/usr/share/pixmaps"));
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempTree {
        root: PathBuf,
    }

    impl TempTree {
        fn new(label: &str) -> Self {
            let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir()
                .join(format!("bwliss-icons-{label}-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn write(&self, rel: &str, bytes: &[u8]) -> PathBuf {
            let path = self.root.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn solid_svg(rgb: &str) -> Vec<u8> {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect width="64" height="64" fill="{rgb}"/></svg>"##
        )
        .into_bytes()
    }

    fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(rgba).unwrap();
            writer.finish().unwrap();
        }
        out
    }

    fn solid_png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            pixels.extend_from_slice(&color);
        }
        encode_png(width, height, &pixels)
    }

    struct Fixture {
        tree: TempTree,
        search_paths: Vec<PathBuf>,
    }

    fn fixture() -> Fixture {
        let tree = TempTree::new("fixture");
        tree.write(
            "icons/Preferred/index.theme",
            br#"[Icon Theme]
Inherits=Parent
Directories=apps/scalable,apps/48x48,apps/128x128

[apps/scalable]
Size=128
MinSize=16
MaxSize=512
Type=Scalable

[apps/48x48]
Size=48
Type=Fixed

[apps/128x128]
Size=128
Type=Fixed
"#,
        );
        tree.write(
            "icons/Parent/index.theme",
            br#"[Icon Theme]
Inherits=hicolor
Directories=apps/48x48

[apps/48x48]
Size=48
Type=Fixed
"#,
        );
        tree.write(
            "icons/hicolor/index.theme",
            br#"[Icon Theme]
Inherits=Preferred
Directories=apps/scalable,48x48/apps

[apps/scalable]
Size=48
Type=Scalable

[48x48/apps]
Size=48
Type=Fixed
"#,
        );
        tree.write(
            "icons/Preferred/apps/scalable/scalable-only.svg",
            &solid_svg("#ff0000"),
        );
        tree.write(
            "icons/Preferred/apps/scalable/both.svg",
            &solid_svg("#00ff00"),
        );
        tree.write(
            "icons/Preferred/apps/128x128/both.png",
            &solid_png(4, 4, [0, 0, 255, 255]),
        );
        tree.write(
            "icons/Preferred/apps/48x48/sized.png",
            &solid_png(4, 4, [255, 0, 0, 255]),
        );
        tree.write(
            "icons/Preferred/apps/128x128/sized.png",
            &solid_png(4, 4, [0, 255, 0, 255]),
        );
        tree.write(
            "icons/Preferred/apps/scalable/clamped.svg",
            &solid_svg("#ffffff"),
        );
        tree.write(
            "icons/Parent/apps/48x48/parent-only.png",
            &solid_png(4, 4, [255, 0, 255, 255]),
        );
        tree.write(
            "icons/hicolor/apps/scalable/fallback.svg",
            &solid_svg("#0000ff"),
        );
        tree.write("icons/hicolor/apps/scalable/wide.svg", {
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16" viewBox="0 0 32 16"><rect width="32" height="16" fill="#0000ff"/></svg>"##
        });
        tree.write(
            "icons/hicolor/apps/scalable/alpha.png",
            &solid_png(4, 4, [200, 100, 50, 128]),
        );
        tree.write("icons/hicolor/apps/scalable/translucent.svg", {
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8" viewBox="0 0 8 8"><rect width="8" height="8" fill="#ff0000" fill-opacity="0.5"/></svg>"##
        });
        tree.write("pixmaps/plain.png", &solid_png(4, 4, [10, 20, 30, 255]));
        tree.write("pixmaps/pixmap-only.svg", &solid_svg("#808080"));
        Fixture {
            search_paths: vec![tree.root.join("icons"), tree.root.join("pixmaps")],
            tree,
        }
    }

    fn pixel(asset: &IconAsset, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * asset.width + x) * 4) as usize;
        [
            asset.pixels[i],
            asset.pixels[i + 1],
            asset.pixels[i + 2],
            asset.pixels[i + 3],
        ]
    }

    #[test]
    fn places_prefers_the_scalable_picture_over_a_small_variant() {
        let fixture = fixture();
        fixture.tree.write(
            "icons/Preferred/apps/48x48/user-trash.png",
            &solid_png(4, 4, [128, 128, 128, 255]),
        );
        fixture.tree.write(
            "icons/Preferred/places/scalable/user-trash.svg",
            &solid_svg("#4060c0"),
        );
        let mut cache =
            IconCache::with_search_paths(vec!["Preferred".into()], fixture.search_paths);
        let asset = cache
            .load_place(&["user-trash", "trash-empty"], 48)
            .unwrap();
        assert!(asset.key.path.ends_with("places/scalable/user-trash.svg"));
        assert_eq!(pixel(&asset, 24, 24), [64, 96, 192, 255]);
    }

    #[test]
    fn resolves_preferred_inherited_and_cyclic_fallback_themes() {
        let fixture = fixture();
        let mut cache =
            IconCache::with_search_paths(vec!["Preferred".into()], fixture.search_paths.clone());

        let scalable = cache.load("scalable-only", 32).unwrap();
        assert_eq!((scalable.width, scalable.height), (32, 32));
        assert_eq!(scalable.pixels.len(), 32 * 32 * 4);
        assert!(scalable
            .key
            .path
            .to_string_lossy()
            .ends_with("Preferred/apps/scalable/scalable-only.svg"));
        assert_eq!(pixel(&scalable, 16, 16), [255, 0, 0, 255]);

        let parent = cache.load("parent-only", 32).unwrap();
        assert!(parent
            .key
            .path
            .to_string_lossy()
            .ends_with("Parent/apps/48x48/parent-only.png"));
        assert_eq!(pixel(&parent, 16, 16), [255, 0, 255, 255]);

        // hicolor inherits Preferred, forming a cycle; lookup still terminates
        // and reaches the hicolor fallback.
        let fallback = cache.load("fallback", 32).unwrap();
        assert!(fallback
            .key
            .path
            .to_string_lossy()
            .ends_with("hicolor/apps/scalable/fallback.svg"));
        assert_eq!(pixel(&fallback, 16, 16), [0, 0, 255, 255]);

        let pixmap = cache.load("pixmap-only", 32).unwrap();
        assert!(pixmap
            .key
            .path
            .to_string_lossy()
            .ends_with("pixmaps/pixmap-only.svg"));
    }

    #[test]
    fn finds_icon_in_theme_directory_missing_from_index() {
        // hicolor ships 1024x1024/apps (e.g. zeron.png) without listing it
        // in Directories=; the lookup must still find the icon there.
        let fixture = fixture();
        fixture.tree.write(
            "icons/hicolor/1024x1024/apps/unlisted.png",
            &solid_png(4, 4, [9, 8, 7, 255]),
        );
        let mut cache =
            IconCache::with_search_paths(vec!["Preferred".into()], fixture.search_paths.clone());
        let asset = cache.load("unlisted", 96).unwrap();
        assert!(asset
            .key
            .path
            .to_string_lossy()
            .ends_with("hicolor/1024x1024/apps/unlisted.png"));
        assert_eq!(pixel(&asset, 48, 48), [9, 8, 7, 255]);
    }

    #[test]
    fn prefers_scalable_svg_and_closest_size_not_below() {
        let fixture = fixture();
        let mut cache =
            IconCache::with_search_paths(vec!["Preferred".into()], fixture.search_paths.clone());

        let both = cache.load("both", 64).unwrap();
        assert!(both
            .key
            .path
            .to_string_lossy()
            .ends_with("Preferred/apps/scalable/both.svg"));
        assert_eq!(pixel(&both, 32, 32), [0, 255, 0, 255]);

        // Explicit extension bypasses the preferred SVG candidate.
        let both_png = cache.load("both.png", 64).unwrap();
        assert!(both_png
            .key
            .path
            .to_string_lossy()
            .ends_with("Preferred/apps/128x128/both.png"));

        // closest size >= request: 48 is picked for 32, 128 for 80 and 100.
        let small = cache.load("sized", 32).unwrap();
        assert!(small
            .key
            .path
            .to_string_lossy()
            .ends_with("Preferred/apps/48x48/sized.png"));
        let medium = cache.load("sized", 80).unwrap();
        assert!(medium
            .key
            .path
            .to_string_lossy()
            .ends_with("Preferred/apps/128x128/sized.png"));
        let large = cache.load("sized", 100).unwrap();
        assert!(large
            .key
            .path
            .to_string_lossy()
            .ends_with("Preferred/apps/128x128/sized.png"));

        // When every candidate is below the request, pick the largest closest.
        let oversized = cache.load("sized", 200).unwrap();
        assert!(oversized
            .key
            .path
            .to_string_lossy()
            .ends_with("Preferred/apps/128x128/sized.png"));
    }

    #[test]
    fn clamps_sizes_and_fits_aspect_ratio_centered() {
        let fixture = fixture();
        let mut cache =
            IconCache::with_search_paths(vec!["Preferred".into()], fixture.search_paths.clone());

        let tiny = cache.load("clamped", 1).unwrap();
        assert_eq!(tiny.width, 8);
        assert_eq!(tiny.key.size, 8);
        let huge = cache.load("clamped", 100_000).unwrap();
        assert_eq!(huge.width, 512);
        assert_eq!(huge.pixels.len(), 512 * 512 * 4);

        let wide = cache.load("wide", 32).unwrap();
        assert_eq!(pixel(&wide, 16, 0), [0, 0, 0, 0]);
        assert_eq!(pixel(&wide, 16, 8), [0, 0, 255, 255]);
        assert_eq!(pixel(&wide, 16, 23), [0, 0, 255, 255]);
        assert_eq!(pixel(&wide, 16, 24), [0, 0, 0, 0]);
    }

    #[test]
    fn png_output_is_premultiplied_and_svg_alpha_is_premultiplied() {
        let fixture = fixture();
        let mut cache =
            IconCache::with_search_paths(vec!["Preferred".into()], fixture.search_paths.clone());
        let alpha = cache.load("alpha", 16).unwrap();
        for y in 0..alpha.height {
            for x in 0..alpha.width {
                let p = pixel(&alpha, x, y);
                assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
                assert!((p[0] as i32 - 100).abs() <= 1, "pixel {p:?}");
                assert!((p[1] as i32 - 50).abs() <= 1, "pixel {p:?}");
                assert!((p[2] as i32 - 25).abs() <= 1, "pixel {p:?}");
                assert_eq!(p[3], 128);
            }
        }

        let translucent = cache.load("translucent", 16).unwrap();
        let p = pixel(&translucent, 8, 8);
        assert!((p[3] as i32 - 128).abs() <= 2, "alpha {p:?}");
        assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
    }

    #[test]
    fn bilinear_resize_preserves_premultiplied_precision_and_fit() {
        // 2x1: red, blue. Fitted into 4x4 => 4x2 centred at y=1..3.
        let source = [255, 0, 0, 255, 0, 0, 255, 255];
        let out = bilinear_resize_premul(&source, 2, 1, 4);
        assert_eq!(out.len(), 4 * 4 * 4);
        for x in 0..4 {
            assert_eq!(&out[x * 4..x * 4 + 4], &[0, 0, 0, 0]);
            assert_eq!(&out[3 * 16 + x * 4..3 * 16 + x * 4 + 4], &[0, 0, 0, 0]);
        }
        assert_eq!(&out[16..20], &[255, 0, 0, 255]);
        assert_eq!(&out[20..24], &[191, 0, 64, 255]);
        assert_eq!(&out[32..36], &[255, 0, 0, 255]);
    }

    #[test]
    fn cache_hits_are_arc_identical_and_lru_evicts_oldest() {
        let tree = TempTree::new("cache");
        let search = vec![tree.root.join("icons")];
        tree.write(
            "icons/hicolor/index.theme",
            br#"[Icon Theme]
Directories=scalable
[scalable]
Size=64
Type=Scalable
"#,
        );
        for name in ["a", "b", "c"] {
            tree.write(
                &format!("icons/hicolor/scalable/{name}.svg"),
                &solid_svg("#112233"),
            );
        }
        let mut cache = IconCache::with_search_paths(vec!["hicolor".into()], search);
        cache.max_assets = 2;
        cache.max_bytes = 1024 * 1024;

        let a = cache.load("a", 16).unwrap();
        let b = cache.load("b", 16).unwrap();
        assert_eq!(cache.cached_assets(), 2);
        assert_eq!(cache.memory_bytes(), 2 * 16 * 16 * 4);

        let a_again = cache.load("a", 16).unwrap();
        assert!(Arc::ptr_eq(&a, &a_again));

        // a was touched, so b is the LRU victim when c arrives.
        let c = cache.load("c", 16).unwrap();
        assert_eq!(cache.cached_assets(), 2);
        assert_eq!(cache.memory_bytes(), 2 * 16 * 16 * 4);
        let a_after = cache.load("a", 16).unwrap();
        assert!(Arc::ptr_eq(&a, &a_after));
        let c_after = cache.load("c", 16).unwrap();
        assert!(Arc::ptr_eq(&c, &c_after));

        let b_reloaded = cache.load("b", 16).unwrap();
        assert!(!Arc::ptr_eq(&b, &b_reloaded));

        assert!(cache.evict(&b_reloaded.key));
        assert_eq!(cache.cached_assets(), 1);
        assert!(!cache.evict(&b_reloaded.key));
        cache.clear();
        assert_eq!(cache.cached_assets(), 0);
        assert_eq!(cache.memory_bytes(), 0);
    }

    #[test]
    fn failure_cache_avoids_repeated_probes_until_cleared() {
        let tree = TempTree::new("failure");
        let search = vec![tree.root.join("icons")];
        tree.write(
            "icons/hicolor/index.theme",
            br#"[Icon Theme]
Directories=scalable
[scalable]
Size=64
Type=Scalable
"#,
        );
        let mut cache = IconCache::with_search_paths(vec!["hicolor".into()], search);
        assert!(cache.load("later", 16).is_none());
        tree.write("icons/hicolor/scalable/later.svg", &solid_svg("#ffffff"));
        // The miss is cached, so creating the file does not change the answer
        // until the caller explicitly clears failures/evicts.
        assert!(cache.load("later", 16).is_none());
        cache.clear_failures();
        assert!(cache.load("later", 16).is_some());
    }

    #[test]
    fn rejects_traversal_bad_names_oversized_files_and_absurd_images() {
        let fixture = fixture();
        let mut cache =
            IconCache::with_search_paths(vec!["Preferred".into()], fixture.search_paths.clone());

        for bad in [
            "",
            ".",
            "..",
            "../icons/Preferred/apps/scalable/scalable-only",
            "apps/scalable/scalable-only",
            "a/b",
            "a\\b",
            "foo..bar",
            "/etc/passwd",
            "/etc",
        ] {
            assert!(cache.load(bad, 32).is_none(), "accepted name {bad:?}");
        }

        // Absolute regular SVG/PNG files are allowed (desktop Icon= paths).
        let abs_png = fixture.tree.root.join("pixmaps/plain.png");
        let abs = cache.load(abs_png.to_str().unwrap(), 16).unwrap();
        assert_eq!(abs.key.path, abs_png);
        assert_eq!(pixel(&abs, 8, 8), [10, 20, 30, 255]);
        let abs_svg = fixture
            .tree
            .root
            .join("icons/hicolor/apps/scalable/fallback.svg");
        let abs = cache.load(abs_svg.to_str().unwrap(), 16).unwrap();
        assert_eq!(pixel(&abs, 8, 8), [0, 0, 255, 255]);

        // Bad image payloads, oversized files and absurd dimensions are rejected.
        fixture
            .tree
            .write("icons/hicolor/apps/scalable/bad.png", b"not a png");
        assert!(cache.load("bad.png", 16).is_none());

        let wide = encode_png(1200, 1, &vec![0u8; 1200 * 4]);
        fixture
            .tree
            .write("icons/hicolor/apps/scalable/absurd.png", &wide);
        assert!(cache.load("absurd.png", 16).is_none());

        fixture.tree.write(
            "icons/hicolor/apps/scalable/oversize.svg",
            &vec![b' '; (MAX_ICON_FILE_BYTES + 1) as usize],
        );
        assert!(cache.load("oversize.svg", 16).is_none());
        let oversize_abs = fixture
            .tree
            .root
            .join("icons/hicolor/apps/scalable/oversize.svg");
        assert!(cache.load(oversize_abs.to_str().unwrap(), 16).is_none());
    }

    fn encode_jpeg(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
        encoder
            .encode(rgb, width, height, image::ExtendedColorType::Rgb8)
            .unwrap();
        out
    }

    #[test]
    fn synthetic_premultiplied_assets_validate_and_use_stable_keys() {
        let pixels = vec![255, 0, 0, 255, 50, 25, 10, 128, 0, 0, 0, 0, 10, 20, 30, 100];
        let a = IconAsset::from_premultiplied_rgba(2, 2, pixels.clone()).unwrap();
        let b = IconAsset::from_premultiplied_rgba(2, 2, pixels.clone()).unwrap();
        assert_eq!((a.width, a.height), (2, 2));
        assert_eq!(a.pixels.as_ref(), pixels.as_slice());
        assert_eq!(a.key, b.key);
        assert_eq!(a.key.size, 2);
        assert_eq!(a.key.mtime_ns, 0);
        assert!(a.key.path.to_string_lossy().starts_with("media:"));
        let mut different = pixels.clone();
        different[0] = 254;
        let c = IconAsset::from_premultiplied_rgba(2, 2, different).unwrap();
        assert_ne!(a.key.hash, c.key.hash);
        assert_ne!(a.key.path, c.key.path);

        assert!(IconAsset::from_premultiplied_rgba(0, 2, vec![]).is_err());
        assert!(IconAsset::from_premultiplied_rgba(2, 0, vec![]).is_err());
        assert!(IconAsset::from_premultiplied_rgba(2, 2, vec![0; 15]).is_err());
        assert!(IconAsset::from_premultiplied_rgba(2, 2, vec![0; 17]).is_err());
        assert!(
            IconAsset::from_premultiplied_rgba(MAX_RASTER_DIMENSION + 1, 1, vec![0; 4]).is_err()
        );
        // Not premultiplied: color channel exceeds alpha.
        assert!(IconAsset::from_premultiplied_rgba(1, 1, vec![128, 0, 0, 64]).is_err());
    }

    #[test]
    fn encoded_raster_decodes_png_jpeg_and_preserves_aspect() {
        let png = solid_png(4, 2, [200, 100, 50, 128]);
        let png_asset = IconAsset::from_encoded_raster(&png, 8).unwrap();
        assert_eq!((png_asset.width, png_asset.height), (4, 2));
        assert_eq!(png_asset.pixels.len(), 4 * 2 * 4);
        assert_eq!(&png_asset.pixels[0..4], &[100, 50, 25, 128]);
        assert_eq!(png_asset.key.size, 4);
        assert!(png_asset.key.path.to_string_lossy().starts_with("media:"));
        let png_again = decode_raster_asset(&png, 8).unwrap();
        assert_eq!(png_asset.key, png_again.key);

        // Larger than max_dim: downscale preserving the 2:1 aspect ratio.
        let wide = solid_png(64, 32, [10, 20, 30, 255]);
        let scaled = IconAsset::from_encoded_raster(&wide, 16).unwrap();
        assert_eq!((scaled.width, scaled.height), (16, 8));
        assert_eq!(scaled.pixels.len(), 16 * 8 * 4);
        assert_eq!(&scaled.pixels[0..4], &[10, 20, 30, 255]);

        // max_dim is clamped to 8..=512: 32x16 with max_dim=1 becomes 8x4.
        let tiny_bound = IconAsset::from_encoded_raster(&wide, 1).unwrap();
        assert_eq!((tiny_bound.width, tiny_bound.height), (8, 4));

        let rgb = vec![220u8, 30, 30].repeat(32 * 16);
        let jpeg = encode_jpeg(32, 16, &rgb);
        let jpeg_asset = IconAsset::from_encoded_raster(&jpeg, 8).unwrap();
        assert_eq!((jpeg_asset.width, jpeg_asset.height), (8, 4));
        assert_eq!(jpeg_asset.pixels.len(), 8 * 4 * 4);
        let center = ((2 * jpeg_asset.width + 4) * 4) as usize;
        assert!(jpeg_asset.pixels[center] > 160);
        assert_eq!(jpeg_asset.pixels[center + 3], 255);
    }

    #[test]
    fn backdrop_decoder_accepts_larger_output_than_icon_limit() {
        let png = solid_png(600, 300, [200, 100, 50, 255]);
        // Unlike from_encoded_raster (clamped to 512), backdrops can keep
        // dimensions above the icon cap while still fitting the output.
        assert!(IconAsset::from_encoded_raster(&png, 1024).unwrap().width <= 512);
        let big = decode_backdrop_asset(&png, 1024).unwrap();
        assert_eq!((big.width, big.height), (600, 300));
        assert_eq!(decode_backdrop_asset(&png, 16).unwrap().width, 16);
        assert!(decode_backdrop_asset(&[], 64).is_err());
        assert!(decode_backdrop_asset(b"not an image", 64).is_err());
        let oversized = vec![0u8; MAX_BACKDROP_INPUT_BYTES + 1];
        assert!(decode_backdrop_asset(&oversized, 64).is_err());
    }

    #[test]
    fn encoded_raster_decodes_webp_gif_and_bmp() {
        let rgba: Vec<u8> = (0..8_u32)
            .flat_map(|_| [200u8, 40, 90, 255])
            .collect::<Vec<_>>()
            .repeat(8);
        let rgba8 = rgba.clone();
        let mut webp = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut webp)
            .encode(&rgba8, 8, 8, image::ExtendedColorType::Rgba8)
            .unwrap();
        let webp_asset = IconAsset::from_encoded_raster(&webp, 8).unwrap();
        assert_eq!((webp_asset.width, webp_asset.height), (8, 8));
        assert!(webp_asset.pixels[3] == 255);

        let mut gif = Vec::new();
        image::codecs::gif::GifEncoder::new(&mut gif)
            .encode(&rgba8, 8, 8, image::ExtendedColorType::Rgba8)
            .unwrap();
        let gif_asset = IconAsset::from_encoded_raster(&gif, 8).unwrap();
        assert_eq!((gif_asset.width, gif_asset.height), (8, 8));

        let mut bmp = Vec::new();
        image::codecs::bmp::BmpEncoder::new(&mut bmp)
            .encode(&rgba8, 8, 8, image::ExtendedColorType::Rgba8)
            .unwrap();
        let bmp_asset = IconAsset::from_encoded_raster(&bmp, 8).unwrap();
        assert_eq!((bmp_asset.width, bmp_asset.height), (8, 8));
    }

    #[test]
    fn encoded_raster_rejects_malformed_unsupported_and_oversized_inputs() {
        assert!(IconAsset::from_encoded_raster(&[], 64).is_err());
        assert!(IconAsset::from_encoded_raster(b"not an image", 64).is_err());
        assert!(IconAsset::from_encoded_raster(&solid_svg("#ff0000"), 64).is_err());

        // PNG header with dimensions above the generic raster limit.
        let absurd = encode_png(
            MAX_RASTER_DIMENSION + 1,
            1,
            &vec![0u8; ((MAX_RASTER_DIMENSION + 1) * 4) as usize],
        );
        assert!(IconAsset::from_encoded_raster(&absurd, 64).is_err());

        // Truncated PNG data is rejected.
        let png = solid_png(8, 8, [1, 2, 3, 255]);
        assert!(IconAsset::from_encoded_raster(&png[..png.len() / 2], 64).is_err());

        let oversized = vec![0u8; MAX_RASTER_INPUT_BYTES + 1];
        assert!(IconAsset::from_encoded_raster(&oversized, 64).is_err());
    }
}

#[cfg(test)]
mod axis_tests {
    use super::*;

    #[test]
    fn icon_axes_defaults_and_clamping_preserve_legacy_defaults() {
        let resolved = IconAxes::default().resolve(24.0, 500);
        assert_eq!(resolved.fill, 0.0);
        assert_eq!(resolved.grad, 0.0);
        assert_eq!(resolved.opsz, 24.0);
        assert_eq!(resolved.weight, 500);

        // Auto opsz follows rounded-up pixel size and clamps to the font range.
        assert_eq!(IconAxes::default().resolve(8.0, 400).opsz, ICON_OPSZ_MIN);
        assert_eq!(IconAxes::default().resolve(64.0, 400).opsz, ICON_OPSZ_MAX);
        assert_eq!(IconAxes::default().resolve(20.2, 400).opsz, 21.0);

        let clamped = IconAxes {
            fill: 99.0,
            grad: 999.0,
            opsz: Some(1.0),
            weight: Some(9999),
        }
        .resolve(24.0, 400);
        assert_eq!(clamped.fill, ICON_FILL_MAX);
        assert_eq!(clamped.grad, ICON_GRAD_MAX);
        assert_eq!(clamped.opsz, ICON_OPSZ_MIN);
        assert_eq!(clamped.weight, ICON_WEIGHT_MAX);

        let low = IconAxes {
            fill: -4.0,
            grad: -999.0,
            opsz: Some(999.0),
            weight: Some(1),
        }
        .resolve(24.0, 400);
        assert_eq!(low.fill, ICON_FILL_MIN);
        assert_eq!(low.grad, ICON_GRAD_MIN);
        assert_eq!(low.opsz, ICON_OPSZ_MAX);
        assert_eq!(low.weight, ICON_WEIGHT_MIN);

        let explicit = IconAxes {
            fill: 0.5,
            grad: 100.0,
            opsz: Some(36.0),
            weight: Some(650),
        }
        .resolve(24.0, 400);
        assert_eq!(
            explicit,
            ResolvedIconAxes {
                fill: 0.5,
                grad: 100.0,
                opsz: 36.0,
                weight: 650
            }
        );

        let nan = IconAxes {
            fill: f32::NAN,
            grad: f32::INFINITY,
            opsz: Some(f32::NAN),
            weight: None,
        }
        .resolve(24.0, 450);
        assert_eq!(
            nan,
            ResolvedIconAxes {
                fill: 0.0,
                grad: 0.0,
                opsz: ICON_OPSZ_DEFAULT,
                weight: 450
            }
        );
    }

    #[test]
    fn decode_animated_image_handles_multiframe_gif_and_static_png() {
        let mut gif_bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif_bytes);
            encoder
                .set_repeat(image::codecs::gif::Repeat::Infinite)
                .expect("repeat");
            let red = image::RgbaImage::from_pixel(16, 12, image::Rgba([255, 0, 0, 255]));
            let blue = image::RgbaImage::from_pixel(16, 12, image::Rgba([0, 0, 255, 255]));
            let f1 = image::Frame::from_parts(
                red.clone(),
                0,
                0,
                image::Delay::from_numer_denom_ms(60, 1),
            );
            let f2 = image::Frame::from_parts(blue, 0, 0, image::Delay::from_numer_denom_ms(10, 1));
            let f3 = image::Frame::from_parts(red, 0, 0, image::Delay::from_numer_denom_ms(0, 1));
            encoder.encode_frames([f1, f2, f3]).expect("encode gif");
        }
        let frames = decode_animated_image(&gif_bytes, 64, 8).expect("decode gif");
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0].asset.width, 16);
        assert_eq!(frames[0].asset.height, 12);
        assert_eq!(frames[0].delay_ms, 60);
        // 10ms (1 centisecond) clamps up to MIN_FRAME_DELAY_MS; 0ms defaults to 100ms.
        assert_eq!(frames[1].delay_ms, MIN_FRAME_DELAY_MS);
        assert_eq!(frames[2].delay_ms, DEFAULT_FRAME_DELAY_MS);
        // Frame cap is honored.
        let capped = decode_animated_image(&gif_bytes, 64, 1).expect("capped gif");
        assert_eq!(capped.len(), 1);
        // max_frames=0 and empty input fail loudly.
        assert!(decode_animated_image(&gif_bytes, 64, 0).is_err());
        assert!(decode_animated_image(&[], 64, 4).is_err());

        // Static PNG falls back to one frame reusing IconAsset::from_encoded_raster.
        use image::ImageEncoder;
        let mut png_bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png_bytes)
            .write_image(
                &[20u8, 120, 220, 255].repeat(4 * 4),
                4,
                4,
                image::ExtendedColorType::Rgba8,
            )
            .expect("encode png");
        let static_frames = decode_animated_image(&png_bytes, 64, 8).expect("decode png");
        assert_eq!(static_frames.len(), 1);
        assert_eq!(static_frames[0].delay_ms, DEFAULT_FRAME_DELAY_MS);
        assert_eq!(static_frames[0].asset.width, 4);
    }
}
