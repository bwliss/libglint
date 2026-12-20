// Original Glint implementation, licensed under the Apache License 2.0.
// Soft shadow of a rounded rectangle. The blurred coverage across a
// straight edge is the Gaussian integral in the signed distance to
// the rounded rect (see rounding_alpha.frag, included by the caller);
// the error function uses the well-known tanh-free exp approximation
// published by Vedder (2005). Corners therefore fall off isotropically
// with distance, and each corner uses its own radius instead of one
// shared value.
precision highp float;

#if defined(DEBUG_FLAGS)
uniform float glint_tint;
#endif

uniform float glint_alpha;
uniform float glint_scale;
uniform vec2 glint_size;
varying vec2 glint_v_coords;

uniform vec4 shadow_color;
uniform float sigma;

uniform mat3 input_to_geo;
uniform vec2 geo_size;
uniform vec4 corner_radius;

uniform mat3 window_input_to_geo;
uniform vec2 window_geo_size;
uniform vec4 window_corner_radius;

float glint_rounded_distance(vec2 point, vec2 size, vec4 corner_radius);
float glint_rounding_alpha(vec2 point, vec2 size, vec4 corner_radius);

float glint_erf(float x) {
    float x2 = x * x;
    float a = 0.147;
    float arg = x2 * (1.2732395447351628 + a * x2) / (1.0 + a * x2);
    return sign(x) * sqrt(max(0.0, 1.0 - exp(-arg)));
}

float glint_shadow_coverage(vec2 point, vec2 size, vec4 radii, float blur) {
    if (blur < 0.1) {
        return glint_rounding_alpha(point, size, radii);
    }
    float dist = glint_rounded_distance(point, size, radii);
    return clamp(0.5 * (1.0 - glint_erf(dist / (blur * 1.4142135623730951))), 0.0, 1.0);
}

void main() {
    vec3 geo = input_to_geo * vec3(glint_v_coords, 1.0);
    vec4 color = shadow_color * glint_shadow_coverage(geo.xy, geo_size, corner_radius, sigma);

    // The window body itself occludes the shadow behind it.
    vec3 window_geo = window_input_to_geo * vec3(glint_v_coords, 1.0);
    float window_cov = glint_rounding_alpha(window_geo.xy, window_geo_size, window_corner_radius);
    color *= 1.0 - window_cov;

    color *= glint_alpha;

#if defined(DEBUG_FLAGS)
    if (glint_tint == 1.0) {
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
    }
#endif

    gl_FragColor = color;
}
