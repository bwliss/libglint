//! Vertex definition for hardware-accelerated particle effects.

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ParticleVertex {

    pub position: [f32; 2],

    pub local: [f32; 2],

    pub color: [f32; 4],

    pub shape: f32,

    pub inv_width: f32,

    pub aspect: f32,
}
