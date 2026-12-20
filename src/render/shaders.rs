// SPDX-License-Identifier: LicenseRef-Unknown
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
    let p = inst.rect.xy + c * inst.rect.zw;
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
    if (in.monochrome < 0.0) {
        let span = -in.monochrome;
        if (span <= 0.05) {
            return textureSample(image_atlas, image_sampler, in.uv);
        }
        // Separable 25-tap Gaussian blur along tint.xy (falls back to vertical if unset).
        let dir = select(vec2<f32>(0.0, 1.0), normalize(in.tint.xy), dot(in.tint.xy, in.tint.xy) > 0.01);
        let texel = 1.0 / vec2<f32>(textureDimensions(image_atlas));
        let step_px = max(span / 12.0, 1.0);
        let sigma = max(span * 0.38, 0.5);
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
        return color / total;
    }
    // Atlas texels are already premultiplied RGBA8 sRGB, matching the mark
    // path's Rgba8Unorm sampling and the non-sRGB surface target.
    let texel = textureSample(image_atlas, image_sampler, in.uv);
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
        let caa = max(fwidth(cdist), 0.5);
        cover *= smoothstep(-caa, caa, cdist);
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
    let pad = 1.0;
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

@fragment
fn fs_rect(in: RectOut) -> @location(0) vec4<f32> {
    var d = rounded_box_sdf(in.local, in.half_size, in.radii);
    let mask = in.border_and_mask.yzw;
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
};

struct TextOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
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
    return out;
}

@fragment
fn fs_text(in: TextOut) -> @location(0) vec4<f32> {
    let coverage = textureSample(atlas, atlas_sampler, in.uv).r;
    let a = coverage * in.color.a;
    if (a <= 0.0001) {
        discard;
    }
    return vec4<f32>(in.color.rgb * a, a);
}
"#;
