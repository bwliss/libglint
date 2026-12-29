// SPDX-License-Identifier: Apache-2.0
//! GPU-native desktop reveal compositor with motion-tiled.

use super::*;

const REVEAL_COVER_WGSL: &str = r#"
struct CoverUniform {
    dst_size: vec2<f32>,
    src_size: vec2<f32>,
};
@group(0) @binding(0) var<uniform> u: CoverUniform;
@group(1) @binding(0) var src_tex: texture_2d<f32>;
@group(1) @binding(1) var src_samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    var out: VsOut;
    out.pos = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let dst_aspect = u.dst_size.x / max(u.dst_size.y, 1.0);
    let src_aspect = u.src_size.x / max(u.src_size.y, 1.0);
    var uv = in.uv;
    if (src_aspect > dst_aspect) {
        let uw = dst_aspect / src_aspect;
        uv.x = (1.0 - uw) * 0.5 + uv.x * uw;
    } else {
        let vh = src_aspect / dst_aspect;
        uv.y = (1.0 - vh) * 0.5 + uv.y * vh;
    }
    let texel = textureSampleLevel(src_tex, src_samp, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    return vec4<f32>(texel.rgb, 1.0);
}
"#;

const REVEAL_BLUR_WGSL: &str = r#"
struct BlurUniform {
    dir: vec2<f32>,
    span_px: f32,
    mirror: f32,
};
@group(0) @binding(0) var<uniform> u: BlurUniform;
@group(1) @binding(0) var src_tex: texture_2d<f32>;
@group(1) @binding(1) var src_samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    var out: VsOut;
    out.pos = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

fn mirror_1d(t: f32) -> f32 {
    let p = t - floor(t * 0.5) * 2.0;
    return select(p, 2.0 - p, p > 1.0);
}

fn sample_wrapped(uv: vec2<f32>, mirror: f32) -> vec4<f32> {
    let muv = vec2<f32>(mirror_1d(uv.x), mirror_1d(uv.y));
    let cuv = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let suv = select(cuv, muv, mirror > 0.5);
    return textureSampleLevel(src_tex, src_samp, suv, 0.0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (u.span_px <= 0.05) {
        return sample_wrapped(in.uv, u.mirror);
    }
    let dir = normalize(u.dir);
    let texel = 1.0 / vec2<f32>(textureDimensions(src_tex));
    let step_px = max(u.span_px / 12.0, 0.75);
    let sigma = max(u.span_px * 0.38, 0.5);
    let inv_two_sigma_sq = 0.5 / (sigma * sigma);
    var color = sample_wrapped(in.uv, u.mirror);
    var total = 1.0;
    for (var i = 1; i <= 12; i++) {
        let offset = f32(i) * step_px;
        let weight = exp(-(offset * offset) * inv_two_sigma_sq);
        let uv_off = dir * (offset * texel);
        color += (sample_wrapped(in.uv + uv_off, u.mirror)
            + sample_wrapped(in.uv - uv_off, u.mirror)) * weight;
        total += weight * 2.0;
    }
    return color / total;
}
"#;

const REVEAL_KAWASE_WGSL: &str = r#"
struct KawaseUniform {
    half_pixel: vec2<f32>,
    offset: f32,
    is_up: f32,
    noise: f32,
    noise_mono: f32,
    seed: f32,
    _pad: f32,
};
@group(0) @binding(0) var<uniform> u: KawaseUniform;
@group(1) @binding(0) var src_tex: texture_2d<f32>;
@group(1) @binding(1) var src_samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    var out: VsOut;
    out.pos = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

fn s(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(src_tex, src_samp, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let r = u.half_pixel * u.offset;
    var out_color: vec4<f32>;
    if (u.is_up < 0.5) {
        let diag = s(in.uv + vec2<f32>(-r.x, -r.y))
            + s(in.uv + vec2<f32>(r.x, -r.y))
            + s(in.uv + vec2<f32>(-r.x, r.y))
            + s(in.uv + vec2<f32>(r.x, r.y));
        out_color = s(in.uv) * 0.5 + diag * 0.125;
    } else {
        let axes = s(in.uv + vec2<f32>(-2.0 * r.x, 0.0))
            + s(in.uv + vec2<f32>(2.0 * r.x, 0.0))
            + s(in.uv + vec2<f32>(0.0, -2.0 * r.y))
            + s(in.uv + vec2<f32>(0.0, 2.0 * r.y));
        let diag = s(in.uv + vec2<f32>(-r.x, r.y))
            + s(in.uv + vec2<f32>(r.x, r.y))
            + s(in.uv + vec2<f32>(-r.x, -r.y))
            + s(in.uv + vec2<f32>(r.x, -r.y));
        out_color = axes * (1.0 / 12.0) + diag * (1.0 / 6.0);
    }
    if (u.noise > 0.0) {
        let cell = floor(in.pos.xy);
        var p3 = fract(vec3<f32>(cell.x + u.seed, cell.y + u.seed, cell.x + u.seed) * 0.1031);
        p3 += dot(p3, p3.yzx + 33.33);
        let n0 = fract((p3.x + p3.y) * p3.z);
        var nvec = vec3<f32>(n0);
        if (u.noise_mono <= 0.5) {
            var q3 = fract(vec3<f32>(cell.x + u.seed + 19.19, cell.y + u.seed + 19.19, cell.x + u.seed + 19.19) * 0.1031);
            q3 += dot(q3, q3.yzx + 33.33);
            let n1 = fract((q3.x + q3.y) * q3.z);
            var r3 = fract(vec3<f32>(cell.x + u.seed + 47.47, cell.y + u.seed + 47.47, cell.x + u.seed + 47.47) * 0.1031);
            r3 += dot(r3, r3.yzx + 33.33);
            let n2 = fract((r3.x + r3.y) * r3.z);
            nvec = vec3<f32>(n0, n1, n2);
        }
        out_color = vec4<f32>(
            clamp(out_color.rgb + (nvec - 0.5) * u.noise * out_color.a, vec3<f32>(0.0), vec3<f32>(1.0)),
            out_color.a,
        );
    }
    return out_color;
}
"#;

const REVEAL_WALL_WGSL: &str = r#"
struct WallUniform {
    viewport: vec2<f32>,
    offset: vec2<f32>,
    focal_px: f32,
    z_offset_px: f32,
    rot_x: f32,
    rot_y: f32,
    alpha: f32,
    focus_blur: f32,
    edge_ramp_px: f32,
    edge_dim: f32,
};
@group(0) @binding(0) var<uniform> u: WallUniform;
@group(1) @binding(0) var wall_sharp: texture_2d<f32>;
@group(1) @binding(1) var wall_mid: texture_2d<f32>;
@group(1) @binding(2) var wall_far: texture_2d<f32>;
@group(1) @binding(3) var samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    var out: VsOut;
    out.pos = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

fn mirror_1d(t: f32) -> f32 {
    let p = t - floor(t * 0.5) * 2.0;
    return select(p, 2.0 - p, p > 1.0);
}

fn project_plane_wall(p: vec2<f32>) -> vec3<f32> {
    let half_vp = u.viewport * 0.5;
    let focal = max(u.focal_px, 200.0);
    let cam = vec3<f32>(0.0, 0.0, -focal);
    let dir = vec3<f32>(p.x - half_vp.x, p.y - half_vp.y, focal);
    let pivot = vec3<f32>(u.offset.x, u.offset.y, u.z_offset_px);
    let cx = cos(u.rot_x);
    let sx = sin(u.rot_x);
    let cy = cos(u.rot_y);
    let sy = sin(u.rot_y);
    let u_axis = vec3<f32>(cy, 0.0, -sy);
    let v_axis = vec3<f32>(sx * sy, cx, sx * cy);
    let normal = vec3<f32>(cx * sy, -sx, cx * cy);
    let denom = dot(dir, normal);
    if (denom <= 0.001) {
        return vec3<f32>(0.5, 0.5, 0.0);
    }
    let t = dot(pivot - cam, normal) / denom;
    if (t <= 0.001) {
        return vec3<f32>(0.5, 0.5, 0.0);
    }
    let d = cam + dir * t - pivot;
    let q = vec2<f32>(half_vp.x + dot(d, u_axis), half_vp.y + dot(d, v_axis));
    let wall_uv = q / max(u.viewport, vec2<f32>(1.0));
    return vec3<f32>(wall_uv.x, wall_uv.y, 1.0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = in.uv * u.viewport;
    let proj = project_plane_wall(p);
    let wall_uv = proj.xy;
    let muv = vec2<f32>(mirror_1d(wall_uv.x), mirror_1d(wall_uv.y));

    let dx = max(0.0, max(-wall_uv.x, wall_uv.x - 1.0));
    let dy = max(0.0, max(-wall_uv.y, wall_uv.y - 1.0));
    let approx_scale = u.focal_px / max(u.focal_px + u.z_offset_px, 100.0);
    let oob_px = length(vec2<f32>(dx * u.viewport.x * approx_scale, dy * u.viewport.y * approx_scale));

    let ramp = max(u.edge_ramp_px, 1.0);
    // Rise quickly past the mirror seam while remaining strictly zero inside [0, 1].
    let edge_t = pow(clamp(oob_px / ramp, 0.0, 1.0), 0.65);
    let focus_t = clamp(u.focus_blur, 0.0, 1.0);
    let blur_t = clamp(1.0 - (1.0 - focus_t) * (1.0 - edge_t), 0.0, 1.0);

    let sharp = textureSampleLevel(wall_sharp, samp, muv, 0.0);
    let mid = textureSampleLevel(wall_mid, samp, muv, 0.0);
    let far = textureSampleLevel(wall_far, samp, muv, 0.0);

    let b0 = smoothstep(0.0, 0.45, blur_t);
    let b1 = smoothstep(0.30, 1.0, blur_t);
    let col = mix(mix(sharp, mid, b0), far, b1);

    let dim_t = smoothstep(0.0, ramp * 1.4, oob_px);
    let radial = length((in.uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(1.15, 1.35));
    let spot = mix(1.0 - 0.34 * (1.0 - u.alpha), 1.0, smoothstep(0.95, 0.12, radial));
    let rgb = col.rgb * (1.0 - u.edge_dim * dim_t) * spot * u.alpha * proj.z;
    return vec4<f32>(rgb, 1.0);
}
"#;

const REVEAL_LAYER_WGSL: &str = r#"
struct LayerUniform {
    viewport: vec2<f32>,
    anchor: vec2<f32>,
    offset: vec2<f32>,
    shadow_offset: vec2<f32>,
    layer_rect: vec4<f32>,
    radii: vec4<f32>,
    shadow_color_alpha: vec4<f32>,
    focal_px: f32,
    z_offset_px: f32,
    rot_x: f32,
    rot_y: f32,
    alpha: f32,
    focus_blur: f32,
    sheen: f32,
    shadow_blur: f32,
    use_rect_mask: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};
@group(0) @binding(0) var<uniform> u: LayerUniform;
@group(1) @binding(0) var layer_tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    var out: VsOut;
    out.pos = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

fn project_plane_q(p: vec2<f32>) -> vec3<f32> {
    let half_vp = u.viewport * 0.5;
    let focal = max(u.focal_px, 200.0);
    let cam = vec3<f32>(0.0, 0.0, -focal);
    let dir = vec3<f32>(p.x - half_vp.x, p.y - half_vp.y, focal);
    let pivot = vec3<f32>(u.anchor.x - half_vp.x + u.offset.x, u.anchor.y - half_vp.y + u.offset.y, u.z_offset_px);
    let cx = cos(u.rot_x);
    let sx = sin(u.rot_x);
    let cy = cos(u.rot_y);
    let sy = sin(u.rot_y);
    let u_axis = vec3<f32>(cy, 0.0, -sy);
    let v_axis = vec3<f32>(sx * sy, cx, sx * cy);
    let normal = vec3<f32>(cx * sy, -sx, cx * cy);
    let denom = dot(dir, normal);
    if (denom <= 0.001) {
        return vec3<f32>(0.0, 0.0, 0.0);
    }
    let t = dot(pivot - cam, normal) / denom;
    if (t <= 0.001) {
        return vec3<f32>(0.0, 0.0, 0.0);
    }
    let d = cam + dir * t - pivot;
    return vec3<f32>(u.anchor.x + dot(d, u_axis), u.anchor.y + dot(d, v_axis), 1.0);
}

fn sample_layer_filtered(luv: vec2<f32>, du: vec2<f32>, dv: vec2<f32>, footprint: f32) -> vec4<f32> {
    let cluv = clamp(luv, vec2<f32>(0.0), vec2<f32>(1.0));
    var col = textureSampleLevel(layer_tex, samp, cluv, 0.0);
    if (footprint > 1.25) {
        let k = clamp(footprint * 0.5, 1.0, 3.0);
        let o1 = du * (0.25 * k);
        let o2 = dv * (0.25 * k);
        col = (textureSampleLevel(layer_tex, samp, clamp(luv + o1 + o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + o1 - o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv - o1 + o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv - o1 - o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)) * 0.25;
    }
    if (u.focus_blur > 0.1) {
        let texel = 1.0 / vec2<f32>(textureDimensions(layer_tex));
        let r = u.focus_blur * 0.45 * texel;
        let d = r * 0.70710678;
        col = (col * 2.0
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(r.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv - vec2<f32>(r.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(0.0, r.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv - vec2<f32>(0.0, r.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(d.x, d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(d.x, -d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(-d.x, d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(-d.x, -d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)) * 0.1;
    }
    return col;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = in.uv * u.viewport;
    let proj = project_plane_q(p);
    let q = proj.xy;
    let sz = max(u.layer_rect.zw, vec2<f32>(1.0));
    let luv = (q - u.layer_rect.xy) / sz;
    let du = dpdx(luv);
    let dv = dpdy(luv);
    let dims = vec2<f32>(textureDimensions(layer_tex));
    let footprint = max(abs(du.x) * dims.x, abs(dv.y) * dims.y);
    let inside = proj.z > 0.5 && luv.x >= 0.0 && luv.x <= 1.0 && luv.y >= 0.0 && luv.y <= 1.0;
    let fg = select(vec4<f32>(0.0), sample_layer_filtered(luv, du, dv, footprint), inside);
    return fg * u.alpha;
}
"#;

const REVEAL_GLASS_LAYER_WGSL: &str = r#"
struct LayerUniform {
    viewport: vec2<f32>,
    anchor: vec2<f32>,
    offset: vec2<f32>,
    shadow_offset: vec2<f32>,
    layer_rect: vec4<f32>,
    radii: vec4<f32>,
    shadow_color_alpha: vec4<f32>,
    focal_px: f32,
    z_offset_px: f32,
    rot_x: f32,
    rot_y: f32,
    alpha: f32,
    focus_blur: f32,
    sheen: f32,
    shadow_blur: f32,
    use_rect_mask: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};
@group(0) @binding(0) var<uniform> u: LayerUniform;
@group(1) @binding(0) var layer_tex: texture_2d<f32>;
@group(1) @binding(1) var mask_tex: texture_2d<f32>;
@group(1) @binding(2) var bg_blur_tex: texture_2d<f32>;
@group(1) @binding(3) var samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    var out: VsOut;
    out.pos = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

fn project_plane_q(p: vec2<f32>) -> vec3<f32> {
    let half_vp = u.viewport * 0.5;
    let focal = max(u.focal_px, 200.0);
    let cam = vec3<f32>(0.0, 0.0, -focal);
    let dir = vec3<f32>(p.x - half_vp.x, p.y - half_vp.y, focal);
    let pivot = vec3<f32>(u.anchor.x - half_vp.x + u.offset.x, u.anchor.y - half_vp.y + u.offset.y, u.z_offset_px);
    let cx = cos(u.rot_x);
    let sx = sin(u.rot_x);
    let cy = cos(u.rot_y);
    let sy = sin(u.rot_y);
    let u_axis = vec3<f32>(cy, 0.0, -sy);
    let v_axis = vec3<f32>(sx * sy, cx, sx * cy);
    let normal = vec3<f32>(cx * sy, -sx, cx * cy);
    let denom = dot(dir, normal);
    if (denom <= 0.001) {
        return vec3<f32>(0.0, 0.0, 0.0);
    }
    let t = dot(pivot - cam, normal) / denom;
    if (t <= 0.001) {
        return vec3<f32>(0.0, 0.0, 0.0);
    }
    let d = cam + dir * t - pivot;
    return vec3<f32>(u.anchor.x + dot(d, u_axis), u.anchor.y + dot(d, v_axis), 1.0);
}

fn rounded_box_sdf(p: vec2<f32>, b: vec2<f32>, radii: vec4<f32>) -> f32 {
    let right = p.x > 0.0;
    let bottom = p.y > 0.0;
    let top_r = select(radii.x, radii.y, right);
    let bot_r = select(radii.w, radii.z, right);
    let r = min(select(top_r, bot_r, bottom), min(b.x, b.y));
    let d = abs(p) - b + vec2<f32>(r);
    return min(max(d.x, d.y), 0.0) + length(max(d, vec2<f32>(0.0))) - r;
}

fn clarion_corner_distance(q: vec2<f32>, radius: f32) -> f32 {
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

fn clarion_box_distance(p: vec2<f32>, size: vec2<f32>, radii: vec4<f32>) -> f32 {
    let r = max(radii, vec4<f32>(0.0));
    let middle = size * 0.5;
    if (all(r == vec4<f32>(r.x))) {
        return clarion_corner_distance(abs(p - middle) - middle + vec2<f32>(r.x), r.x);
    }
    let opposite = size - p;
    let top = max(
        clarion_corner_distance(vec2<f32>(r.x) - p, r.x),
        clarion_corner_distance(vec2<f32>(r.y) - vec2<f32>(opposite.x, p.y), r.y),
    );
    let bottom = max(
        clarion_corner_distance(vec2<f32>(r.z) - opposite, r.z),
        clarion_corner_distance(vec2<f32>(r.w) - vec2<f32>(p.x, opposite.y), r.w),
    );
    return max(top, bottom);
}

fn clarion_shape_alpha(p: vec2<f32>, size: vec2<f32>, radii: vec4<f32>) -> f32 {
    if (any(size <= vec2<f32>(0.0))) {
        return 0.0;
    }
    return 1.0 - smoothstep(-0.5, 0.5, clarion_box_distance(p, size, radii));
}

fn clarion_normal_cdf(x: f32) -> f32 {
    let z = clamp(x, -8.0, 8.0);
    return 1.0 / (1.0 + exp(-1.5957691216 * (z + 0.044715 * z * z * z)));
}

fn clarion_corner_inset(edge_distance: f32, radius: f32) -> f32 {
    let r = max(radius, 0.0);
    let d = clamp(r - edge_distance, 0.0, r);
    return r - sqrt(max((r - d) * (r + d), 0.0));
}

fn clarion_shadow_row(point: vec2<f32>, size: vec2<f32>, radii: vec4<f32>, sigma: f32, y: f32) -> f32 {
    let left = max(clarion_corner_inset(y, radii.x), clarion_corner_inset(size.y - y, radii.w));
    let right = size.x - max(clarion_corner_inset(y, radii.y), clarion_corner_inset(size.y - y, radii.z));
    let horizontal = max(
        clarion_normal_cdf((right - point.x) / sigma) - clarion_normal_cdf((left - point.x) / sigma),
        0.0,
    );
    let dy = (y - point.y) / sigma;
    return horizontal * exp(-0.5 * dy * dy) * (0.3989422804 / sigma);
}

// Exact WGSL port of KitWM's separable 2D Gauss-Legendre shadow kernel.
fn clarion_shadow_mass(point_in: vec2<f32>, size_in: vec2<f32>, radii_in: vec4<f32>, sigma: f32) -> f32 {
    if (any(size_in <= vec2<f32>(0.0))) {
        return 0.0;
    }
    var point = point_in;
    var size = size_in;
    var radii = radii_in;
    let edge = max(-point, point - size);
    if (edge.x > 4.0 * sigma || edge.y > 4.0 * sigma) {
        return 0.0;
    }
    if (edge.y > edge.x) {
        point = point.yx;
        size = size.yx;
        radii = radii.xwzy;
    }
    let lower = max(0.0, point.y - 4.0 * sigma);
    let upper = min(size.y, point.y + 4.0 * sigma);
    if (upper <= lower) {
        return 0.0;
    }
    let midpoint = 0.5 * (lower + upper);
    let half_span = 0.5 * (upper - lower);
    let nodes = vec4<f32>(0.1834346425, 0.5255324099, 0.7966664774, 0.9602898565);
    let weights = vec4<f32>(0.3626837834, 0.3137066459, 0.2223810345, 0.1012285363);
    var mass = 0.0;
    for (var i = 0; i < 4; i++) {
        let offset_y = half_span * nodes[i];
        mass += weights[i] * (
            clarion_shadow_row(point, size, radii, sigma, midpoint - offset_y)
            + clarion_shadow_row(point, size, radii, sigma, midpoint + offset_y)
        );
    }
    return clamp(mass * half_span, 0.0, 1.0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = in.uv * u.viewport;
    let proj = project_plane_q(p);
    let q = proj.xy;
    let sz = max(u.layer_rect.zw, vec2<f32>(1.0));
    let luv = (q - u.layer_rect.xy) / sz;
    let du = dpdx(luv);
    let dv = dpdy(luv);
    let dims = vec2<f32>(textureDimensions(layer_tex));
    let footprint = max(abs(du.x) * dims.x, abs(dv.y) * dims.y);
    let inside = proj.z > 0.5 && luv.x >= 0.0 && luv.x <= 1.0 && luv.y >= 0.0 && luv.y <= 1.0;
    let cluv = clamp(luv, vec2<f32>(0.0), vec2<f32>(1.0));

    var fg = textureSampleLevel(layer_tex, samp, cluv, 0.0);
    var mask_tex_a = textureSampleLevel(mask_tex, samp, cluv, 0.0).a;
    if (footprint > 1.0) {
        let blend = smoothstep(1.0, 1.35, footprint);
        let k = clamp(footprint * 0.5, 1.0, 3.0);
        let o1 = du * (0.25 * k);
        let o2 = dv * (0.25 * k);
        let fg4 = (textureSampleLevel(layer_tex, samp, clamp(luv + o1 + o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + o1 - o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv - o1 + o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv - o1 - o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)) * 0.25;
        let m4 = (textureSampleLevel(mask_tex, samp, clamp(luv + o1 + o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a
            + textureSampleLevel(mask_tex, samp, clamp(luv + o1 - o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a
            + textureSampleLevel(mask_tex, samp, clamp(luv - o1 + o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a
            + textureSampleLevel(mask_tex, samp, clamp(luv - o1 - o2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a) * 0.25;
        fg = mix(fg, fg4, blend);
        mask_tex_a = mix(mask_tex_a, m4, blend);
    }
    if (u.focus_blur > 0.01) {
        let texel = 1.0 / dims;
        let r = u.focus_blur * 0.45 * texel;
        let d = r * 0.70710678;
        fg = (fg * 2.0
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(r.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv - vec2<f32>(r.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(0.0, r.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv - vec2<f32>(0.0, r.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(d.x, d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(d.x, -d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(-d.x, d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
            + textureSampleLevel(layer_tex, samp, clamp(luv + vec2<f32>(-d.x, -d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)) * 0.1;
        mask_tex_a = (mask_tex_a * 2.0
            + textureSampleLevel(mask_tex, samp, clamp(luv + vec2<f32>(r.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a
            + textureSampleLevel(mask_tex, samp, clamp(luv - vec2<f32>(r.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a
            + textureSampleLevel(mask_tex, samp, clamp(luv + vec2<f32>(0.0, r.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a
            + textureSampleLevel(mask_tex, samp, clamp(luv - vec2<f32>(0.0, r.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a
            + textureSampleLevel(mask_tex, samp, clamp(luv + vec2<f32>(d.x, d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a
            + textureSampleLevel(mask_tex, samp, clamp(luv + vec2<f32>(d.x, -d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a
            + textureSampleLevel(mask_tex, samp, clamp(luv + vec2<f32>(-d.x, d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a
            + textureSampleLevel(mask_tex, samp, clamp(luv + vec2<f32>(-d.x, -d.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a) * 0.1;
    }

    let half_box = sz * 0.5;
    let center = u.layer_rect.xy + half_box;
    let rect_d = rounded_box_sdf(q - center, half_box, u.radii);
    let rect_aa = max(fwidth(rect_d), 0.5);
    let rect_cov = select(0.0, 1.0 - smoothstep(-rect_aa, rect_aa, rect_d), proj.z > 0.5);

    var mask = select(select(0.0, mask_tex_a, inside), rect_cov, u.use_rect_mask > 0.5);
    fg = select(select(vec4<f32>(0.0), fg, inside), fg * rect_cov, u.use_rect_mask > 0.5);

    // Exact KitWM shadow mass + silhouette hole cutout (matches shadow.frag).
    var sh = vec4<f32>(0.0);
    if (u.shadow_color_alpha.a > 0.001 && proj.z > 0.5) {
        let p_win = q - u.layer_rect.xy;
        let p_sh = p_win - u.shadow_offset;
        let sigma = max(u.shadow_blur, 0.0);
        var cov = 0.0;
        if (sigma < 0.1) {
            cov = clarion_shape_alpha(p_sh, sz, u.radii);
        } else {
            cov = clarion_shadow_mass(p_sh, sz, u.radii, sigma);
        }
        cov *= 1.0 - clarion_shape_alpha(p_win, sz, u.radii);
        let sa = u.shadow_color_alpha.a * cov * u.alpha;
        sh = vec4<f32>(u.shadow_color_alpha.rgb * sa, sa);
    }

    let m = mask * u.alpha;
    let fg_a = fg * u.alpha;
    if (m <= 0.0001 && fg_a.a <= 0.0001 && sh.a <= 0.0001) {
        discard;
    }
    let bg = textureSampleLevel(bg_blur_tex, samp, in.uv, 0.0);
    let glass = vec4<f32>(bg.rgb * m, m);
    var top = fg_a + glass * (1.0 - fg_a.a);
    let sheen_pos = (luv.x * 0.72 + luv.y * 0.28) - (0.5 + u.rot_x * 1.9 - u.rot_y * 1.4);
    let spec = exp(-sheen_pos * sheen_pos * 18.0) * u.sheen * m;
    top = vec4<f32>(top.rgb + vec3<f32>(spec), top.a);
    return top + sh * (1.0 - top.a);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CoverUniform {
    dst_size: [f32; 2],
    src_size: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BlurUniform {
    dir: [f32; 2],
    span_px: f32,
    mirror: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct KawaseUniform {
    half_pixel: [f32; 2],
    offset: f32,
    is_up: f32,
    noise: f32,
    noise_mono: f32,
    seed: f32,
    _pad: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct WallUniform {
    viewport: [f32; 2],
    offset: [f32; 2],
    focal_px: f32,
    z_offset_px: f32,
    rot_x: f32,
    rot_y: f32,
    alpha: f32,
    focus_blur: f32,
    edge_ramp_px: f32,
    edge_dim: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LayerUniform {
    viewport: [f32; 2],
    anchor: [f32; 2],
    offset: [f32; 2],
    shadow_offset: [f32; 2],
    layer_rect: [f32; 4],
    radii: [f32; 4],
    shadow_color_alpha: [f32; 4],
    focal_px: f32,
    z_offset_px: f32,
    rot_x: f32,
    rot_y: f32,
    alpha: f32,
    focus_blur: f32,
    sheen: f32,
    shadow_blur: f32,
    use_rect_mask: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RevealBlurConfig {

    pub enabled: bool,

    pub passes: u8,

    pub radius: f32,

    pub downsample: bool,

    pub noise: f32,

    pub noise_mono: bool,

    pub layers: bool,
}

impl Default for RevealBlurConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            passes: 3,
            radius: 1.0,
            downsample: true,
            noise: 0.0,
            noise_mono: true,
            layers: true,
        }
    }
}

pub struct RevealLayerSpec<'a> {

    pub scene: &'a Scene,

    pub mask: &'a Scene,

    pub y_offset: f32,

    pub height: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct RevealWallFrame {

    pub focal_px: f32,

    pub z_offset_px: f32,

    pub rot_x: f32,

    pub rot_y: f32,

    pub offset: [f32; 2],

    pub alpha: f32,

    pub focus_blur: f32,

    pub edge_blur_ramp_px: f32,

    pub edge_dim: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct RevealLayerFrame {

    pub focal_px: f32,

    pub z_offset_px: f32,

    pub rot_x: f32,

    pub rot_y: f32,

    pub anchor: [f32; 2],

    pub offset: [f32; 2],

    pub alpha: f32,

    pub focus_blur_px: f32,

    pub sheen: f32,
}

pub struct RevealWindowSpec<'a> {

    pub width: u32,

    pub height: u32,

    pub rgba: &'a [u8],

    pub x: f32,

    pub y: f32,

    pub w: f32,

    pub h: f32,

    pub corner_radii: [f32; 4],

    pub shadow_blur_px: f32,

    pub shadow_offset: [f32; 2],

    pub shadow_color: [f32; 3],

    pub shadow_opacity: f32,

    pub opaque: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct RevealWindowFrame {

    pub layer: RevealLayerFrame,

    pub shadow_alpha: f32,

    pub shadow_spread_px: f32,
}

#[derive(Clone, Debug)]
pub struct RevealFrame {

    pub fade: f32,

    pub wall: RevealWallFrame,

    pub widgets: RevealLayerFrame,

    pub windows: Vec<RevealWindowFrame>,

    pub visualiser: RevealLayerFrame,

    pub bar: RevealLayerFrame,

    pub dock: RevealLayerFrame,

    pub blur: RevealBlurConfig,

    pub wall_transition_uniforms: Option<[u8; 80]>,
}

struct WallTransitionGpu {
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,
    tex_bg: wgpu::BindGroup,
    out_view: wgpu::TextureView,
    wall_bg: wgpu::BindGroup,
    _out_tex: wgpu::Texture,
    _from_tex: wgpu::Texture,
    _mask_tex: wgpu::Texture,
}

struct GlassLayerGpu {
    layer_rect_phys: [f32; 4],
    radii_phys: [f32; 4],
    shadow_offset_phys: [f32; 2],
    shadow_color: [f32; 3],
    shadow_opacity: f32,
    shadow_blur_phys: f32,
    use_rect_mask: bool,
    opaque: bool,
    bind_group_blurred: wgpu::BindGroup,
    bind_group_sharp: wgpu::BindGroup,
    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,
    _tex: wgpu::Texture,
    _mask_tex: Option<wgpu::Texture>,
}

struct PlainLayerGpu {
    layer_rect_phys: [f32; 4],
    bind_group: wgpu::BindGroup,
    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,
    _tex: wgpu::Texture,
}

struct KawaseLevel {
    w: u32,
    h: u32,
    view: wgpu::TextureView,
    bg: wgpu::BindGroup,
    _tex: wgpu::Texture,
    down_ubuf: wgpu::Buffer,
    down_ubg: wgpu::BindGroup,
    up_ubuf: wgpu::Buffer,
    up_ubg: wgpu::BindGroup,
}

pub struct DesktopReveal {
    format: wgpu::TextureFormat,
    phys_w: u32,
    phys_h: u32,
    scale: f32,

    wall_pipeline: wgpu::RenderPipeline,
    kawase_pipeline: wgpu::RenderPipeline,
    layer_pipeline_opaque: wgpu::RenderPipeline,
    layer_pipeline_blend: wgpu::RenderPipeline,
    glass_pipeline: wgpu::RenderPipeline,

    wall_uniform_buf: wgpu::Buffer,
    wall_uniform_bg: wgpu::BindGroup,
    wall_bg: wgpu::BindGroup,
    wall_sharp_view: wgpu::TextureView,
    wall_mid_view: wgpu::TextureView,
    wall_far_view: wgpu::TextureView,
    wall_tex_layout: wgpu::BindGroupLayout,
    wall_transition: Option<WallTransitionGpu>,
    _wall_sharp: wgpu::Texture,
    _wall_mid: wgpu::Texture,
    _wall_far: wgpu::Texture,

    comp_view: wgpu::TextureView,
    comp_bg: wgpu::BindGroup,
    comp_blit_uniform_bg: wgpu::BindGroup,
    _comp_blit_uniform_buf: wgpu::Buffer,
    _comp_tex: wgpu::Texture,

    final_view: wgpu::TextureView,
    final_bg: wgpu::BindGroup,
    final_blit_uniform_buf: wgpu::Buffer,
    final_blit_uniform_bg: wgpu::BindGroup,
    _final_tex: wgpu::Texture,

    kawase_levels: Vec<KawaseLevel>,
    kawase_out_view: wgpu::TextureView,
    kawase_out_ubuf: wgpu::Buffer,
    kawase_out_ubg: wgpu::BindGroup,
    _kawase_out_tex: wgpu::Texture,

    widgets: Option<GlassLayerGpu>,
    windows: Vec<GlassLayerGpu>,
    visualiser: Option<PlainLayerGpu>,
    bar: Option<GlassLayerGpu>,
    dock: Option<GlassLayerGpu>,
}

fn make_uniform_layout(device: &wgpu::Device, label: &str) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

fn make_tex_layout(device: &wgpu::Device, label: &str, tex_count: u32) -> wgpu::BindGroupLayout {
    let mut entries = Vec::with_capacity(tex_count as usize + 1);
    for binding in 0..tex_count {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
    }
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: tex_count,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    });
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

fn make_render_tex(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    (tex, view)
}

fn make_uniform_buf<T: Pod>(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    label: &str,
    initial: T,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: std::mem::size_of::<T>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: true,
    });
    buf.slice(..)
        .get_mapped_range_mut()
        .copy_from_slice(bytemuck::bytes_of(&initial));
    buf.unmap();
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buf.as_entire_binding(),
        }],
    });
    (buf, bg)
}

fn make_pipeline(
    device: &wgpu::Device,
    label: &str,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

fn premul_blend() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

fn run_fullscreen_pass(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    uniform_bg: &wgpu::BindGroup,
    src_bg: &wgpu::BindGroup,
    dst_view: &wgpu::TextureView,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("glint reveal pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: dst_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, uniform_bg, &[]);
    pass.set_bind_group(1, src_bg, &[]);
    pass.draw(0..6, 0..1);
}

fn render_scene_into(
    renderer: &mut Renderer,
    scene: &Scene,
    view: &wgpu::TextureView,
    width: u32,
    height: u32,
    scale: f32,
    format: wgpu::TextureFormat,
) -> Result<(), RenderError> {
    let linear = format.is_srgb();
    let _ = renderer.ensure_fonts();
    let frame = renderer.gpu.prepare_frame(
        renderer.fonts.as_mut(),
        scene,
        &renderer.geometry,
        scale,
        (width, height),
        linear,
    )?;
    let use_msaa = !frame.shape_vertices.is_empty()
        && renderer
            .gpu
            .adapter
            .get_texture_format_features(format)
            .flags
            .contains(
                wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                    | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
            );
    let msaa_view = use_msaa.then(|| {
        renderer
            .gpu
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("glint reveal scene msaa"),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 4,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    });
    renderer.gpu.render_frame(
        &frame,
        view,
        [0.0; 4],
        format,
        msaa_view.as_ref(),
        None,
        None,
        false,
    )
}

impl DesktopReveal {
    fn write_kawase_uniforms(&self, queue: &wgpu::Queue, blur: RevealBlurConfig) {
        let active = (blur.passes.clamp(1, 8) as usize).min(self.kawase_levels.len());
        let offset = if blur.radius.is_finite() {
            blur.radius.clamp(0.5, 64.0)
        } else {
            1.0
        };
        let noise = if blur.noise.is_finite() {
            blur.noise.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let noise_mono = if blur.noise_mono { 1.0 } else { 0.0 };
        let mut prev_w = self.phys_w;
        let mut prev_h = self.phys_h;
        for i in 0..active {
            let level = &self.kawase_levels[i];
            let down_u = KawaseUniform {
                half_pixel: [0.5 / prev_w.max(1) as f32, 0.5 / prev_h.max(1) as f32],
                offset,
                is_up: 0.0,
                noise: 0.0,
                noise_mono,
                seed: 0.0,
                _pad: 0.0,
            };
            queue.write_buffer(&level.down_ubuf, 0, bytemuck::bytes_of(&down_u));
            let up_u = KawaseUniform {
                half_pixel: [0.5 / level.w.max(1) as f32, 0.5 / level.h.max(1) as f32],
                offset,
                is_up: 1.0,
                noise: 0.0,
                noise_mono,
                seed: 0.0,
                _pad: 0.0,
            };
            queue.write_buffer(&level.up_ubuf, 0, bytemuck::bytes_of(&up_u));
            prev_w = level.w;
            prev_h = level.h;
        }
        if active > 0 {
            let first = &self.kawase_levels[0];
            let out_u = KawaseUniform {
                half_pixel: [0.5 / first.w.max(1) as f32, 0.5 / first.h.max(1) as f32],
                offset,
                is_up: 1.0,
                noise,
                noise_mono,
                seed: 0.0,
                _pad: 0.0,
            };
            queue.write_buffer(&self.kawase_out_ubuf, 0, bytemuck::bytes_of(&out_u));
        }
    }

    fn run_kawase_blur(&self, encoder: &mut wgpu::CommandEncoder, passes: u8) {
        let active = (passes.clamp(1, 8) as usize).min(self.kawase_levels.len());
        if active == 0 {
            return;
        }

        run_fullscreen_pass(
            encoder,
            &self.kawase_pipeline,
            &self.kawase_levels[0].down_ubg,
            &self.comp_bg,
            &self.kawase_levels[0].view,
        );
        for i in 1..active {
            run_fullscreen_pass(
                encoder,
                &self.kawase_pipeline,
                &self.kawase_levels[i].down_ubg,
                &self.kawase_levels[i - 1].bg,
                &self.kawase_levels[i].view,
            );
        }

        for i in (1..active).rev() {
            run_fullscreen_pass(
                encoder,
                &self.kawase_pipeline,
                &self.kawase_levels[i].up_ubg,
                &self.kawase_levels[i].bg,
                &self.kawase_levels[i - 1].view,
            );
        }
        run_fullscreen_pass(
            encoder,
            &self.kawase_pipeline,
            &self.kawase_out_ubg,
            &self.kawase_levels[0].bg,
            &self.kawase_out_view,
        );
    }

    pub fn physical_size(&self) -> (u32, u32) {
        (self.phys_w, self.phys_h)
    }
}

fn zero_layer_uniform(phys_w: u32, phys_h: u32, scale: f32) -> LayerUniform {
    LayerUniform {
        viewport: [phys_w as f32, phys_h as f32],
        anchor: [phys_w as f32 * 0.5, phys_h as f32 * 0.5],
        offset: [0.0, 0.0],
        shadow_offset: [0.0, 0.0],
        layer_rect: [0.0, 0.0, phys_w as f32, phys_h as f32],
        radii: [0.0; 4],
        shadow_color_alpha: [0.0; 4],
        focal_px: 1400.0 * scale,
        z_offset_px: 0.0,
        rot_x: 0.0,
        rot_y: 0.0,
        alpha: 0.0,
        focus_blur: 0.0,
        sheen: 0.0,
        shadow_blur: 0.0,
        use_rect_mask: 0.0,
        _pad0: 0.0,
        _pad1: 0.0,
        _pad2: 0.0,
    }
}

impl Renderer {

    #[allow(clippy::too_many_arguments)]
    pub fn create_desktop_reveal(
        &mut self,
        target: &SurfaceTarget,
        wall_w: u32,
        wall_h: u32,
        wall_rgba: &[u8],
        widgets: Option<RevealLayerSpec<'_>>,
        windows: &[RevealWindowSpec<'_>],
        visualiser: Option<(&Scene, f32, f32)>,
        bar: Option<RevealLayerSpec<'_>>,
        dock: Option<RevealLayerSpec<'_>>,
        blur: RevealBlurConfig,
    ) -> Result<DesktopReveal, RenderError> {
        self.create_desktop_reveal_raw(
            target.config.format,
            target.config.width,
            target.config.height,
            target.scale,
            wall_w,
            wall_h,
            wall_rgba,
            widgets,
            windows,
            visualiser,
            bar,
            dock,
            blur,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn create_desktop_reveal_raw(
        &mut self,
        format: wgpu::TextureFormat,
        phys_w: u32,
        phys_h: u32,
        target_scale: f64,
        wall_w: u32,
        wall_h: u32,
        wall_rgba: &[u8],
        widgets: Option<RevealLayerSpec<'_>>,
        windows: &[RevealWindowSpec<'_>],
        visualiser: Option<(&Scene, f32, f32)>,
        bar: Option<RevealLayerSpec<'_>>,
        dock: Option<RevealLayerSpec<'_>>,
        blur: RevealBlurConfig,
    ) -> Result<DesktopReveal, RenderError> {
        let phys_w = phys_w.max(1);
        let phys_h = phys_h.max(1);
        let scale = if target_scale.is_finite() && target_scale > 0.0 {
            target_scale as f32
        } else {
            1.0
        };
        let limit = self.gpu.device.limits().max_texture_dimension_2d;
        if wall_w == 0
            || wall_h == 0
            || wall_w > limit
            || wall_h > limit
            || wall_rgba.len() != (wall_w as usize) * (wall_h as usize) * 4
        {
            return Err(RenderError::new(format!(
                "unsupported reveal wallpaper size {wall_w}x{wall_h}"
            )));
        }

        let uniform_layout = make_uniform_layout(&self.gpu.device, "glint reveal uniform");
        let tex1_layout = make_tex_layout(&self.gpu.device, "glint reveal tex1", 1);
        let tex3_layout = make_tex_layout(&self.gpu.device, "glint reveal tex3", 3);

        let cover_shader = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("glint reveal cover"),
                source: wgpu::ShaderSource::Wgsl(REVEAL_COVER_WGSL.into()),
            });
        let blur_shader = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("glint reveal blur"),
                source: wgpu::ShaderSource::Wgsl(REVEAL_BLUR_WGSL.into()),
            });
        let kawase_shader = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("glint reveal kawase"),
                source: wgpu::ShaderSource::Wgsl(REVEAL_KAWASE_WGSL.into()),
            });
        let wall_shader = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("glint reveal wall"),
                source: wgpu::ShaderSource::Wgsl(REVEAL_WALL_WGSL.into()),
            });
        let layer_shader = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("glint reveal layer"),
                source: wgpu::ShaderSource::Wgsl(REVEAL_LAYER_WGSL.into()),
            });
        let glass_shader = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("glint reveal glass"),
                source: wgpu::ShaderSource::Wgsl(REVEAL_GLASS_LAYER_WGSL.into()),
            });

        let layout_1 = self
            .gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("glint reveal l1"),
                bind_group_layouts: &[&uniform_layout, &tex1_layout],
                push_constant_ranges: &[],
            });
        let layout_3 = self
            .gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("glint reveal l3"),
                bind_group_layouts: &[&uniform_layout, &tex3_layout],
                push_constant_ranges: &[],
            });

        let cover_pipeline = make_pipeline(
            &self.gpu.device,
            "glint reveal cover",
            &cover_shader,
            &layout_1,
            format,
            None,
        );
        let blur_pipeline = make_pipeline(
            &self.gpu.device,
            "glint reveal blur",
            &blur_shader,
            &layout_1,
            format,
            None,
        );
        let kawase_pipeline = make_pipeline(
            &self.gpu.device,
            "glint reveal kawase",
            &kawase_shader,
            &layout_1,
            format,
            None,
        );
        let wall_pipeline = make_pipeline(
            &self.gpu.device,
            "glint reveal wall",
            &wall_shader,
            &layout_3,
            format,
            None,
        );
        let layer_pipeline_opaque = make_pipeline(
            &self.gpu.device,
            "glint reveal blit",
            &layer_shader,
            &layout_1,
            format,
            None,
        );
        let layer_pipeline_blend = make_pipeline(
            &self.gpu.device,
            "glint reveal layer",
            &layer_shader,
            &layout_1,
            format,
            Some(premul_blend()),
        );
        let glass_pipeline = make_pipeline(
            &self.gpu.device,
            "glint reveal glass",
            &glass_shader,
            &layout_3,
            format,
            Some(premul_blend()),
        );

        let tex_fmt = if format.is_srgb() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let wall_src_size = wgpu::Extent3d {
            width: wall_w,
            height: wall_h,
            depth_or_array_layers: 1,
        };
        let wall_src_tex = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glint reveal wall src"),
            size: wall_src_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: tex_fmt,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.gpu.queue.write_texture(
            wall_src_tex.as_image_copy(),
            wall_rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(wall_w * 4),
                rows_per_image: Some(wall_h),
            },
            wall_src_size,
        );
        let wall_src_view = wall_src_tex.create_view(&Default::default());
        let make_single_bg =
            |device: &wgpu::Device, sampler: &wgpu::Sampler, label, view: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: &tex1_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(sampler),
                        },
                    ],
                })
            };
        let wall_src_bg = make_single_bg(
            &self.gpu.device,
            &self.gpu.sampler,
            "glint reveal wall src bg",
            &wall_src_view,
        );

        let (wall_sharp, wall_sharp_view) = make_render_tex(
            &self.gpu.device,
            "glint reveal wall sharp",
            phys_w,
            phys_h,
            format,
        );
        let wall_sharp_bg = make_single_bg(
            &self.gpu.device,
            &self.gpu.sampler,
            "glint reveal wall sharp bg",
            &wall_sharp_view,
        );
        let half_w = (phys_w / 2).max(1);
        let half_h = (phys_h / 2).max(1);
        let quarter_w = (phys_w / 4).max(1);
        let quarter_h = (phys_h / 4).max(1);

        let (wall_mid_h, wall_mid_h_view) = make_render_tex(
            &self.gpu.device,
            "glint reveal wall mid h",
            half_w,
            half_h,
            format,
        );
        let (wall_mid, wall_mid_view) = make_render_tex(
            &self.gpu.device,
            "glint reveal wall mid",
            half_w,
            half_h,
            format,
        );
        let (wall_far_h, wall_far_h_view) = make_render_tex(
            &self.gpu.device,
            "glint reveal wall far h",
            quarter_w,
            quarter_h,
            format,
        );
        let (wall_far, wall_far_view) = make_render_tex(
            &self.gpu.device,
            "glint reveal wall far",
            quarter_w,
            quarter_h,
            format,
        );
        let wall_mid_h_bg = make_single_bg(
            &self.gpu.device,
            &self.gpu.sampler,
            "glint reveal wall mid h bg",
            &wall_mid_h_view,
        );
        let wall_mid_bg = make_single_bg(
            &self.gpu.device,
            &self.gpu.sampler,
            "glint reveal wall mid bg",
            &wall_mid_view,
        );
        let wall_far_h_bg = make_single_bg(
            &self.gpu.device,
            &self.gpu.sampler,
            "glint reveal wall far h bg",
            &wall_far_h_view,
        );
        let wall_far_bg = make_single_bg(
            &self.gpu.device,
            &self.gpu.sampler,
            "glint reveal wall far bg",
            &wall_far_view,
        );

        let (_, cover_ubg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal cover u",
            CoverUniform {
                dst_size: [phys_w as f32, phys_h as f32],
                src_size: [wall_w as f32, wall_h as f32],
            },
        );
        let (_, m0_bg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal mid0",
            BlurUniform {
                dir: [1.0, 0.0],
                span_px: 14.0 * scale,
                mirror: 1.0,
            },
        );
        let (_, m1_bg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal mid1",
            BlurUniform {
                dir: [0.0, 1.0],
                span_px: 7.0 * scale,
                mirror: 1.0,
            },
        );
        let (_, m2_bg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal mid2",
            BlurUniform {
                dir: [1.0, 0.0],
                span_px: 7.0 * scale,
                mirror: 1.0,
            },
        );
        let (_, m3_bg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal mid3",
            BlurUniform {
                dir: [0.0, 1.0],
                span_px: 7.0 * scale,
                mirror: 1.0,
            },
        );
        let (_, f0_bg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal far0",
            BlurUniform {
                dir: [1.0, 0.0],
                span_px: 14.0 * scale,
                mirror: 1.0,
            },
        );
        let (_, f1_bg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal far1",
            BlurUniform {
                dir: [0.0, 1.0],
                span_px: 9.0 * scale,
                mirror: 1.0,
            },
        );
        let (_, f2_bg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal far2",
            BlurUniform {
                dir: [1.0, 0.0],
                span_px: 10.0 * scale,
                mirror: 1.0,
            },
        );
        let (_, f3_bg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal far3",
            BlurUniform {
                dir: [0.0, 1.0],
                span_px: 10.0 * scale,
                mirror: 1.0,
            },
        );

        let mut init_enc =
            self.gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("glint reveal wall init"),
                });
        run_fullscreen_pass(
            &mut init_enc,
            &cover_pipeline,
            &cover_ubg,
            &wall_src_bg,
            &wall_sharp_view,
        );
        run_fullscreen_pass(
            &mut init_enc,
            &blur_pipeline,
            &m0_bg,
            &wall_sharp_bg,
            &wall_mid_h_view,
        );
        run_fullscreen_pass(
            &mut init_enc,
            &blur_pipeline,
            &m1_bg,
            &wall_mid_h_bg,
            &wall_mid_view,
        );
        run_fullscreen_pass(
            &mut init_enc,
            &blur_pipeline,
            &m2_bg,
            &wall_mid_bg,
            &wall_mid_h_view,
        );
        run_fullscreen_pass(
            &mut init_enc,
            &blur_pipeline,
            &m3_bg,
            &wall_mid_h_bg,
            &wall_mid_view,
        );
        run_fullscreen_pass(
            &mut init_enc,
            &blur_pipeline,
            &f0_bg,
            &wall_mid_bg,
            &wall_far_h_view,
        );
        run_fullscreen_pass(
            &mut init_enc,
            &blur_pipeline,
            &f1_bg,
            &wall_far_h_bg,
            &wall_far_view,
        );
        run_fullscreen_pass(
            &mut init_enc,
            &blur_pipeline,
            &f2_bg,
            &wall_far_bg,
            &wall_far_h_view,
        );
        run_fullscreen_pass(
            &mut init_enc,
            &blur_pipeline,
            &f3_bg,
            &wall_far_h_bg,
            &wall_far_view,
        );
        {
            let _vk_lock = crate::shared_vk::acquire_lock();
            self.gpu.queue.submit(Some(init_enc.finish()));
        }
        drop((wall_mid_h, wall_far_h, wall_src_tex));

        let wall_bg = self
            .gpu
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glint reveal wall triple bg"),
                layout: &tex3_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&wall_sharp_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&wall_mid_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&wall_far_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.gpu.sampler),
                    },
                ],
            });
        let (wall_uniform_buf, wall_uniform_bg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal wall u",
            WallUniform {
                viewport: [phys_w as f32, phys_h as f32],
                offset: [0.0, 0.0],
                focal_px: 1400.0 * scale,
                z_offset_px: 0.0,
                rot_x: 0.0,
                rot_y: 0.0,
                alpha: 0.0,
                focus_blur: 0.0,
                edge_ramp_px: 54.0 * scale,
                edge_dim: 0.09,
            },
        );

        let (comp_tex, comp_view) = make_render_tex(
            &self.gpu.device,
            "glint reveal comp",
            phys_w,
            phys_h,
            format,
        );
        let comp_bg = make_single_bg(
            &self.gpu.device,
            &self.gpu.sampler,
            "glint reveal comp bg",
            &comp_view,
        );
        let mut comp_blit_u = zero_layer_uniform(phys_w, phys_h, scale);
        comp_blit_u.alpha = 1.0;
        let (comp_blit_uniform_buf, comp_blit_uniform_bg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal comp blit u",
            comp_blit_u,
        );
        let (final_tex, final_view) = make_render_tex(
            &self.gpu.device,
            "glint reveal final",
            phys_w,
            phys_h,
            format,
        );
        let final_bg = make_single_bg(
            &self.gpu.device,
            &self.gpu.sampler,
            "glint reveal final bg",
            &final_view,
        );
        let (final_blit_uniform_buf, final_blit_uniform_bg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal final blit u",
            comp_blit_u,
        );

        let level_count = blur.passes.clamp(1, 8) as usize;
        let mut kawase_levels = Vec::with_capacity(level_count);
        let mut lw = phys_w;
        let mut lh = phys_h;
        let zero_kawase = KawaseUniform {
            half_pixel: [0.5 / phys_w as f32, 0.5 / phys_h as f32],
            offset: 1.0,
            is_up: 0.0,
            noise: 0.0,
            noise_mono: 1.0,
            seed: 0.0,
            _pad: 0.0,
        };
        for i in 0..level_count {
            if blur.downsample {
                lw = (lw / 2).max(1);
                lh = (lh / 2).max(1);
            }
            let (tex, view) =
                make_render_tex(&self.gpu.device, "glint reveal kawase lvl", lw, lh, format);
            let bg = make_single_bg(
                &self.gpu.device,
                &self.gpu.sampler,
                "glint reveal kawase bg",
                &view,
            );
            let (down_ubuf, down_ubg) = make_uniform_buf(
                &self.gpu.device,
                &uniform_layout,
                "glint reveal kd",
                zero_kawase,
            );
            let (up_ubuf, up_ubg) = make_uniform_buf(
                &self.gpu.device,
                &uniform_layout,
                "glint reveal ku",
                zero_kawase,
            );
            let _ = i;
            kawase_levels.push(KawaseLevel {
                w: lw,
                h: lh,
                view,
                bg,
                _tex: tex,
                down_ubuf,
                down_ubg,
                up_ubuf,
                up_ubg,
            });
        }
        let (kawase_out_tex, kawase_out_view) = make_render_tex(
            &self.gpu.device,
            "glint reveal kawase out",
            phys_w,
            phys_h,
            format,
        );
        let (kawase_out_ubuf, kawase_out_ubg) = make_uniform_buf(
            &self.gpu.device,
            &uniform_layout,
            "glint reveal ko",
            zero_kawase,
        );

        let make_glass_bg = |device: &wgpu::Device,
                             sampler: &wgpu::Sampler,
                             layout: &wgpu::BindGroupLayout,
                             label: &str,
                             fg: &wgpu::TextureView,
                             mask: &wgpu::TextureView,
                             bg: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(fg),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(mask),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(bg),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };

        let mut build_scene_glass =
            |label: &str, spec: RevealLayerSpec<'_>| -> Result<GlassLayerGpu, RenderError> {
                let h_phys = physical_dim(spec.height.ceil().max(1.0) as u32, target_scale);
                let (tex, view) = make_render_tex(&self.gpu.device, label, phys_w, h_phys, format);
                render_scene_into(self, spec.scene, &view, phys_w, h_phys, scale, format)?;
                let (mask_tex, mask_view) =
                    make_render_tex(&self.gpu.device, label, phys_w, h_phys, format);
                render_scene_into(self, spec.mask, &mask_view, phys_w, h_phys, scale, format)?;
                let bind_group_blurred = make_glass_bg(
                    &self.gpu.device,
                    &self.gpu.sampler,
                    &tex3_layout,
                    label,
                    &view,
                    &mask_view,
                    &kawase_out_view,
                );
                let bind_group_sharp = make_glass_bg(
                    &self.gpu.device,
                    &self.gpu.sampler,
                    &tex3_layout,
                    label,
                    &view,
                    &mask_view,
                    &comp_view,
                );
                let layer_rect_phys = [
                    0.0,
                    spec.y_offset * scale,
                    phys_w as f32,
                    spec.height * scale,
                ];
                let mut u = zero_layer_uniform(phys_w, phys_h, scale);
                u.layer_rect = layer_rect_phys;
                let (uniform_buf, uniform_bg) =
                    make_uniform_buf(&self.gpu.device, &uniform_layout, label, u);
                Ok(GlassLayerGpu {
                    layer_rect_phys,
                    radii_phys: [0.0; 4],
                    shadow_offset_phys: [0.0; 2],
                    shadow_color: [0.0; 3],
                    shadow_opacity: 0.0,
                    shadow_blur_phys: 0.0,
                    use_rect_mask: false,
                    opaque: false,
                    bind_group_blurred,
                    bind_group_sharp,
                    uniform_buf,
                    uniform_bg,
                    _tex: tex,
                    _mask_tex: Some(mask_tex),
                })
            };

        let widgets_gpu = widgets
            .map(|s| build_scene_glass("glint reveal widgets", s))
            .transpose()?;
        let bar_gpu = bar
            .map(|s| build_scene_glass("glint reveal bar", s))
            .transpose()?;
        let dock_gpu = dock
            .map(|s| build_scene_glass("glint reveal dock", s))
            .transpose()?;

        let mut windows_gpu = Vec::with_capacity(windows.len());
        for win in windows {
            if win.width == 0
                || win.height == 0
                || win.width > limit
                || win.height > limit
                || win.rgba.len() != (win.width as usize) * (win.height as usize) * 4
                || win.w <= 0.0
                || win.h <= 0.0
            {
                continue;
            }
            let size = wgpu::Extent3d {
                width: win.width,
                height: win.height,
                depth_or_array_layers: 1,
            };
            let tex = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("glint reveal window"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: tex_fmt,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.gpu.queue.write_texture(
                tex.as_image_copy(),
                win.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(win.width * 4),
                    rows_per_image: Some(win.height),
                },
                size,
            );
            let tex_view = tex.create_view(&Default::default());

            let bind_group_blurred = make_glass_bg(
                &self.gpu.device,
                &self.gpu.sampler,
                &tex3_layout,
                "glint reveal win bg",
                &tex_view,
                &tex_view,
                &kawase_out_view,
            );
            let bind_group_sharp = make_glass_bg(
                &self.gpu.device,
                &self.gpu.sampler,
                &tex3_layout,
                "glint reveal win sharp",
                &tex_view,
                &tex_view,
                &comp_view,
            );
            let layer_rect_phys = [win.x * scale, win.y * scale, win.w * scale, win.h * scale];
            let radii_phys = win.corner_radii.map(|r| (r * scale).max(0.0));
            let mut u = zero_layer_uniform(phys_w, phys_h, scale);
            u.layer_rect = layer_rect_phys;
            u.radii = radii_phys;
            u.use_rect_mask = 1.0;
            let (uniform_buf, uniform_bg) = make_uniform_buf(
                &self.gpu.device,
                &uniform_layout,
                "glint reveal window u",
                u,
            );
            windows_gpu.push(GlassLayerGpu {
                layer_rect_phys,
                radii_phys,
                shadow_offset_phys: [win.shadow_offset[0] * scale, win.shadow_offset[1] * scale],
                shadow_color: win.shadow_color,
                shadow_opacity: win.shadow_opacity.clamp(0.0, 1.0),
                shadow_blur_phys: (win.shadow_blur_px * scale).max(0.0),
                use_rect_mask: true,
                opaque: win.opaque,
                bind_group_blurred,
                bind_group_sharp,
                uniform_buf,
                uniform_bg,
                _tex: tex,
                _mask_tex: None,
            });
        }

        let visualiser_gpu = if let Some((scene, y_offset, height)) = visualiser {
            let h_phys = physical_dim(height.ceil().max(1.0) as u32, target_scale);
            let (tex, view) = make_render_tex(
                &self.gpu.device,
                "glint reveal visualiser",
                phys_w,
                h_phys,
                format,
            );
            render_scene_into(self, scene, &view, phys_w, h_phys, scale, format)?;
            let bind_group = make_single_bg(
                &self.gpu.device,
                &self.gpu.sampler,
                "glint reveal visualiser bg",
                &view,
            );
            let layer_rect_phys = [0.0, y_offset * scale, phys_w as f32, height * scale];
            let mut u = zero_layer_uniform(phys_w, phys_h, scale);
            u.layer_rect = layer_rect_phys;
            let (uniform_buf, uniform_bg) = make_uniform_buf(
                &self.gpu.device,
                &uniform_layout,
                "glint reveal visualiser u",
                u,
            );
            Some(PlainLayerGpu {
                layer_rect_phys,
                bind_group,
                uniform_buf,
                uniform_bg,
                _tex: tex,
            })
        } else {
            None
        };

        Ok(DesktopReveal {
            format,
            phys_w,
            phys_h,
            scale,
            wall_pipeline,
            kawase_pipeline,
            layer_pipeline_opaque,
            layer_pipeline_blend,
            glass_pipeline,
            wall_uniform_buf,
            wall_uniform_bg,
            wall_bg,
            wall_sharp_view,
            wall_mid_view,
            wall_far_view,
            wall_tex_layout: tex3_layout,
            wall_transition: None,
            _wall_sharp: wall_sharp,
            _wall_mid: wall_mid,
            _wall_far: wall_far,
            comp_view,
            comp_bg,
            comp_blit_uniform_bg,
            _comp_blit_uniform_buf: comp_blit_uniform_buf,
            _comp_tex: comp_tex,
            final_view,
            final_bg,
            final_blit_uniform_buf,
            final_blit_uniform_bg,
            _final_tex: final_tex,
            kawase_levels,
            kawase_out_view,
            kawase_out_ubuf,
            kawase_out_ubg,
            _kawase_out_tex: kawase_out_tex,
            widgets: widgets_gpu,
            windows: windows_gpu,
            visualiser: visualiser_gpu,
            bar: bar_gpu,
            dock: dock_gpu,
        })
    }

    fn encode_desktop_reveal(
        &self,
        view: &wgpu::TextureView,
        reveal: &DesktopReveal,
        frame: &RevealFrame,
    ) -> wgpu::CommandEncoder {
        let scale = reveal.scale;
        let fade = frame.fade.clamp(0.0, 1.0);
        let mut final_blit_u = zero_layer_uniform(reveal.phys_w, reveal.phys_h, scale);
        final_blit_u.alpha = fade;
        self.gpu.queue.write_buffer(
            &reveal.final_blit_uniform_buf,
            0,
            bytemuck::bytes_of(&final_blit_u),
        );

        let wall_u = WallUniform {
            viewport: [reveal.phys_w as f32, reveal.phys_h as f32],
            offset: [frame.wall.offset[0] * scale, frame.wall.offset[1] * scale],
            focal_px: (frame.wall.focal_px * scale).max(200.0),
            z_offset_px: frame.wall.z_offset_px * scale,
            rot_x: frame.wall.rot_x,
            rot_y: frame.wall.rot_y,
            alpha: frame.wall.alpha.clamp(0.0, 1.0),
            focus_blur: frame.wall.focus_blur.clamp(0.0, 1.0),
            edge_ramp_px: (frame.wall.edge_blur_ramp_px * scale).max(1.0),
            edge_dim: frame.wall.edge_dim.clamp(0.0, 1.0),
        };
        self.gpu
            .queue
            .write_buffer(&reveal.wall_uniform_buf, 0, bytemuck::bytes_of(&wall_u));

        let write_glass_u = |gpu: &Gpu,
                             layer: &GlassLayerGpu,
                             lf: &RevealLayerFrame,
                             extra_sh_a: f32,
                             extra_sh_blur: f32| {
            let total_sh_a = (layer.shadow_opacity + extra_sh_a).clamp(0.0, 1.0);
            let total_sh_blur = (layer.shadow_blur_phys + extra_sh_blur * scale).max(0.0);
            let u = LayerUniform {
                viewport: [reveal.phys_w as f32, reveal.phys_h as f32],
                anchor: [lf.anchor[0] * scale, lf.anchor[1] * scale],
                offset: [lf.offset[0] * scale, lf.offset[1] * scale],
                shadow_offset: layer.shadow_offset_phys,
                layer_rect: layer.layer_rect_phys,
                radii: layer.radii_phys,
                shadow_color_alpha: [
                    layer.shadow_color[0],
                    layer.shadow_color[1],
                    layer.shadow_color[2],
                    total_sh_a,
                ],
                focal_px: (lf.focal_px * scale).max(200.0),
                z_offset_px: lf.z_offset_px * scale,
                rot_x: lf.rot_x,
                rot_y: lf.rot_y,
                alpha: lf.alpha.clamp(0.0, 1.0),
                focus_blur: (lf.focus_blur_px * scale).max(0.0),
                sheen: lf.sheen.clamp(0.0, 1.0),
                shadow_blur: total_sh_blur,
                use_rect_mask: if layer.use_rect_mask { 1.0 } else { 0.0 },
                _pad0: 0.0,
                _pad1: 0.0,
                _pad2: 0.0,
            };
            gpu.queue
                .write_buffer(&layer.uniform_buf, 0, bytemuck::bytes_of(&u));
        };
        if let Some(layer) = &reveal.widgets {
            write_glass_u(&self.gpu, layer, &frame.widgets, 0.0, 0.0);
        }
        for (layer, wf) in reveal.windows.iter().zip(frame.windows.iter()) {
            write_glass_u(
                &self.gpu,
                layer,
                &wf.layer,
                wf.shadow_alpha,
                wf.shadow_spread_px,
            );
        }
        if let Some(layer) = &reveal.visualiser {
            let mut u = zero_layer_uniform(reveal.phys_w, reveal.phys_h, scale);
            u.anchor = [
                frame.visualiser.anchor[0] * scale,
                frame.visualiser.anchor[1] * scale,
            ];
            u.offset = [
                frame.visualiser.offset[0] * scale,
                frame.visualiser.offset[1] * scale,
            ];
            u.layer_rect = layer.layer_rect_phys;
            u.focal_px = (frame.visualiser.focal_px * scale).max(200.0);
            u.z_offset_px = frame.visualiser.z_offset_px * scale;
            u.rot_x = frame.visualiser.rot_x;
            u.rot_y = frame.visualiser.rot_y;
            u.alpha = frame.visualiser.alpha.clamp(0.0, 1.0);
            u.focus_blur = (frame.visualiser.focus_blur_px * scale).max(0.0);
            self.gpu
                .queue
                .write_buffer(&layer.uniform_buf, 0, bytemuck::bytes_of(&u));
        }
        if let Some(layer) = &reveal.bar {
            write_glass_u(&self.gpu, layer, &frame.bar, 0.0, 0.0);
        }
        if let Some(layer) = &reveal.dock {
            write_glass_u(&self.gpu, layer, &frame.dock, 0.0, 0.0);
        }
        reveal.write_kawase_uniforms(&self.gpu.queue, frame.blur);

        if let (Some(wt), Some(uniforms)) = (
            reveal.wall_transition.as_ref(),
            frame.wall_transition_uniforms.as_ref(),
        ) {
            self.gpu.queue.write_buffer(&wt.uniform_buf, 0, uniforms);
        }

        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("glint reveal frame"),
            });

        let use_wt = reveal.wall_transition.is_some() && frame.wall_transition_uniforms.is_some();
        if use_wt {
            let wt = reveal.wall_transition.as_ref().unwrap();
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glint reveal wall transition"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &wt.out_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&wt.pipeline);
            pass.set_bind_group(0, &wt.uniform_bg, &[]);
            pass.set_bind_group(1, &wt.tex_bg, &[]);
            pass.draw(0..6, 0..1);
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glint reveal wall"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &reveal.comp_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&reveal.wall_pipeline);
            pass.set_bind_group(0, &reveal.wall_uniform_bg, &[]);
            let active_wall_bg = if use_wt {
                &reveal.wall_transition.as_ref().unwrap().wall_bg
            } else {
                &reveal.wall_bg
            };
            pass.set_bind_group(1, active_wall_bg, &[]);
            pass.draw(0..6, 0..1);
        }

        let layer_blur_on = frame.blur.enabled && frame.blur.layers;
        let window_blur_on = frame.blur.enabled;

        if let Some(widgets) = &reveal.widgets {
            if frame.widgets.alpha > 0.001 {
                if layer_blur_on {
                    reveal.run_kawase_blur(&mut encoder, frame.blur.passes);
                }
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("glint reveal widgets"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &reveal.comp_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&reveal.glass_pipeline);
                pass.set_bind_group(0, &widgets.uniform_bg, &[]);
                pass.set_bind_group(
                    1,
                    if layer_blur_on {
                        &widgets.bind_group_blurred
                    } else {
                        &widgets.bind_group_sharp
                    },
                    &[],
                );
                pass.draw(0..6, 0..1);
            }
        }

        for (layer, wf) in reveal.windows.iter().zip(frame.windows.iter()) {
            if wf.layer.alpha <= 0.001 {
                continue;
            }
            let use_blur = window_blur_on && !layer.opaque;
            if use_blur {
                reveal.run_kawase_blur(&mut encoder, frame.blur.passes);
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glint reveal window"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &reveal.comp_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&reveal.glass_pipeline);
            pass.set_bind_group(0, &layer.uniform_bg, &[]);
            pass.set_bind_group(
                1,
                if use_blur {
                    &layer.bind_group_blurred
                } else {
                    &layer.bind_group_sharp
                },
                &[],
            );
            pass.draw(0..6, 0..1);
        }

        if let Some(vis) = &reveal.visualiser {
            if frame.visualiser.alpha > 0.001 {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("glint reveal visualiser"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &reveal.comp_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&reveal.layer_pipeline_blend);
                pass.set_bind_group(0, &vis.uniform_bg, &[]);
                pass.set_bind_group(1, &vis.bind_group, &[]);
                pass.draw(0..6, 0..1);
            }
        }

        let need_chrome_blur = layer_blur_on
            && (reveal.bar.as_ref().is_some_and(|_| frame.bar.alpha > 0.001)
                || reveal
                    .dock
                    .as_ref()
                    .is_some_and(|_| frame.dock.alpha > 0.001));
        if need_chrome_blur {
            reveal.run_kawase_blur(&mut encoder, frame.blur.passes);
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glint reveal present"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &reveal.final_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&reveal.layer_pipeline_opaque);
            pass.set_bind_group(0, &reveal.comp_blit_uniform_bg, &[]);
            pass.set_bind_group(1, &reveal.comp_bg, &[]);
            pass.draw(0..6, 0..1);

            if let Some(bar) = &reveal.bar {
                if frame.bar.alpha > 0.001 {
                    pass.set_pipeline(&reveal.glass_pipeline);
                    pass.set_bind_group(0, &bar.uniform_bg, &[]);
                    pass.set_bind_group(
                        1,
                        if layer_blur_on {
                            &bar.bind_group_blurred
                        } else {
                            &bar.bind_group_sharp
                        },
                        &[],
                    );
                    pass.draw(0..6, 0..1);
                }
            }
            if let Some(dock) = &reveal.dock {
                if frame.dock.alpha > 0.001 {
                    pass.set_pipeline(&reveal.glass_pipeline);
                    pass.set_bind_group(0, &dock.uniform_bg, &[]);
                    pass.set_bind_group(
                        1,
                        if layer_blur_on {
                            &dock.bind_group_blurred
                        } else {
                            &dock.bind_group_sharp
                        },
                        &[],
                    );
                    pass.draw(0..6, 0..1);
                }
            }
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glint reveal fade"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if fade > 0.0 {
                pass.set_pipeline(&reveal.layer_pipeline_blend);
                pass.set_bind_group(0, &reveal.final_blit_uniform_bg, &[]);
                pass.set_bind_group(1, &reveal.final_bg, &[]);
                pass.draw(0..6, 0..1);
            }
        }
        encoder
    }

    pub fn attach_reveal_wall_transition(
        &self,
        reveal: &mut DesktopReveal,
        wgsl_source: &str,
        mask_rgba: Option<(u32, u32, &[u8])>,
    ) {
        let device = &self.gpu.device;
        let queue = &self.gpu.queue;
        let uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glint reveal wt uniform bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glint reveal wt tex bgl"),
            entries: &[
                tex_entry(0),
                tex_entry(1),
                tex_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glint reveal wt layout"),
            bind_group_layouts: &[&uniform_bgl, &tex_bgl],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glint reveal wt shader"),
            source: wgpu::ShaderSource::Wgsl(wgsl_source.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glint reveal wt pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: reveal.format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let upload_rgba = |w: u32, h: u32, px: &[u8], label: &str| {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                px,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            let view = tex.create_view(&Default::default());
            (tex, view)
        };
        let (from_tex, from_view) = upload_rgba(1, 1, &[0, 0, 0, 255], "glint reveal wt black");
        let (mask_tex, mask_view) = match mask_rgba {
            Some((w, h, px)) if w > 0 && h > 0 && px.len() == (w as usize) * (h as usize) * 4 => {
                upload_rgba(w, h, px, "glint reveal wt mask")
            }
            _ => upload_rgba(1, 1, &[255, 255, 255, 255], "glint reveal wt white"),
        };
        let (out_tex, out_view) = make_render_tex(
            device,
            "glint reveal wt out",
            reveal.phys_w,
            reveal.phys_h,
            reveal.format,
        );
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glint reveal wt ubuf"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glint reveal wt ubg"),
            layout: &uniform_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });
        let tex_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glint reveal wt tex bg"),
            layout: &tex_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&from_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&reveal.wall_sharp_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&mask_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.gpu.sampler),
                },
            ],
        });
        let wall_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glint reveal wt wall bg"),
            layout: &reveal.wall_tex_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&out_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&reveal.wall_mid_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&reveal.wall_far_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.gpu.sampler),
                },
            ],
        });
        reveal.wall_transition = Some(WallTransitionGpu {
            pipeline,
            uniform_buf,
            uniform_bg,
            tex_bg,
            out_view,
            wall_bg,
            _out_tex: out_tex,
            _from_tex: from_tex,
            _mask_tex: mask_tex,
        });
    }

    pub fn render_desktop_reveal(
        &mut self,
        target: &mut SurfaceTarget,
        reveal: &DesktopReveal,
        frame: &RevealFrame,
    ) -> Result<RenderOutcome, RenderError> {
        if target.config.format != reveal.format
            || target.config.width != reveal.phys_w
            || target.config.height != reveal.phys_h
        {
            return Err(RenderError::new(
                "reveal target dimensions or format changed",
            ));
        }
        let frame_texture = match target.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                target.surface.configure(&self.gpu.device, &target.config);
                match target.surface.get_current_texture() {
                    Ok(frame) => frame,
                    Err(wgpu::SurfaceError::Timeout) => return Ok(RenderOutcome::Deferred),
                    Err(err) => {
                        return Err(RenderError::new(format!("surface acquire failed: {err}")))
                    }
                }
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(RenderOutcome::Deferred),
            Err(err) => return Err(RenderError::new(format!("surface acquire failed: {err}"))),
        };
        let view = frame_texture.texture.create_view(&Default::default());
        let encoder = self.encode_desktop_reveal(&view, reveal, frame);
        {
            let _vk_lock = crate::shared_vk::acquire_lock();
            self.gpu.queue.submit(Some(encoder.finish()));
        }
        frame_texture.present();
        Ok(RenderOutcome::Presented)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_reveal_frame(
        renderer: &mut Renderer,
        reveal: &DesktopReveal,
        frame: &RevealFrame,
    ) -> Vec<u8> {
        let (w, h) = reveal.physical_size();
        let tex = renderer
            .gpu
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("reveal test readback"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: reveal.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
        let view = tex.create_view(&Default::default());
        let mut encoder = renderer.encode_desktop_reveal(&view, reveal, frame);
        let unpadded = w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = unpadded.div_ceil(align) * align;
        let buf = renderer.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("reveal test buf"),
            size: u64::from(padded) * u64::from(h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        {
            let _vk_lock = crate::shared_vk::acquire_lock();
            renderer.gpu.queue.submit(Some(encoder.finish()));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        renderer
            .gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        rx.recv().unwrap().unwrap();
        let mapped = buf.slice(..).get_mapped_range();
        let mut out = Vec::with_capacity((unpadded * h) as usize);
        for row in 0..h as usize {
            let s = row * padded as usize;
            out.extend_from_slice(&mapped[s..s + unpadded as usize]);
        }
        drop(mapped);
        buf.unmap();
        out
    }

    #[test]
    fn reveal_shaders_kawase_blur_through_transparent_window_and_offscreen() {
        let Ok(mut renderer) = Renderer::new_embedded() else {
            return;
        };
        let (w, h) = (320u32, 200u32);
        let mut wall = Vec::with_capacity((w * h * 4) as usize);
        for _y in 0..h {
            for x in 0..w {
                let c = if (x / 8) % 2 == 0 { 240u8 } else { 20u8 };
                wall.extend_from_slice(&[c, 60, 255 - c, 255]);
            }
        }

        let mut glass_win = Vec::with_capacity(140 * 80 * 4);
        for _ in 0..(140 * 80) {
            glass_win.extend_from_slice(&[10, 12, 16, 89]);
        }
        let windows = [RevealWindowSpec {
            width: 140,
            height: 80,
            rgba: &glass_win,
            x: 90.0,
            y: 60.0,
            w: 140.0,
            h: 80.0,
            corner_radii: [12.0, 12.0, 4.0, 4.0],
            shadow_blur_px: 14.0,
            shadow_offset: [0.0, 4.0],
            shadow_color: [0.0, 0.0, 0.0],
            shadow_opacity: 0.45,
            opaque: false,
        }];
        let mut bar_scene = Scene::new([0.0; 4]);
        bar_scene.round_rect(40.0, 8.0, 240.0, 32.0, 12.0, [0.1, 0.1, 0.12, 0.35]);
        let mut bar_mask = Scene::new([0.0; 4]);
        bar_mask.round_rect(40.0, 8.0, 240.0, 32.0, 12.0, [1.0, 1.0, 1.0, 1.0]);
        let blur = RevealBlurConfig {
            enabled: true,
            passes: 3,
            radius: 1.5,
            downsample: true,
            noise: 0.0,
            noise_mono: true,
            layers: true,
        };
        let reveal = renderer
            .create_desktop_reveal_raw(
                wgpu::TextureFormat::Rgba8Unorm,
                w,
                h,
                1.0,
                w,
                h,
                &wall,
                None,
                &windows,
                None,
                Some(RevealLayerSpec {
                    scene: &bar_scene,
                    mask: &bar_mask,
                    y_offset: 0.0,
                    height: 48.0,
                }),
                None,
                blur,
            )
            .expect("create_desktop_reveal_raw failed");

        let px = |buf: &[u8], x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };
        let frame = RevealFrame {
            fade: 1.0,
            wall: RevealWallFrame {
                focal_px: 400.0,
                z_offset_px: 0.0,
                rot_x: 0.0,
                rot_y: 0.0,
                offset: [0.0, 0.0],
                alpha: 1.0,
                focus_blur: 0.0,
                edge_blur_ramp_px: 30.0,
                edge_dim: 0.0,
            },
            widgets: RevealLayerFrame {
                focal_px: 400.0,
                z_offset_px: 0.0,
                rot_x: 0.0,
                rot_y: 0.0,
                anchor: [160.0, 100.0],
                offset: [0.0, 0.0],
                alpha: 0.0,
                focus_blur_px: 0.0,
                sheen: 0.0,
            },
            windows: vec![RevealWindowFrame {
                layer: RevealLayerFrame {
                    focal_px: 400.0,
                    z_offset_px: 0.0,
                    rot_x: 0.0,
                    rot_y: 0.0,
                    anchor: [160.0, 100.0],
                    offset: [0.0, 0.0],
                    alpha: 1.0,
                    focus_blur_px: 0.0,
                    sheen: 0.0,
                },
                shadow_alpha: 0.0,
                shadow_spread_px: 0.0,
            }],
            visualiser: RevealLayerFrame {
                focal_px: 400.0,
                z_offset_px: 0.0,
                rot_x: 0.0,
                rot_y: 0.0,
                anchor: [160.0, 200.0],
                offset: [0.0, 0.0],
                alpha: 0.0,
                focus_blur_px: 0.0,
                sheen: 0.0,
            },
            bar: RevealLayerFrame {
                focal_px: 400.0,
                z_offset_px: 0.0,
                rot_x: 0.0,
                rot_y: 0.0,
                anchor: [160.0, 0.0],
                offset: [0.0, 0.0],
                alpha: 1.0,
                focus_blur_px: 0.0,
                sheen: 0.0,
            },
            dock: RevealLayerFrame {
                focal_px: 400.0,
                z_offset_px: 0.0,
                rot_x: 0.0,
                rot_y: 0.0,
                anchor: [160.0, 200.0],
                offset: [0.0, 0.0],
                alpha: 0.0,
                focus_blur_px: 0.0,
                sheen: 0.0,
            },
            blur,
            wall_transition_uniforms: None,
        };
        let out = read_reveal_frame(&mut renderer, &reveal, &frame);
        let win_var: i32 = (110..210u32)
            .map(|x| (i32::from(px(&out, x, 100)[0]) - i32::from(px(&out, x + 1, 100)[0])).abs())
            .sum();
        let sharp_var: i32 = (110..210u32)
            .map(|x| (i32::from(px(&out, x, 175)[0]) - i32::from(px(&out, x + 1, 175)[0])).abs())
            .sum();
        assert!(win_var * 3 < sharp_var, "expected live Dual Kawase blur through translucent window RGBA (win={win_var}, sharp={sharp_var})");

        let pill_var: i32 = (100..220u32)
            .map(|x| (i32::from(px(&out, x, 24)[0]) - i32::from(px(&out, x + 1, 24)[0])).abs())
            .sum();
        assert!(
            pill_var * 3 < sharp_var,
            "expected live Dual Kawase blur inside bar pill (pill={pill_var}, sharp={sharp_var})"
        );

        let near_sh: u32 = (110..210u32).map(|x| u32::from(px(&out, x, 148)[0])).sum();
        let mid_sh: u32 = (110..210u32).map(|x| u32::from(px(&out, x, 162)[0])).sum();
        let far_sh: u32 = (110..210u32).map(|x| u32::from(px(&out, x, 195)[0])).sum();
        assert!(near_sh < mid_sh && mid_sh < far_sh, "shadow should fall off smoothly across 14px sigma (near={near_sh}, mid={mid_sh}, far={far_sh})");
    }
}
