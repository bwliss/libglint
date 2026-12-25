//! Effect parameters shared by the CPU masks and the GPU renderer.

use serde::{Deserialize, Serialize};

/// Per-corner radii, in logical pixels.
///
/// The order matches CSS and the shader uniform: top-left, top-right,
/// bottom-right, bottom-left. Negative values are treated as zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CornerRadius {
    /// Top-left radius.
    pub top_left: f32,
    /// Top-right radius.
    pub top_right: f32,
    /// Bottom-right radius.
    pub bottom_right: f32,
    /// Bottom-left radius.
    pub bottom_left: f32,
}

impl CornerRadius {
    /// No rounding.
    pub const ZERO: Self = Self {
        top_left: 0.0,
        top_right: 0.0,
        bottom_right: 0.0,
        bottom_left: 0.0,
    };

    /// The same radius on every corner.
    #[must_use]
    pub const fn uniform(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }

    /// Maximum radius.
    #[must_use]
    pub fn max(self) -> f32 {
        self.top_left
            .max(self.top_right)
            .max(self.bottom_right)
            .max(self.bottom_left)
    }

    /// Scales every radius.
    #[must_use]
    pub fn scaled(self, factor: f32) -> Self {
        Self {
            top_left: (self.top_left * factor).max(0.0),
            top_right: (self.top_right * factor).max(0.0),
            bottom_right: (self.bottom_right * factor).max(0.0),
            bottom_left: (self.bottom_left * factor).max(0.0),
        }
    }

    /// Clamps negative values and applies the CSS overlap rule:
    /// adjacent radii may not sum to more than the shared side.
    #[must_use]
    pub fn fitted(self, width: f32, height: f32) -> Self {
        let mut r = Self {
            top_left: self.top_left.max(0.0),
            top_right: self.top_right.max(0.0),
            bottom_right: self.bottom_right.max(0.0),
            bottom_left: self.bottom_left.max(0.0),
        };

        if width <= 0.0 || height <= 0.0 {
            return Self::ZERO;
        }

        let mut scale = 1.0_f32;
        for (sum, side) in [
            (r.top_left + r.top_right, width),
            (r.bottom_left + r.bottom_right, width),
            (r.top_left + r.bottom_left, height),
            (r.top_right + r.bottom_right, height),
        ] {
            if sum > side && sum > 0.0 {
                scale = scale.min(side / sum);
            }
        }
        r = r.scaled(scale);

        // No per-corner cap beyond the pairwise CSS rule: a single
        // radius may exceed half the smaller side (e.g. 22px on a
        // 35px-tall bar with a 4px junction radius) as long as every
        // adjacent pair fits its shared side. Capping each corner at
        // half the smaller side made the titlebar raster (which used
        // the pairwise rule) disagree with border/shadow consumers,
        // producing a double outline at the top corners.
        r
    }

    /// Radius for the corner containing `(x, y)` in a `width` by `height`
    /// rectangle. Points exactly on the centre line choose the right/bottom
    /// corner, matching the shader's branch order.
    #[must_use]
    pub fn at(self, x: f32, y: f32, width: f32, height: f32) -> f32 {
        let right = x >= width / 2.0;
        let bottom = y >= height / 2.0;
        match (right, bottom) {
            (false, false) => self.top_left,
            (true, false) => self.top_right,
            (false, true) => self.bottom_left,
            (true, true) => self.bottom_right,
        }
    }
}

/// A surface's rounded geometry and border.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurfaceStyle {
    /// Corner radii before fitting.
    pub radius: CornerRadius,
    /// Border width in pixels. Zero disables the border.
    pub border_width: f32,
}

impl Default for SurfaceStyle {
    fn default() -> Self {
        Self {
            radius: CornerRadius::ZERO,
            border_width: 0.0,
        }
    }
}

impl SurfaceStyle {
    /// Fits the radii to a surface of the given size.
    #[must_use]
    pub fn fitted(self, width: f32, height: f32) -> Self {
        Self {
            radius: self.radius.fitted(width, height),
            border_width: self.border_width.max(0.0).min(width.min(height) / 2.0),
        }
    }

    /// The inner radii after subtracting the border width.
    #[must_use]
    pub fn inner_radius(self, width: f32, height: f32) -> CornerRadius {
        let fitted = self.fitted(width, height);
        let inset = fitted.border_width;
        CornerRadius {
            top_left: (fitted.radius.top_left - inset).max(0.0),
            top_right: (fitted.radius.top_right - inset).max(0.0),
            bottom_right: (fitted.radius.bottom_right - inset).max(0.0),
            bottom_left: (fitted.radius.bottom_left - inset).max(0.0),
        }
    }
}

/// Drop-shadow parameters.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShadowStyle {
    /// Gaussian sigma in logical pixels.
    pub sigma: f32,
    /// Horizontal offset.
    pub offset_x: f32,
    /// Vertical offset.
    pub offset_y: f32,
    /// Straight (non-premultiplied) RGBA, 0..=1.
    pub color: [f32; 4],
}

impl Default for ShadowStyle {
    fn default() -> Self {
        Self {
            sigma: 8.0,
            offset_x: 0.0,
            offset_y: 0.0,
            color: [0.0, 0.0, 0.0, 0.15],
        }
    }
}

/// Radius of one box pass in the three-box Gaussian approximation
/// (`mask::gaussian_blur`). Three passes of width `2r+1` approximate a
/// Gaussian, with total support `3r`.
///
/// `r = ceil(sqrt(4*sigma^2 + 1) / 2)`, so `r >= sigma`: the support is
/// `3r`, which exceeds `3*sigma` (by up to 3, relatively more at small
/// sigma, e.g. sigma=1 gives r=2 and support 6). Padding must be sized
/// from the support, not from `3*sigma`.
pub(crate) fn shadow_box_radius(sigma: f32) -> i32 {
    if !sigma.is_finite() || sigma <= 0.0 {
        return 0;
    }
    let r = ((4.0 * sigma * sigma + 1.0).sqrt() / 2.0).ceil();
    if r < 1.0 {
        1
    } else if r >= i32::MAX as f32 {
        i32::MAX
    } else {
        r as i32
    }
}

impl ShadowStyle {
    /// Total support (radius) of the three-pass box blur: non-zero blurred
    /// alpha can reach this many pixels beyond the source rectangle.
    #[must_use]
    pub(crate) fn blur_support(self) -> i32 {
        shadow_box_radius(self.sigma).saturating_mul(3)
    }

    /// Shadow offset rounded to whole pixels, as placed by the CPU mask.
    #[must_use]
    pub(crate) fn rounded_offset(self) -> (i32, i32) {
        // `as i32` saturates for huge finite values and maps NaN to 0.
        (self.offset_x.round() as i32, self.offset_y.round() as i32)
    }

    /// Padding needed around a surface for the full shadow.
    ///
    /// This is a single symmetric pad, safe for a canvas inset by this
    /// amount on every side: blur support plus a 2px anti-aliasing margin
    /// plus the larger offset magnitude. With a symmetric inset `p`, the
    /// shadow rectangle (shifted by the offset) is at least
    /// `blur_support + 2` from every canvas edge, so blurred alpha has
    /// decayed to exactly zero before the edge. The CPU mask may use
    /// smaller per-side insets (see `ShadowMask::rounded_rect`).
    #[must_use]
    pub fn padding(self) -> i32 {
        let ceil_abs = |v: f32| -> i64 {
            if !v.is_finite() {
                0
            } else {
                v.abs().ceil() as i64
            }
        };
        let offset = ceil_abs(self.offset_x).max(ceil_abs(self.offset_y));
        let pad = i64::from(self.blur_support()) + 2 + offset;
        pad.min(i64::from(i32::MAX)) as i32
    }
}

/// Background blur parameters.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlurStyle {
    /// Number of down/up passes.
    pub passes: u8,
    /// Blur radius in logical pixels.
    pub radius: f32,
    /// Noise amount, 0..=1.
    pub noise: f32,
    /// Brightness multiplier.
    pub brightness: f32,
    /// Contrast multiplier.
    pub contrast: f32,
    /// Saturation multiplier.
    pub saturation: f32,
}

impl Default for BlurStyle {
    fn default() -> Self {
        Self {
            passes: 3,
            radius: 5.0,
            noise: 0.0,
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
        }
    }
}

/// A border's paint.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BorderStyle {
    /// Border colour, straight RGBA 0..=1.
    pub color: [f32; 4],
    /// Width in pixels.
    pub width: f32,
}

impl Default for BorderStyle {
    fn default() -> Self {
        Self {
            color: [1.0, 1.0, 1.0, 1.0],
            width: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitted_handles_negative_and_zero() {
        let r = CornerRadius {
            top_left: -4.0,
            top_right: 10.0,
            bottom_right: 10.0,
            bottom_left: 10.0,
        }
        .fitted(100.0, 100.0);
        assert_eq!(r.top_left, 0.0);
        assert_eq!(r.top_right, 10.0);
    }

    #[test]
    fn fitted_applies_css_overlap_rule() {
        let r = CornerRadius::uniform(80.0).fitted(100.0, 100.0);
        // Opposite corners share each side, so the pair must fit in 100px.
        assert!((r.top_left + r.top_right - 100.0).abs() < 0.01);
        assert!((r.top_left - 50.0).abs() < 0.01);
    }

    #[test]
    fn fitted_clamps_single_large_radius() {
        let r = CornerRadius::uniform(200.0).fitted(40.0, 20.0);
        assert_eq!(r.top_left, 10.0);
        assert_eq!(r.bottom_right, 10.0);
    }

    #[test]
    fn corner_selection_uses_quadrants() {
        let r = CornerRadius {
            top_left: 1.0,
            top_right: 2.0,
            bottom_right: 3.0,
            bottom_left: 4.0,
        };
        assert_eq!(r.at(1.0, 1.0, 100.0, 100.0), 1.0);
        assert_eq!(r.at(99.0, 1.0, 100.0, 100.0), 2.0);
        assert_eq!(r.at(99.0, 99.0, 100.0, 100.0), 3.0);
        assert_eq!(r.at(1.0, 99.0, 100.0, 100.0), 4.0);
    }

    #[test]
    fn shadow_padding_covers_actual_blur_support() {
        // sigma=1: box radius is 2 (not 1), so support is 6, not 3.
        let style = ShadowStyle {
            sigma: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            color: [0.0; 4],
        };
        assert_eq!(style.blur_support(), 6);
        assert_eq!(style.padding(), 8);
        // sigma=24: box radius 25, support 75; offset magnitude included.
        let style = ShadowStyle {
            sigma: 24.0,
            offset_x: 0.0,
            offset_y: 6.0,
            color: [0.0; 4],
        };
        assert_eq!(style.blur_support(), 75);
        assert_eq!(style.padding(), 75 + 2 + 6);
        let style = ShadowStyle {
            sigma: 4.0,
            offset_x: -3.0,
            offset_y: 5.0,
            color: [0.0; 4],
        };
        assert_eq!(style.padding(), 15 + 2 + 5);
        let style = ShadowStyle {
            sigma: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
            color: [0.0; 4],
        };
        assert_eq!(style.padding(), 2);
    }

    #[test]
    fn inner_radius_never_negative() {
        let style = SurfaceStyle {
            radius: CornerRadius::uniform(4.0),
            border_width: 10.0,
        };
        let inner = style.inner_radius(100.0, 100.0);
        assert_eq!(inner, CornerRadius::ZERO);
    }
}
