// Original Glint implementation, licensed under the Apache License 2.0.
// Gradient border ring: a two-colour gradient (in sRGB, linear sRGB,
// Oklab or Oklch, per CSS Color 4 interpolation rules) clipped to the
// ring between an outer and an inner rounded rect. Colour conversion
// matrices are the published Oklab definitions (Ottosson); everything
// else is written for Glint in the interface the historical shader
// exposed, with uniforms renamed niri_* -> glint_*.
precision highp float;

#if defined(DEBUG_FLAGS)
uniform float glint_tint;
#endif

uniform float glint_alpha;
uniform float glint_scale;
uniform vec2 glint_size;
varying vec2 glint_v_coords;

uniform float colorspace;
uniform float hue_interpolation;
uniform vec4 color_from;
uniform vec4 color_to;
uniform vec2 grad_offset;
uniform float grad_width;
uniform vec2 grad_vec;

uniform mat3 input_to_geo;
uniform vec2 geo_size;
uniform vec4 outer_radius;
uniform float border_width;

float glint_rounding_alpha(vec2 point, vec2 size, vec4 corner_radius);

// Alpha handling. In polar (LCh) space only lightness/chroma are
// premultiplied; the hue angle must never be scaled by alpha.
vec4 scale_alpha(vec4 c, bool polar, float factor) {
    if (polar) {
        c.xy *= factor;
    } else {
        c.rgb *= factor;
    }
    return c;
}

vec4 premultiply(vec4 c, bool polar) {
    return scale_alpha(c, polar, c.a);
}

vec4 unpremultiply(vec4 c, bool polar) {
    if (c.a == 0.0) {
        return c;
    }
    return scale_alpha(c, polar, 1.0 / c.a);
}

vec3 to_linear(vec3 encoded) {
    return pow(encoded, vec3(2.2));
}

vec3 to_encoded(vec3 linear) {
    return pow(max(linear, vec3(0.0)), vec3(1.0 / 2.2));
}

// Published Oklab matrices, applied row by row.
vec3 linear_to_oklab(vec3 rgb) {
    vec3 lms = vec3(
        dot(rgb, vec3(0.4122214708, 0.5363325363, 0.0514459929)),
        dot(rgb, vec3(0.2119034982, 0.6806995451, 0.1073969566)),
        dot(rgb, vec3(0.0883024619, 0.2817188376, 0.6299787005)));
    lms = pow(lms, vec3(1.0 / 3.0));
    return vec3(
        dot(lms, vec3(0.2104542553, 0.7936177850, -0.0040720468)),
        dot(lms, vec3(1.9779984951, -2.4285922050, 0.4505937099)),
        dot(lms, vec3(0.0259040371, 0.7827717662, -0.8086757660)));
}

vec3 oklab_to_linear(vec3 lab) {
    vec3 lms = vec3(
        dot(lab, vec3(1.0, 0.3963377774, 0.2158037573)),
        dot(lab, vec3(1.0, -0.1055613458, -0.0638541728)),
        dot(lab, vec3(1.0, -0.0894841775, -1.2914855480)));
    lms = lms * lms * lms;
    return vec3(
        dot(lms, vec3(4.0767416621, -3.3077115913, 0.2309699292)),
        dot(lms, vec3(-1.2684380046, 2.6097574011, -0.3413193965)),
        dot(lms, vec3(-0.0041960863, -0.7034186147, 1.7076147010)));
}

vec3 oklab_to_oklch(vec3 lab) {
    float chroma = length(lab.yz);
    float hue = mod(degrees(atan(lab.z, lab.y)), 360.0);
    return vec3(lab.x, chroma, hue);
}

vec3 oklch_to_oklab(vec3 lch) {
    float rad = radians(lch.z);
    return vec3(lch.x, lch.y * cos(rad), lch.y * sin(rad));
}

// Signed hue travel from `from_h` to `to_h` under the CSS hue
// interpolation method selected by `hue_interpolation`
// (0 shorter, 1 longer, 2 increasing, 3 decreasing).
float hue_travel(float from_h, float to_h, float method) {
    float direct = to_h - from_h;
    float wrapped = direct > 0.0 ? direct - 360.0 : direct + 360.0;
    if (method < 0.5) {
        return abs(wrapped) < abs(direct) ? wrapped : direct;
    }
    if (method < 1.5) {
        return abs(wrapped) >= abs(direct) ? wrapped : direct;
    }
    if (method < 2.5) {
        return direct < 0.0 ? wrapped : direct;
    }
    return direct > 0.0 ? wrapped : direct;
}

// Interpolate two colours at `ratio`, in the space given by
// `colorspace` (0 srgb, 1 srgb-linear, 2 oklab, 3 oklch).
// The result is premultiplied, matching the historical output.
vec4 mix_gradient_colors(vec4 start, vec4 end, float ratio) {
    if (colorspace < 0.5) {
        return mix(premultiply(start, false), premultiply(end, false), ratio);
    }

    vec3 a = to_linear(start.rgb);
    vec3 b = to_linear(end.rgb);
    bool polar = colorspace > 2.5;

    if (!polar && colorspace > 1.5) {
        a = linear_to_oklab(a);
        b = linear_to_oklab(b);
    } else if (polar) {
        a = oklab_to_oklch(linear_to_oklab(a));
        b = oklab_to_oklch(linear_to_oklab(b));
    }

    vec4 mixed = unpremultiply(
        mix(premultiply(vec4(a, start.a), polar),
            premultiply(vec4(b, end.a), polar),
            ratio),
        polar);

    if (polar) {
        mixed.z = a.z + hue_travel(a.z, b.z, hue_interpolation) * ratio;
        mixed = vec4(oklab_to_linear(oklch_to_oklab(mixed.xyz)), mixed.w);
    } else if (colorspace > 1.5) {
        mixed = vec4(oklab_to_linear(mixed.xyz), mixed.w);
    }

    vec3 encoded = polar
        ? to_encoded(clamp(mixed.rgb, 0.0, 1.0))
        : to_encoded(mixed.rgb);

    return premultiply(vec4(encoded, mixed.a), false);
}

float gradient_position(vec2 point) {
    vec2 q = point + grad_offset;
    bool x_negative = grad_vec.x < 0.0;
    bool y_negative = grad_vec.y < 0.0;
    if (x_negative != y_negative) {
        q.x -= grad_width;
    }
    float t = dot(q, grad_vec) / dot(grad_vec, grad_vec);
    if (y_negative) {
        t += 1.0;
    }
    return clamp(t, 0.0, 1.0);
}

void main() {
    vec3 geo = input_to_geo * vec3(glint_v_coords, 1.0);
    vec4 color = mix_gradient_colors(color_from, color_to, gradient_position(geo.xy));

    float coverage = glint_rounding_alpha(geo.xy, geo_size, outer_radius);
    if (border_width > 0.0) {
        vec2 inner_size = geo_size - vec2(border_width * 2.0);
        vec4 inner_radii = max(outer_radius - vec4(border_width), vec4(0.0));
        float inner = glint_rounding_alpha(geo.xy - vec2(border_width), inner_size, inner_radii);
        coverage *= 1.0 - inner;
    }
    color *= coverage;
    color *= glint_alpha;

#if defined(DEBUG_FLAGS)
    if (glint_tint == 1.0) {
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
    }
#endif

    gl_FragColor = color;
}
