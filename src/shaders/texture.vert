// Original Glint implementation, licensed under the Apache License 2.0.
// Quad vertex shader: each vertex carries its translation and scale
// packed in `vert_position`, so one draw can place the unit quad first
// and then transform it into clip and texture space.
#version 100

uniform mat3 matrix;
uniform mat3 tex_matrix;

attribute vec2 vert;
attribute vec4 vert_position;

varying vec2 glint_v_coords;

void main() {
    vec2 placed = vert * vert_position.zw + vert_position.xy;
    vec3 position = vec3(placed, 1.0);
    glint_v_coords = (tex_matrix * position).xy;
    gl_Position = vec4(matrix * position, 1.0);
}
