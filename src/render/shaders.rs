// SPDX-License-Identifier: Apache-2.0
//! WGSL shaders used by the wgpu pipelines.

pub(super) const SHAPE_WGSL: &str = r#"
struct Viewport {
    size: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> viewport: Viewport;

struct ShapeVertex {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
};

struct ShapeOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_shape(v: ShapeVertex) -> ShapeOut {
    let p = v.pos;
    var out: ShapeOut;
    out.pos = vec4<f32>(
        p.x / viewport.size.x * 2.0 - 1.0,
        1.0 - p.y / viewport.size.y * 2.0,
        0.0,
        1.0,
    );
    out.color = v.color;
    return out;
}

@fragment
fn fs_shape(in: ShapeOut) -> @location(0) vec4<f32> {
    let a = in.color.a;
    if (a <= 0.0001) {
        discard;
    }
    // Premultiplied output to match the shared One/OneMinusSrcAlpha blend.
    return vec4<f32>(in.color.rgb * a, a);
}
"#;

pub(super) const IMAGE_WGSL: &str = r#"
struct Viewport {
    size: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> viewport: Viewport;
@group(1) @binding(0) var image_atlas: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;

struct ImageInstance {
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
    @location(2) alpha: f32,
    @location(3) radius: f32,
    @location(4) monochrome: f32,
    @location(5) tint: vec4<f32>,
    @location(6) cutout_rect: vec4<f32>,
    @location(7) cutout_radius: f32,
    @location(8) rotation: f32,
};

struct ImageOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
    @location(2) local: vec2<f32>,
    @location(3) half_size: vec2<f32>,
    @location(4) radius: f32,
    @location(5) @interpolate(flat) monochrome: f32,
    @location(6) @interpolate(flat) tint: vec4<f32>,
    @location(7) @interpolate(flat) cutout_rect: vec4<f32>,
    @location(8) @interpolate(flat) cutout_radius: f32,
};

@vertex
fn vs_image(@builtin(vertex_index) vi: u32, inst: ImageInstance) -> ImageOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    let centered = (c - vec2<f32>(0.5, 0.5)) * inst.rect.zw;
    let cs = cos(inst.rotation);
    let sn = sin(inst.rotation);
    let rotated = vec2<f32>(centered.x * cs - centered.y * sn, centered.x * sn + centered.y * cs);
    let p = inst.rect.xy + inst.rect.zw * 0.5 + rotated;
    let half_size = inst.rect.zw * 0.5;
    var out: ImageOut;
    out.pos = vec4<f32>(
        p.x / viewport.size.x * 2.0 - 1.0,
        1.0 - p.y / viewport.size.y * 2.0,
        0.0,
        1.0,
    );
    out.uv = vec2<f32>(mix(inst.uv.x, inst.uv.z, c.x), mix(inst.uv.y, inst.uv.w, c.y));
    out.alpha = inst.alpha;
    out.local = (c - vec2<f32>(0.5, 0.5)) * inst.rect.zw;
    out.half_size = half_size;
    out.radius = min(inst.radius, min(half_size.x, half_size.y));
    out.monochrome = inst.monochrome;
    out.tint = inst.tint;
    out.cutout_rect = inst.cutout_rect;
    out.cutout_radius = inst.cutout_radius;
    return out;
}

@fragment
fn fs_image(in: ImageOut) -> @location(0) vec4<f32> {
    // Shape cover (radius + cutout/clip) applies to blur passes too.
    var cover = 1.0;
    if (in.radius > 0.0) {
        let q = abs(in.local) - (in.half_size - vec2<f32>(in.radius, in.radius));
        let outside = max(q, vec2<f32>(0.0, 0.0));
        let dist = length(outside) + min(max(q.x, q.y), 0.0) - in.radius;
        let aa = max(fwidth(dist), 0.0001);
        cover = 1.0 - smoothstep(-aa, aa, dist);
    }
    if (in.cutout_rect.z > 0.0 && in.cutout_rect.w > 0.0) {
        let cr = min(in.cutout_radius, min(in.cutout_rect.z, in.cutout_rect.w));
        let cq = abs(in.local - in.cutout_rect.xy) - (in.cutout_rect.zw - vec2<f32>(cr, cr));
        let cout = max(cq, vec2<f32>(0.0, 0.0));
        let cdist = length(cout) + min(max(cq.x, cq.y), 0.0) - cr;
        // Blur composites (monochrome < 0) carry a feather width in
        // tint.a: widen the smoothstep so the masked frost blends
        // into the sharp content across the clip edge.
        let caa = max(fwidth(cdist), 0.5) + select(0.0, in.tint.a, in.monochrome < 0.0);
        let cut = smoothstep(-caa, caa, cdist);
        // tint.b = 1 inverts the cutout into a keep-inside clip (used
        // to mask foreground-blur composites to their panel shape).
        cover *= select(cut, 1.0 - cut, in.tint.b > 0.5);
    }
    if (in.monochrome < 0.0) {
        let span = -in.monochrome;
        if (span <= 0.05) {
            return textureSample(image_atlas, image_sampler, in.uv) * cover;
        }
        // Separable 25-tap Gaussian blur along tint.xy (falls back to vertical if unset).
        let dir = select(vec2<f32>(0.0, 1.0), normalize(in.tint.xy), dot(in.tint.xy, in.tint.xy) > 0.01);
        let texel = 1.0 / vec2<f32>(textureDimensions(image_atlas));
        let step_px = max(span * 1.2 / 12.0, 1.0);
        let sigma = max(span * 0.42, 0.5);
        let inv_two_sigma_sq = 0.5 / (sigma * sigma);
        var color = textureSample(image_atlas, image_sampler, in.uv);
        var total = 1.0;
        for (var i = 1; i <= 12; i++) {
            let offset = f32(i) * step_px;
            let weight = exp(-(offset * offset) * inv_two_sigma_sq);
            let uv_off = dir * (offset * texel);
            color += (textureSample(image_atlas, image_sampler, in.uv + uv_off)
                + textureSample(image_atlas, image_sampler, in.uv - uv_off)) * weight;
            total += weight * 2.0;
        }
        let col = color / total;
        // Fused frost (tint.b > 1.5): composite the blurred copy as
        // opaque over the sharp scene — un-premultiply and pin alpha
        // to the mask cover — so translucent source content frosts
        // properly instead of glowing through. Fully transparent
        // source texels keep alpha 0 and let the sharp scene show.
        if (in.tint.b > 1.5) {
            if (col.a > 0.0001) {
                let a = cover * in.alpha;
                return vec4<f32>(col.rgb / col.a * a, a);
            }
            return vec4<f32>(0.0, 0.0, 0.0, 0.0);
        }
        return col * cover;
    }
    // Atlas texels are already premultiplied RGBA8 sRGB, matching the mark
    // path's Rgba8Unorm sampling and the non-sRGB surface target.
    // The atlas carries no mip chain, so minified images (peak-raster dock
    // icons drawn at rest size) alias badly with a single tap. When the
    // texel footprint exceeds ~1px, integrate a 4-tap box over the pixel's
    // footprint instead (Gauss points along both screen derivatives).
    let atlas_px = vec2<f32>(textureDimensions(image_atlas));
    let footprint = max(fwidth(in.uv.x) * atlas_px.x, fwidth(in.uv.y) * atlas_px.y);
    var texel = textureSample(image_atlas, image_sampler, in.uv);
    if (footprint > 1.25) {
        let k = clamp(footprint * 0.5, 1.0, 3.0);
        let du = dpdx(in.uv) * (0.25 * k);
        let dv = dpdy(in.uv) * (0.25 * k);
        texel = (textureSample(image_atlas, image_sampler, in.uv + du + dv)
            + textureSample(image_atlas, image_sampler, in.uv + du - dv)
            + textureSample(image_atlas, image_sampler, in.uv - du + dv)
            + textureSample(image_atlas, image_sampler, in.uv - du - dv)) * 0.25;
    }
    let a = texel.a * in.alpha * cover;
    if (a <= 0.0001) {
        discard;
    }
    let gray = dot(texel.rgb, vec3<f32>(0.299, 0.587, 0.114));
    let original = mix(texel.rgb, vec3<f32>(gray), in.monochrome);
    let shaded_tint = in.tint.rgb * gray;
    let rgb = mix(original, shaded_tint, in.tint.a);
    return vec4<f32>(rgb * in.alpha * cover, a);
}
"#;

pub(super) const MARK_WGSL: &str = r#"
struct Viewport {
    size: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> viewport: Viewport;
@group(1) @binding(0) var mark_tex: texture_2d<f32>;
@group(1) @binding(1) var mark_sampler: sampler;

struct MarkInstance {
    @location(0) rect: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) mode: f32,
};

struct MarkOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) mode: f32,
};

@vertex
fn vs_mark(@builtin(vertex_index) vi: u32, inst: MarkInstance) -> MarkOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    let p = inst.rect.xy + c * inst.rect.zw;
    var out: MarkOut;
    out.pos = vec4<f32>(
        p.x / viewport.size.x * 2.0 - 1.0,
        1.0 - p.y / viewport.size.y * 2.0,
        0.0,
        1.0,
    );
    out.uv = c;
    out.color = inst.color;
    out.mode = inst.mode;
    return out;
}

@fragment
fn fs_mark(in: MarkOut) -> @location(0) vec4<f32> {
    let texel = textureSample(mark_tex, mark_sampler, in.uv);
    if (in.mode < 0.5) {
        // Flat tint through the SVG's original alpha mask (cut-outs stay open).
        let a = texel.a * in.color.a;
        if (a <= 0.0001) {
            discard;
        }
        return vec4<f32>(in.color.rgb * a, a);
    }
    // Original artwork: resvg's premultiplied gradient texels.
    let a = texel.a * in.color.a;
    if (a <= 0.0001) {
        discard;
    }
    return vec4<f32>(texel.rgb * in.color.a, a);
}
"#;

pub(super) const RECT_WGSL: &str = r#"
struct Viewport {
    size: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> viewport: Viewport;

struct RectInstance {
    @location(0) rect: vec4<f32>,
    @location(1) radii: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) border_color: vec4<f32>,
    @location(4) border_and_mask: vec4<f32>,
};

struct RectOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    @location(2) radii: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) border_color: vec4<f32>,
    @location(5) border_and_mask: vec4<f32>,
};

@vertex
fn vs_rect(@builtin(vertex_index) vi: u32, inst: RectInstance) -> RectOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    // Ordinary rects need only a 1px anti-aliasing margin. A soft shadow
    // (border_and_mask.w == -10) needs its quad to reach where the
    // Gaussian tail has decayed below output precision: at 3.5 sigma the
    // coverage is ~2.3e-4 of the layer alpha, under 0.1 output LSB, so
    // truncating there leaves no visible edge.
    let shadow_sigma = inst.border_and_mask.y;
    let pad = select(1.0, shadow_sigma * 3.5 + 1.0, inst.border_and_mask.w == -10.0);
    let top_left = inst.rect.xy - vec2<f32>(pad);
    let padded_size = inst.rect.zw + vec2<f32>(pad * 2.0);
    let p = top_left + c * padded_size;
    let center = inst.rect.xy + inst.rect.zw * 0.5;
    var out: RectOut;
    out.pos = vec4<f32>(
        p.x / viewport.size.x * 2.0 - 1.0,
        1.0 - p.y / viewport.size.y * 2.0,
        0.0,
        1.0,
    );
    out.local = p - center;
    out.half_size = inst.rect.zw * 0.5;
    out.radii = inst.radii;
    out.color = inst.color;
    out.border_color = inst.border_color;
    out.border_and_mask = inst.border_and_mask;
    return out;
}

fn rounded_box_sdf(p: vec2<f32>, b: vec2<f32>, radii: vec4<f32>) -> f32 {
    let q = abs(p);
    let right = p.x > 0.0;
    let bottom = p.y > 0.0;
    let top_r = select(radii.x, radii.y, right);
    let bottom_r = select(radii.w, radii.z, right);
    let r = min(select(top_r, bottom_r, bottom), min(b.x, b.y));
    let d = q - b + vec2<f32>(r);
    return min(max(d.x, d.y), 0.0) + length(max(d, vec2<f32>(0.0))) - r;
}

/// Error-function approximation (Vedder 2005), the same form the GLSL
/// shadow shader in `src/shaders/shadow.frag` uses, so the wgpu and
/// Smithay-GLES paths agree. Max absolute error is ~1e-3, far below the
/// layer alphas it scales.
fn glint_erf(x: f32) -> f32 {
    let x2 = x * x;
    let a = 0.147;
    let arg = x2 * (1.2732395447351628 + a * x2) / (1.0 + a * x2);
    let s = select(-1.0, 1.0, x >= 0.0);
    return s * sqrt(max(0.0, 1.0 - exp(-arg)));
}

@fragment
fn fs_rect(in: RectOut) -> @location(0) vec4<f32> {
    var d = rounded_box_sdf(in.local, in.half_size, in.radii);
    let mask = in.border_and_mask.yzw;
    if (mask.z == -50.0) {
        // Analytic SDF round-cap two-segment Material checkmark stroke-draw.
        let p = in.local / max(min(in.half_size.x, in.half_size.y) * 2.0, 1.0);
        let progress = clamp(mask.x, 0.0, 1.0);
        let half_t = max(in.border_and_mask.x, 0.5) * 0.5
            / max(min(in.half_size.x, in.half_size.y) * 2.0, 1.0);
        let p0 = vec2<f32>(-0.27, 0.02);
        let p1 = vec2<f32>(-0.07, 0.22);
        let p2 = vec2<f32>(0.29, -0.20);
        var sd = 10.0;
        let t1 = clamp(progress / 0.40, 0.0, 1.0);
        if (t1 > 0.001) {
            let b1 = mix(p0, p1, t1);
            let ab = b1 - p0;
            let len_sq = max(dot(ab, ab), 0.000001);
            let h = clamp(dot(p - p0, ab) / len_sq, 0.0, 1.0);
            sd = min(sd, length(p - p0 - ab * h) - half_t);
        }
        let t2 = clamp((progress - 0.36) / 0.64, 0.0, 1.0);
        if (t2 > 0.001) {
            let b2 = mix(p1, p2, t2);
            let ab = b2 - p1;
            let len_sq = max(dot(ab, ab), 0.000001);
            let h = clamp(dot(p - p1, ab) / len_sq, 0.0, 1.0);
            sd = min(sd, length(p - p1 - ab * h) - half_t);
        }
        let aa = max(fwidth(sd), 0.0001);
        let cov = select(0.0, clamp(0.5 - sd / aa, 0.0, 1.0), progress > 0.001);
        let a = in.color.a * cov;
        if (a <= 0.0001) {
            discard;
        }
        return vec4<f32>(in.color.rgb * a, a);
    }
    if (mask.z == -40.0) {
        // Aspect-matched elliptical radial vignette (GNOME-style scrim) with
        // quintic smootherstep falloff and interleaved gradient noise dither.
        let uv = in.local / max(in.half_size, vec2<f32>(1.0, 1.0));
        let t = clamp(length(uv) / 1.25, 0.0, 1.0);
        let smooth_t = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let ratio = mix(clamp(mask.x, 0.0, 1.0), 1.0, smooth_t);
        let ign = fract(52.9829189 * fract(dot(in.pos.xy, vec2<f32>(0.06711056, 0.00583715))));
        let a = clamp(in.color.a * ratio + (ign - 0.5) / 255.0, 0.0, 1.0);
        if (a <= 0.0001) {
            discard;
        }
        return vec4<f32>(in.color.rgb * a, a);
    }
    if (mask.z == -30.0) {
        // Analytic circular arc with round caps: outer radius fills the
        // rect's inscribed circle, thickness runs inward (matching the
        // rounded-rect track stroke), and the fragment coverage is an SDF
        // so curved edges antialias at every scale without tessellation.
        let half = min(in.half_size.x, in.half_size.y);
        let thickness = clamp(in.border_and_mask.x, 0.0, half * 2.0);
        let mid = half - thickness * 0.5;
        let half_t = thickness * 0.5;
        let sweep = mask.y;
        let r = length(in.local);
        var center_dist: f32;
        if (sweep >= 6.2831853 - 0.0001) {
            center_dist = abs(r - mid);
        } else {
            let ang = atan2(in.local.y, in.local.x);
            var rel = ang - mask.x;
            rel = rel - floor(rel / 6.2831853) * 6.2831853;
            if (rel <= sweep) {
                center_dist = abs(r - mid);
            } else {
                let end = mask.x + sweep;
                let s = vec2<f32>(cos(mask.x), sin(mask.x)) * mid;
                let e = vec2<f32>(cos(end), sin(end)) * mid;
                center_dist = min(length(in.local - s), length(in.local - e));
            }
        }
        let sd = center_dist - half_t;
        let aa = max(fwidth(sd), 0.0001);
        let visible = thickness > 0.0001 && sweep > 0.0001;
        let cov = select(0.0, clamp(0.5 - sd / aa, 0.0, 1.0), visible);
        let a = in.color.a * cov;
        if (a <= 0.0001) {
            discard;
        }
        return vec4<f32>(in.color.rgb * a, a);
    }
    if (mask.z == -10.0) {
        // Soft shadow: coverage is the Gaussian integral across the rect
        // edge in signed-distance space (isotropic falloff, including at
        // corners), plateauing at the fill alpha inside the silhouette.
        let sigma = max(mask.x, 0.0001);
        let cov = clamp(0.5 * (1.0 - glint_erf(d / (sigma * 1.4142135623730951))), 0.0, 1.0);
        let a = in.color.a * cov;
        if (a <= 0.0001) {
            discard;
        }
        return vec4<f32>(in.color.rgb * a, a);
    }
    if (mask.z == -20.0) {
        let reach = max(mask.x, 0.001);
        let t = clamp(1.0 + d / reach, 0.0, 1.0);
        let falloff = t * t * (3.0 - 2.0 * t);
        let aa = max(fwidth(d), 0.0001);
        let outer = clamp(0.5 - d / aa, 0.0, 1.0);
        let a = in.color.a * outer * falloff;
        if (a <= 0.0001) {
            discard;
        }
        return vec4<f32>(in.color.rgb * a, a);
    }
    if (mask.z == -1.0) {
        // Intersect with the fill band as its own rounded rect, so the
        // band's top corners stay round (Lucid's fill Rectangle has the
        // tile radius on all corners) instead of a straight cut.
        let frac = clamp(0.5 - mask.x / (in.half_size.y * 2.0), 0.0, 1.0);
        let fh = in.half_size.y * frac;
        let fc = vec2<f32>(0.0, in.half_size.y - fh);
        let fq = abs(in.local - fc);
        let fright = in.local.x > 0.0;
        let fbottom = in.local.y > fc.y;
        let ftop_r = select(in.radii.x, in.radii.y, fright);
        let fbot_r = select(in.radii.w, in.radii.z, fright);
        let fr = min(select(ftop_r, fbot_r, fbottom), min(in.half_size.x, fh));
        let fd = fq - vec2<f32>(in.half_size.x, fh) + vec2<f32>(fr);
        let fill_d = min(max(fd.x, fd.y), 0.0) + length(max(fd, vec2<f32>(0.0))) - fr;
        d = max(d, fill_d);
    } else if (mask.z > 0.0) {
        d = max(d, length(in.local - mask.xy) - mask.z);
    }
    let aa = max(fwidth(d), 0.0001);
    let outer = clamp(0.5 - d / aa, 0.0, 1.0);
    var fill_cov = outer;
    var ring_cov = 0.0;
    let border_width = in.border_and_mask.x;
    if (border_width > 0.0) {
        let inner = clamp(0.5 - (d + border_width) / aa, 0.0, 1.0);
        fill_cov = inner;
        ring_cov = clamp(outer - inner, 0.0, 1.0);
    }
    var opacity = 1.0;
    if (mask.z <= -2.0) {
        let y = clamp(0.5 + in.local.y / (in.half_size.y * 2.0), 0.0, 1.0);
        opacity = select(
            mix(mask.x, mask.y, y / 0.45),
            mix(mask.y, -2.0 - mask.z, (y - 0.45) / 0.55),
            y >= 0.45,
        );
    }
    let fill_a = in.color.a * fill_cov * opacity;
    let ring_a = in.border_color.a * ring_cov;
    let rgb = in.color.rgb * fill_a + in.border_color.rgb * ring_a;
    let a = fill_a + ring_a;
    if (a <= 0.0001) {
        discard;
    }
    return vec4<f32>(rgb, a);
}
"#;

pub(super) const TEXT_WGSL: &str = r#"
struct Viewport {
    size: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> viewport: Viewport;
@group(1) @binding(0) var atlas: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;

struct GlyphInstance {
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) fade: vec4<f32>,
};

struct TextOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) fade: vec4<f32>,
};

@vertex
fn vs_text(@builtin(vertex_index) vi: u32, inst: GlyphInstance) -> TextOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    let p = inst.rect.xy + c * inst.rect.zw;
    var out: TextOut;
    out.pos = vec4<f32>(
        p.x / viewport.size.x * 2.0 - 1.0,
        1.0 - p.y / viewport.size.y * 2.0,
        0.0,
        1.0,
    );
    out.uv = vec2<f32>(mix(inst.uv.x, inst.uv.z, c.x), mix(inst.uv.y, inst.uv.w, c.y));
    out.color = inst.color;
    out.fade = inst.fade;
    return out;
}

@fragment
fn fs_text(in: TextOut) -> @location(0) vec4<f32> {
    let coverage = textureSample(atlas, atlas_sampler, in.uv).r;
let left = select(1.0, clamp((in.pos.x - in.fade.x) / max(in.fade.y - in.fade.x, 0.0001), 0.0, 1.0), in.fade.y > in.fade.x);
    let right = select(1.0, clamp((in.fade.w - in.pos.x) / max(in.fade.w - in.fade.z, 0.0001), 0.0, 1.0), in.fade.w > in.fade.z);
    let factor = left * right;
    let a = coverage * in.color.a * factor;
    if (a <= 0.0001) {
        discard;
    }
    return vec4<f32>(in.color.rgb * a, a);
}

/// Colour (emoji) glyphs: the atlas texels are premultiplied RGBA
/// bitmaps from swash, so only the instance alpha scales them. The
/// instance rgb is unused (white).
@fragment
fn fs_color_text(in: TextOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas, atlas_sampler, in.uv);
let left = select(1.0, clamp((in.pos.x - in.fade.x) / max(in.fade.y - in.fade.x, 0.0001), 0.0, 1.0), in.fade.y > in.fade.x);
    let right = select(1.0, clamp((in.fade.w - in.pos.x) / max(in.fade.w - in.fade.z, 0.0001), 0.0, 1.0), in.fade.w > in.fade.z);
    let factor = left * right;
    let a = texel.a * in.color.a * factor;
    if (a <= 0.0001) {
        discard;
    }
    return vec4<f32>(texel.rgb * in.color.a * factor, a);
}
"#;

pub(super) const GLOW_TEXT_WGSL: &str = r#"
struct Viewport {
    size: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> viewport: Viewport;
@group(1) @binding(0) var atlas: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;

struct GlowGlyphInstance {
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) params: vec4<f32>,
    @location(4) fade: vec4<f32>,
};

struct GlowOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) params: vec4<f32>,
    @location(3) @interpolate(flat) fade: vec4<f32>,
};

@vertex
fn vs_glow_text(@builtin(vertex_index) vi: u32, inst: GlowGlyphInstance) -> GlowOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    let p = inst.rect.xy + c * inst.rect.zw;
    var out: GlowOut;
    out.pos = vec4<f32>(
        p.x / viewport.size.x * 2.0 - 1.0,
        1.0 - p.y / viewport.size.y * 2.0,
        0.0,
        1.0,
    );
    out.uv = vec2<f32>(mix(inst.uv.x, inst.uv.z, c.x), mix(inst.uv.y, inst.uv.w, c.y));
    out.color = inst.color;
    out.params = inst.params;
    out.fade = inst.fade;
    return out;
}

@fragment
fn fs_glow_text(in: GlowOut) -> @location(0) vec4<f32> {
    let intensity = in.params.y;
    if (intensity <= 0.0001) {
        discard;
    }
    let coverage = textureSample(atlas, atlas_sampler, in.uv).r;
    let left = select(1.0, clamp((in.pos.x - in.fade.x) / max(in.fade.y - in.fade.x, 0.0001), 0.0, 1.0), in.fade.y > in.fade.x);
    let right = select(1.0, clamp((in.fade.w - in.pos.x) / max(in.fade.w - in.fade.z, 0.0001), 0.0, 1.0), in.fade.w > in.fade.z);
    let factor = left * right;
    let a = coverage * in.color.a * intensity * factor;
    if (a <= 0.0001) {
        discard;
    }
    return vec4<f32>(in.color.rgb * a, a);
}
"#;
