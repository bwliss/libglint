#version 450
layout(push_constant) uniform BlurPushConstants { mat4 matrix; vec4 params; vec4 noise; } pc;
layout(binding=0) uniform sampler2D tex;
layout(location=0) in vec2 tap_center;
layout(location=1) in vec4 tap_lower;
layout(location=2) in vec4 tap_upper;
layout(location=3) in vec4 tap_horizontal;
layout(location=4) in vec4 tap_vertical;
layout(location=0) out vec4 out_color;
void main() {
    if (pc.params.z == 0.0) {
        // Center mass1/2, diagonal masses1/8 each. This is a probability
        // measure, independent of the source's alpha or color representation.
        vec4 diagonals = texture(tex,tap_lower.xy) + texture(tex,tap_lower.zw);
        diagonals += texture(tex,tap_upper.xy) + texture(tex,tap_upper.zw);
        out_color = texture(tex,tap_center)*0.5 + diagonals*0.125;
    } else {
        // Axis masses1/12, diagonal masses1/6. Preserve all RGBA channels.
        vec4 axes = texture(tex,tap_horizontal.xy) + texture(tex,tap_horizontal.zw);
        axes += texture(tex,tap_vertical.xy) + texture(tex,tap_vertical.zw);
        vec4 diagonals = texture(tex,tap_upper.xy) + texture(tex,tap_upper.zw);
        diagonals += texture(tex,tap_lower.xy) + texture(tex,tap_lower.zw);
        out_color = axes*(1.0/12.0) + diagonals*(1.0/6.0);
    }
    if (pc.noise.x > 0.0) {
        vec2 cell = floor(gl_FragCoord.xy);
        vec3 p3 = fract(vec3(cell.xyx + pc.noise.z) * 0.1031);
        p3 += dot(p3, p3.yzx + 33.33);
        float n0 = fract((p3.x + p3.y) * p3.z);
        vec3 nvec;
        if (pc.noise.y > 0.5) {
            nvec = vec3(n0);
        } else {
            vec3 q3 = fract(vec3(cell.xyx + pc.noise.z + 19.19) * 0.1031);
            q3 += dot(q3, q3.yzx + 33.33);
            float n1 = fract((q3.x + q3.y) * q3.z);
            vec3 r3 = fract(vec3(cell.xyx + pc.noise.z + 47.47) * 0.1031);
            r3 += dot(r3, r3.yzx + 33.33);
            float n2 = fract((r3.x + r3.y) * r3.z);
            nvec = vec3(n0, n1, n2);
        }
        out_color.rgb += (nvec - 0.5) * pc.noise.x * out_color.a;
    }
}
