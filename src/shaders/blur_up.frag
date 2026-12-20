// Original Glint implementation, licensed under the Apache License 2.0.
// Dual-filter upsample pass matching blur_down.frag: edge-centre taps
// at twice the step, diagonal taps at the step with double weight.
#version 100

precision highp float;

varying vec2 v_coords;

uniform sampler2D tex;
uniform vec2 half_pixel;
uniform float offset;

vec4 fetch(vec2 uv) {
    return texture2D(tex, uv);
}

void main() {
    vec2 step = half_pixel * offset;

    vec4 acc = vec4(0.0);
    acc += fetch(v_coords + vec2(-step.x * 2.0, 0.0));
    acc += fetch(v_coords + vec2( step.x * 2.0, 0.0));
    acc += fetch(v_coords + vec2(0.0, -step.y * 2.0));
    acc += fetch(v_coords + vec2(0.0,  step.y * 2.0));

    acc += fetch(v_coords + vec2(-step.x, -step.y)) * 2.0;
    acc += fetch(v_coords + vec2( step.x, -step.y)) * 2.0;
    acc += fetch(v_coords + vec2(-step.x,  step.y)) * 2.0;
    acc += fetch(v_coords + vec2( step.x,  step.y)) * 2.0;

    gl_FragColor = acc / 12.0;
}
