//! CPU coverage masks.

use thiserror::Error;

use crate::sdf::{rounded_rect_coverage, rounded_rect_sdf};
use crate::style::{shadow_box_radius, CornerRadius, ShadowStyle};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum MaskError {

    #[error("mask dimensions must be non-zero (got {width}x{height})")]
    Empty {

        width: u32,

        height: u32,
    },

    #[error("mask dimensions {width}x{height} are too large")]
    TooLarge {

        width: u32,

        height: u32,
    },
}

fn checked_len(width: u32, height: u32) -> Result<usize, MaskError> {
    if width == 0 || height == 0 {
        return Err(MaskError::Empty { width, height });
    }
    let len = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(MaskError::TooLarge { width, height })?;
    Ok(len)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mask {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Mask {

    pub fn empty(width: u32, height: u32) -> Result<Self, MaskError> {
        let len = checked_len(width, height)?;
        Ok(Self {
            width,
            height,
            data: vec![0; len],
        })
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    #[must_use]
    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    #[must_use]
    pub fn get(&self, x: u32, y: u32) -> u8 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        self.data[(y * self.width + x) as usize]
    }

    pub fn rounded_rect(
        width: u32,
        height: u32,
        radius: CornerRadius,
        scale: f32,
    ) -> Result<Self, MaskError> {
        let mut mask = Self::empty(width, height)?;
        let _ = scale;
        for y in 0..height {
            for x in 0..width {
                let centre_sdf = rounded_rect_sdf(
                    x as f32 + 0.5,
                    y as f32 + 0.5,
                    width as f32,
                    height as f32,
                    radius,
                );
                let coverage = if centre_sdf <= -0.6 {
                    1.0
                } else if centre_sdf >= 0.6 {
                    0.0
                } else {
                    let mut inside = 0u32;
                    for j in 0..4 {
                        for i in 0..4 {
                            let sx = x as f32 + (i as f32 + 0.5) / 4.0;
                            let sy = y as f32 + (j as f32 + 0.5) / 4.0;
                            if rounded_rect_sdf(sx, sy, width as f32, height as f32, radius) < 0.0 {
                                inside += 1;
                            }
                        }
                    }
                    inside as f32 / 16.0
                };
                mask.data[(y * width + x) as usize] =
                    (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        Ok(mask)
    }

    pub fn border(
        width: u32,
        height: u32,
        radius: CornerRadius,
        border_width: f32,
        scale: f32,
    ) -> Result<Self, MaskError> {
        let mut mask = Self::empty(width, height)?;
        let _ = scale;
        if border_width <= 0.0 || width == 0 || height == 0 {
            return Ok(mask);
        }
        let inner_width = width as f32 - border_width * 2.0;
        let inner_height = height as f32 - border_width * 2.0;
        let inner_radius = CornerRadius {
            top_left: (radius.top_left - border_width).max(0.0),
            top_right: (radius.top_right - border_width).max(0.0),
            bottom_right: (radius.bottom_right - border_width).max(0.0),
            bottom_left: (radius.bottom_left - border_width).max(0.0),
        };

        let soft = |distance: f32| {
            let t = (0.5 - distance / 1.5).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };

        let covered_at = |x: u32, y: u32| -> f32 {
            let mut covered = 0.0f32;
            for j in 0..4 {
                for i in 0..4 {
                    let sx = x as f32 + (i as f32 + 0.5) / 4.0;
                    let sy = y as f32 + (j as f32 + 0.5) / 4.0;
                    let outer = soft(rounded_rect_sdf(
                        sx,
                        sy,
                        width as f32,
                        height as f32,
                        radius,
                    ));
                    let inner = if inner_width > 0.0 && inner_height > 0.0 {
                        soft(rounded_rect_sdf(
                            sx - border_width,
                            sy - border_width,
                            inner_width,
                            inner_height,
                            inner_radius,
                        ))
                    } else {
                        0.0
                    };
                    covered += (outer - inner).clamp(0.0, 1.0);
                }
            }
            covered / 16.0
        };
        for y in 0..height {
            for x in 0..width {
                let cx = x as f32 + 0.5;
                let cy = y as f32 + 0.5;
                let outer_centre = rounded_rect_sdf(cx, cy, width as f32, height as f32, radius);
                let coverage = if outer_centre >= 1.3 {
                    0.0
                } else if outer_centre <= -1.3
                    && inner_width > 0.0
                    && inner_height > 0.0
                    && rounded_rect_sdf(
                        cx - border_width,
                        cy - border_width,
                        inner_width,
                        inner_height,
                        inner_radius,
                    ) <= -1.3
                {
                    0.0
                } else {
                    covered_at(x, y)
                };
                mask.data[(y * width + x) as usize] =
                    (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        Ok(mask)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShadowMask {
    mask: Mask,
    offset_x: i32,
    offset_y: i32,
}

impl ShadowMask {

    pub fn rounded_rect(
        width: u32,
        height: u32,
        radius: CornerRadius,
        style: ShadowStyle,
    ) -> Result<Self, MaskError> {

        let radius = radius.fitted(width as f32, height as f32);
        let need = i64::from(style.blur_support()) + 2;
        let (ox, oy) = style.rounded_offset();
        let (ox, oy) = (i64::from(ox), i64::from(oy));
        let inset_left = need + (-ox).max(0);
        let inset_right = need + ox.max(0);
        let inset_top = need + (-oy).max(0);
        let inset_bottom = need + oy.max(0);
        let mask_width_i = inset_left + i64::from(width) + inset_right;
        let mask_height_i = inset_top + i64::from(height) + inset_bottom;
        let to_u32 = |v: i64| u32::try_from(v).unwrap_or(u32::MAX);
        let (mask_width, mask_height) = (to_u32(mask_width_i), to_u32(mask_height_i));
        if mask_width_i > i64::from(u32::MAX) || mask_height_i > i64::from(u32::MAX) {
            return Err(MaskError::TooLarge {
                width: mask_width,
                height: mask_height,
            });
        }
        let origin_x = inset_left + ox;
        let origin_y = inset_top + oy;

        let mut alpha = vec![0.0_f32; checked_len(mask_width, mask_height)?];
        for y in 0..height {
            for x in 0..width {
                let coverage = rounded_rect_coverage(
                    x as f32 + 0.5,
                    y as f32 + 0.5,
                    width as f32,
                    height as f32,
                    radius,
                    1.0,
                );
                if coverage <= 0.0 {
                    continue;
                }
                let px = i64::from(x) + origin_x;
                let py = i64::from(y) + origin_y;
                if px < 0 || py < 0 || px >= i64::from(mask_width) || py >= i64::from(mask_height) {
                    continue;
                }
                alpha[(py as u32 * mask_width + px as u32) as usize] += coverage;
            }
        }

        if style.sigma > 0.0 {
            alpha = blur_shadow_alpha(
                &alpha,
                mask_width,
                mask_height,
                origin_x,
                origin_y,
                width,
                height,
                radius,
                style.sigma,
            );
        }

        let mut mask = Mask::empty(mask_width, mask_height)?;
        let color_alpha = style.color[3].clamp(0.0, 1.0);
        for (dst, src) in mask.data.iter_mut().zip(alpha) {
            *dst = (src.clamp(0.0, 1.0) * color_alpha * 255.0).round() as u8;
        }

        let sat_i32 = |v: i64| -> i32 {
            if v > i64::from(i32::MAX) {
                i32::MAX
            } else if v < i64::from(i32::MIN) {
                i32::MIN
            } else {
                v as i32
            }
        };
        Ok(Self {
            mask,
            offset_x: -sat_i32(inset_left),
            offset_y: -sat_i32(inset_top),
        })
    }

    #[must_use]
    pub const fn mask(&self) -> &Mask {
        &self.mask
    }

    #[must_use]
    pub const fn offset(&self) -> (i32, i32) {
        (self.offset_x, self.offset_y)
    }
}

fn gaussian_blur(src: &[f32], width: u32, height: u32, sigma: f32) -> Vec<f32> {
    if !(sigma > 0.0) || width == 0 || height == 0 {
        return src.to_vec();
    }
    let radius = i64::from(shadow_box_radius(sigma)).max(1);
    let w = width as usize;
    let h = height as usize;
    let divisor = (2 * radius + 1) as f32;
    let mut current = src.to_vec();
    let mut scratch = vec![0.0_f32; src.len()];
    let mut prefix = vec![0.0_f32; w.max(h) + 1];
    for _ in 0..3 {

        for y in 0..h {
            let row = &current[y * w..(y + 1) * w];
            prefix[0] = 0.0;
            for x in 0..w {
                prefix[x + 1] = prefix[x] + row[x];
            }
            for x in 0..w {
                let lo = (x as i64 - radius).max(0) as usize;
                let hi = (x as i64 + radius + 1).min(w as i64) as usize;
                scratch[y * w + x] = (prefix[hi] - prefix[lo]) / divisor;
            }
        }

        for x in 0..w {
            prefix[0] = 0.0;
            for y in 0..h {
                prefix[y + 1] = prefix[y] + scratch[y * w + x];
            }
            for y in 0..h {
                let lo = (y as i64 - radius).max(0) as usize;
                let hi = (y as i64 + radius + 1).min(h as i64) as usize;
                current[y * w + x] = (prefix[hi] - prefix[lo]) / divisor;
            }
        }
    }
    current
}

#[allow(clippy::too_many_arguments, clippy::similar_names)]
fn blur_shadow_alpha(
    src: &[f32],
    width: u32,
    height: u32,
    rect_x: i64,
    rect_y: i64,
    rect_w: u32,
    rect_h: u32,
    radius: CornerRadius,
    sigma: f32,
) -> Vec<f32> {
    if !sigma.is_finite() || sigma <= 0.0 {
        return gaussian_blur(src, width, height, sigma);
    }
    let support = i64::from(shadow_box_radius(sigma)).saturating_mul(3);
    if support <= 0 {
        return gaussian_blur(src, width, height, sigma);
    }
    let (w, h) = (i64::from(width), i64::from(height));
    let (rx0, ry0) = (rect_x, rect_y);
    let (rx1, ry1) = (rect_x + i64::from(rect_w), rect_y + i64::from(rect_h));
    let bx0 = (rx0 - support - 1).max(0);
    let bx1 = (rx1 + support + 1).min(w);
    let by0 = (ry0 - support - 1).max(0);
    let by1 = (ry1 + support + 1).min(h);

    let ix0 = rx0 + support + 1;
    let ix1 = rx1 - support - 1;
    let iy0 = ry0 + support + 1;
    let iy1 = ry1 - support - 1;
    if ix1 <= ix0 || iy1 <= iy0 || bx1 <= bx0 || by1 <= by0 {
        return gaussian_blur(src, width, height, sigma);
    }
    let area = |x1: i64, y1: i64, x0: i64, y0: i64| -> u128 {
        u128::try_from((x1 - x0).max(0)).unwrap_or(0)
            * u128::try_from((y1 - y0).max(0)).unwrap_or(0)
    };
    let band_area = area(bx1, by1, bx0, by0);
    let hole_area = area(ix1, iy1, ix0, iy0);

    if hole_area * 4 < band_area * 3 {
        return gaussian_blur(src, width, height, sigma);
    }
    let ceil_r = |r: f32| -> i64 {
        if r.is_finite() && r > 0.0 {
            r.ceil() as i64
        } else {
            0
        }
    };
    let (r_tl, r_tr, r_bl, r_br) = (
        ceil_r(radius.top_left),
        ceil_r(radius.top_right),
        ceil_r(radius.bottom_left),
        ceil_r(radius.bottom_right),
    );

    let rects: [(i64, i64, i64, i64); 8] = [
        (bx0, by0, bx1, iy0),
        (bx0, iy1, bx1, by1),
        (bx0, iy0, ix0, iy1),
        (ix1, iy0, bx1, iy1),
        (
            ix0,
            iy0,
            (ix0 + r_tl + 1).min(ix1),
            (iy0 + r_tl + 1).min(iy1),
        ),
        (
            (ix1 - r_tr - 1).max(ix0),
            iy0,
            ix1,
            (iy0 + r_tr + 1).min(iy1),
        ),
        (
            ix0,
            (iy1 - r_bl - 1).max(iy0),
            (ix0 + r_bl + 1).min(ix1),
            iy1,
        ),
        (
            (ix1 - r_br - 1).max(ix0),
            (iy1 - r_br - 1).max(iy0),
            ix1,
            iy1,
        ),
    ];
    let mut out = src.to_vec();
    for rect in rects {
        blur_rect_into(&mut out, src, width, height, rect, support, sigma);
    }
    out
}

fn blur_rect_into(
    out: &mut [f32],
    src: &[f32],
    width: u32,
    height: u32,
    rect: (i64, i64, i64, i64),
    support: i64,
    sigma: f32,
) {
    let (w, h) = (i64::from(width), i64::from(height));
    let (x0, y0) = (rect.0.max(0), rect.1.max(0));
    let (x1, y1) = (rect.2.min(w), rect.3.min(h));
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let (dx0, dy0) = ((x0 - support).max(0), (y0 - support).max(0));
    let (dx1, dy1) = ((x1 + support).min(w), (y1 + support).min(h));
    let (sub_w, sub_h) = ((dx1 - dx0) as u32, (dy1 - dy0) as u32);
    let w_us = width as usize;
    let mut sub = vec![0.0_f32; (sub_w as usize) * (sub_h as usize)];
    for row in 0..sub_h as usize {
        let s = ((dy0 as usize + row) * w_us) + dx0 as usize;
        sub[row * sub_w as usize..(row + 1) * sub_w as usize]
            .copy_from_slice(&src[s..s + sub_w as usize]);
    }
    let blurred = gaussian_blur(&sub, sub_w, sub_h, sigma);
    let copy_w = (x1 - x0) as usize;
    let (ox, oy) = ((x0 - dx0) as usize, (y0 - dy0) as usize);
    for row in 0..(y1 - y0) as usize {
        let d = ((y0 as usize + row) * w_us) + x0 as usize;
        let s = (oy + row) * (sub_w as usize) + ox;
        out[d..d + copy_w].copy_from_slice(&blurred[s..s + copy_w]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_mask_centre_is_opaque() {
        let mask = Mask::rounded_rect(100, 100, CornerRadius::uniform(10.0), 1.0).unwrap();
        assert_eq!(mask.get(50, 50), 255);
        assert_eq!(mask.get(0, 0), 0);
        assert_eq!(mask.get(99, 99), 0);

        assert_eq!(mask.get(0, 50), 255);
    }

    #[test]
    fn border_mask_is_hollow() {
        let mask = Mask::border(100, 100, CornerRadius::uniform(10.0), 2.0, 1.0).unwrap();
        assert_eq!(mask.get(50, 50), 0);
        assert!(mask.get(1, 50) > 200);
        assert_eq!(mask.get(0, 0), 0);
    }

    #[test]
    fn border_mask_corner_is_antialiased() {
        let mask = Mask::border(100, 100, CornerRadius::uniform(10.0), 2.0, 1.0).unwrap();
        let corner = mask.get(4, 4);
        assert!(corner > 0 && corner < 255, "{corner}");
    }

    #[test]
    fn shadow_mask_has_padding_and_soft_edges() {
        let style = ShadowStyle {
            sigma: 4.0,
            offset_x: 0.0,
            offset_y: 5.0,
            color: [0.0, 0.0, 0.0, 0.5],
        };
        let shadow = ShadowMask::rounded_rect(100, 100, CornerRadius::uniform(8.0), style).unwrap();
        assert!(shadow.mask().width() > 100);
        assert!(shadow.mask().height() > 100);
        let (ox, oy) = shadow.offset();
        assert!(ox < 0 && oy < 0);
        let centre = shadow.mask().get((50 - ox) as u32, (50 - oy) as u32);
        assert!(centre > 0, "{centre}");
    }

    #[test]
    fn zero_sigma_shadow_is_hard() {
        let style = ShadowStyle {
            sigma: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
            color: [0.0, 0.0, 0.0, 1.0],
        };
        let shadow = ShadowMask::rounded_rect(50, 50, CornerRadius::ZERO, style).unwrap();
        let (ox, oy) = shadow.offset();
        assert_eq!(shadow.mask().get((25 - ox) as u32, (25 - oy) as u32), 255);
    }

    fn edge_maxima(mask: &Mask) -> [u8; 4] {
        let top = (0..mask.width()).map(|x| mask.get(x, 0)).max().unwrap_or(0);
        let bottom = (0..mask.width())
            .map(|x| mask.get(x, mask.height() - 1))
            .max()
            .unwrap_or(0);
        let left = (0..mask.height())
            .map(|y| mask.get(0, y))
            .max()
            .unwrap_or(0);
        let right = (0..mask.height())
            .map(|y| mask.get(mask.width() - 1, y))
            .max()
            .unwrap_or(0);
        [top, bottom, left, right]
    }

    #[test]
    fn shadow_alpha_is_zero_at_every_canvas_edge() {

        let cases: [(f32, f32, f32, u32, u32, f32, bool); 11] = [
            (24.0, 0.0, 6.0, 200, 200, 8.0, true),
            (24.0, 10.0, -8.0, 220, 180, 12.0, true),
            (24.0, -14.0, -4.0, 220, 200, 8.0, true),
            (24.0, 10.0, -8.0, 40, 30, 8.0, false),
            (1.0, 0.0, 0.0, 50, 50, 8.0, true),
            (4.0, 3.0, 5.0, 100, 100, 8.0, true),
            (2.0, -7.0, 9.0, 80, 70, 20.0, true),
            (8.0, -20.0, 15.0, 60, 50, 4.0, false),
            (12.0, 4.0, -4.0, 3, 3, 2.0, false),
            (0.0, 5.0, -3.0, 50, 40, 0.0, true),
            (24.0, 0.0, 6.0, 200, 200, 60.0, true),
        ];
        for (sigma, ox, oy, w, h, rad, centre_opaque) in cases {
            let style = ShadowStyle {
                sigma,
                offset_x: ox,
                offset_y: oy,
                color: [0.0, 0.0, 0.0, 1.0],
            };
            let shadow = ShadowMask::rounded_rect(w, h, CornerRadius::uniform(rad), style).unwrap();
            let mask = shadow.mask();
            assert_eq!(
                edge_maxima(mask),
                [0, 0, 0, 0],
                "sigma={sigma} offset=({ox},{oy}) win={w}x{h} radius={rad} mask={}x{} offset={:?}",
                mask.width(),
                mask.height(),
                shadow.offset()
            );
            let (off_x, off_y) = shadow.offset();

            let (cx, cy) = ((w as i32 / 2 - off_x) as u32, (h as i32 / 2 - off_y) as u32);
            let centre = mask.get(cx, cy);
            if centre_opaque {
                assert_eq!(centre, 255, "surface centre sigma={sigma} win={w}x{h}");

                let (sx, sy) = (
                    (cx as i32 + ox.round() as i32) as u32,
                    (cy as i32 + oy.round() as i32) as u32,
                );
                assert_eq!(mask.get(sx, sy), 255, "shadow centre sigma={sigma}");
            } else {
                assert!(centre > 0, "centre should still be lit sigma={sigma}");
            }
        }
    }

    #[test]
    fn shadow_vertical_edge_is_blurred_not_a_step() {
        let style = ShadowStyle {
            sigma: 24.0,
            offset_x: 0.0,
            offset_y: 6.0,
            color: [0.0, 0.0, 0.0, 1.0],
        };
        let shadow = ShadowMask::rounded_rect(200, 200, CornerRadius::uniform(8.0), style).unwrap();
        let mask = shadow.mask();
        let (off_x, off_y) = shadow.offset();
        let cx = (100 - off_x) as u32;
        let rect_top = (-off_y + 6) as u32;
        let profile: Vec<u8> = (rect_top - 2..rect_top + 3)
            .map(|y| mask.get(cx, y))
            .collect();
        assert!(
            profile.windows(2).all(|p| p[1] > p[0]),
            "strictly increasing across top edge: {profile:?}"
        );
        assert!(
            profile.windows(2).all(|p| p[1] - p[0] <= 20),
            "no 0->255 step across top edge: {profile:?}"
        );
        assert!(
            (80..=180).contains(&u32::from(profile[2])),
            "mid-edge alpha near half: {profile:?}"
        );
    }

    #[test]
    fn gaussian_blur_blurs_vertically() {

        let mut src = vec![0.0_f32; 25 * 25];
        src[12 * 25 + 12] = 1.0;
        let out = gaussian_blur(&src, 25, 25, 2.0);
        let get = |x: usize, y: usize| out[y * 25 + x];
        assert!(get(12, 12) > 0.005, "centre {}", get(12, 12));
        assert!(
            get(12, 15) > 0.0 && get(12, 15) < get(12, 12),
            "vertical blur"
        );
        assert!(
            get(15, 12) > 0.0 && get(15, 12) < get(12, 12),
            "horizontal blur"
        );

        assert!((get(12, 9) - get(12, 15)).abs() < 1e-6);
        assert_eq!(get(12, 12 + 10), 0.0);
        assert_eq!(get(12 + 10, 12), 0.0);
    }

    #[test]
    fn shadow_offset_and_dims_geometry() {

        let style = ShadowStyle {
            sigma: 24.0,
            offset_x: 10.0,
            offset_y: -8.0,
            color: [0.0, 0.0, 0.0, 1.0],
        };
        let shadow = ShadowMask::rounded_rect(200, 160, CornerRadius::uniform(8.0), style).unwrap();
        assert_eq!(shadow.mask().width(), 200 + 77 + 87);
        assert_eq!(shadow.mask().height(), 160 + 85 + 77);
        assert_eq!(shadow.offset(), (-77, -85));

        let style = ShadowStyle {
            sigma: 0.0,
            offset_x: 5.0,
            offset_y: -3.0,
            color: [0.0, 0.0, 0.0, 1.0],
        };
        let shadow = ShadowMask::rounded_rect(50, 40, CornerRadius::ZERO, style).unwrap();
        let (off_x, off_y) = shadow.offset();
        assert_eq!((off_x, off_y), (-2, -5));
        assert_eq!(shadow.mask().width(), 50 + 2 + 7);
        assert_eq!(shadow.mask().height(), 40 + 5 + 2);
        let (rx, ry) = ((-off_x + 5) as u32, (-off_y - 3) as u32);

        let inside = shadow.mask().get(rx, ry);
        assert!(inside > 200, "inside edge pixel {inside}");
        assert!(shadow.mask().get(rx - 1, ry) < 40);
        assert!(shadow.mask().get(rx, ry - 1) < 40);
        assert!(shadow.mask().get(rx + 49, ry + 39) > 200);
        assert!(shadow.mask().get(rx + 50, ry + 39) < 40);
    }

    #[test]
    fn banded_shadow_matches_full_blur() {

        let cases: [(f32, f32, f32, u32, u32, f32); 7] = [
            (4.0, 2.0, 6.0, 600, 500, 30.0),
            (8.0, -9.0, 4.0, 1000, 800, 45.0),
            (24.0, 0.0, 6.0, 200, 200, 8.0),
            (8.0, 10.0, -8.0, 120, 90, 30.0),
            (2.0, 3.0, -4.0, 80, 60, 18.0),
            (24.0, 10.0, -8.0, 40, 30, 8.0),
            (16.0, 0.0, 0.0, 90, 70, 25.0),
        ];
        for (sigma, ox, oy, w, h, rad) in cases {
            let style = ShadowStyle {
                sigma,
                offset_x: ox,
                offset_y: oy,
                color: [0.0, 0.0, 0.0, 1.0],
            };
            let radius = CornerRadius::uniform(rad);
            let shadow = ShadowMask::rounded_rect(w, h, radius, style).unwrap();
            let mask = shadow.mask();
            let (off_x, off_y) = shadow.offset();
            let fitted = radius.fitted(w as f32, h as f32);
            let (rx0, ry0) = (-off_x + ox.round() as i32, -off_y + oy.round() as i32);
            let mut src = vec![0.0_f32; (mask.width() * mask.height()) as usize];
            for y in 0..h {
                for x in 0..w {
                    let c = rounded_rect_coverage(
                        x as f32 + 0.5,
                        y as f32 + 0.5,
                        w as f32,
                        h as f32,
                        fitted,
                        1.0,
                    );
                    let px = (rx0 + x as i32) as u32;
                    let py = (ry0 + y as i32) as u32;
                    src[(py * mask.width() + px) as usize] = c;
                }
            }
            let blurred = gaussian_blur(&src, mask.width(), mask.height(), sigma);
            let max_diff = mask
                .data()
                .iter()
                .zip(&blurred)
                .map(|(a, b)| {
                    let expected = (b.clamp(0.0, 1.0) * 255.0).round() as i32;
                    (i32::from(*a) - expected).abs()
                })
                .max()
                .unwrap_or(0);
            assert!(
                max_diff <= 1,
                "sigma={sigma} offset=({ox},{oy}) win={w}x{h} radius={rad}: max alpha diff {max_diff}"
            );
        }
    }

    #[test]
    fn empty_dimensions_are_rejected() {
        assert!(matches!(Mask::empty(0, 10), Err(MaskError::Empty { .. })));
    }
}
