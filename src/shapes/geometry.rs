// SPDX-License-Identifier: Apache-2.0
//! Exact AndroidX cubic geometry: curves, features, rounded polygons and tessellation.

use super::*;

/// Corner rounding definition matching `androidx.graphics.shapes.CornerRounding`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CornerRounding {
    /// Corner radius in logical pixels.
    pub radius: f32,
    /// Antialiasing width around the edge.
    pub smoothing: f32,
}

impl CornerRounding {
    /// Corner rounding with zero radius and smoothing.
    pub const UNROUNDED: Self = Self {
        radius: 0.0,
        smoothing: 0.0,
    };

    /// Creates a new corner rounding.
    pub const fn new(radius: f32, smoothing: f32) -> Self {
        Self { radius, smoothing }
    }
}

impl Default for CornerRounding {
    fn default() -> Self {
        Self::UNROUNDED
    }
}

/// A single cubic Bezier: `[anchor0.x, anchor0.y, control0.x, control0.y,
/// control1.x, control1.y, anchor1.x, anchor1.y]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cubic {
    /// Control points in drawing order.
    pub points: [f32; 8],
}

impl Cubic {
    /// Creates a new cubic curve.
    pub const fn new(points: [f32; 8]) -> Self {
        Self { points }
    }

    /// Builds the cubic curve from points.
    pub const fn from_points(
        anchor0: [f32; 2],
        control0: [f32; 2],
        control1: [f32; 2],
        anchor1: [f32; 2],
    ) -> Self {
        Self {
            points: [
                anchor0[0],
                anchor0[1],
                control0[0],
                control0[1],
                control1[0],
                control1[1],
                anchor1[0],
                anchor1[1],
            ],
        }
    }

    /// Builds a cubic representation of a straight line segment.
    pub fn straight_line(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self::new([
            x0,
            y0,
            interpolate(x0, x1, 1.0 / 3.0),
            interpolate(y0, y1, 1.0 / 3.0),
            interpolate(x0, x1, 2.0 / 3.0),
            interpolate(y0, y1, 2.0 / 3.0),
            x1,
            y1,
        ])
    }

    /// Builds a cubic representation of a circular arc.
    pub fn circular_arc(center_x: f32, center_y: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let p0d = direction(x0 - center_x, y0 - center_y);
        let p1d = direction(x1 - center_x, y1 - center_y);
        let rotated_p0 = rotate90(p0d);
        let rotated_p1 = rotate90(p1d);
        let clockwise = dot(rotated_p0, [x1 - center_x, y1 - center_y]) >= 0.0;
        let cosa = dot(p0d, p1d);
        if cosa > 0.999 {
            return Self::straight_line(x0, y0, x1, y1);
        }
        let k = distance(x0 - center_x, y0 - center_y) * 4.0 / 3.0
            * ((2.0 * (1.0 - cosa)).sqrt() - (1.0 - cosa * cosa).max(0.0).sqrt())
            / (1.0 - cosa)
            * if clockwise { 1.0 } else { -1.0 };
        Self::new([
            x0,
            y0,
            x0 + rotated_p0[0] * k,
            y0 + rotated_p0[1] * k,
            x1 - rotated_p1[0] * k,
            y1 - rotated_p1[1] * k,
            x1,
            y1,
        ])
    }

    #[inline]
    /// Returns the starting anchor point.
    pub fn anchor0(&self) -> [f32; 2] {
        [self.points[0], self.points[1]]
    }

    #[inline]
    /// Returns the first control point.
    pub fn control0(&self) -> [f32; 2] {
        [self.points[2], self.points[3]]
    }

    #[inline]
    /// Returns the second control point.
    pub fn control1(&self) -> [f32; 2] {
        [self.points[4], self.points[5]]
    }

    #[inline]
    /// Returns the ending anchor point.
    pub fn anchor1(&self) -> [f32; 2] {
        [self.points[6], self.points[7]]
    }

    #[inline]
    /// Returns the point at the supplied curve progress.
    pub fn point_on_curve(&self, t: f32) -> [f32; 2] {
        let u = 1.0 - t;
        let p = &self.points;
        [
            p[0] * (u * u * u)
                + p[2] * (3.0 * t * u * u)
                + p[4] * (3.0 * t * t * u)
                + p[6] * (t * t * t),
            p[1] * (u * u * u)
                + p[3] * (3.0 * t * u * u)
                + p[5] * (3.0 * t * t * u)
                + p[7] * (t * t * t),
        ]
    }

    #[inline]
    /// Returns whether the curve endpoints coincide.
    pub fn zero_length(&self) -> bool {
        (self.points[0] - self.points[6]).abs() < DISTANCE_EPSILON
            && (self.points[1] - self.points[7]).abs() < DISTANCE_EPSILON
    }

    /// Splits the curve at progress `t`.
    pub fn split(&self, t: f32) -> (Self, Self) {
        let u = 1.0 - t;
        let p = self.point_on_curve(t);
        let a0 = self.anchor0();
        let c0 = self.control0();
        let c1 = self.control1();
        let a1 = self.anchor1();
        let left = Self::from_points(
            a0,
            interpolate_point(a0, c0, t),
            [
                a0[0] * u * u + c0[0] * 2.0 * u * t + c1[0] * t * t,
                a0[1] * u * u + c0[1] * 2.0 * u * t + c1[1] * t * t,
            ],
            p,
        );
        let right = Self::from_points(
            p,
            [
                c0[0] * u * u + c1[0] * 2.0 * u * t + a1[0] * t * t,
                c0[1] * u * u + c1[1] * 2.0 * u * t + a1[1] * t * t,
            ],
            interpolate_point(c1, a1, t),
            a1,
        );
        (left, right)
    }

    /// Returns the curve with its endpoints reversed.
    pub fn reversed(&self) -> Self {
        Self::from_points(
            self.anchor1(),
            self.control1(),
            self.control0(),
            self.anchor0(),
        )
    }

    /// Returns the curve after transforming each control point.
    pub fn transformed(&self, f: &dyn Fn([f32; 2]) -> [f32; 2]) -> Self {
        let mut points = [0.0f32; 8];
        for i in 0..4 {
            let p = f([self.points[i * 2], self.points[i * 2 + 1]]);
            points[i * 2] = p[0];
            points[i * 2 + 1] = p[1];
        }
        Self::new(points)
    }

    /// Axis-aligned bounds `[left, top, right, bottom]`.
    pub fn calculate_bounds(&self, approximate: bool) -> [f32; 4] {
        if self.zero_length() {
            let p = self.anchor0();
            return [p[0], p[1], p[0], p[1]];
        }
        let a0 = self.anchor0();
        let c0 = self.control0();
        let c1 = self.control1();
        let a1 = self.anchor1();
        let mut min_x = a0[0].min(a1[0]);
        let mut min_y = a0[1].min(a1[1]);
        let mut max_x = a0[0].max(a1[0]);
        let mut max_y = a0[1].max(a1[1]);
        if approximate {
            min_x = min_x.min(c0[0]).min(c1[0]);
            min_y = min_y.min(c0[1]).min(c1[1]);
            max_x = max_x.max(c0[0]).max(c1[0]);
            max_y = max_y.max(c0[1]).max(c1[1]);
            return [min_x, min_y, max_x, max_y];
        }
        let solve = |a0: f32, c0: f32, c1: f32, a1: f32, min: &mut f32, max: &mut f32| {
            let a = -a0 + 3.0 * c0 - 3.0 * c1 + a1;
            let b = 2.0 * a0 - 4.0 * c0 + 2.0 * c1;
            let c = -a0 + c0;
            let update = |t: f32, min: &mut f32, max: &mut f32| {
                if (0.0..=1.0).contains(&t) {
                    let value = self.point_on_curve(t);
                    let v = if a0 == self.points[0] && c0 == self.points[2] {
                        value[0]
                    } else {
                        value[1]
                    };
                    *min = min.min(v);
                    *max = max.max(v);
                }
            };
            if a.abs() < DISTANCE_EPSILON {
                if b != 0.0 {
                    update(2.0 * c / (-2.0 * b), min, max);
                }
            } else {
                let disc = b * b - 4.0 * a * c;
                if disc >= 0.0 {
                    let s = disc.sqrt();
                    update((-b + s) / (2.0 * a), min, max);
                    update((-b - s) / (2.0 * a), min, max);
                }
            }
        };
        solve(a0[0], c0[0], c1[0], a1[0], &mut min_x, &mut max_x);
        solve(a0[1], c0[1], c1[1], a1[1], &mut min_y, &mut max_y);
        [min_x, min_y, max_x, max_y]
    }
}

/// A feature groups cubics into an edge or a (convex/concave) corner.
#[derive(Clone, Debug, PartialEq)]
pub enum Feature {
    /// A straight boundary described by cubic Bézier segments.
    Edge {
        /// Curves that form the edge.
        cubics: Vec<Cubic>,
    },
    /// A boundary turn described by cubic Bézier segments.
    Corner {
        /// Curves that form the corner.
        cubics: Vec<Cubic>,
        /// Whether the corner bulges outward from the shape.
        convex: bool,
    },
}

impl Feature {
    /// Returns the cubic segments that form this feature.
    pub fn cubics(&self) -> &[Cubic] {
        match self {
            Feature::Edge { cubics } | Feature::Corner { cubics, .. } => cubics,
        }
    }

    /// Returns whether this feature is a corner.
    pub fn is_corner(&self) -> bool {
        matches!(self, Feature::Corner { .. })
    }

    /// Returns corner convexity, or `None` for an edge.
    pub fn is_convex(&self) -> Option<bool> {
        match self {
            Feature::Corner { convex, .. } => Some(*convex),
            Feature::Edge { .. } => None,
        }
    }

    pub(super) fn transformed(&self, f: &dyn Fn([f32; 2]) -> [f32; 2]) -> Self {
        let cubics = self.cubics().iter().map(|c| c.transformed(f)).collect();
        match self {
            Feature::Edge { .. } => Feature::Edge { cubics },
            Feature::Corner { convex, .. } => Feature::Corner {
                cubics,
                convex: *convex,
            },
        }
    }

    pub(super) fn representative_point(&self) -> [f32; 2] {
        let first = self.cubics().first().expect("feature has cubics");
        let last = self.cubics().last().expect("feature has cubics");
        let a = first.anchor0();
        let b = last.anchor1();
        [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
    }
}

struct RoundedCorner {
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    d1: [f32; 2],
    d2: [f32; 2],
    corner_radius: f32,
    smoothing: f32,
    expected_round_cut: f32,
    center: [f32; 2],
}

impl RoundedCorner {
    fn new(p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], rounding: CornerRounding) -> Self {
        let v01 = sub(p0, p1);
        let v21 = sub(p2, p1);
        let d01 = distance(v01[0], v01[1]);
        let d21 = distance(v21[0], v21[1]);
        if d01 > 0.0 && d21 > 0.0 {
            let d1 = scale(v01, 1.0 / d01);
            let d2 = scale(v21, 1.0 / d21);
            let corner_radius = rounding.radius;
            let smoothing = rounding.smoothing;
            let cos_angle = dot(d1, d2);
            let sin_angle = (1.0 - cos_angle * cos_angle).max(0.0).sqrt();
            let expected_round_cut = if sin_angle > 1e-3 {
                corner_radius * (cos_angle + 1.0) / sin_angle
            } else {
                0.0
            };
            Self {
                p0,
                p1,
                p2,
                d1,
                d2,
                corner_radius,
                smoothing,
                expected_round_cut,
                center: [0.0, 0.0],
            }
        } else {
            Self {
                p0,
                p1,
                p2,
                d1: [0.0, 0.0],
                d2: [0.0, 0.0],
                corner_radius: 0.0,
                smoothing: 0.0,
                expected_round_cut: 0.0,
                center: [0.0, 0.0],
            }
        }
    }

    #[inline]
    fn expected_cut(&self) -> f32 {
        (1.0 + self.smoothing) * self.expected_round_cut
    }

    fn calculate_actual_smoothing(&self, allowed_cut: f32) -> f32 {
        let expected_cut = self.expected_cut();
        if allowed_cut > expected_cut {
            self.smoothing
        } else if allowed_cut > self.expected_round_cut {
            self.smoothing * (allowed_cut - self.expected_round_cut)
                / (expected_cut - self.expected_round_cut)
        } else {
            0.0
        }
    }

    fn compute_flanking_curve(
        &self,
        actual_round_cut: f32,
        actual_smoothing: f32,
        corner: [f32; 2],
        side_start: [f32; 2],
        circle_segment_intersection: [f32; 2],
        other_circle_segment_intersection: [f32; 2],
        circle_center: [f32; 2],
        actual_r: f32,
    ) -> Cubic {
        let side_direction = direction_of(sub(side_start, corner));
        let curve_start = add(
            corner,
            scale(side_direction, actual_round_cut * (1.0 + actual_smoothing)),
        );
        let p = interpolate_point(
            circle_segment_intersection,
            scale(
                add(
                    circle_segment_intersection,
                    other_circle_segment_intersection,
                ),
                0.5,
            ),
            actual_smoothing,
        );
        let curve_end = add(
            circle_center,
            scale(direction_of(sub(p, circle_center)), actual_r),
        );
        let circle_tangent = rotate90(sub(curve_end, circle_center));
        let anchor_end = line_intersection(side_start, side_direction, curve_end, circle_tangent)
            .unwrap_or(circle_segment_intersection);
        let anchor_start = scale(add(curve_start, scale(anchor_end, 2.0)), 1.0 / 3.0);
        Cubic::from_points(curve_start, anchor_start, anchor_end, curve_end)
    }

    fn get_cubics(&mut self, allowed_cut0: f32, allowed_cut1: f32) -> Vec<Cubic> {
        let allowed_cut = allowed_cut0.min(allowed_cut1);
        if self.expected_round_cut < DISTANCE_EPSILON
            || allowed_cut < DISTANCE_EPSILON
            || self.corner_radius < DISTANCE_EPSILON
        {
            self.center = self.p1;
            return vec![Cubic::straight_line(
                self.p1[0], self.p1[1], self.p1[0], self.p1[1],
            )];
        }
        let actual_round_cut = allowed_cut.min(self.expected_round_cut);
        let actual_smoothing0 = self.calculate_actual_smoothing(allowed_cut0);
        let actual_smoothing1 = self.calculate_actual_smoothing(allowed_cut1);
        let actual_r = self.corner_radius * actual_round_cut / self.expected_round_cut;
        let center_distance = (actual_r * actual_r + actual_round_cut * actual_round_cut).sqrt();
        self.center = add(
            self.p1,
            scale(
                direction_of(scale(add(self.d1, self.d2), 0.5)),
                center_distance,
            ),
        );
        let circle_intersection0 = add(self.p1, scale(self.d1, actual_round_cut));
        let circle_intersection2 = add(self.p1, scale(self.d2, actual_round_cut));
        let flanking0 = self.compute_flanking_curve(
            actual_round_cut,
            actual_smoothing0,
            self.p1,
            self.p0,
            circle_intersection0,
            circle_intersection2,
            self.center,
            actual_r,
        );
        let flanking2 = self
            .compute_flanking_curve(
                actual_round_cut,
                actual_smoothing1,
                self.p1,
                self.p2,
                circle_intersection2,
                circle_intersection0,
                self.center,
                actual_r,
            )
            .reversed();
        let arc = Cubic::circular_arc(
            self.center[0],
            self.center[1],
            flanking0.anchor1()[0],
            flanking0.anchor1()[1],
            flanking2.anchor0()[0],
            flanking2.anchor0()[1],
        );
        vec![flanking0, arc, flanking2]
    }
}

fn line_intersection(p0: [f32; 2], d0: [f32; 2], p1: [f32; 2], d1: [f32; 2]) -> Option<[f32; 2]> {
    let rotated_d1 = rotate90(d1);
    let den = dot(d0, rotated_d1);
    if den.abs() < DISTANCE_EPSILON {
        return None;
    }
    let num = dot(sub(p1, p0), rotated_d1);
    if den.abs() < DISTANCE_EPSILON * num.abs() {
        return None;
    }
    let k = num / den;
    Some(add(p0, scale(d0, k)))
}

fn calculate_center(vertices: &[[f32; 2]]) -> [f32; 2] {
    let mut x = 0.0;
    let mut y = 0.0;
    for v in vertices {
        x += v[0];
        y += v[1];
    }
    let n = vertices.len() as f32;
    [x / n, y / n]
}

fn build_cubics(features: &[Feature], center: [f32; 2]) -> Vec<Cubic> {
    let mut result = Vec::new();
    let mut first_cubic: Option<Cubic> = None;
    let mut last_cubic: Option<Cubic> = None;
    let mut first_feature_split_start: Option<Vec<Cubic>> = None;
    let mut first_feature_split_end: Option<Vec<Cubic>> = None;
    if let Some(Feature::Corner { cubics, .. }) = features.first() {
        if cubics.len() == 3 {
            let (start, end) = cubics[1].split(0.5);
            first_feature_split_start = Some(vec![cubics[0], start]);
            first_feature_split_end = Some(vec![end, cubics[2]]);
        }
    }
    for i in 0..=features.len() {
        let feature_cubics: &[Cubic] = if i == 0 && first_feature_split_end.is_some() {
            first_feature_split_end.as_deref().unwrap()
        } else if i == features.len() {
            match first_feature_split_start.as_deref() {
                Some(c) => c,
                None => break,
            }
        } else {
            features[i].cubics()
        };
        for cubic in feature_cubics {
            if !cubic.zero_length() {
                if let Some(last) = last_cubic {
                    result.push(last);
                }
                last_cubic = Some(*cubic);
                if first_cubic.is_none() {
                    first_cubic = Some(*cubic);
                }
            } else if let Some(last) = last_cubic.as_mut() {
                last.points[6] = cubic.anchor1()[0];
                last.points[7] = cubic.anchor1()[1];
            }
        }
    }
    if let (Some(last), Some(first)) = (last_cubic, first_cubic) {
        result.push(Cubic::from_points(
            last.anchor0(),
            last.control0(),
            last.control1(),
            first.anchor0(),
        ));
    } else {
        result.push(Cubic::from_points(center, center, center, center));
    }
    result
}

/// A rounded polygon in the AndroidX `androidx.graphics.shapes` model.
#[derive(Clone, Debug, PartialEq)]
pub struct RoundedPolygon {
    /// Edges and corners that form the outline.
    pub features: Vec<Feature>,
    /// Center point in logical coordinates.
    pub center: [f32; 2],
    /// Cubic segments that form the polygon outline.
    pub cubics: Vec<Cubic>,
}

impl RoundedPolygon {
    /// Builds a rounded polygon from edge and corner features.
    pub fn from_features(features: Vec<Feature>, center: Option<[f32; 2]>) -> Self {
        let center = center.unwrap_or_else(|| {
            let mut anchors = Vec::new();
            for feature in &features {
                for cubic in feature.cubics() {
                    anchors.push(cubic.anchor0());
                }
            }
            calculate_center(&anchors)
        });
        let cubics = build_cubics(&features, center);
        Self {
            features,
            center,
            cubics,
        }
    }

    /// AndroidX vertex constructor with per-vertex rounding (and optional center).
    pub fn from_vertices(
        vertices: &[[f32; 2]],
        per_vertex_rounding: &[CornerRounding],
        center: Option<[f32; 2]>,
    ) -> Self {
        assert!(
            vertices.len() >= 3,
            "Polygons must have at least 3 vertices"
        );
        assert_eq!(
            per_vertex_rounding.len(),
            vertices.len(),
            "perVertexRounding must match vertex count"
        );
        let n = vertices.len();
        let mut rounded_corners = Vec::with_capacity(n);
        for i in 0..n {
            let prev = vertices[(i + n - 1) % n];
            let curr = vertices[i];
            let next = vertices[(i + 1) % n];
            rounded_corners.push(RoundedCorner::new(prev, curr, next, per_vertex_rounding[i]));
        }
        let mut cut_adjusts = Vec::with_capacity(n);
        for ix in 0..n {
            let expected_round_cut = rounded_corners[ix].expected_round_cut
                + rounded_corners[(ix + 1) % n].expected_round_cut;
            let expected_cut =
                rounded_corners[ix].expected_cut() + rounded_corners[(ix + 1) % n].expected_cut();
            let side_size = distance(
                vertices[ix][0] - vertices[(ix + 1) % n][0],
                vertices[ix][1] - vertices[(ix + 1) % n][1],
            );
            if expected_round_cut > side_size {
                cut_adjusts.push((side_size / expected_round_cut, 0.0));
            } else if expected_cut > side_size {
                cut_adjusts.push((
                    1.0,
                    (side_size - expected_round_cut) / (expected_cut - expected_round_cut),
                ));
            } else {
                cut_adjusts.push((1.0, 1.0));
            }
        }
        let mut corners = Vec::with_capacity(n);
        for i in 0..n {
            let mut allowed_cuts = [0.0f32; 2];
            for delta in 0..2 {
                let (round_cut_ratio, cut_ratio) = cut_adjusts[(i + n - 1 + delta) % n];
                allowed_cuts[delta] = rounded_corners[i].expected_round_cut * round_cut_ratio
                    + (rounded_corners[i].expected_cut() - rounded_corners[i].expected_round_cut)
                        * cut_ratio;
            }
            corners.push(rounded_corners[i].get_cubics(allowed_cuts[0], allowed_cuts[1]));
        }
        let mut features = Vec::with_capacity(n * 2);
        for i in 0..n {
            let prev_vertex = vertices[(i + n - 1) % n];
            let curr_vertex = vertices[i];
            let next_vertex = vertices[(i + 1) % n];
            let is_convex = convex(prev_vertex, curr_vertex, next_vertex);
            features.push(Feature::Corner {
                cubics: corners[i].clone(),
                convex: is_convex,
            });
            let next_first = &corners[(i + 1) % n][0];
            let last = &corners[i][corners[i].len() - 1];
            let a = last.anchor1();
            let b = next_first.anchor0();
            features.push(Feature::Edge {
                cubics: vec![Cubic::straight_line(a[0], a[1], b[0], b[1])],
            });
        }
        Self::from_features(features, center)
    }

    /// Builds a regular rounded polygon with the requested vertex count.
    pub fn from_num_vertices(
        num_vertices: usize,
        radius: f32,
        center: [f32; 2],
        rounding: CornerRounding,
        per_vertex_rounding: Option<&[CornerRounding]>,
    ) -> Self {
        assert!(num_vertices >= 3, "Polygons must have at least 3 vertices");
        let mut vertices = Vec::with_capacity(num_vertices);
        for i in 0..num_vertices {
            let v = radial_to_cartesian(radius, FLOAT_PI / num_vertices as f32 * 2.0 * i as f32);
            vertices.push(add(v, center));
        }
        let rounding = match per_vertex_rounding {
            Some(r) => r.to_vec(),
            None => vec![rounding; num_vertices],
        };
        Self::from_vertices(&vertices, &rounding, Some(center))
    }

    /// AndroidX `circle()` primitive.
    pub fn circle(num_vertices: usize, radius: f32, center: [f32; 2]) -> Self {
        assert!(
            num_vertices >= 3,
            "Circle must have at least three vertices"
        );
        let theta = FLOAT_PI / num_vertices as f32;
        let polygon_radius = radius / theta.cos();
        Self::from_num_vertices(
            num_vertices,
            polygon_radius,
            center,
            CornerRounding::new(radius, 0.0),
            None,
        )
    }

    /// AndroidX `rectangle()` primitive.
    pub fn rectangle(
        width: f32,
        height: f32,
        rounding: CornerRounding,
        per_vertex_rounding: Option<&[CornerRounding]>,
        center: [f32; 2],
    ) -> Self {
        let left = center[0] - width / 2.0;
        let top = center[1] - height / 2.0;
        let right = center[0] + width / 2.0;
        let bottom = center[1] + height / 2.0;
        let vertices = [[right, bottom], [left, bottom], [left, top], [right, top]];
        let rounding = match per_vertex_rounding {
            Some(r) => r.to_vec(),
            None => vec![rounding; 4],
        };
        Self::from_vertices(&vertices, &rounding, Some(center))
    }

    /// AndroidX `star()` primitive.
    pub fn star(
        num_vertices_per_radius: usize,
        radius: f32,
        inner_radius: f32,
        rounding: CornerRounding,
        inner_rounding: Option<CornerRounding>,
        per_vertex_rounding: Option<&[CornerRounding]>,
        center: [f32; 2],
    ) -> Self {
        assert!(
            radius > 0.0 && inner_radius > 0.0,
            "Star radii must both be greater than 0"
        );
        assert!(
            inner_radius < radius,
            "innerRadius must be less than radius"
        );
        let rounding_list = if per_vertex_rounding.is_none() && inner_rounding.is_some() {
            let mut list = Vec::with_capacity(num_vertices_per_radius * 2);
            for _ in 0..num_vertices_per_radius {
                list.push(rounding);
                list.push(inner_rounding.unwrap());
            }
            Some(list)
        } else {
            per_vertex_rounding.map(|r| r.to_vec())
        };
        let mut vertices = Vec::with_capacity(num_vertices_per_radius * 2);
        for i in 0..num_vertices_per_radius {
            let outer = radial_to_cartesian(
                radius,
                FLOAT_PI / num_vertices_per_radius as f32 * 2.0 * i as f32,
            );
            vertices.push(add(outer, center));
            let inner = radial_to_cartesian(
                inner_radius,
                FLOAT_PI / num_vertices_per_radius as f32 * (2.0 * i as f32 + 1.0),
            );
            vertices.push(add(inner, center));
        }
        let rounding_list = rounding_list.unwrap_or_else(|| vec![rounding; vertices.len()]);
        Self::from_vertices(&vertices, &rounding_list, Some(center))
    }

    /// Returns the polygon after transforming its control points.
    pub fn transformed(&self, f: &dyn Fn([f32; 2]) -> [f32; 2]) -> Self {
        let features = self
            .features
            .iter()
            .map(|feat| feat.transformed(f))
            .collect();
        let center = f(self.center);
        Self::from_features(features, Some(center))
    }

    /// Returns polygon bounds, with an optional fast approximation.
    pub fn calculate_bounds(&self, approximate: bool) -> [f32; 4] {
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for cubic in &self.cubics {
            let b = cubic.calculate_bounds(approximate);
            min_x = min_x.min(b[0]);
            min_y = min_y.min(b[1]);
            max_x = max_x.max(b[2]);
            max_y = max_y.max(b[3]);
        }
        [min_x, min_y, max_x, max_y]
    }

    /// Returns bounds that contain every curve point.
    pub fn calculate_max_bounds(&self) -> [f32; 4] {
        let mut max_dist_sq = 0.0f32;
        for cubic in &self.cubics {
            let anchor_dist = {
                let a = cubic.anchor0();
                distance_sq(a, self.center)
            };
            let mid = cubic.point_on_curve(0.5);
            let mid_dist = distance_sq(mid, self.center);
            max_dist_sq = max_dist_sq.max(anchor_dist).max(mid_dist);
        }
        let dist = max_dist_sq.sqrt();
        [
            self.center[0] - dist,
            self.center[1] - dist,
            self.center[0] + dist,
            self.center[1] + dist,
        ]
    }

    /// Moves and scales the polygon into `(0,0)..(1,1)`, centred if bounds are
    /// not square. This is the AndroidX `normalized()` transform, fitted to
    /// exact cubic bounds rather than control-point bounds so every shape's
    /// actual outline fills the unit square and matches the Lucid/ShapeRadii
    /// sampling convention (all 28 reference tables agree to 1e-4).
    pub fn normalized(&self) -> Self {
        let bounds = self.calculate_bounds(false);
        let width = bounds[2] - bounds[0];
        let height = bounds[3] - bounds[1];
        let side = width.max(height);
        let offset_x = (side - width) / 2.0 - bounds[0];
        let offset_y = (side - height) / 2.0 - bounds[1];
        self.transformed(&|p| [(p[0] + offset_x) / side, (p[1] + offset_y) / side])
    }

    /// Returns the polygon outline as shape geometry.
    pub fn outline(&self) -> ShapeGeometry {
        ShapeGeometry {
            cubics: self.cubics.clone(),
            center: self.center,
        }
    }
}

// ---------------------------------------------------------------------------
// ShapeGeometry / outline helpers
// ---------------------------------------------------------------------------

/// Normalized closed shape outline as cubic Beziers in the unit square.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeGeometry {
    /// Cubic segments that form the outline.
    pub cubics: Vec<Cubic>,
    /// Center point in logical coordinates.
    pub center: [f32; 2],
}

/// Alias requested by the shape API (`sample -> ShapeOutline`).
pub type ShapeOutline = ShapeGeometry;

/// Normalized stroked-ring sector outline (unit square, centre 0.5,0.5)
/// with **round caps** at both ends: the outline runs along the outer arc,
/// wraps a semicircle of radius `thickness/2` around the end mid-point,
/// returns along the inner arc and wraps the start cap. Angles follow the
/// screen convention (radians, clockwise positive, `-π/2` is twelve
/// o'clock). A sweep of a full turn or more yields a closed annulus with
/// no caps. `steps` subdivides the arc; callers size it so chords stay
/// ≲2px at the painted size.
pub fn ring_arc_geometry(
    start_rad: f32,
    sweep_rad: f32,
    outer_r: f32,
    thickness: f32,
    steps: usize,
) -> ShapeGeometry {
    let center = [0.5f32, 0.5f32];
    let thickness = thickness.clamp(0.001, outer_r.max(0.001));
    let inner_r = (outer_r - thickness).max(0.001);
    let half_t = thickness * 0.5;
    let mid_r = (outer_r + inner_r) * 0.5;
    let steps = steps.clamp(2, 1024);
    let pt = |angle: f32, r: f32| [center[0] + r * angle.cos(), center[1] + r * angle.sin()];
    let mut points: Vec<[f32; 2]> = Vec::new();
    let sweep = sweep_rad;
    if sweep.abs() >= std::f32::consts::TAU - 1e-4 {
        for i in 0..steps {
            points.push(pt(start_rad + sweep * i as f32 / steps as f32, outer_r));
        }
        for i in (0..steps).rev() {
            points.push(pt(start_rad + sweep * i as f32 / steps as f32, inner_r));
        }
    } else {
        let end = start_rad + sweep;
        for i in 0..=steps {
            points.push(pt(start_rad + sweep * i as f32 / steps as f32, outer_r));
        }
        // End cap: outer -> inner around the end mid-point, bulging along
        // the direction of travel.
        let dir = if sweep >= 0.0 { 1.0f32 } else { -1.0f32 };
        let cap_steps = 8usize;
        let (re, ce, se) = (end.cos(), end.sin(), end);
        let _ = se;
        let rad_e = [re, ce];
        let tan_e = [-ce * dir, re * dir];
        let mid_e = pt(end, mid_r);
        for i in 1..cap_steps {
            let a = std::f32::consts::PI * i as f32 / cap_steps as f32;
            points.push([
                mid_e[0] + half_t * (rad_e[0] * a.cos() + tan_e[0] * a.sin()),
                mid_e[1] + half_t * (rad_e[1] * a.cos() + tan_e[1] * a.sin()),
            ]);
        }
        for i in (0..=steps).rev() {
            points.push(pt(start_rad + sweep * i as f32 / steps as f32, inner_r));
        }
        // Start cap: inner -> outer around the start mid-point, bulging
        // opposite the direction of travel.
        let rad_s = [start_rad.cos(), start_rad.sin()];
        let tan_s = [-rad_s[1] * dir, rad_s[0] * dir];
        let mid_s = pt(start_rad, mid_r);
        for i in 1..cap_steps {
            let a = std::f32::consts::PI * i as f32 / cap_steps as f32;
            points.push([
                mid_s[0] + half_t * (-rad_s[0] * a.cos() - tan_s[0] * a.sin()),
                mid_s[1] + half_t * (-rad_s[1] * a.cos() - tan_s[1] * a.sin()),
            ]);
        }
    }
    points.push(points[0]);
    let mut cubics = Vec::with_capacity(points.len());
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if (a[0] - b[0]).abs() > 1e-7 || (a[1] - b[1]).abs() > 1e-7 {
            cubics.push(Cubic::straight_line(a[0], a[1], b[0], b[1]));
        }
    }
    ShapeGeometry::new(cubics, center)
}

impl ShapeGeometry {
    /// Builds shape geometry from cubic segments and a center point.
    pub fn new(cubics: Vec<Cubic>, center: [f32; 2]) -> Self {
        Self { cubics, center }
    }

    /// Flattens the cubics into a closed polyline (no duplicated closing point).
    pub fn flatten(&self, tolerance: f32) -> Vec<[f32; 2]> {
        let tolerance = tolerance.max(1e-6);
        let mut out: Vec<[f32; 2]> = Vec::new();
        for cubic in &self.cubics {
            if cubic.zero_length() {
                continue;
            }
            let start = cubic.anchor0();
            if out.is_empty() {
                out.push(start);
            }
            flatten_cubic(*cubic, tolerance, 0, &mut out);
        }
        if out.len() > 1 {
            let first = out[0];
            let last = out[out.len() - 1];
            if distance_sq(first, last) < 1e-12 {
                out.pop();
            }
        }
        out
    }

    /// Returns the geometry bounds as `[x, y, width, height]`.
    pub fn bounds(&self) -> [f32; 4] {
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for cubic in &self.cubics {
            let b = cubic.calculate_bounds(false);
            min_x = min_x.min(b[0]);
            min_y = min_y.min(b[1]);
            max_x = max_x.max(b[2]);
            max_y = max_y.max(b[3]);
        }
        [min_x, min_y, max_x, max_y]
    }

    /// Affine map from normalized `(0..1)` coordinates into a target box.
    pub fn mapped(&self, x: f32, y: f32, w: f32, h: f32) -> Self {
        let f = |p: [f32; 2]| [x + p[0] * w, y + p[1] * h];
        Self {
            cubics: self.cubics.iter().map(|c| c.transformed(&f)).collect(),
            center: f(self.center),
        }
    }

    /// Rotates the outline around its centroid by `degrees` (y-down, so
    /// positive angles turn clockwise on screen, matching AndroidX Matrix).
    pub fn rotated(&self, degrees: f32) -> Self {
        if degrees == 0.0 {
            return self.clone();
        }
        let rad = degrees.to_radians();
        let (s, c) = (rad.sin(), rad.cos());
        let center = self.center;
        let f = |p: [f32; 2]| {
            let dx = p[0] - center[0];
            let dy = p[1] - center[1];
            [center[0] + dx * c - dy * s, center[1] + dx * s + dy * c]
        };
        Self {
            cubics: self.cubics.iter().map(|cu| cu.transformed(&f)).collect(),
            center,
        }
    }

    /// Even-odd containment test against a flattened outline.
    pub fn contains(&self, point: [f32; 2]) -> bool {
        let poly = self.flatten(0.001);
        if poly.len() < 3 {
            return false;
        }
        let mut inside = false;
        let mut j = poly.len() - 1;
        for i in 0..poly.len() {
            let a = poly[i];
            let b = poly[j];
            if (a[1] > point[1]) != (b[1] > point[1]) {
                let x = (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0];
                if point[0] < x {
                    inside = !inside;
                }
            }
            j = i;
        }
        inside
    }

    /// Polar radii sampled around `(0.5, 0.5)` at `samples` evenly spaced
    /// angles, normalized so the half-size equals 1 (Lucid/ShapeRadii
    /// convention). The first sample is at angle 0 (+x, 3 o'clock).
    pub fn radial_profile(&self, samples: usize) -> Vec<f32> {
        let poly = self.flatten(2e-5);
        if poly.len() < 3 {
            return vec![0.0; samples];
        }
        let center = [0.5, 0.5];
        let mut radii = Vec::with_capacity(samples);
        for i in 0..samples {
            let theta = i as f32 / samples as f32 * TWO_PI;
            let dir = [theta.cos(), theta.sin()];
            let mut best = 0.0f32;
            for j in 0..poly.len() {
                let a = poly[j];
                let b = poly[(j + 1) % poly.len()];
                let e = sub(b, a);
                let denom = dir[0] * e[1] - dir[1] * e[0];
                if denom.abs() < 1e-12 {
                    continue;
                }
                let rel = sub(a, center);
                let t = (rel[0] * e[1] - rel[1] * e[0]) / denom;
                let u = (rel[0] * dir[1] - rel[1] * dir[0]) / denom;
                if t > 0.0 && (-1e-6..=1.0 + 1e-6).contains(&u) {
                    best = best.max(t);
                }
            }
            radii.push(best * 2.0);
        }
        radii
    }
}

fn flatten_cubic(cubic: Cubic, tolerance: f32, depth: u32, out: &mut Vec<[f32; 2]>) {
    let p0 = cubic.anchor0();
    let p1 = cubic.control0();
    let p2 = cubic.control1();
    let p3 = cubic.anchor1();
    let flat_enough = depth >= 15
        || (point_line_distance(p1, p0, p3) <= tolerance
            && point_line_distance(p2, p0, p3) <= tolerance);
    if flat_enough {
        out.push(p3);
    } else {
        let (a, b) = cubic.split(0.5);
        flatten_cubic(a, tolerance, depth + 1, out);
        flatten_cubic(b, tolerance, depth + 1, out);
    }
}

fn point_line_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let ab = sub(b, a);
    let len = distance(ab[0], ab[1]);
    if len < 1e-12 {
        return distance(sub(p, a)[0], sub(p, a)[1]);
    }
    let ap = sub(p, a);
    (ap[0] * ab[1] - ap[1] * ab[0]).abs() / len
}

/// Builds the closed Catmull-Rom cubic outline from 144 polar radii, matching
/// Lucid's `Shapes.js` `svg()` formula (centered at 0.5,0.5, halved radius).
pub fn radial_outline(radii: &[f32], rotation: f32) -> ShapeGeometry {
    let n = radii.len().max(1);
    let pts: Vec<[f32; 2]> = (0..n)
        .map(|i| {
            let theta = i as f32 / n as f32 * TWO_PI + rotation;
            [
                0.5 + 0.5 * radii[i] * theta.cos(),
                0.5 + 0.5 * radii[i] * theta.sin(),
            ]
        })
        .collect();
    let mut cubics = Vec::with_capacity(n);
    for j in 0..n {
        let p0 = pts[(j + n - 1) % n];
        let p1 = pts[j];
        let p2 = pts[(j + 1) % n];
        let p3 = pts[(j + 2) % n];
        let c1 = [p1[0] + (p2[0] - p0[0]) / 6.0, p1[1] + (p2[1] - p0[1]) / 6.0];
        let c2 = [p2[0] - (p3[0] - p1[0]) / 6.0, p2[1] - (p3[1] - p1[1]) / 6.0];
        cubics.push(Cubic::from_points(p1, c1, c2, p2));
    }
    ShapeGeometry::new(cubics, [0.5, 0.5])
}

/// Polar points for `radii` in a `size x size` square, matching `Shapes.js`.
pub fn radial_points(radii: &[f32], size: f32, rotation: f32) -> Vec<[f32; 2]> {
    let n = radii.len();
    let c = size / 2.0;
    let r = size / 2.0;
    (0..n)
        .map(|i| {
            let theta = i as f32 / n as f32 * TWO_PI + rotation;
            [
                c + r * radii[i] * theta.cos(),
                c + r * radii[i] * theta.sin(),
            ]
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Tessellation
// ---------------------------------------------------------------------------

/// Style controlling CPU tessellation of a shape outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeStyle {
    /// Maximum flattening distance in the outline's coordinate space.
    pub tolerance: f32,
}

impl Default for ShapeStyle {
    fn default() -> Self {
        Self { tolerance: 0.01 }
    }
}

/// Indexed triangle mesh produced by lyon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapeMesh {
    /// Vertex positions in drawing order.
    pub vertices: Vec<[f32; 2]>,
    /// Triangle indices into `vertices`.
    pub indices: Vec<u32>,
}

impl ShapeMesh {
    /// Returns whether the mesh has no vertices.
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Returns the number of triangles in the mesh.
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Returns the mesh as triangle vertex triples.
    pub fn triangles(&self) -> Vec<[[f32; 2]; 3]> {
        self.indices
            .chunks_exact(3)
            .map(|tri| {
                [
                    self.vertices[tri[0] as usize],
                    self.vertices[tri[1] as usize],
                    self.vertices[tri[2] as usize],
                ]
            })
            .collect()
    }
}

fn build_path(outline: &ShapeGeometry) -> Option<Path> {
    let first = outline.cubics.iter().find(|c| !c.zero_length())?;
    let mut builder = Path::builder();
    let a0 = first.anchor0();
    builder.begin(lyon::math::point(a0[0], a0[1]));
    for cubic in &outline.cubics {
        if cubic.zero_length() {
            continue;
        }
        let c0 = cubic.control0();
        let c1 = cubic.control1();
        let a1 = cubic.anchor1();
        builder.cubic_bezier_to(
            lyon::math::point(c0[0], c0[1]),
            lyon::math::point(c1[0], c1[1]),
            lyon::math::point(a1[0], a1[1]),
        );
    }
    builder.end(true);
    Some(builder.build())
}

/// Tessellates a filled outline into triangles using lyon.
pub fn tessellate(outline: &ShapeGeometry, style: ShapeStyle) -> ShapeMesh {
    let Some(path) = build_path(outline) else {
        return ShapeMesh::default();
    };
    let mut geometry: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
    let mut tessellator = FillTessellator::new();
    let options = FillOptions::tolerance(style.tolerance.max(1e-5))
        .with_fill_rule(lyon::path::FillRule::NonZero);
    let result = tessellator.tessellate_path(
        &path,
        &options,
        &mut BuffersBuilder::new(&mut geometry, |v: FillVertex| {
            let p = v.position();
            [p.x, p.y]
        }),
    );
    if result.is_err() {
        return ShapeMesh::default();
    }
    ShapeMesh {
        vertices: geometry.vertices,
        indices: geometry.indices,
    }
}

/// Tessellates a centered stroke around the outline (used for shape borders).
pub fn stroke_outline(outline: &ShapeGeometry, width: f32, style: ShapeStyle) -> ShapeMesh {
    if width <= 0.0 || !width.is_finite() {
        return ShapeMesh::default();
    }
    let Some(path) = build_path(outline) else {
        return ShapeMesh::default();
    };
    let mut geometry: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
    let mut tessellator = StrokeTessellator::new();
    let options = StrokeOptions::default()
        .with_line_width(width)
        .with_tolerance(style.tolerance.max(1e-5));
    let result = tessellator.tessellate_path(
        &path,
        &options,
        &mut BuffersBuilder::new(&mut geometry, |v: StrokeVertex| {
            let p = v.position();
            [p.x, p.y]
        }),
    );
    if result.is_err() {
        return ShapeMesh::default();
    }
    ShapeMesh {
        vertices: geometry.vertices,
        indices: geometry.indices,
    }
}

/// Convenience: fill tessellation returning plain triangles.
pub fn tessellate_triangles(outline: &ShapeGeometry, style: ShapeStyle) -> Vec<[[f32; 2]; 3]> {
    tessellate(outline, style).triangles()
}

