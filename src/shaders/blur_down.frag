// Original Glint implementation, licensed under the Apache License 2.0.
// Dual-filter downsample pass: the centre tap plus the four diagonal
// neighbours, weighted 4:1:1:1:1 so the pass both shrinks and blurs.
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

    vec4 acc = fetch(v_coords) * 4.0;
    acc += fetch(v_coords + vec2(-step.x, -step.y));
    acc += fetch(v_coords + vec2( step.x, -step.y));
    acc += fetch(v_coords + vec2(-step.x,  step.y));
    acc += fetch(v_coords + vec2( step.x,  step.y));

    gl_FragColor = acc * 0.125;
}
