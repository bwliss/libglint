//! Signed-distance geometry for rounded rectangles.
//!
//! All coordinates are in logical pixels with the origin at the top-left of
//! the rectangle. The signed distance is negative inside and positive outside;
//! coverage is derived from it with a one-pixel filter width, matching the
//! anti-aliasing used by the GPU shaders.

use crate::style::CornerRadius;

/// Signed distance from `(x, y)` to a rounded rectangle.
///
/// `width` and `height` must be non-negative. `radius` is fitted internally,
/// so callers may pass raw configuration values.
#[must_use]
pub fn rounded_rect_sdf(x: f32, y: f32, width: f32, height: f32, radius: CornerRadius) -> f32 {
    if width <= 0.0 || height <= 0.0 {
        return f32::INFINITY;
    }
    let radius = radius.fitted(width, height);
    let r = radius.at(x, y, width, height);

    // Work from the rectangle centre. For a corner radius r, the inner
    // rectangle is (width - 2r, height - 2r); outside it the distance is the
    // distance to the corner circle, inside it the signed distance to the
    // nearest edge.
    let px = x - width / 2.0;
    let py = y - height / 2.0;
    let qx = px.abs() - (width / 2.0 - r);
    let qy = py.abs() - (height / 2.0 - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// Anti-aliased coverage in `0..=1` from a signed distance.
///
/// `scale` is the physical-pixels-per-logical-pixel ratio. Mirrors the
/// shader's fwidth ramp at its axis-aligned width: a 1.5-physical-pixel
/// smoothstep (the GPU widens it further on diagonals via `fwidth`).
#[must_use]
pub fn coverage_from_sdf(distance: f32, scale: f32) -> f32 {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let t = (0.5 - distance * scale / 1.5).clamp(0.0, 1.0);
    // smoothstep, same as the shader's manual smoothstep.
    t * t * (3.0 - 2.0 * t)
}

/// Coverage of a rounded rectangle at `(x, y)`.
#[must_use]
pub fn rounded_rect_coverage(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: CornerRadius,
    scale: f32,
) -> f32 {
    coverage_from_sdf(rounded_rect_sdf(x, y, width, height, radius), scale)
}

/// Coverage of a border ring at `(x, y)`.
///
/// The ring occupies the outer `border_width` pixels of the rectangle. The
/// returned value is the outer coverage minus the inner coverage, so it is
/// anti-aliased on both edges.
#[must_use]
pub fn border_coverage(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: CornerRadius,
    border_width: f32,
    scale: f32,
) -> f32 {
    if border_width <= 0.0 || width <= 0.0 || height <= 0.0 {
        return 0.0;
    }
    let outer = rounded_rect_coverage(x, y, width, height, radius, scale);
    let inset = border_width;
    let inner_width = width - inset * 2.0;
    let inner_height = height - inset * 2.0;
    if inner_width <= 0.0 || inner_height <= 0.0 {
        return outer;
    }
    let inner_radius = CornerRadius {
        top_left: (radius.top_left - inset).max(0.0),
        top_right: (radius.top_right - inset).max(0.0),
        bottom_right: (radius.bottom_right - inset).max(0.0),
        bottom_left: (radius.bottom_left - inset).max(0.0),
    };
    let inner = rounded_rect_coverage(
        x - inset,
        y - inset,
        inner_width,
        inner_height,
        inner_radius,
        scale,
    );
    (outer - inner).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 0.001;

    #[test]
    fn centre_is_inside() {
        let d = rounded_rect_sdf(50.0, 50.0, 100.0, 100.0, CornerRadius::uniform(8.0));
        assert!(d < 0.0, "{d}");
        assert!((d + 50.0).abs() < EPS, "{d}");
    }

    #[test]
    fn middle_of_edge_is_on_boundary() {
        let d = rounded_rect_sdf(0.0, 50.0, 100.0, 100.0, CornerRadius::uniform(8.0));
        assert!(d.abs() < EPS, "{d}");
    }

    #[test]
    fn sharp_corner_distance() {
        let d = rounded_rect_sdf(0.0, 0.0, 100.0, 100.0, CornerRadius::ZERO);
        assert!((d - 0.0).abs() < EPS, "{d}");
        let d = rounded_rect_sdf(-3.0, -4.0, 100.0, 100.0, CornerRadius::ZERO);
        assert!((d - 5.0).abs() < EPS, "{d}");
    }

    #[test]
    fn rounded_corner_distance_matches_circle() {
        let d = rounded_rect_sdf(0.0, 0.0, 100.0, 100.0, CornerRadius::uniform(10.0));
        // Distance from the corner circle centre (10, 10) minus radius 10.
        let expected = 200.0_f32.sqrt() - 10.0;
        assert!((d - expected).abs() < EPS, "{d} vs {expected}");
    }

    #[test]
    fn per_corner_radius_changes_distance() {
        let radius = CornerRadius {
            top_left: 30.0,
            top_right: 0.0,
            bottom_right: 0.0,
            bottom_left: 0.0,
        };
        let d = rounded_rect_sdf(0.0, 0.0, 100.0, 100.0, radius);
        let expected = (30.0_f32 * 30.0 + 30.0 * 30.0).sqrt() - 30.0;
        assert!((d - expected).abs() < EPS, "{d} vs {expected}");
    }

    #[test]
    fn coverage_is_antialiased_at_edge() {
        let a = rounded_rect_coverage(0.0, 50.0, 100.0, 100.0, CornerRadius::ZERO, 1.0);
        assert!((a - 0.5).abs() < EPS, "{a}");
        let inside = rounded_rect_coverage(1.0, 50.0, 100.0, 100.0, CornerRadius::ZERO, 1.0);
        assert!(inside > 0.99, "{inside}");
        let outside = rounded_rect_coverage(-1.0, 50.0, 100.0, 100.0, CornerRadius::ZERO, 1.0);
        assert!(outside < 0.01, "{outside}");
    }

    #[test]
    fn border_ring_excludes_inner_area() {
        let center = border_coverage(
            50.0,
            50.0,
            100.0,
            100.0,
            CornerRadius::uniform(8.0),
            2.0,
            1.0,
        );
        assert!(center < 0.01, "{center}");
        let edge = border_coverage(
            1.0,
            50.0,
            100.0,
            100.0,
            CornerRadius::uniform(8.0),
            2.0,
            1.0,
        );
        assert!(edge > 0.5, "{edge}");
    }
}
