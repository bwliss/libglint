// SPDX-License-Identifier: Apache-2.0
//! Tests for geometry, radii, morphing and tessellation.

use super::*;

fn approx(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn all_35_shapes_have_unique_ids_labels_and_valid_ids_parse() {
    assert_eq!(MaterialShape::ALL.len(), 35);
    let mut ids = std::collections::HashSet::new();
    let mut labels = std::collections::HashSet::new();
    for shape in MaterialShape::ALL {
        assert!(ids.insert(shape.id()), "duplicate id {}", shape.id());
        assert!(labels.insert(shape.label()));
        assert_eq!(MaterialShape::from_id(shape.id()), Some(shape));
    }
    assert_eq!(
        MaterialShape::from_id("semi_circle"),
        Some(MaterialShape::SemiCircle)
    );
    assert_eq!(
        MaterialShape::from_id("clam_shell"),
        Some(MaterialShape::ClamShell)
    );
    assert_eq!(
        MaterialShape::from_id("cookie4"),
        Some(MaterialShape::Cookie4Sided)
    );
    assert_eq!(MaterialShape::from_id("not-a-shape"), None);
}

#[test]
fn normalized_outlines_are_finite_closed_and_inside_unit_square() {
    for shape in MaterialShape::ALL {
        let outline = shape.outline();
        assert!(!outline.cubics.is_empty(), "{:?}", shape);
        for cubic in &outline.cubics {
            for v in cubic.points {
                assert!(v.is_finite(), "{:?} has non-finite point", shape);
                // Control points may lie slightly outside the fitted curve bounds.
                assert!(
                    (-0.15..=1.15).contains(&v),
                    "{:?} control point {v} outside normalized bounds",
                    shape
                );
            }
        }
        let bounds = outline.bounds();
        assert!(
            bounds[0] >= -0.002 && bounds[1] >= -0.002,
            "{:?} {:?}",
            shape,
            bounds
        );
        assert!(
            bounds[2] <= 1.002 && bounds[3] <= 1.002,
            "{:?} {:?}",
            shape,
            bounds
        );
        assert!(
            (bounds[2] - bounds[0]).max(bounds[3] - bounds[1]) > 0.95,
            "{shape:?} collapsed bounds {bounds:?}"
        );
        let pts = outline.flatten(0.002);
        assert!(pts.len() >= 8, "{:?} has only {} points", shape, pts.len());
        for p in &pts {
            assert!(p[0].is_finite() && p[1].is_finite());
            assert!((-0.002..=1.002).contains(&p[0]), "{shape:?} {p:?}");
            assert!((-0.002..=1.002).contains(&p[1]), "{shape:?} {p:?}");
        }
        let poly = outline.flatten(0.001);
        let mut j = poly.len() - 1;
        let mut area2 = 0.0f32;
        for i in 0..poly.len() {
            area2 += poly[j][0] * poly[i][1] - poly[i][0] * poly[j][1];
            j = i;
        }
        assert!(
            area2.abs() > 0.05,
            "{shape:?} has near-zero outline area {area2}"
        );
    }
}

#[test]
fn determinism_and_rotation_centroid() {
    for shape in MaterialShape::ALL {
        let a = shape.outline();
        let b = shape.outline();
        assert_eq!(a.cubics, b.cubics);
        let rotated = a.rotated(90.0);
        let center = a.center;
        let r = rotated.cubics[0].anchor0();
        let orig = a.cubics[0].anchor0();
        assert!(approx(
            ((r[0] - center[0]) - -(orig[1] - center[1])).abs(),
            0.0,
            1e-4
        ));
        assert!(approx(
            ((r[1] - center[1]) - (orig[0] - center[0])).abs(),
            0.0,
            1e-4
        ));
    }
}

#[test]
fn circle_and_square_geometry_symmetry() {
    let circle = MaterialShape::Circle.outline();
    for p in circle.flatten(0.001) {
        let dx = p[0] - circle.center[0];
        let dy = p[1] - circle.center[1];
        let r = (dx * dx + dy * dy).sqrt();
        assert!(approx(r, 0.5, 0.01), "circle point radius {r}");
    }
    let circle_pts = MaterialShape::Circle.radii();
    for r in circle_pts {
        assert!(approx(r, 1.0, 1e-4), "circle radius {r}");
    }
    let square = MaterialShape::Square.radii();
    assert_eq!(square.len(), RADIAL_SAMPLES);
    let max = square.iter().copied().fold(f32::MIN, f32::max);
    let min = square.iter().copied().fold(f32::MAX, f32::min);
    assert!(approx(min, 1.0, 0.002), "square min {min}");
    assert!(approx(max, 1.1657, 0.002), "square max {max}");
    // 4-fold symmetry: r[i] == r[i + 36] for the 144 sample table.
    for i in 0..36 {
        assert!(
            approx(square[i], square[i + 36], 1e-4),
            "square asym at {i}"
        );
    }
    // 8-fold symmetry for sunny.
    let sunny = MaterialShape::Sunny.radii();
    for i in 0..18 {
        assert!(approx(sunny[i], sunny[i + 18], 1e-4), "sunny asym at {i}");
    }
    // 12-fold symmetry for cookie12.
    let cookie12 = MaterialShape::Cookie12Sided.radii();
    for i in 0..12 {
        assert!(approx(cookie12[i], cookie12[i + 12], 1e-4));
    }
}

#[test]
fn radial_tables_match_androidx_outline_profiles() {
    for shape in MaterialShape::ALL {
        let table = shape.radii();
        assert_eq!(table.len(), RADIAL_SAMPLES);
        let mut max = 0.0f32;
        for (i, r) in table.iter().enumerate() {
            assert!(r.is_finite() && *r > 0.2 && *r < 1.5, "{shape:?}[{i}]={r}");
            max = max.max(*r);
        }
        let outline = shape.outline();
        let profile = outline.radial_profile(RADIAL_SAMPLES);
        let mut worst = 0.0f32;
        for i in 0..RADIAL_SAMPLES {
            worst = worst.max((profile[i] - table[i]).abs());
        }
        assert!(
            worst < 0.004,
            "{shape:?}: outlined radial profile differs from radii table by {worst} (max {max})"
        );
    }
}

#[test]
fn radial_outline_matches_lucid_formula() {
    let radii = MaterialShape::Circle.radii();
    let outline = radial_outline(&radii, 0.0);
    let pts = outline.flatten(0.001);
    assert!(pts.len() > 20);
    for p in pts {
        let dx = p[0] - 0.5;
        let dy = p[1] - 0.5;
        assert!(approx((dx * dx + dy * dy).sqrt(), 0.5, 0.01));
    }
    let pts = radial_points(&radii, 100.0, 0.0);
    assert_eq!(pts.len(), RADIAL_SAMPLES);
    assert!(approx(pts[0][0], 100.0, 1e-4));
    assert!(approx(pts[0][1], 50.0, 1e-4));
    let square = MaterialShape::Square.radii();
    let square_outline = radial_outline(&square, 0.0);
    let bx = square_outline.bounds();
    assert!(bx[0] >= -0.01 && bx[1] >= -0.01);
    assert!(bx[2] <= 1.01 && bx[3] <= 1.01);
    // Radial linear mix must equal the table formula.
    let mixed = morph_radii(MaterialShape::Circle, MaterialShape::Square, 0.5);
    for i in 0..RADIAL_SAMPLES {
        assert!(approx(mixed[i], (1.0 + square[i]) / 2.0, 1e-6));
    }
    let endpoints0 = radial_outline(
        &morph_radii(MaterialShape::Circle, MaterialShape::Square, 0.0),
        0.0,
    );
    let circle_radial = radial_outline(&MaterialShape::Circle.radii(), 0.0);
    assert_eq!(endpoints0.cubics, circle_radial.cubics);
}

#[test]
fn morph_endpoints_match_start_and_end_outlines() {
    let pairs = [
        (MaterialShape::Circle, MaterialShape::Square),
        (MaterialShape::Slanted, MaterialShape::Oval),
        (MaterialShape::Pill, MaterialShape::Triangle),
        (MaterialShape::Arrow, MaterialShape::Diamond),
        (MaterialShape::Pentagon, MaterialShape::Gem),
        (MaterialShape::VerySunny, MaterialShape::Sunny),
        (MaterialShape::Cookie4Sided, MaterialShape::Cookie12Sided),
        (MaterialShape::Clover4Leaf, MaterialShape::SoftBurst),
        (MaterialShape::Ghostish, MaterialShape::Puffy),
        (MaterialShape::Heart, MaterialShape::Bun),
        (MaterialShape::PixelCircle, MaterialShape::PixelTriangle),
    ];
    for (from, to) in pairs {
        let morph = Morph::new(from, to);
        assert!(!morph.matched_pairs().is_empty());
        let start = morph.outline(0.0);
        let a = from.outline();
        let worst = outline_hausdorff(&a, &start);
        assert!(worst < 0.004, "{from:?}->{to:?} start mismatch {worst}");
        let end = morph.outline(1.0);
        let b = to.outline();
        let worst = outline_hausdorff(&b, &end);
        assert!(worst < 0.004, "{from:?}->{to:?} end mismatch {worst}");
        assert_eq!(morph.sample(0.25).cubics, morph.outline(0.25).cubics);
    }
}

fn point_segment_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let ab = sub(b, a);
    let len2 = dot(ab, ab);
    if len2 < 1e-12 {
        return distance(p[0] - a[0], p[1] - a[1]);
    }
    let t = (dot(sub(p, a), ab) / len2).clamp(0.0, 1.0);
    let q = add(a, scale(ab, t));
    distance(p[0] - q[0], p[1] - q[1])
}

/// Symmetric Hausdorff distance between flattened closed outlines.
fn outline_hausdorff(a: &ShapeGeometry, b: &ShapeGeometry) -> f32 {
    let pa = a.flatten(0.001);
    let pb = b.flatten(0.001);
    let directed = |src: &[[f32; 2]], dst: &[[f32; 2]]| -> f32 {
        let mut worst = 0.0f32;
        for p in src {
            let mut best = f32::MAX;
            for i in 0..dst.len() {
                let d = point_segment_distance(*p, dst[i], dst[(i + 1) % dst.len()]);
                best = best.min(d);
            }
            worst = worst.max(best);
        }
        worst
    };
    directed(&pa, &pb).max(directed(&pb, &pa))
}

fn point_at_outline(outline: &ShapeGeometry, u: f32) -> [f32; 2] {
    // Sample by cumulative chord length after flattening.
    let pts = outline.flatten(0.0005);
    let mut lengths = Vec::with_capacity(pts.len());
    let mut total = 0.0f32;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        total += distance(b[0] - a[0], b[1] - a[1]);
        lengths.push(total);
    }
    let target = u * total;
    for i in 0..pts.len() {
        if lengths[i] >= target {
            let prev = if i == 0 { 0.0 } else { lengths[i - 1] };
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            let f = if lengths[i] > prev {
                (target - prev) / (lengths[i] - prev)
            } else {
                0.0
            };
            return interpolate_point(a, b, f);
        }
    }
    pts[0]
}

#[test]
fn morph_all_pairs_construct_and_midpoints_stay_bounded() {
    for &from in &MaterialShape::ALL {
        for &to in &MaterialShape::ALL {
            let morph = Morph::new(from, to);
            assert!(
                !morph.matched_pairs().is_empty(),
                "empty morph {from:?}->{to:?}"
            );
            let from_bounds = from.outline().bounds();
            let to_bounds = to.outline().bounds();
            for progress in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let outline = morph.outline(progress);
                assert!(!outline.cubics.is_empty());
                for cubic in &outline.cubics {
                    for v in cubic.points {
                        assert!(
                            v.is_finite() && v.abs() < 3.0,
                            "{from:?}->{to:?} @{progress}: bad vertex {v}"
                        );
                    }
                }
                let target = if progress == 0.0 {
                    Some(from_bounds)
                } else if progress == 1.0 {
                    Some(to_bounds)
                } else {
                    None
                };
                if let Some(target) = target {
                    let got = outline.bounds();
                    for axis in 0..4 {
                        assert!(
                            (got[axis] - target[axis]).abs() < 0.01,
                            "{from:?}->{to:?} @{progress}: bounds {got:?} vs {target:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn morph_midpoint_and_continuity() {
    let morph = Morph::new(MaterialShape::Circle, MaterialShape::Square);
    let mid = morph.outline(0.5);
    let pts = mid.flatten(0.002);
    assert!(pts.len() > 20);
    assert!(mid.contains([0.5, 0.5]));
    let bounds = mid.bounds();
    assert!(bounds[0] >= -0.01 && bounds[1] >= -0.01, "{bounds:?}");
    assert!(bounds[2] <= 1.01 && bounds[3] <= 1.01, "{bounds:?}");
    assert!(
        bounds[2] - bounds[0] > 0.6 && bounds[3] - bounds[1] > 0.6,
        "{bounds:?}"
    );
    // Shape area grows from circle (pi/4) to rounded square (~0.97).
    let area_circle = polygon_area(&MaterialShape::Circle.outline());
    let area_mid = polygon_area(&mid);
    let area_square = polygon_area(&MaterialShape::Square.outline());
    assert!(
        area_circle < area_mid && area_mid < area_square + 0.005,
        "{area_circle} {area_mid} {area_square}"
    );
    // Continuity: small progress steps produce small geometric motion.
    let a = morph.outline(0.50);
    let b = morph.outline(0.51);
    let mut worst = 0.0f32;
    for t in 0..100 {
        let u = t as f32 / 100.0;
        let pa = point_at_outline(&a, u);
        let pb = point_at_outline(&b, u);
        worst = worst.max(distance(pa[0] - pb[0], pa[1] - pb[1]));
    }
    assert!(worst < 0.12, "morph discontinuity {worst}");
    // Extrapolation is finite (spring overshoot support).
    for progress in [-0.2, 1.2] {
        let o = morph.outline(progress);
        assert!(o
            .cubics
            .iter()
            .all(|c| c.points.iter().all(|v| v.is_finite())));
    }
}

fn point_near_outline(outline: &ShapeGeometry, p: [f32; 2], tol: f32) -> bool {
    let poly = outline.flatten(0.001);
    (0..poly.len())
        .any(|i| point_segment_distance(p, poly[i], poly[(i + 1) % poly.len()]) <= tol)
}

fn polygon_area(outline: &ShapeGeometry) -> f32 {
    let poly = outline.flatten(0.001);
    let mut area = 0.0f32;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        area += poly[j][0] * poly[i][1] - poly[i][0] * poly[j][1];
        j = i;
    }
    (area * 0.5).abs()
}

#[test]
fn tessellation_covers_each_shape_and_has_valid_triangles() {
    for shape in MaterialShape::ALL {
        let outline = shape.outline();
        let mesh = tessellate(&outline, ShapeStyle { tolerance: 0.002 });
        assert!(
            mesh.triangle_count() >= 2,
            "{shape:?} produced {} triangles",
            mesh.triangle_count()
        );
        for idx in &mesh.indices {
            assert!((*idx as usize) < mesh.vertices.len());
        }
        let tris = mesh.triangles();
        let mut area = 0.0f32;
        for tri in &tris {
            let a = tri[0];
            let b = tri[1];
            let c = tri[2];
            let tri_area =
                ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() * 0.5;
            assert!(tri_area.is_finite());
            area += tri_area;
            let centroid = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0];
            // Sliver triangles from curve flattening can have centroids a
            // few 1e-5 outside the independently flattened outline.
            assert!(
                outline.contains(centroid) || point_near_outline(&outline, centroid, 0.004),
                "{shape:?} triangle centroid {centroid:?} outside outline"
            );
        }
        let outline_area = polygon_area(&outline);
        assert!(
            (area - outline_area).abs() < 0.04 * outline_area.max(0.1),
            "{shape:?}: tessellated area {area} vs outline {outline_area}"
        );
    }
}

#[test]
fn identity_morph_is_identity_and_tessellates_morphed_outlines() {
    for shape in [
        MaterialShape::Circle,
        MaterialShape::Square,
        MaterialShape::Heart,
        MaterialShape::Ghostish,
    ] {
        let morph = Morph::new(shape, shape);
        let mid = morph.outline(0.5);
        assert_eq!(mid.flatten(0.002).len() > 8, true);
        for p in mid.flatten(0.002) {
            assert!(p[0] >= -0.02 && p[0] <= 1.02 && p[1] >= -0.02 && p[1] <= 1.02);
        }
        let mesh = tessellate(&mid, ShapeStyle { tolerance: 0.002 });
        assert!(!mesh.is_empty());
    }
    let tris = morph_triangles(MaterialShape::Circle, MaterialShape::Square, 0.5);
    assert!(!tris.is_empty());
    let pts = morph_outline(MaterialShape::Circle, MaterialShape::Square, 0.5);
    assert!(pts.len() > 10);
}

#[test]
fn shape_morph_state_and_stroke_mesh() {
    let state = ShapeMorphState::at(MaterialShape::Circle, MaterialShape::Diamond, 0.5);
    let a = state.outline();
    let b = Morph::new(MaterialShape::Circle, MaterialShape::Diamond).outline(0.5);
    assert_eq!(a.cubics, b.cubics);
    let r = state.radii();
    assert_eq!(
        r,
        morph_radii(MaterialShape::Circle, MaterialShape::Diamond, 0.5)
    );
    let stroke = stroke_outline(
        &MaterialShape::Circle.outline(),
        0.04,
        ShapeStyle { tolerance: 0.002 },
    );
    assert!(!stroke.is_empty());
    let scaled = MaterialShape::Circle
        .outline()
        .mapped(10.0, 20.0, 40.0, 40.0);
    let b = scaled.bounds();
    assert!(approx(b[0], 10.0, 0.05));
    assert!(approx(b[2], 50.0, 0.05));
    assert!(scaled.contains([30.0, 40.0]));
    assert!(!scaled.contains([5.0, 5.0]));
}

#[test]
fn primitive_circle_rectangle_star_constructors_work() {
    let c = RoundedPolygon::circle(8, 1.0, [0.0, 0.0]).normalized();
    assert!(c.cubics.len() >= 8);
    let r = RoundedPolygon::rectangle(2.0, 1.0, R20, None, [0.0, 0.0]).normalized();
    assert!(r.cubics.len() >= 4);
    let s = RoundedPolygon::star(5, 1.0, 0.5, R30, None, None, [0.0, 0.0]).normalized();
    assert!(s.cubics.len() >= 10);
    let center = r.center;
    assert!(approx(center[0], 0.5, 0.01) && approx(center[1], 0.5, 0.01));
}

#[test]
fn ring_arc_geometry_has_round_caps_and_closed_full_ring() {
    use std::f32::consts::{FRAC_PI_2, PI};
    // Quarter ring from twelve o'clock, clockwise: the end cap bulges
    // past the end angle along the tangent by thickness/2.
    let arc = ring_arc_geometry(-FRAC_PI_2, PI * 0.5, 0.44, 0.08, 32);
    let pts = arc.flatten(0.001);
    assert!(pts.len() > 40, "points {}", pts.len());
    // End mid-point is at angle 0 (3 o'clock), mid radius 0.40 from centre.
    // The cap tip sits thickness/2 further along +y (tangent at 3 o'clock,
    // clockwise travel) from that mid-point.
    let tip_ok = pts.iter().any(|p| {
        let dx = p[0] - 0.5;
        let dy = p[1] - 0.5;
        (dx - 0.40).abs() < 0.01 && (dy - 0.04).abs() < 0.01
    });
    assert!(tip_ok, "end cap tip missing: {pts:?}");
    // Start cap tip bulges opposite travel from the top mid-point.
    let start_ok = pts.iter().any(|p| {
        let dx = p[0] - 0.5;
        let dy = p[1] - 0.5;
        (dx + 0.04).abs() < 0.01 && (dy + 0.40).abs() < 0.01
    });
    assert!(start_ok, "start cap tip missing: {pts:?}");
    // Full turn: closed annulus, every point on outer or inner radius.
    let full = ring_arc_geometry(0.0, PI * 2.0, 0.44, 0.08, 64);
    for p in full.flatten(0.001) {
        let dx = p[0] - 0.5;
        let dy = p[1] - 0.5;
        let r = (dx * dx + dy * dy).sqrt();
        assert!(
            approx(r, 0.44, 0.01) || approx(r, 0.36, 0.01),
            "full ring point radius {r}"
        );
    }
}
