// Original Glint implementation, licensed under the Apache License 2.0.
// Rounded-rectangle coverage from a signed distance, mirroring the CPU
// reference in src/sdf.rs: the radius in effect is the one belonging to
// the quadrant that contains the sample, the distance is measured to
// that corner's arc (or to the nearest straight edge inside), and the
// distance is mapped through an fwidth-sized smoothstep (see below).
// `glint_scale` (physical px per logical px) must be declared by the
// includer, as in the historical interface this replaces.
float glint_rounded_distance(vec2 point, vec2 size, vec4 corner_radius)
{
    vec2 half_size = size * 0.5;
    vec2 rel = point - half_size;

    float radius = rel.x < 0.0
        ? (rel.y < 0.0 ? corner_radius.x : corner_radius.w)
        : (rel.y < 0.0 ? corner_radius.y : corner_radius.z);
    radius = clamp(radius, 0.0, min(half_size.x, half_size.y));

    vec2 q = abs(rel) - (half_size - vec2(radius));
    float outside = length(max(q, vec2(0.0)));
    float inside = min(max(q.x, q.y), 0.0);
    return outside + inside - radius;
}

float glint_rounding_alpha(vec2 point, vec2 size, vec4 corner_radius)
{
    // Coverage from the pixel footprint of the distance field
    // (fwidth), not a fixed 1px band: on diagonal/curved edges one
    // pixel spans up to ~1.4x the distance range of an axis-aligned
    // edge, and a fixed band under-covers exactly there, which reads
    // as stair-stepping on rounded corners. The 1.5x widening spreads
    // the ramp over ~1.5-2 physical pixels (no MSAA on this path),
    // matching the fwidth smoothsteps in the WGSL shape shaders.
    float dist = glint_rounded_distance(point, size, corner_radius) * glint_scale;
    float aa = max(fwidth(dist), 1.0) * 0.75;
    float t = clamp(0.5 - dist / (2.0 * aa), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}
