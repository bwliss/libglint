// SPDX-License-Identifier: Apache-2.0
//! Shared horizontal slider geometry for settings, levels and media.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

use crate::shapes::{Cubic, ShapeGeometry};

use super::{with_alpha, Rect, Rgba, Scene};

const CAP_STEPS: usize = 8;

/// Parameters for a flowing wavy active track with optional end stop dot.
#[derive(Clone, Copy, Debug)]
pub struct WaveSpec {
    /// Animation phase in radians.
    pub phase: f32,
    /// Wave height in logical pixels.
    pub amplitude: f32,
    /// Wave period in logical pixels.
    pub wavelength: f32,
    /// Optional end stop dot `(diameter, alpha)`.
    pub stop: Option<(f32, f32)>,
}

/// Returns the slider fraction at the supplied horizontal position.
pub fn fraction_at(track: Rect, handle: f32, x: f32) -> f32 {
    if !x.is_finite() || track.w <= handle {
        return 0.0;
    }
    ((x - track.x - handle * 0.5) / (track.w - handle)).clamp(0.0, 1.0)
}

fn normalized_polygon(points: &[(f32, f32)]) -> Option<(f32, f32, f32, f32, ShapeGeometry)> {
    if points.len() < 3 || !points.iter().all(|(x, y)| x.is_finite() && y.is_finite()) {
        return None;
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &(x, y) in points {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    let w = max_x - min_x;
    let h = max_y - min_y;
    if !(w.is_finite() && h.is_finite()) || w <= 1e-5 || h <= 1e-5 {
        return None;
    }
    let mut cubics = Vec::with_capacity(points.len());
    let mut sum = [0.0f32; 2];
    for (index, &(x, y)) in points.iter().enumerate() {
        let a = ((x - min_x) / w, (y - min_y) / h);
        let (bx, by) = points[(index + 1) % points.len()];
        let b = ((bx - min_x) / w, (by - min_y) / h);
        sum[0] += a.0;
        sum[1] += a.1;
        if (a.0 - b.0).abs() > 1e-8 || (a.1 - b.1).abs() > 1e-8 {
            cubics.push(Cubic::straight_line(a.0, a.1, b.0, b.1));
        }
    }
    if cubics.is_empty() {
        return None;
    }
    let count = points.len() as f32;
    Some((
        min_x,
        min_y,
        w,
        h,
        ShapeGeometry::new(cubics, [sum[0] / count, sum[1] / count]),
    ))
}

fn wave_ribbon(
    origin_x: f32,
    center_y: f32,
    start: f32,
    end: f32,
    half_stroke: f32,
    spec: WaveSpec,
    clamp_x: (f32, f32),
) -> Option<(f32, f32, f32, f32, ShapeGeometry)> {
    let span = end - start;
    if !span.is_finite() || span <= 0.0 || !half_stroke.is_finite() || half_stroke <= 0.0 {
        return None;
    }
    let period = spec.wavelength.max(1.0);
    // Persistently wavy: full amplitude along the whole ribbon (no
    // flat ease-in at the ends); the round caps close the ribbon.
    let step = (period / 24.0).clamp(0.5, 1.0);
    let mut centers = Vec::with_capacity((span / step).ceil() as usize + 2);
    let mut x = start;
    while x < end - 1e-4 {
        let angle = (x - origin_x) * TAU / period - spec.phase;
        centers.push((x, center_y + spec.amplitude * angle.sin()));
        x += step;
    }
    let end_angle = (end - origin_x) * TAU / period - spec.phase;
    centers.push((end, center_y + spec.amplitude * end_angle.sin()));
    if centers.len() < 2 {
        return None;
    }

    let n = centers.len();
    let mut normals = Vec::with_capacity(n);
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let (dx, dy) = if i == 0 || i + 1 == n {
            (1.0, 0.0)
        } else {
            (
                centers[i + 1].0 - centers[i - 1].0,
                centers[i + 1].1 - centers[i - 1].1,
            )
        };
        let len = (dx * dx + dy * dy).sqrt().max(1e-5);
        let (tx, ty) = (dx / len, dy / len);
        tangents.push((tx, ty));
        normals.push((-ty, tx));
    }

    let clamp = |px: f32| px.clamp(clamp_x.0, clamp_x.1);
    let mut outline = Vec::with_capacity(n * 2 + CAP_STEPS * 2);
    for i in 0..n {
        outline.push((
            clamp(centers[i].0 - normals[i].0 * half_stroke),
            centers[i].1 - normals[i].1 * half_stroke,
        ));
    }
    let last = centers[n - 1];
    let last_angle = tangents[n - 1].1.atan2(tangents[n - 1].0);
    for k in 1..CAP_STEPS {
        let theta = last_angle - FRAC_PI_2 + PI * (k as f32 / CAP_STEPS as f32);
        outline.push((
            clamp(last.0 + theta.cos() * half_stroke),
            last.1 + theta.sin() * half_stroke,
        ));
    }
    for i in (0..n).rev() {
        outline.push((
            clamp(centers[i].0 + normals[i].0 * half_stroke),
            centers[i].1 + normals[i].1 * half_stroke,
        ));
    }
    let first = centers[0];
    let first_angle = tangents[0].1.atan2(tangents[0].0);
    for k in 1..CAP_STEPS {
        let theta = first_angle + FRAC_PI_2 + PI * (k as f32 / CAP_STEPS as f32);
        outline.push((
            clamp(first.0 + theta.cos() * half_stroke),
            first.1 + theta.sin() * half_stroke,
        ));
    }
    normalized_polygon(&outline)
}

/// Geometry and colors used to paint a slider.
pub struct Slider {
    /// Slider track bounds.
    pub track: Rect,
    /// Handle width in logical pixels.
    pub handle_w: f32,
    /// Handle height in logical pixels.
    pub handle_h: f32,
    /// Space between the handle and track.
    pub gap: f32,
    /// Color or state used for the active part.
    pub active: Rgba,
    /// Color or state used for the inactive part.
    pub inactive: Rgba,
}

impl Slider {
    /// Returns the handle center for the supplied fraction.
    pub fn center(&self, fraction: f32) -> f32 {
        let w = self.handle_w.min(self.track.w);
        self.track.x + w * 0.5 + (self.track.w - w) * fraction.clamp(0.0, 1.0)
    }

    /// Adds the track and handle to the scene at the supplied fraction.
    pub fn paint(&self, scene: &mut Scene, fraction: f32, wave: Option<WaveSpec>) {
        let r = self.track;
        if !(r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite()) || r.h <= 0.0
        {
            return;
        }
        let fraction = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let x = self.center(fraction);
        let half = self.handle_w * 0.5;
        let left = x - half - self.gap;
        let right = x + half + self.gap;
        let outer = r.h * 0.5;
        let inner = 2.0_f32.min(outer);
        if let Some(spec) = wave {
            let active_w = left - r.x;
            if spec.amplitude.abs() <= 0.05 {
                if active_w > r.h {
                    scene.round_rect(r.x, r.y, active_w, r.h, outer, self.active);
                }
            } else if active_w > r.h {
                let start = r.x + outer;
                let end = left - outer;
                if let Some((bx, by, bw, bh, geometry)) =
                    wave_ribbon(r.x, r.cy(), start, end, outer, spec, (r.x, left))
                {
                    scene.shape_outline(bx, by, bw, bh, Arc::new(geometry), self.active);
                }
            }
            let (track_end, stop) = match spec.stop {
                Some((dot, alpha)) if dot.is_finite() && dot > 0.0 => {
                    (r.right() - dot * 2.0, Some((dot, alpha)))
                }
                _ => (r.right(), None),
            };
            let min_inactive = if stop.is_some() { r.h } else { 0.5 };
            if track_end - right > min_inactive {
                scene.round_rect(right, r.y, track_end - right, r.h, outer, self.inactive);
            }
            if let Some((dot, alpha)) = stop {
                if fraction <= 0.97 {
                    let radius = dot * 0.5;
                    scene.circle(
                        r.right() - radius,
                        r.cy(),
                        radius,
                        with_alpha(self.active, alpha),
                    );
                }
            }
        } else {
            scene.round_rect_radii(
                r.x,
                r.y,
                left - r.x,
                r.h,
                [outer, inner, inner, outer],
                self.active,
            );
            scene.round_rect_radii(
                right,
                r.y,
                r.right() - right,
                r.h,
                [inner, outer, outer, inner],
                self.inactive,
            );
        }
        scene.round_rect(
            x - half,
            r.cy() - self.handle_h / 2.0,
            self.handle_w,
            self.handle_h,
            half,
            self.active,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_and_handle_agree_and_both_sides_clear_the_thumb() {
        let slider = Slider {
            track: Rect {
                x: 17.,
                y: 20.,
                w: 200.,
                h: 16.,
            },
            handle_w: 4.,
            handle_h: 44.,
            gap: 6.,
            active: [1.; 4],
            inactive: [0.5; 4],
        };
        for t in [0., 0.25, 0.5, 1.] {
            let center = slider.center(t);
            assert_eq!(fraction_at(slider.track, slider.handle_w, center), t);
            let mut scene = Scene::new([0.; 4]);
            slider.paint(&mut scene, t, None);
            let thumb = scene.rects.pop().unwrap();
            assert_eq!(thumb.x, center - 2.);
            for rect in scene.rects {
                assert!(rect.x + rect.w <= center - 8. || rect.x >= center + 8.);
            }
        }
    }

    #[test]
    fn wave_ribbon_clears_thumb_full_amplitude_to_ends_and_draws_stop_dot() {
        let slider = Slider {
            track: Rect {
                x: 16.,
                y: 30.,
                w: 368.,
                h: 4.,
            },
            handle_w: 4.,
            handle_h: 14.,
            gap: 6.,
            active: [1., 0.5, 0.2, 1.],
            inactive: [0.3, 0.3, 0.3, 0.6],
        };
        let spec = WaveSpec {
            phase: 0.7,
            amplitude: 3.5,
            wavelength: 26.,
            stop: Some((4., 0.55)),
        };
        let mut scene = Scene::new([0.; 4]);
        slider.paint(&mut scene, 0.5, Some(spec));
        let center = slider.center(0.5);
        assert_eq!(scene.shapes.len(), 1);
        let wave = &scene.shapes[0];
        assert!(wave.x >= 16. - 1e-4);
        assert!(wave.x + wave.w <= center - 8. + 1e-4);
        assert!(
            wave.h > slider.track.h + 2.0,
            "expected visible wave amplitude"
        );
        // Full amplitude reaches the ribbon ends: bbox height covers
        // nearly the whole stroke + 2*amplitude swing.
        assert!(
            wave.h > slider.track.h + 2.0 * spec.amplitude * 0.9,
            "wave tapered at ends: h={}",
            wave.h
        );

        let thumb = scene.rects.pop().unwrap();
        assert!((thumb.x - (center - 2.)).abs() < 1e-4);
        let stop = scene.rects.pop().unwrap();
        assert!((stop.x + stop.w - slider.track.right()).abs() < 1e-4);
        assert!((stop.fill[3] - 0.55).abs() < 1e-4);
        let inactive = scene.rects.pop().unwrap();
        assert!(inactive.x >= center + 8. - 1e-4);
        assert!((inactive.x + inactive.w - (slider.track.right() - 8.)).abs() < 1e-4);

        let mut paused = Scene::new([0.; 4]);
        slider.paint(
            &mut paused,
            0.5,
            Some(WaveSpec {
                amplitude: 0.0,
                ..spec
            }),
        );
        assert!(paused.shapes.is_empty());
        assert_eq!(paused.rects.len(), 4);

        let mut done = Scene::new([0.; 4]);
        slider.paint(&mut done, 0.98, Some(spec));
        assert!(done.rects.iter().all(|rect| rect.fill[3] != 0.55));
    }
}
