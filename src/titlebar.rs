//! Titlebar and window-decoration geometry shared by compositors.
//!
//! Everything here is pure arithmetic over logical pixels: rounded-rect
//! signed-distance fields with the exact row spans a CPU rasterizer
//! needs to touch only the covered band, border-ring coverage, gradient
//! sampling, premultiplied-alpha byte blending, contrast helpers, and
//! the frame plan that splits one window box into bar, content, border
//! and shadow rects (attached, detached and hidden bars), traffic-light
//! layout and hit rects, and title-area limits.
//!
//! No windowing policy lives here: callers decide visibility, focus,
//! drag state and texture caching, and pass the results in. Radii are
//! `[f32; 4]` in `[top-left, top-right, bottom-right, bottom-left]`
//! order, matching the shader uniforms consumers already use.
//!
//! Radii fitting is uniformly the CSS adjacent-sum rule
//! ([`crate::style::CornerRadius::fitted`], [`clamped_radii`],
//! [`fit_radii`]): adjacent pairs are scaled into their shared side,
//! with no per-corner cap at half the smaller side. Mixing policies
//! made border/shadow arcs disagree with the titlebar raster's arc
//! whenever a radius exceeded half the bar height (a 22px radius on
//! a 35px bar), producing a double outline at the top corners.

/// Horizontal span of the `sdf <= c` region of a rounded rect at row
/// `y` (pixel-centre coordinates). `radii` are `[tl, tr, br, bl]`
/// (already clamped by [`clamped_radii`]); `c > 0` dilates, `c < 0`
/// erodes. `None` when the row lies outside the offset region
/// vertically.
///
/// The offset region is the rounded rect expanded/eroded by `c`: bounds
/// `[-c, w+c] x [-c, h+c]`, corner radii `r + c` (clamped at 0, where the
/// corner becomes sharp) around the original corner centres. This is
/// the Minkowski offset of the distance field, exact for
/// [`rounded_sdf`].
#[must_use]
pub fn rounded_offset_row_span(
    y: f32,
    width: f32,
    height: f32,
    radii: [f32; 4],
    c: f32,
) -> Option<(f32, f32)> {
    if y < -c || y > height + c {
        return None;
    }
    let arc_left = |r: f32, centre_y: f32| -> f32 {
        let off = r + c;
        if off <= 0.0 {
            -c
        } else {
            let dy = y - centre_y;
            r - (off * off - dy * dy).max(0.0).sqrt()
        }
    };
    let arc_right = |r: f32, centre_y: f32| -> f32 {
        let off = r + c;
        if off <= 0.0 {
            width + c
        } else {
            let dy = y - centre_y;
            (width - r) + (off * off - dy * dy).max(0.0).sqrt()
        }
    };
    let left = if y < radii[0] {
        arc_left(radii[0], radii[0])
    } else if y > height - radii[3] {
        arc_left(radii[3], height - radii[3])
    } else {
        -c
    };
    let right = if y < radii[1] {
        arc_right(radii[1], radii[1])
    } else if y > height - radii[2] {
        arc_right(radii[2], height - radii[2])
    } else {
        width + c
    };
    Some((left, right))
}

/// Pixel-index window covering x span `[lo, hi]` (pixel centres at
/// `px - origin + 0.5`), widened by `margin` pixels on both sides.
#[must_use]
pub fn span_pixel_window(origin: i32, lo: f32, hi: f32, margin: i32) -> (i32, i32) {
    let start = (origin as f32 + lo - 0.5).ceil() as i32 - margin;
    let end = (origin as f32 + hi - 0.5).floor() as i32 + margin;
    (start, end)
}

/// CSS adjacent-sum scale factor for radii `[tl, tr, br, bl]` on a
/// `width` by `height` rect: the largest `f <= 1` keeping every
/// adjacent pair within its shared side. Non-finite radii or sides
/// yield 1 (callers that need hostile-input rejection use
/// [`clamped_radii`]).
fn css_fit_scale(width: f32, height: f32, radii: [f32; 4]) -> f32 {
    let mut scale = 1.0f32;
    for (sum, side) in [
        (radii[0] + radii[1], width),
        (radii[3] + radii[2], width),
        (radii[0] + radii[3], height),
        (radii[1] + radii[2], height),
    ] {
        if sum > side && sum > 0.0 && side >= 0.0 {
            scale = scale.min(side / sum);
        }
    }
    if scale.is_finite() {
        scale
    } else {
        1.0
    }
}

/// Rounded-rect signed distance with per-corner radii `[tl, tr, br, bl]`.
/// Radii are CSS-fitted internally (adjacent sums scaled to their
/// sides), so callers may pass raw configuration values: a 22px radius
/// on a 35px-tall bar with a 4px junction radius stays 22px. The sqrt
/// is only needed in the corner squares; elsewhere the distance
/// reduces to one axis (same value, no libm call). Non-positive sizes
/// have no interior and return positive infinity.
#[must_use]
pub fn rounded_sdf(x: f32, y: f32, width: f32, height: f32, radii: [f32; 4]) -> f32 {
    if width <= 0.0 || height <= 0.0 {
        return f32::INFINITY;
    }
    let radii = {
        let f = css_fit_scale(width, height, radii);
        radii.map(|r| (r * f).max(0.0))
    };
    let cx = width * 0.5;
    let cy = height * 0.5;
    let r = if x < cx {
        if y < cy {
            radii[0]
        } else {
            radii[3]
        }
    } else if y < cy {
        radii[1]
    } else {
        radii[2]
    };
    let qx = (x - cx).abs() - (cx - r);
    let qy = (y - cy).abs() - (cy - r);
    if qx <= 0.0 && qy <= 0.0 {
        qx.max(qy) - r
    } else if qx <= 0.0 {
        qy - r
    } else if qy <= 0.0 {
        qx - r
    } else {
        (qx * qx + qy * qy).sqrt() - r
    }
}

/// Radii fitted the way [`rounded_sdf`] fits them (CSS adjacent-sum
/// scaling), or `None` when the geometry is hostile (non-finite,
/// negative, or huge) and callers must fall back to per-pixel
/// evaluation. A single corner may exceed half the smaller side as
/// long as every adjacent pair fits its side.
#[must_use]
pub fn clamped_radii(width: f32, height: f32, radii: [f32; 4]) -> Option<[f32; 4]> {
    if !width.is_finite()
        || !height.is_finite()
        || width <= 0.0
        || height <= 0.0
        || width > 1.0e6
        || height > 1.0e6
    {
        return None;
    }
    let mut out = [0.0f32; 4];
    for (dst, r) in out.iter_mut().zip(radii) {
        if !r.is_finite() || r < 0.0 || r > 1.0e6 {
            return None;
        }
        *dst = r;
    }
    let f = css_fit_scale(width, height, out);
    Some(out.map(|r| r * f))
}

/// Fits radii to a rect the way [`rounded_sdf`] fits them (CSS
/// adjacent-sum scaling), but infallibly: non-finite or negative
/// radii become 0, and a non-finite or non-positive rect zeroes every
/// corner.
#[must_use]
pub fn fit_radii(radii: [f32; 4], width: f32, height: f32) -> [f32; 4] {
    if !(width.is_finite() && height.is_finite()) || width <= 0.0 || height <= 0.0 {
        return [0.0; 4];
    }
    let clean = radii.map(|r| {
        if r.is_finite() && r > 0.0 {
            r
        } else {
            0.0
        }
    });
    let f = css_fit_scale(width, height, clean);
    clean.map(|r| r * f)
}

/// Anti-aliased fill coverage from signed distance: `clamp(0.5 - sdf)`
/// is the exact pixel-area coverage for a straight edge (the SDF
/// gradient has magnitude 1) and a first-order-exact ramp on curves.
#[must_use]
pub fn fill_coverage(sdf: f32) -> f32 {
    (0.5 - sdf).clamp(0.0, 1.0)
}

/// Stroke coverage: fraction of the pixel covered by the band
/// `|sdf| <= half`, linear in `|sdf|` (exact for straight bands).
#[must_use]
pub fn stroke_coverage(sdf: f32, half: f32) -> f32 {
    (half + 0.5 - sdf.abs()).clamp(0.0, 1.0)
}

/// Smoothstep coverage over a filter of `filter_width` logical pixels
/// around the signed distance: 1 well inside, 0 well outside, 0.5 on
/// the edge. A non-positive or non-finite filter falls back to the
/// linear one-pixel ramp ([`fill_coverage`]).
#[must_use]
pub fn soft_coverage(sdf: f32, filter_width: f32) -> f32 {
    if !filter_width.is_finite() || filter_width <= 0.0 {
        return fill_coverage(sdf);
    }
    let t = (0.5 - sdf / filter_width).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Border soft-edge filter: smoothstep over a 1.5px ramp around the
/// signed distance (the filter CPU border rasters were tuned with).
#[must_use]
pub fn border_soft(distance: f32) -> f32 {
    soft_coverage(distance, 1.5)
}

/// Border-ring coverage at pixel centre `(cx, cy)`:
/// `soft(outer) - soft(inner)` with the 1.5px [`border_soft`] filter.
/// `has_inner` is false when the ring saturates the rect (no hole).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn border_ring_coverage(
    cx: f32,
    cy: f32,
    width: f32,
    height: f32,
    outer_radii: [f32; 4],
    has_inner: bool,
    border_width: f32,
    inner_width: f32,
    inner_height: f32,
    inner_radii: [f32; 4],
) -> f32 {
    let outer = border_soft(rounded_sdf(cx, cy, width, height, outer_radii));
    if outer <= 0.0 {
        return 0.0;
    }
    if has_inner {
        let inner = border_soft(rounded_sdf(
            cx - border_width,
            cy - border_width,
            inner_width,
            inner_height,
            inner_radii,
        ));
        (outer - inner).clamp(0.0, 1.0)
    } else {
        outer
    }
}

/// Gradient direction `(dx, dy, extent)` for a border sample, or
/// `None` when fewer than two stops exist (single-colour border).
/// The angle follows the Hyprland convention: 0 degrees runs
/// left-to-right, 90 degrees bottom-to-top. Hoisting this out of a
/// pixel loop keeps per-pixel sampling to one multiply-add.
#[must_use]
pub fn gradient_direction(
    width: f32,
    height: f32,
    angle_degrees: f32,
    stop_count: usize,
) -> Option<(f32, f32, f32)> {
    if stop_count < 2 {
        return None;
    }
    let (sin, cos) = angle_degrees.to_radians().sin_cos();
    let extent = (width * 0.5 * cos.abs() + height * 0.5 * sin.abs()).max(0.0001);
    Some((cos, -sin, extent))
}

/// Samples a linear gradient at `(x, y)`. With no direction (see
/// [`gradient_direction`]) the first stop wins, or `fallback` when the
/// gradient is empty. Stops are evenly distributed.
#[must_use]
pub fn gradient_sample(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    direction: Option<(f32, f32, f32)>,
    gradient: &[[f32; 3]],
    fallback: [f32; 3],
) -> [f32; 3] {
    match direction {
        Some((dx, dy, extent)) => {
            let t = (((x - width * 0.5) * dx + (y - height * 0.5) * dy) / (extent * 2.0) + 0.5)
                .clamp(0.0, 1.0);
            let position = t * (gradient.len() - 1) as f32;
            let index = (position.floor() as usize).min(gradient.len() - 2);
            let fraction = position - index as f32;
            let from = gradient[index];
            let to = gradient[index + 1];
            [
                from[0] + (to[0] - from[0]) * fraction,
                from[1] + (to[1] - from[1]) * fraction,
                from[2] + (to[2] - from[2]) * fraction,
            ]
        }
        None => gradient.first().copied().unwrap_or(fallback),
    }
}

/// Premultiplies a straight RGBA colour by an extra opacity factor.
#[must_use]
pub fn premultiply(color: [f32; 4], opacity: f32) -> [f32; 4] {
    let alpha = (color[3] * opacity).clamp(0.0, 1.0);
    [
        color[0].clamp(0.0, 1.0) * alpha,
        color[1].clamp(0.0, 1.0) * alpha,
        color[2].clamp(0.0, 1.0) * alpha,
        alpha,
    ]
}

/// Premultiplies an RGB colour into a packed RGBA byte pixel with the
/// given alpha (clamped to `0..=1`).
#[must_use]
pub fn premultiply_rgb(color: [f32; 3], alpha: f32) -> [u8; 4] {
    let alpha = alpha.clamp(0.0, 1.0);
    [
        (color[0].clamp(0.0, 1.0) * alpha * 255.0).round() as u8,
        (color[1].clamp(0.0, 1.0) * alpha * 255.0).round() as u8,
        (color[2].clamp(0.0, 1.0) * alpha * 255.0).round() as u8,
        (alpha * 255.0).round() as u8,
    ]
}

/// Source-over blends one premultiplied RGBA source pixel into a
/// packed RGBA destination pixel.
pub fn blend(dst: &mut [u8], src: [f32; 4]) {
    let inv = 1.0 - src[3];
    dst[0] = ((src[0] * 255.0) + f32::from(dst[0]) * inv).round() as u8;
    dst[1] = ((src[1] * 255.0) + f32::from(dst[1]) * inv).round() as u8;
    dst[2] = ((src[2] * 255.0) + f32::from(dst[2]) * inv).round() as u8;
    dst[3] = ((src[3] * 255.0) + f32::from(dst[3]) * inv).round() as u8;
}

/// Bounds-safe index for one RGBA pixel in a tightly packed buffer.
#[must_use]
pub fn pixel_index(len: usize, stride: usize, x: i32, y: i32) -> Option<usize> {
    if x < 0 || y < 0 || stride == 0 {
        return None;
    }
    let index = (y as usize)
        .checked_mul(stride)?
        .checked_add((x as usize).checked_mul(4)?)?;
    (index.checked_add(4)? <= len).then_some(index)
}

/// WCAG relative luminance of an sRGB colour.
#[must_use]
pub fn relative_luminance(rgb: [f32; 3]) -> f32 {
    let linear = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

/// WCAG contrast ratio between two sRGB colours (`1.0` for identical
/// colours, up to `21.0` for black against white).
#[must_use]
pub fn contrast_ratio(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (hi, lo) = {
        let (la, lb) = (relative_luminance(a), relative_luminance(b));
        if la >= lb {
            (la, lb)
        } else {
            (lb, la)
        }
    };
    (hi + 0.05) / (lo + 0.05)
}

/// Glyph colour that reads on a filled button: near-black or
/// near-white ink, whichever contrasts more with the fill as
/// composited over the given background.
#[must_use]
pub fn glyph_contrast_color(fill: [f32; 4], over: [f32; 4], alpha: f32) -> [f32; 4] {
    let effective = [
        fill[0].clamp(0.0, 1.0) * fill[3] + over[0].clamp(0.0, 1.0) * (1.0 - fill[3]),
        fill[1].clamp(0.0, 1.0) * fill[3] + over[1].clamp(0.0, 1.0) * (1.0 - fill[3]),
        fill[2].clamp(0.0, 1.0) * fill[3] + over[2].clamp(0.0, 1.0) * (1.0 - fill[3]),
    ];
    let dark = [0.08, 0.08, 0.08];
    let light = [0.96, 0.96, 0.96];
    let ink = if contrast_ratio(effective, dark) >= contrast_ratio(effective, light) {
        dark
    } else {
        light
    };
    [ink[0], ink[1], ink[2], alpha.clamp(0.0, 1.0)]
}

/// Moves a colour toward its luminance grey. `amount` 1 is fully grey.
#[must_use]
pub fn desaturate(color: [f32; 4], amount: f32) -> [f32; 4] {
    let amount = amount.clamp(0.0, 1.0);
    let grey = 0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2];
    [
        color[0] + (grey - color[0]) * amount,
        color[1] + (grey - color[1]) * amount,
        color[2] + (grey - color[2]) * amount,
        color[3],
    ]
}

/// Moves a colour's RGB toward white by `amount` (hover brightening).
#[must_use]
pub fn brighten(color: [f32; 4], amount: f32) -> [f32; 4] {
    let amount = amount.clamp(0.0, 1.0);
    [
        color[0] + (1.0 - color[0]) * amount,
        color[1] + (1.0 - color[1]) * amount,
        color[2] + (1.0 - color[2]) * amount,
        color[3],
    ]
}

/// sRGB luma (Rec. 601 weights) of a straight colour in `0..=1`.
/// This is the luma CPU icon tinting was tuned with; it is not the
/// linear-light WCAG luminance of [`relative_luminance`].
#[must_use]
pub fn srgb_luma(rgb: [f32; 3]) -> f32 {
    0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2]
}

/// Tints a pixel by its luminance, the way dock icon tinting does:
/// the result keeps the source pixel's luma (so internal shading and
/// contrast survive at any size) while its hue moves toward `tint`
/// by `amount` (`0` = source unchanged, `1` = fully tinted). The
/// fully tinted colour is `tint` scaled so its luma equals the
/// source luma, clamped per channel. A near-black `tint` has no hue
/// to scale, so it falls back to plain desaturation (grey at the
/// source luma). Alpha is the caller's concern and is never part of
/// this computation — translucent pixels keep both their alpha and
/// their straight-colour shading.
#[must_use]
pub fn tint_by_luminance(src_rgb: [f32; 3], tint_rgb: [f32; 3], amount: f32) -> [f32; 3] {
    let amount = amount.clamp(0.0, 1.0);
    if amount <= 0.0 {
        return src_rgb;
    }
    let luma = srgb_luma(src_rgb);
    let tint_luma = srgb_luma(tint_rgb);
    let tinted = if tint_luma <= 0.001 {
        [luma; 3]
    } else {
        let scale = luma / tint_luma;
        [
            (tint_rgb[0] * scale).clamp(0.0, 1.0),
            (tint_rgb[1] * scale).clamp(0.0, 1.0),
            (tint_rgb[2] * scale).clamp(0.0, 1.0),
        ]
    };
    [
        src_rgb[0] + (tinted[0] - src_rgb[0]) * amount,
        src_rgb[1] + (tinted[1] - src_rgb[1]) * amount,
        src_rgb[2] + (tinted[2] - src_rgb[2]) * amount,
    ]
}

/// Whether an icon is a symbolic glyph (transparent surround, the
/// alpha shape is the glyph) rather than full-bleed art (an opaque
/// tile, possibly with a transparent margin). Classification samples
/// a ring just inside the frame plus overall opaque coverage: a
/// sparse ring alone misclassifies margined rounded tiles as
/// symbolic, which would flatten them to a solid accent fill, so a
/// sparse ring only counts as symbolic when opaque pixels are also a
/// minority of the frame. `rgba` is straight-alpha, tightly packed;
/// empty or truncated input reports symbolic (there is no tile to
/// preserve).
#[must_use]
pub fn icon_is_symbolic(rgba: &[u8], width: usize, height: usize) -> bool {
    if width == 0 || height == 0 || rgba.len() < width.saturating_mul(height).saturating_mul(4) {
        return true;
    }
    let px = |x: usize, y: usize| -> [f32; 4] {
        let i = (y * width + x) * 4;
        [
            f32::from(rgba[i]),
            f32::from(rgba[i + 1]),
            f32::from(rgba[i + 2]),
            f32::from(rgba[i + 3]),
        ]
    };
    let inset = (width.min(height) / 10).max(1);
    let ring = [
        px(inset, inset),
        px(width / 2, inset),
        px(width - 1 - inset, inset),
        px(inset, height / 2),
        px(width - 1 - inset, height / 2),
        px(inset, height - 1 - inset),
        px(width / 2, height - 1 - inset),
        px(width - 1 - inset, height - 1 - inset),
    ];
    let opaque_ring = ring.iter().filter(|p| p[3] > 200.0).count();
    if opaque_ring > 2 {
        return false;
    }
    // Sparse ring: require low overall coverage too. Stride the grid
    // so huge sources stay cheap.
    let step = (width.max(height) / 64).max(1);
    let (mut opaque, mut total) = (0usize, 0usize);
    let mut y = 0;
    while y < height {
        let mut x = 0;
        while x < width {
            total += 1;
            if px(x, y)[3] > 200.0 {
                opaque += 1;
            }
            x += step;
        }
        y += step;
    }
    total == 0 || (opaque as f32 / total as f32) < 0.35
}

fn joins_previous_cluster(ch: char, prev: Option<char>) -> bool {
    // Conservative grapheme-cluster approximation: combining marks,
    // variation selectors, emoji modifiers and ZWJ sequences stay
    // with their base character, so a cut never orphans them.
    if prev == Some('\u{200d}') {
        return true;
    }
    matches!(ch,
        '\u{0300}'..='\u{036f}'
        | '\u{1ab0}'..='\u{1aff}'
        | '\u{1dc0}'..='\u{1dff}'
        | '\u{200d}'
        | '\u{20d0}'..='\u{20ff}'
        | '\u{fe00}'..='\u{fe0f}'
        | '\u{fe20}'..='\u{fe2e}'
        | '\u{1f3fb}'..='\u{1f3ff}')
}

/// Ellipsizes `text` to fit `max_width`, returning either the text
/// unchanged (it fits) or the longest cluster prefix that fits
/// alongside `ellipsis`, with the ellipsis appended. `measure`
/// returns the advance width of a candidate string in the same unit
/// as `max_width` (logical pixels at the target font size — callers
/// at other output scales pass widths already scaled); it is only
/// ever called with `text` itself and its prefixes, never with the
/// ellipsis, whose width is supplied separately. Cuts land on
/// cluster boundaries (see `joins_previous_cluster`), trailing
/// whitespace is trimmed, and if even the ellipsis alone exceeds
/// `max_width` the result is empty. Non-finite widths measure as
/// overflow, except that a fitting empty text still returns empty.
#[must_use]
pub fn ellipsize_to_width(
    text: &str,
    max_width: f32,
    ellipsis: &str,
    ellipsis_width: f32,
    measure: &dyn Fn(&str) -> f32,
) -> String {
    if measure(text) <= max_width {
        return text.to_owned();
    }
    if !max_width.is_finite() || ellipsis_width > max_width {
        return String::new();
    }
    let budget = max_width - ellipsis_width;
    // Cluster byte boundaries: a new cluster starts at every char
    // that does not join the previous cluster.
    let mut ends: Vec<usize> = Vec::new();
    let mut prev: Option<char> = None;
    for (i, ch) in text.char_indices() {
        if !joins_previous_cluster(ch, prev) {
            ends.push(i);
        }
        prev = Some(ch);
    }
    ends.push(text.len());
    let mut fitted_end = 0usize;
    for &end in &ends {
        if end == 0 {
            continue;
        }
        if measure(&text[..end]) <= budget {
            fitted_end = end;
        } else {
            break;
        }
    }
    let prefix = text[..fitted_end].trim_end();
    let mut out = String::with_capacity(prefix.len() + ellipsis.len());
    out.push_str(prefix);
    out.push_str(ellipsis);
    out
}

/// An integer rectangle in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IRect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl IRect {
    /// Creates a rectangle.
    #[must_use]
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// Converts from a Smithay logical rect (compositor consumers).
    #[cfg(feature = "compositor")]
    #[must_use]
    pub fn from_smithay(rect: smithay::utils::Rectangle<i32, smithay::utils::Logical>) -> Self {
        Self::new(rect.loc.x, rect.loc.y, rect.size.w, rect.size.h)
    }

    /// Converts to a Smithay logical rect (compositor consumers).
    #[cfg(feature = "compositor")]
    #[must_use]
    pub fn to_smithay(self) -> smithay::utils::Rectangle<i32, smithay::utils::Logical> {
        smithay::utils::Rectangle::new((self.x, self.y).into(), (self.w, self.h).into())
    }

    /// Right edge (exclusive).
    #[must_use]
    pub const fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }

    /// Bottom edge (exclusive).
    #[must_use]
    pub const fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }

    /// Smallest rect containing both inputs (sizes clamped to >= 1,
    /// matching `WindowFrame::outer` semantics compositor callers use).
    #[must_use]
    pub fn union(a: Self, b: Self) -> Self {
        let min_x = a.x.min(b.x);
        let min_y = a.y.min(b.y);
        let max_x = a.right().max(b.right());
        let max_y = a.bottom().max(b.bottom());
        Self::new(min_x, min_y, (max_x - min_x).max(1), (max_y - min_y).max(1))
    }
}

/// Edge of the window where the titlebar is placed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TitlebarPosition {
    /// Traditional titlebar above the content (default).
    #[default]
    Top,
    /// Titlebar placed below the content.
    Bottom,
}

impl TitlebarPosition {
    /// Returns `true` when the titlebar sits along the bottom edge.
    #[must_use]
    pub const fn is_bottom(self) -> bool {
        matches!(self, Self::Bottom)
    }
}

/// Inputs to [`plan_titlebar_frame`]. See the module docs for the
/// per-mode meaning of `outer`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitlebarFrameInput {
    /// The window box (full box, or the content box when detached).
    pub outer: IRect,
    /// Whether the bar touches the content (`titlebar::Style::attached`).
    pub attached: bool,
    /// Effective bar visibility, after fullscreen auto-hide state.
    pub bar_visible: bool,
    /// Reserved strip height in logical pixels (`Style::reserved`).
    pub bar_height: i32,
    /// Window corner radii `[tl, tr, br, bl]`.
    pub outer_radii: [f32; 4],
    /// Junction radius where an attached bar meets the content sides.
    pub bar_bottom_radius: f32,
    /// Border ring width in logical pixels (negative treated as 0).
    pub border_width: i32,
    /// Output scale; the logical plan does not depend on it.
    pub scale: f64,
    /// Which horizontal edge carries the titlebar (`Top` or `Bottom`).
    pub position: TitlebarPosition,
}

/// The planned frame: every rect a draw site needs, derived once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitlebarFrame {
    /// Bar rect inside the window box (attached), above it
    /// (detached), or `None` when hidden / zero-height.
    pub bar_rect: Option<IRect>,
    /// Content rect: below the bar (attached) or the full box
    /// (detached, hidden).
    pub content_rect: IRect,
    /// Border ring rect: always the outer box.
    pub border_rect: IRect,
    /// Shadow silhouette: the union of bar and content (the outer box
    /// for attached/hidden, the upward-expanded box for detached).
    pub shadow_rect: IRect,
    /// Where a hidden bar draws when revealed (fullscreen hover):
    /// the top strip inside the outer box, over the content.
    /// `None` while a bar rect is planned in the layout.
    pub bar_overlay_rect: Option<IRect>,
    /// Content corner radii `[tl, tr, br, bl]`, fitted to `content_rect`.
    pub content_radii: [f32; 4],
    /// Bar corner radii `[tl, tr, br, bl]`, fitted to `bar_rect`
    /// (all 0 when there is no bar).
    pub bar_radii: [f32; 4],
    /// Overlay corner radii: outer top radii, square bottoms.
    pub bar_overlay_radii: [f32; 4],
    /// Border ring inner radii: per corner
    /// `max(0, outer_radius - border_width)`, fitted to the ring hole
    /// (the semantics CPU border rasters use).
    pub border_radii_inset: [f32; 4],
}

fn fit_radii_i32(radii: [f32; 4], w: i32, h: i32) -> [f32; 4] {
    fit_radii(radii, w as f32, h as f32)
}

/// Plans the whole frame from one outer box. Pure arithmetic; hostile
/// inputs (negative sizes, `bar_height >= outer height`, non-finite
/// radii) clamp instead of panicking, and attached content always
/// keeps at least 1px.
///
/// Caller conventions:
/// * `outer` is the full window box for attached and hidden bars. For
///   a detached bar it is the content box; the bar expands upward.
/// * `outer_radii` carries the window's top radii in `[0]`/`[1]` (the
///   titlebar radius while a bar is attached) and the content radii in
///   `[2]`/`[3]`.
/// * `bar_height` is the reserved strip height (bar height + gap).
/// * `bar_visible` is the effective visibility after fullscreen
///   auto-hide state, not the raw titlebar-enabled flag.
/// * `scale` is carried for API parity with rasterizers; the plan is
///   scale-invariant because every rect is logical.
#[must_use]
pub fn plan_titlebar_frame(input: &TitlebarFrameInput) -> TitlebarFrame {
    let outer = IRect::new(
        input.outer.x,
        input.outer.y,
        input.outer.w.max(1),
        input.outer.h.max(1),
    );
    let bar_h = input.bar_height.max(0);
    let bw = input.border_width.max(0);
    let outer_radii = fit_radii_i32(input.outer_radii, outer.w, outer.h);
    let [otl, otr, obr, obl] = outer_radii;
    let junction = if input.bar_bottom_radius.is_finite() && input.bar_bottom_radius > 0.0 {
        input.bar_bottom_radius
    } else {
        0.0
    };

    let bottom = input.position.is_bottom();
    let (bar_rect, content_rect, content_radii, bar_radii, overlay, overlay_radii) =
        if input.bar_visible && input.attached {
            // Bar inside the top or bottom of the outer box; content fills the rest.
            // The strip is capped so the content keeps >= 1px.
            let eff_h = bar_h.min(outer.h - 1);
            if eff_h > 0 {
                if bottom {
                    let content = IRect::new(outer.x, outer.y, outer.w, outer.h - eff_h);
                    let bar = IRect::new(
                        outer.x,
                        outer.y.saturating_add(outer.h - eff_h),
                        outer.w,
                        eff_h,
                    );
                    (
                        Some(bar),
                        content,
                        fit_radii_i32([otl, otr, junction, junction], content.w, content.h),
                        fit_radii_i32([junction, junction, obr, obl], bar.w, bar.h),
                        None,
                        [0.0; 4],
                    )
                } else {
                    let bar = IRect::new(outer.x, outer.y, outer.w, eff_h);
                    let content = IRect::new(
                        outer.x,
                        outer.y.saturating_add(eff_h),
                        outer.w,
                        outer.h - eff_h,
                    );
                    (
                        Some(bar),
                        content,
                        fit_radii_i32([junction, junction, obr, obl], content.w, content.h),
                        fit_radii_i32([otl, otr, junction, junction], bar.w, bar.h),
                        None,
                        [0.0; 4],
                    )
                }
            } else {
                (None, outer, outer_radii, [0.0; 4], None, [0.0; 4])
            }
        } else if input.bar_visible {
            // Detached (floating): the outer box is the content box
            // and the bar expands upward (Top) or downward (Bottom).
            if bar_h > 0 {
                if bottom {
                    let bar = IRect::new(outer.x, outer.bottom(), outer.w, bar_h);
                    (
                        Some(bar),
                        outer,
                        outer_radii,
                        fit_radii_i32([obr, obl, obr, obl], bar.w, bar.h),
                        None,
                        [0.0; 4],
                    )
                } else {
                    let bar = IRect::new(outer.x, outer.y.saturating_sub(bar_h), outer.w, bar_h);
                    (
                        Some(bar),
                        outer,
                        outer_radii,
                        fit_radii_i32([otl, otr, otl, otr], bar.w, bar.h),
                        None,
                        [0.0; 4],
                    )
                }
            } else {
                (None, outer, outer_radii, [0.0; 4], None, [0.0; 4])
            }
        } else {
            // Hidden (fullscreen auto-hide): content keeps the full
            // box — hiding must not reflow it. The reveal bar draws
            // over the top or bottom strip inside the box.
            let overlay_h = bar_h.min(outer.h);
            let (overlay, overlay_radii) = if overlay_h > 0 {
                if bottom {
                    let rect = IRect::new(
                        outer.x,
                        outer.bottom().saturating_sub(overlay_h),
                        outer.w,
                        overlay_h,
                    );
                    (
                        Some(rect),
                        fit_radii_i32([0.0, 0.0, obr, obl], rect.w, rect.h),
                    )
                } else {
                    let rect = IRect::new(outer.x, outer.y, outer.w, overlay_h);
                    (
                        Some(rect),
                        fit_radii_i32([otl, otr, 0.0, 0.0], rect.w, rect.h),
                    )
                }
            } else {
                (None, [0.0; 4])
            };
            (None, outer, outer_radii, [0.0; 4], overlay, overlay_radii)
        };

    let shadow_rect = match bar_rect {
        Some(bar) => IRect::union(bar, content_rect),
        None => content_rect,
    };

    // Ring hole radii: inset by the border width per corner, clamped
    // at 0, then fitted to the hole. (A rasterizer additionally clamps
    // the width itself so a hole survives bad sizes; that stays with
    // the rasterizer.)
    let inner_w = outer.w - 2 * bw;
    let inner_h = outer.h - 2 * bw;
    let border_radii_inset = if inner_w > 0 && inner_h > 0 {
        let inset = outer_radii.map(|r| (r - bw as f32).max(0.0));
        fit_radii_i32(inset, inner_w, inner_h)
    } else {
        [0.0; 4]
    };

    TitlebarFrame {
        bar_rect,
        content_rect,
        border_rect: outer,
        shadow_rect,
        bar_overlay_rect: overlay,
        content_radii,
        bar_radii,
        bar_overlay_radii: overlay_radii,
        border_radii_inset,
    }
}

/// Full silhouette including a detached bar hanging above the content
/// box. Equals `shadow_rect`; named for callers that need the union
/// explicitly.
#[must_use]
pub fn silhouette_rect(frame: &TitlebarFrame) -> IRect {
    frame.shadow_rect
}

/// Bar slide-in amount for the fullscreen hover reveal: 0 when fully
/// hidden, `bar_height` when fully shown, linear in eased
/// `progress` (the caller eases). Detached bars do not slide and
/// always return 0. Convert with [`bar_slide_dy`] for the draw
/// offset convention (0 shown, `-bar_height` hidden).
#[must_use]
pub fn bar_slide_offset(progress: f64, bar_height: i32, attached: bool) -> i32 {
    if !attached || !progress.is_finite() || progress <= 0.0 {
        return 0;
    }
    let bar_h = bar_height.max(0);
    (progress.min(1.0) * f64::from(bar_h)).round() as i32
}

/// Draw Y offset for a sliding bar relative to its shown position:
/// `bar_slide_offset(...) - bar_height` for attached bars (0 shown,
/// `-bar_height` hidden), and 0 for detached bars, which do not slide.
#[must_use]
pub fn bar_slide_dy(progress: f64, bar_height: i32, attached: bool) -> i32 {
    bar_slide_dy_for(progress, bar_height, attached, TitlebarPosition::Top)
}

/// Position-aware draw Y offset for a fullscreen sliding titlebar:
/// `-bar_height..=0` for [`TitlebarPosition::Top`] and `0..=bar_height` for
/// [`TitlebarPosition::Bottom`].
#[must_use]
pub fn bar_slide_dy_for(
    progress: f64,
    bar_height: i32,
    attached: bool,
    position: TitlebarPosition,
) -> i32 {
    if !attached {
        return 0;
    }
    let delta = bar_height.max(0) - bar_slide_offset(progress, bar_height, attached);
    if position.is_bottom() {
        delta
    } else {
        -delta
    }
}

/// Horizontal slot for the traffic-light cluster or the title. There
/// is no RTL mirroring: slot alignment and button order fully
/// determine placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Left edge (plus the slot padding).
    Left,
    /// Centered on the bar.
    Center,
    /// Right edge (minus the slot padding).
    Right,
}

/// Total width of the traffic-light cluster: `count` glyphs of
/// `glyph_size` with `spacing` between them (0 for no buttons).
#[must_use]
pub fn traffic_cluster_width(button_count: usize, glyph_size: i32, spacing: i32) -> i32 {
    if button_count == 0 {
        return 0;
    }
    let size = glyph_size.max(0);
    let gap = spacing.max(0);
    button_count as i32 * size + (button_count as i32 - 1) * gap
}

/// Left edge of the traffic-light cluster inside `bar_rect`, for
/// `slot` with `padding` inset from the bar edge (center ignores
/// padding).
#[must_use]
pub fn traffic_left(
    bar_rect: IRect,
    slot: Slot,
    button_count: usize,
    padding: i32,
    spacing: i32,
    glyph_size: i32,
) -> i32 {
    let box_w = traffic_cluster_width(button_count, glyph_size, spacing);
    match slot {
        Slot::Left => bar_rect.x.saturating_add(padding.max(0)),
        Slot::Center => bar_rect.x.saturating_add((bar_rect.w.max(0) - box_w) / 2),
        Slot::Right => bar_rect
            .x
            .saturating_add(bar_rect.w.max(0) - padding.max(0) - box_w),
    }
}

/// Glyph rects for the traffic lights, in output coordinates.
/// Glyphs are `glyph_size` squares, horizontally stepped by
/// `glyph_size + spacing`, and vertically centered on the bar
/// (integer division truncates toward zero, so an odd bar/glyph
/// height difference is off by at most half a pixel from the float
/// centre). Rasterizers draw the circle/glyph centered on each
/// rect's center.
#[must_use]
pub fn traffic_light_layout(
    bar_rect: IRect,
    slot: Slot,
    button_count: usize,
    padding: i32,
    spacing: i32,
    glyph_size: i32,
) -> Vec<IRect> {
    let size = glyph_size.max(0);
    let gap = spacing.max(0);
    let left = traffic_left(bar_rect, slot, button_count, padding, gap, size);
    let y = bar_rect.y.saturating_add((bar_rect.h - size) / 2);
    (0..button_count)
        .map(|i| IRect::new(left.saturating_add(i as i32 * (size + gap)), y, size, size))
        .collect()
}

/// Hit rects for laid-out glyphs: each glyph claims half the spacing
/// on either side horizontally, so adjacent hits tile without gaps.
/// Vertically the hit is the glyph box.
#[must_use]
pub fn traffic_hit_rects(glyphs: &[IRect], spacing: i32) -> Vec<IRect> {
    let half_gap = spacing.max(0) / 2;
    glyphs
        .iter()
        .map(|g| IRect::new(g.x - half_gap, g.y, g.w + spacing.max(0), g.h))
        .collect()
}

/// Title x limits inside the bar: start from the bar padding, then
/// yield to a left-slot cluster (`left_occupied_right` is its
/// exclusive right edge) and a right-slot decoration
/// (`right_occupied_left` is its left edge), each separated by `gap`.
/// The result never inverts.
#[must_use]
pub fn title_limits(
    bar_rect: IRect,
    padding_x: i32,
    gap: i32,
    left_occupied_right: Option<i32>,
    right_occupied_left: Option<i32>,
) -> (i32, i32) {
    let pad = padding_x.max(0);
    let gap = gap.max(0);
    let mut left = bar_rect.x.saturating_add(pad);
    let mut right = bar_rect.x.saturating_add(bar_rect.w.max(0) - pad);
    if let Some(edge) = left_occupied_right {
        left = left.max(edge.saturating_add(gap));
    }
    if let Some(edge) = right_occupied_left {
        right = right.min(edge.saturating_sub(gap));
    }
    (left, right.max(left))
}

/// Title rect for `slot` between `left_limit` and `right_limit`
/// (see [`title_limits`]), spanning the full bar height; the caller
/// ellipsizes/clips the title text to `rect.w`. Center uses the
/// symmetric-reserve rule: inset by the larger side reserve so the
/// title stays centered on the full bar, falling back to the gap
/// between the slots when that would leave under 35% of the bar width.
#[must_use]
pub fn title_rect(bar_rect: IRect, slot: Slot, left_limit: i32, right_limit: i32) -> IRect {
    let bar_w = bar_rect.w.max(0);
    let ll = left_limit - bar_rect.x;
    let rl = (right_limit - bar_rect.x).max(ll);
    let (local_x, w) = match slot {
        Slot::Left | Slot::Right => (ll, (rl - ll).max(0)),
        Slot::Center => {
            let symmetric = ll.max(bar_w - rl);
            let width = (bar_w - 2 * symmetric).max(0);
            if width as f32 >= bar_w as f32 * 0.35 {
                (symmetric, width)
            } else {
                (ll, (rl - ll).max(0))
            }
        }
    };
    IRect::new(
        bar_rect.x.saturating_add(local_x),
        bar_rect.y,
        w,
        bar_rect.h.max(0),
    )
}

/// Centered-title rect between the limits ([`title_rect`] with
/// [`Slot::Center`]).
#[must_use]
pub fn centered_title_rect(bar_rect: IRect, left_limit: i32, right_limit: i32) -> IRect {
    title_rect(bar_rect, Slot::Center, left_limit, right_limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdf_centre_edge_and_corner() {
        let radii = [10.0, 10.0, 10.0, 10.0];
        // Centre of a 100x100 box is 50px from every edge.
        assert!((rounded_sdf(50.0, 50.0, 100.0, 100.0, radii) + 50.0).abs() < 0.001);
        // Midpoint of the top edge sits on the boundary.
        assert!(rounded_sdf(50.0, 0.0, 100.0, 100.0, radii).abs() < 0.001);
        // Corner point distance is to the corner circle.
        let expected = (200.0f32).sqrt() - 10.0;
        assert!((rounded_sdf(0.0, 0.0, 100.0, 100.0, radii) - expected).abs() < 0.001);
        // Degenerate sizes have no interior.
        assert_eq!(rounded_sdf(0.0, 0.0, 0.0, 10.0, radii), f32::INFINITY);
    }

    #[test]
    fn sdf_css_fits_radii_to_adjacent_sums() {
        // 200px radius on a 100x40 bar: CSS pairs scale by
        // min(100/400, 40/400) = 0.1, giving 20 per corner.
        let d = rounded_sdf(0.0, 0.0, 100.0, 40.0, [200.0; 4]);
        let expected = (800.0f32).sqrt() - 20.0;
        assert!((d - expected).abs() < 0.001, "{d} vs {expected}");
        assert_eq!(clamped_radii(100.0, 40.0, [200.0; 4]), Some([20.0; 4]));
        // Hostile entries sanitize to 0 before fitting: [200, 0, 0, 5]
        // scales by min(100/200, 40/205) = 40/205.
        let fitted = fit_radii([200.0, -1.0, f32::NAN, 5.0], 100.0, 40.0);
        let f = 40.0 / 205.0;
        assert!((fitted[0] - 200.0 * f).abs() < 0.001, "{fitted:?}");
        assert_eq!(fitted[1], 0.0);
        assert_eq!(fitted[2], 0.0);
        assert!((fitted[3] - 5.0 * f).abs() < 0.001, "{fitted:?}");
        // A lone 22px radius on a 35px bar (4px junction) is NOT capped
        // to half the height: adjacent sums 26 <= 35 fit untouched.
        assert_eq!(
            clamped_radii(220.0, 35.0, [22.0, 22.0, 4.0, 4.0]),
            Some([22.0, 22.0, 4.0, 4.0])
        );
        assert_eq!(fit_radii([22.0, 22.0, 4.0, 4.0], 220.0, 35.0), [22.0, 22.0, 4.0, 4.0]);
    }

    #[test]
    fn clamped_radii_rejects_hostile_geometry() {
        assert_eq!(clamped_radii(f32::NAN, 40.0, [1.0; 4]), None);
        assert_eq!(clamped_radii(100.0, 40.0, [-1.0, 0.0, 0.0, 0.0]), None);
        assert_eq!(
            clamped_radii(100.0, 40.0, [f32::INFINITY, 0.0, 0.0, 0.0]),
            None
        );
        assert_eq!(clamped_radii(2.0e6, 40.0, [1.0; 4]), None);
        assert_eq!(clamped_radii(0.0, 40.0, [1.0; 4]), None);
    }

    #[test]
    fn row_span_matches_sdf_level_set() {
        // The span fast path is only valid if its endpoints lie on the
        // sdf == c contour: sample both sides of every row.
        let (w, h) = (137.0, 41.0);
        let radii = clamped_radii(w, h, [13.0, 7.0, 3.0, 11.0]).unwrap();
        for c in [0.5f32, -0.5, 2.75, -1.25] {
            for row in 0..43 {
                let y = row as f32 - 1.0;
                let Some((lo, hi)) = rounded_offset_row_span(y, w, h, radii, c) else {
                    // Outside the offset region vertically: no point on
                    // this row may satisfy sdf <= c.
                    let mut x = -3.0;
                    while x < w + 3.0 {
                        assert!(rounded_sdf(x, y, w, h, radii) > c, "c={c} y={y} x={x}");
                        x += 1.37;
                    }
                    continue;
                };
                let mut x = -3.0;
                while x < w + 3.0 {
                    let inside = x >= lo && x <= hi;
                    let sdf = rounded_sdf(x, y, w, h, radii);
                    // Away from the contour (float noise band) the two
                    // must agree exactly.
                    if (sdf - c).abs() > 0.01 {
                        assert_eq!(inside, sdf <= c, "c={c} y={y} x={x} sdf={sdf}");
                    }
                    x += 1.37;
                }
            }
        }
    }

    #[test]
    fn coverages_hit_their_ramps() {
        assert_eq!(fill_coverage(-0.5), 1.0);
        assert_eq!(fill_coverage(0.0), 0.5);
        assert_eq!(fill_coverage(0.5), 0.0);
        assert_eq!(stroke_coverage(0.0, 0.75), 1.0);
        assert_eq!(stroke_coverage(1.25, 0.75), 0.0);
        assert_eq!(border_soft(0.0), 0.5);
        assert_eq!(border_soft(-10.0), 1.0);
        assert_eq!(border_soft(10.0), 0.0);
        // Ring: hollow centre, covered edge midpoint.
        let centre = border_ring_coverage(
            50.0, 50.0, 100.0, 100.0, [8.0; 4], true, 2.0, 96.0, 96.0, [6.0; 4],
        );
        assert!(centre < 0.01, "{centre}");
        let edge = border_ring_coverage(
            1.0, 50.0, 100.0, 100.0, [8.0; 4], true, 2.0, 96.0, 96.0, [6.0; 4],
        );
        assert!(edge > 0.5, "{edge}");
    }

    #[test]
    fn premultiply_blend_and_gradient() {
        assert_eq!(
            premultiply([1.0, 0.5, 0.0, 1.0], 0.5),
            [0.5, 0.25, 0.0, 0.5]
        );
        assert_eq!(premultiply_rgb([1.0, 0.5, 0.0], 0.5), [128, 64, 0, 128]);
        let mut dst = [0u8, 0, 0, 0];
        blend(&mut dst, [0.5, 0.25, 0.0, 0.5]);
        assert_eq!(dst, [128, 64, 0, 128]);
        let gradient = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        let dir = gradient_direction(100.0, 100.0, 0.0, gradient.len());
        let left = gradient_sample(0.0, 50.0, 100.0, 100.0, dir, &gradient, [0.0; 3]);
        let right = gradient_sample(100.0, 50.0, 100.0, 100.0, dir, &gradient, [0.0; 3]);
        assert!(left[0] > 0.99 && left[2] < 0.01, "{left:?}");
        assert!(right[2] > 0.99 && right[0] < 0.01, "{right:?}");
        assert_eq!(gradient_direction(100.0, 100.0, 0.0, 1), None);
        assert_eq!(
            gradient_sample(0.0, 0.0, 100.0, 100.0, None, &[], [0.25; 3]),
            [0.25; 3]
        );
    }

    #[test]
    fn contrast_helpers_pick_a_readable_ink() {
        assert!(contrast_ratio([0.0; 3], [1.0; 3]) > 20.0);
        assert_eq!(contrast_ratio([0.4; 3], [0.4; 3]), 1.0);
        let on_light = glyph_contrast_color([1.0, 1.0, 1.0, 1.0], [0.0; 4], 1.0);
        assert!(relative_luminance(on_light[..3].try_into().unwrap()) < 0.1);
        let on_dark = glyph_contrast_color([0.0, 0.0, 0.0, 1.0], [1.0; 4], 1.0);
        assert!(relative_luminance(on_dark[..3].try_into().unwrap()) > 0.8);
        assert_eq!(
            desaturate([1.0, 0.0, 0.0, 1.0], 1.0)[1],
            desaturate([1.0, 0.0, 0.0, 1.0], 1.0)[0]
        );
        assert_eq!(brighten([0.0; 4], 1.0), [1.0, 1.0, 1.0, 0.0]);
    }

    fn input(outer: IRect, attached: bool, visible: bool) -> TitlebarFrameInput {
        TitlebarFrameInput {
            outer,
            attached,
            bar_visible: visible,
            bar_height: 35,
            outer_radii: [13.0, 13.0, 8.0, 8.0],
            bar_bottom_radius: 4.0,
            border_width: 2,
            scale: 1.0,
            position: TitlebarPosition::Top,
        }
    }

    #[test]
    fn attached_bar_takes_top_strip_content_below() {
        let outer = IRect::new(100, 50, 800, 600);
        let frame = plan_titlebar_frame(&input(outer, true, true));
        assert_eq!(frame.bar_rect, Some(IRect::new(100, 50, 800, 35)));
        assert_eq!(frame.content_rect, IRect::new(100, 85, 800, 565));
        assert_eq!(frame.border_rect, outer);
        assert_eq!(frame.shadow_rect, outer);
        assert_eq!(frame.bar_overlay_rect, None);
    }

    #[test]
    fn detached_and_hidden_plans() {
        let outer = IRect::new(100, 50, 800, 600);
        let detached = plan_titlebar_frame(&input(outer, false, true));
        assert_eq!(detached.bar_rect, Some(IRect::new(100, 15, 800, 35)));
        assert_eq!(detached.content_rect, outer);
        assert_eq!(detached.shadow_rect, IRect::new(100, 15, 800, 635));
        assert_eq!(silhouette_rect(&detached), detached.shadow_rect);

        let hidden = plan_titlebar_frame(&input(outer, true, false));
        assert_eq!(hidden.bar_rect, None);
        assert_eq!(hidden.content_rect, outer);
        assert_eq!(hidden.bar_overlay_rect, Some(IRect::new(100, 50, 800, 35)));
    }

    #[test]
    fn traffic_layout_and_hits_tile() {
        let bar = IRect::new(10, 20, 400, 38);
        assert_eq!(traffic_cluster_width(3, 14, 8), 58);
        let left = traffic_light_layout(bar, Slot::Left, 3, 14, 8, 14);
        assert_eq!(
            left,
            vec![
                IRect::new(24, 32, 14, 14),
                IRect::new(46, 32, 14, 14),
                IRect::new(68, 32, 14, 14),
            ]
        );
        let hits = traffic_hit_rects(&left, 8);
        assert_eq!(hits[0].right(), hits[1].x);
        assert_eq!(hits[1].right(), hits[2].x);
        let right = traffic_light_layout(bar, Slot::Right, 3, 14, 8, 14);
        assert_eq!(right[2].right(), 10 + 400 - 14);
    }

    #[test]
    fn title_limits_and_centered_rect() {
        let bar = IRect::new(0, 0, 800, 38);
        assert_eq!(title_limits(bar, 12, 8, Some(72), Some(746)), (80, 738));
        let rect = centered_title_rect(bar, 80, 758);
        assert_eq!(rect, IRect::new(80, 0, 640, 38));
        assert_eq!(2 * rect.x + rect.w, 2 * bar.x + bar.w);
        // Too narrow for symmetric reserves: fall back to the gap.
        let narrow = IRect::new(0, 0, 200, 38);
        assert_eq!(
            centered_title_rect(narrow, 80, 158),
            IRect::new(80, 0, 78, 38)
        );
    }

    #[test]
    fn tint_preserves_internal_contrast_and_alpha_colour() {
        let tint = [0.73, 0.78, 0.82];
        // Amount 0 is the identity; amount 1 is monochrome in the tint.
        let red = [0.9, 0.1, 0.1];
        assert_eq!(tint_by_luminance(red, tint, 0.0), red);
        let mono = tint_by_luminance(red, tint, 1.0);
        let tint_luma = srgb_luma(tint);
        for c in 0..3 {
            assert!((mono[c] - tint[c] * srgb_luma(red) / tint_luma).abs() < 0.001);
        }
        // Ordering survives: a dark detail on a light tile stays
        // darker than the tile after tinting, at dock amount too.
        let tile = tint_by_luminance([0.95, 0.95, 0.95], tint, 0.85);
        let detail = tint_by_luminance([0.2, 0.3, 0.8], tint, 0.85);
        assert!(
            srgb_luma(detail) < srgb_luma(tile),
            "{detail:?} vs {tile:?}"
        );
        assert!(
            (srgb_luma(tile) - 0.95).abs() < 0.06,
            "tile luma drifted: {tile:?}"
        );
        // Near-black tint desaturates instead of dividing by ~0.
        let grey = tint_by_luminance([0.8, 0.2, 0.2], [0.0, 0.0, 0.0], 1.0);
        assert!(grey
            .iter()
            .all(|v| (v - srgb_luma([0.8, 0.2, 0.2])).abs() < 0.001));
        // Amount clamps.
        assert_eq!(
            tint_by_luminance(red, tint, 2.0),
            tint_by_luminance(red, tint, 1.0)
        );
    }

    #[test]
    fn symbolic_classification_handles_margined_tiles() {
        let make = |w: usize, h: usize, f: &dyn Fn(usize, usize) -> [u8; 4]| {
            let mut rgba = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * 4;
                    rgba[i..i + 4].copy_from_slice(&f(x, y));
                }
            }
            rgba
        };
        // Full opaque tile: not symbolic.
        let tile = make(16, 16, &|_, _| [240, 240, 240, 255]);
        assert!(!icon_is_symbolic(&tile, 16, 16));
        // Margined tile (transparent 2px frame, tile inside): the ring
        // is sparse but coverage is high — must NOT be symbolic, or
        // the tile flattens to a solid fill.
        let margined = make(16, 16, &|x, y| {
            if x < 2 || y < 2 || x >= 14 || y >= 14 {
                [0, 0, 0, 0]
            } else {
                [240, 240, 240, 255]
            }
        });
        assert!(!icon_is_symbolic(&margined, 16, 16));
        // Sparse glyph strokes on transparency: symbolic.
        let glyph = make(16, 16, &|x, y| {
            if x >= 6 && x < 10 && y >= 2 && y < 14 {
                [20, 20, 20, 255]
            } else {
                [0, 0, 0, 0]
            }
        });
        assert!(icon_is_symbolic(&glyph, 16, 16));
        // Degenerate input is symbolic (nothing to preserve).
        assert!(icon_is_symbolic(&[], 0, 0));
        assert!(icon_is_symbolic(&[0u8; 4], 16, 16));
    }

    #[test]
    fn ellipsize_fits_short_and_truncates_long() {
        let per_char = |s: &str| s.chars().count() as f32 * 10.0;
        let ell = ellipsize_to_width("short", 100.0, "…", 10.0, &per_char);
        assert_eq!(ell, "short");
        // Budget 35 - 10 = 25: two chars fit, third does not.
        let long = ellipsize_to_width("abcdefgh", 35.0, "…", 10.0, &per_char);
        assert_eq!(long, "ab…");
        // Exact fit at the ellipsis boundary.
        let exact = ellipsize_to_width("abcdefgh", 30.0, "…", 10.0, &per_char);
        assert_eq!(exact, "ab…");
        // Only the ellipsis fits.
        let bare = ellipsize_to_width("abcdefgh", 15.0, "…", 10.0, &per_char);
        assert_eq!(bare, "…");
        // Nothing fits, not even the ellipsis.
        assert_eq!(
            ellipsize_to_width("abcdefgh", 5.0, "…", 10.0, &per_char),
            ""
        );
        assert_eq!(
            ellipsize_to_width("abcdefgh", 0.0, "…", 10.0, &per_char),
            ""
        );
        // Widths scale uniformly (HiDPI): same string at 2x.
        let doubled = |s: &str| s.chars().count() as f32 * 20.0;
        assert_eq!(
            ellipsize_to_width("abcdefgh", 70.0, "…", 20.0, &doubled),
            "ab…"
        );
    }

    #[test]
    fn ellipsize_cuts_on_cluster_boundaries_and_trims_space() {
        let per_char = |s: &str| s.chars().count() as f32 * 10.0;
        // Combining acute stays with its base 'a' (20px cluster);
        // budget 25 fits the cluster but not the next char.
        let accented = ellipsize_to_width("a\u{301}bcdef", 35.0, "…", 10.0, &per_char);
        assert_eq!(accented, "a\u{301}…");
        // CJK wide chars measure through the caller's closure.
        let wide = |s: &str| {
            s.chars()
                .map(|c| {
                    if ('\u{4e00}'..='\u{9fff}').contains(&c) {
                        20.0
                    } else {
                        10.0
                    }
                })
                .sum::<f32>()
        };
        let cjk = ellipsize_to_width("a\u{4e2d}\u{6587}bcdef", 55.0, "…", 10.0, &wide);
        assert_eq!(cjk, "a\u{4e2d}…");
        // Trailing space at the cut is trimmed before the ellipsis.
        let spaced = ellipsize_to_width("ab cdef", 45.0, "…", 10.0, &per_char);
        assert_eq!(spaced, "ab…");
    }

    #[test]
    fn slide_offsets_match_draw_sign_convention() {
        assert_eq!(bar_slide_offset(0.5, 35, true), 18);
        assert_eq!(bar_slide_dy(1.0, 35, true), 0);
        assert_eq!(bar_slide_dy(0.0, 35, true), -35);
        assert_eq!(bar_slide_dy(0.5, 35, false), 0);
        assert_eq!(bar_slide_dy_for(1.0, 35, true, TitlebarPosition::Bottom), 0);
        assert_eq!(bar_slide_dy_for(0.0, 35, true, TitlebarPosition::Bottom), 35);
        assert_eq!(bar_slide_dy_for(0.5, 35, true, TitlebarPosition::Bottom), 17);
    }

    #[test]
    fn bottom_titlebar_plans_attached_detached_and_hidden() {
        let outer = IRect::new(100, 50, 800, 600);
        let mut inp = input(outer, true, true);
        inp.position = TitlebarPosition::Bottom;
        inp.outer_radii = [8.0, 8.0, 13.0, 13.0];
        let attached = plan_titlebar_frame(&inp);
        assert_eq!(attached.content_rect, IRect::new(100, 50, 800, 565));
        assert_eq!(attached.bar_rect, Some(IRect::new(100, 615, 800, 35)));
        assert_eq!(attached.content_radii, [8.0, 8.0, 4.0, 4.0]);
        assert_eq!(attached.bar_radii, [4.0, 4.0, 13.0, 13.0]);

        inp.attached = false;
        let detached = plan_titlebar_frame(&inp);
        assert_eq!(detached.content_rect, outer);
        assert_eq!(detached.bar_rect, Some(IRect::new(100, 650, 800, 35)));
        assert_eq!(detached.shadow_rect, IRect::new(100, 50, 800, 635));

        inp.bar_visible = false;
        let hidden = plan_titlebar_frame(&inp);
        assert_eq!(hidden.bar_rect, None);
        assert_eq!(hidden.bar_overlay_rect, Some(IRect::new(100, 615, 800, 35)));
        assert_eq!(hidden.bar_overlay_radii, [0.0, 0.0, 13.0, 13.0]);
    }
}
