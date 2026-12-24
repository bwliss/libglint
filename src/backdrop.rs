// SPDX-License-Identifier: Apache-2.0
//! Content-aware dimming for wallpapers and backdrops.
//!
//! Bright or vivid images wash out overlaid text and controls at a flat
//! dim, while dark images lose their art if dimmed too heavily. These
//! helpers sample a bounded set of pixels from an [`IconAsset`] and derive
//! a scrim alpha that scales with perceived luminance and chroma.

use crate::icons::IconAsset;
use crate::render::{rgb, Rgba};

/// Perceptual brightness and chroma spread sampled from an image.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ImageTone {
    /// Bright-pass luminance in `0..=1`: the 85th percentile of
    /// linear-light Rec. 709 luminance over the sampled pixels. A
    /// percentile (not the mean) is what legibility cares about — a
    /// mostly-dark cover with a bright centre still washes out overlaid
    /// text, and the mean would call it dark. Linear-light (sRGB EOTF
    /// applied first) keeps mid-tones honest: sRGB 0.5 grey is ~0.21,
    /// not 0.5.
    pub luminance: f32,
    /// Mean chroma spread (`max(r,g,b) - min(r,g,b)`, sRGB) in `0..=1`.
    pub chroma: f32,
}

/// sRGB electro-optical transfer: encoded channel to linear light.
fn linearize(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

impl ImageTone {
    /// Samples `asset`'s premultiplied pixels on a bounded stride (at most
    /// ~4096 samples), un-premultiplying each sample first. Transparent
    /// pixels are ignored; an empty/fully transparent asset returns a
    /// neutral mid-tone (linear luminance `0.18` ≈ sRGB mid-grey, `0.0`).
    pub fn from_asset(asset: &IconAsset) -> Self {
        const NEUTRAL: ImageTone = ImageTone {
            luminance: 0.18,
            chroma: 0.0,
        };
        let total = (asset.width as usize).saturating_mul(asset.height as usize);
        if total == 0 || asset.pixels.len() < 4 {
            return NEUTRAL;
        }
        let stride = (total / 4096).max(1);
        let mut lumas: Vec<f32> = Vec::new();
        let (mut chroma, mut n) = (0.0f32, 0u32);
        let mut px = 0usize;
        while px < total {
            let i = px * 4;
            if i + 3 < asset.pixels.len() {
                let a = f32::from(asset.pixels[i + 3]);
                if a > 0.0 {
                    let un = |c: u8| (f32::from(c) * 255.0 / a).min(255.0) / 255.0;
                    let (r, g, b) = (
                        un(asset.pixels[i]),
                        un(asset.pixels[i + 1]),
                        un(asset.pixels[i + 2]),
                    );
                    let (lr, lg, lb) = (linearize(r), linearize(g), linearize(b));
                    lumas.push(0.2126 * lr + 0.7152 * lg + 0.0722 * lb);
                    chroma += r.max(g).max(b) - r.min(g).min(b);
                    n += 1;
                }
            }
            px += stride;
        }
        if n == 0 || lumas.is_empty() {
            NEUTRAL
        } else {
            lumas.sort_by(f32::total_cmp);
            let p85 = ((lumas.len() as f32 * 0.85) as usize).min(lumas.len() - 1);
            Self {
                luminance: lumas[p85].clamp(0.0, 1.0),
                chroma: chroma / n as f32,
            }
        }
    }

    /// Content-aware scrim alpha in `0.62..=0.90`: bright/vivid images
    /// get pushed further toward the surface colour, while dark images
    /// keep the flat baseline so their art still reads.
    pub fn dim_alpha(self) -> f32 {
        content_dim_alpha(self.luminance, self.chroma)
    }

    /// Content-aware scrim colour for `surface`, with [`Self::dim_alpha`].
    pub fn dim_color(self, surface: [u8; 3]) -> Rgba {
        rgb(surface, self.dim_alpha())
    }
}

/// Content-aware dim alpha from bright-pass linear luminance and chroma.
///
/// The original curve (0.62 baseline → 0.90 cap): the layer-order fix
/// made the dim actually land, and the briefly-raised 0.70–0.95 curve
/// crushed colourful covers to near-black under the additional panel
/// glass. Thresholds are mapped to linear-light luminance (0.07 ≈ the
/// old sRGB 0.30 knee, 0.70 ≈ sRGB 0.85) to match
/// [`ImageTone::luminance`]'s percentile measure.
pub fn content_dim_alpha(luminance: f32, chroma: f32) -> f32 {
    let luminance = if luminance.is_finite() {
        luminance
    } else {
        0.18
    };
    let chroma = if chroma.is_finite() { chroma } else { 0.0 };
    let bright = ((luminance - 0.07) / 0.63).clamp(0.0, 1.0);
    let vivid = ((chroma - 0.25) / 0.50).clamp(0.0, 1.0);
    (0.62 + 0.28 * bright + 0.08 * vivid).min(0.90)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(width: u32, height: u32, pixels: Vec<u8>) -> IconAsset {
        IconAsset::from_premultiplied_rgba(width, height, pixels).unwrap()
    }

    #[test]
    fn dim_alpha_grows_with_brightness_and_vividness() {
        let dark = content_dim_alpha(0.1, 0.05);
        let mid = content_dim_alpha(0.45, 0.3);
        let bright = content_dim_alpha(0.9, 0.1);
        let vivid = content_dim_alpha(0.5, 0.9);
        assert!(dark < mid && mid < bright, "{dark} {mid} {bright}");
        assert!(vivid > content_dim_alpha(0.5, 0.1));
        assert!(bright <= 0.90 && dark >= 0.60);
        assert!(content_dim_alpha(f32::NAN, f32::NAN).is_finite());
    }

    #[test]
    fn image_tone_reads_premultiplied_pixels_and_ignores_transparency() {
        // One opaque white pixel + one half-alpha premultiplied red pixel
        // (un-premultiplies back to pure red) + one transparent pixel.
        let art = asset(3, 1, vec![255, 255, 255, 255, 128, 0, 0, 128, 0, 0, 0, 0]);
        let tone = ImageTone::from_asset(&art);
        // Bright-pass (p85) of [white=1.0, linear red=0.2126] is white.
        assert!(
            (tone.luminance - 1.0).abs() < 0.02,
            "lum {}",
            tone.luminance
        );
        assert!((tone.chroma - 0.5).abs() < 0.02, "chroma {}", tone.chroma);
        let color = tone.dim_color([10, 20, 30]);
        assert_eq!(
            [color[0], color[1], color[2]],
            [10.0 / 255.0, 20.0 / 255.0, 30.0 / 255.0]
        );
        assert!((color[3] - tone.dim_alpha()).abs() < 1e-6);

        let empty = asset(1, 1, vec![0, 0, 0, 0]);
        let neutral = ImageTone::from_asset(&empty);
        assert_eq!(neutral.luminance, 0.18);
        assert_eq!(neutral.chroma, 0.0);

        // Bright-pass, not mean: a mostly-dark cover whose brightest
        // quarter is white still measures bright (that quarter is where
        // overlaid text fights the art).
        let mut px = Vec::new();
        for i in 0..16 {
            px.extend_from_slice(if i >= 12 {
                &[255, 255, 255, 255]
            } else {
                &[0, 0, 0, 255]
            });
        }
        let dark_with_bright = asset(16, 1, px);
        let tone = ImageTone::from_asset(&dark_with_bright);
        assert!(tone.luminance > 0.9, "p85 lum {}", tone.luminance);
        assert!(tone.dim_alpha() >= 0.88, "dim {}", tone.dim_alpha());
    }
}
