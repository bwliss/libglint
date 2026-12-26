//! Blur options for compositor effects.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlurOptions {
    pub passes: u8,
    pub offset: f64,
    pub downsample: bool,

    pub noise: f32,

    pub noise_mono: bool,
}

impl Default for BlurOptions {
    fn default() -> Self {
        Self {
            passes: 0,
            offset: 0.0,
            downsample: true,
            noise: 0.0,
            noise_mono: true,
        }
    }
}

impl BlurOptions {
    pub fn new(passes: u8, offset: f64) -> Self {
        Self {
            passes,
            offset,
            downsample: true,
            noise: 0.0,
            noise_mono: true,
        }
    }
}
