// SPDX-License-Identifier: Apache-2.0
//! Exact AndroidX feature-matching morph between Material shapes.

use super::*;

// ---------------------------------------------------------------------------
// Morph (exact AndroidX Morph port)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct MeasuredCubic {
    cubic: Cubic,
    start: f32,
    end: f32,
    measured_size: f32,
}

impl MeasuredCubic {
    fn new(cubic: Cubic, start: f32, end: f32) -> Self {
        Self {
            cubic,
            start,
            end,
            measured_size: measure_cubic(cubic),
        }
    }

    fn cut_at_progress(&self, cut_progress: f32) -> (Self, Self) {
        let bounded = cut_progress.clamp(self.start, self.end);
        let outline_size = self.end - self.start;
        let from_start = bounded - self.start;
        let relative = if outline_size > 0.0 {
            from_start / outline_size
        } else {
            0.0
        };
        let t = find_cubic_cut_point(self.cubic, relative * self.measured_size);
        let t = t.clamp(0.0, 1.0);
        let (c1, c2) = self.cubic.split(t);
        (
            Self::new(c1, self.start, bounded),
            Self::new(c2, bounded, self.end),
        )
    }
}

/// `LengthMeasurer` from AndroidX PolygonMeasure.kt (segments = 3).
fn closest_progress_to(cubic: Cubic, threshold: f32) -> (f32, f32) {
    let mut total = 0.0f32;
    let mut remainder = threshold;
    let mut prev = cubic.anchor0();
    for i in 1..=3 {
        let progress = i as f32 / 3.0;
        let point = cubic.point_on_curve(progress);
        let segment = distance(point[0] - prev[0], point[1] - prev[1]);
        if segment >= remainder {
            return (progress - (1.0 - remainder / segment) / 3.0, threshold);
        }
        remainder -= segment;
        total += segment;
        prev = point;
    }
    (1.0, total)
}

fn measure_cubic(cubic: Cubic) -> f32 {
    closest_progress_to(cubic, f32::INFINITY).1
}

fn find_cubic_cut_point(cubic: Cubic, measure: f32) -> f32 {
    closest_progress_to(cubic, measure).0
}

#[derive(Clone, Copy, Debug)]
struct MeasuredFeature {
    progress: f32,
    id: usize,
    convex: bool,
    rep: [f32; 2],
}

#[derive(Clone, Debug)]
struct MeasuredPolygon {
    features: Vec<MeasuredFeature>,
    cubics: Vec<MeasuredCubic>,
}

impl MeasuredPolygon {
    fn new(features: Vec<MeasuredFeature>, cubics: &[Cubic], outline_progress: &[f32]) -> Self {
        assert_eq!(outline_progress.len(), cubics.len() + 1);
        assert!((outline_progress[0] - 0.0).abs() < 1e-6);
        assert!((outline_progress[outline_progress.len() - 1] - 1.0).abs() < 1e-6);
        let mut measured_cubics = Vec::new();
        let mut start_progress = 0.0f32;
        for index in 0..cubics.len() {
            if outline_progress[index + 1] - outline_progress[index] > DISTANCE_EPSILON {
                measured_cubics.push(MeasuredCubic::new(
                    cubics[index],
                    start_progress,
                    outline_progress[index + 1],
                ));
                start_progress = outline_progress[index + 1];
            }
        }
        if let Some(last) = measured_cubics.last_mut() {
            last.end = 1.0;
        }
        Self {
            features,
            cubics: measured_cubics,
        }
    }

    fn measure_polygon(polygon: &RoundedPolygon) -> Self {
        let mut cubics = Vec::new();
        let mut feature_to_cubic: Vec<(usize, Feature)> = Vec::new();
        for (_feature_index, feature) in polygon.features.iter().enumerate() {
            for (cubic_index, cubic) in feature.cubics().iter().enumerate() {
                if feature.is_corner() && cubic_index == feature.cubics().len() / 2 {
                    feature_to_cubic.push((cubics.len(), feature.clone()));
                }
                cubics.push(*cubic);
            }
        }
        let mut measures = vec![0.0f32];
        for cubic in &cubics {
            let size = measure_cubic(*cubic).max(0.0);
            let last = *measures.last().unwrap();
            measures.push(last + size);
        }
        let total = *measures.last().unwrap_or(&0.0);
        let outline_progress: Vec<f32> = if total > 0.0 {
            measures.iter().map(|m| m / total).collect()
        } else {
            (0..=cubics.len())
                .map(|i| i as f32 / cubics.len().max(1) as f32)
                .collect()
        };
        let mut features = Vec::with_capacity(feature_to_cubic.len());
        for (ix, feature) in feature_to_cubic {
            let progress =
                positive_modulo((outline_progress[ix] + outline_progress[ix + 1]) / 2.0, 1.0);
            let convex = feature.is_convex().unwrap_or(false);
            features.push(MeasuredFeature {
                progress,
                id: features.len(),
                convex,
                rep: feature.representative_point(),
            });
        }
        MeasuredPolygon::new(features, &cubics, &outline_progress)
    }

    fn cut_and_shift(&self, cutting_point: f32) -> Self {
        if cutting_point < DISTANCE_EPSILON {
            return self.clone();
        }
        let target_index = self
            .cubics
            .iter()
            .position(|c| cutting_point >= c.start && cutting_point <= c.end)
            .unwrap_or(0);
        let target = self.cubics[target_index].clone();
        let (b1, b2) = target.cut_at_progress(cutting_point);
        let mut ret_cubics = Vec::with_capacity(self.cubics.len() + 1);
        ret_cubics.push(b2.cubic);
        for i in 1..self.cubics.len() {
            ret_cubics.push(self.cubics[(i + target_index) % self.cubics.len()].cubic);
        }
        ret_cubics.push(b1.cubic);
        let mut ret_outline_progress = Vec::with_capacity(self.cubics.len() + 2);
        for index in 0..self.cubics.len() + 2 {
            ret_outline_progress.push(if index == 0 {
                0.0
            } else if index == self.cubics.len() + 1 {
                1.0
            } else {
                let cubic_index = (target_index + index - 1) % self.cubics.len();
                positive_modulo(self.cubics[cubic_index].end - cutting_point, 1.0)
            });
        }
        // Keep monotonic outline progress; a tiny wrap rounding glitch should
        // not create a backward segment.
        for i in 1..ret_outline_progress.len() - 1 {
            if ret_outline_progress[i] < ret_outline_progress[i - 1] {
                ret_outline_progress[i] = ret_outline_progress[i - 1];
            }
            if ret_outline_progress[i] >= 1.0 {
                ret_outline_progress[i] = 1.0 - 1e-6;
            }
        }
        let new_features = self
            .features
            .iter()
            .map(|f| MeasuredFeature {
                progress: positive_modulo(f.progress - cutting_point, 1.0),
                ..*f
            })
            .collect();
        let _ = target_index;
        MeasuredPolygon::new(new_features, &ret_cubics, &ret_outline_progress)
    }
}

struct DoubleMapper {
    source: Vec<f32>,
    target: Vec<f32>,
}

impl DoubleMapper {
    fn new(mappings: &[(f32, f32)]) -> Self {
        let mut source: Vec<f32> = mappings.iter().map(|m| m.0).collect();
        let mut target: Vec<f32> = mappings.iter().map(|m| m.1).collect();
        if source.is_empty() {
            source = vec![0.0, 0.5];
            target = vec![0.0, 0.5];
        } else if source.len() == 1 {
            let (a, b) = mappings[0];
            source.push(positive_modulo(a + 0.5, 1.0));
            target.push(positive_modulo(b + 0.5, 1.0));
        }
        Self { source, target }
    }

    fn map(&self, x: f32) -> f32 {
        linear_map(&self.source, &self.target, x)
    }

    fn map_back(&self, x: f32) -> f32 {
        linear_map(&self.target, &self.source, x)
    }
}

fn progress_in_range(progress: f32, from: f32, to: f32) -> bool {
    if to >= from {
        progress >= from && progress <= to
    } else {
        progress >= from || progress <= to
    }
}

fn linear_map(x_values: &[f32], y_values: &[f32], x: f32) -> f32 {
    let n = x_values.len();
    assert!(n > 0);
    let segment_start = (0..n)
        .find(|&i| progress_in_range(x, x_values[i], x_values[(i + 1) % n]))
        .unwrap_or(0);
    let segment_end = (segment_start + 1) % n;
    let segment_size_x = positive_modulo(x_values[segment_end] - x_values[segment_start], 1.0);
    let segment_size_y = positive_modulo(y_values[segment_end] - y_values[segment_start], 1.0);
    let position = if segment_size_x < 0.001 {
        0.5
    } else {
        positive_modulo(x - x_values[segment_start], 1.0) / segment_size_x
    };
    positive_modulo(y_values[segment_start] + segment_size_y * position, 1.0)
}

fn progress_distance(a: f32, b: f32) -> f32 {
    let d = (a - b).abs();
    d.min(1.0 - d)
}

#[derive(Clone, Copy)]
struct DistanceVertex {
    distance: f32,
    f1: MeasuredFeature,
    f2: MeasuredFeature,
}

fn feature_dist_squared(f1: &MeasuredFeature, f2: &MeasuredFeature) -> f32 {
    if f1.convex != f2.convex {
        return f32::MAX;
    }
    distance_sq(f1.rep, f2.rep)
}

fn do_mapping(features1: &[MeasuredFeature], features2: &[MeasuredFeature]) -> Vec<(f32, f32)> {
    let mut vertices: Vec<DistanceVertex> = Vec::new();
    for f1 in features1 {
        for f2 in features2 {
            let d = feature_dist_squared(f1, f2);
            if d != f32::MAX {
                vertices.push(DistanceVertex {
                    distance: d,
                    f1: *f1,
                    f2: *f2,
                });
            }
        }
    }
    vertices.sort_by(|a, b| {
        a.distance
            .partial_cmp(&b.distance)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if vertices.is_empty() {
        return vec![(0.0, 0.0), (0.5, 0.5)];
    }
    if vertices.len() == 1 {
        let v = vertices[0];
        return vec![
            (v.f1.progress, v.f2.progress),
            (
                positive_modulo(v.f1.progress + 0.5, 1.0),
                positive_modulo(v.f2.progress + 0.5, 1.0),
            ),
        ];
    }
    let mut mapping: Vec<(f32, f32)> = Vec::new();
    let mut used_f1_ids = Vec::new();
    let mut used_f2_ids = Vec::new();
    for v in vertices {
        // Features are unique by id; ids are assigned in feature list order.
        if used_f1_ids.contains(&v.f1.id) || used_f2_ids.contains(&v.f2.id) {
            continue;
        }
        let pos = mapping
            .iter()
            .position(|m| m.0 >= v.f1.progress)
            .unwrap_or(mapping.len());
        // Duplicate progress is not expected; keep binary-search semantics.
        let insertion_index = pos;
        let n = mapping.len();
        if n >= 1 {
            let (before1, before2) = mapping[(insertion_index + n - 1) % n];
            let (after1, after2) = mapping[insertion_index % n];
            if progress_distance(v.f1.progress, before1) < DISTANCE_EPSILON
                || progress_distance(v.f1.progress, after1) < DISTANCE_EPSILON
                || progress_distance(v.f2.progress, before2) < DISTANCE_EPSILON
                || progress_distance(v.f2.progress, after2) < DISTANCE_EPSILON
            {
                continue;
            }
            if n > 1 && !progress_in_range(v.f2.progress, before2, after2) {
                continue;
            }
        }
        mapping.insert(insertion_index, (v.f1.progress, v.f2.progress));
        used_f1_ids.push(v.f1.id);
        used_f2_ids.push(v.f2.id);
    }
    if mapping.len() == 1 {
        let (a, b) = mapping[0];
        mapping.push((positive_modulo(a + 0.5, 1.0), positive_modulo(b + 0.5, 1.0)));
    }
    if mapping.is_empty() {
        return vec![(0.0, 0.0), (0.5, 0.5)];
    }
    mapping
}

fn feature_mapper(features1: &[MeasuredFeature], features2: &[MeasuredFeature]) -> DoubleMapper {
    // MeasuredPolygon::features already contains only Corner features (the
    // representative middle cubic of each corner).
    let mapping = do_mapping(features1, features2);
    DoubleMapper::new(&mapping)
}

fn match_polygons(p1: &RoundedPolygon, p2: &RoundedPolygon) -> Vec<(Cubic, Cubic)> {
    let measured1 = MeasuredPolygon::measure_polygon(p1);
    let measured2 = MeasuredPolygon::measure_polygon(p2);
    let double_mapper = feature_mapper(&measured1.features, &measured2.features);
    let polygon2_cut_point = double_mapper.map(0.0);
    let bs1 = &measured1;
    let bs2 = measured2.cut_and_shift(polygon2_cut_point);

    let mut ret = Vec::new();
    let mut i1 = 0usize;
    let mut i2 = 0usize;
    let mut b1 = bs1.cubics.get(i1).cloned();
    i1 += 1;
    let mut b2 = bs2.cubics.get(i2).cloned();
    i2 += 1;
    while b1.is_some() && b2.is_some() {
        let b1a = if i1 == bs1.cubics.len() {
            1.0
        } else {
            b1.as_ref().unwrap().end
        };
        let b2a = if i2 == bs2.cubics.len() {
            1.0
        } else {
            let b2_end = b2.as_ref().unwrap().end;
            double_mapper.map_back(positive_modulo(b2_end + polygon2_cut_point, 1.0))
        };
        let minb = b1a.min(b2a);
        let (seg1, newb1) = if b1a > minb + ANGLE_EPSILON {
            let (seg, newb) = b1.as_ref().unwrap().cut_at_progress(minb);
            (seg, Some(newb))
        } else {
            let seg = b1.take().unwrap();
            let next = bs1.cubics.get(i1).cloned();
            i1 += 1;
            (seg, next)
        };
        let (seg2, newb2) = if b2a > minb + ANGLE_EPSILON {
            let cut_progress = positive_modulo(double_mapper.map(minb) - polygon2_cut_point, 1.0);
            let (seg, newb) = b2.as_ref().unwrap().cut_at_progress(cut_progress);
            (seg, Some(newb))
        } else {
            let seg = b2.take().unwrap();
            let next = bs2.cubics.get(i2).cloned();
            i2 += 1;
            (seg, next)
        };
        ret.push((seg1.cubic, seg2.cubic));
        b1 = newb1;
        b2 = newb2;
    }
    // Floating point rounding in outline progress can leave one trailing
    // zero-length piece. Pair it with the matching endpoint rather than panic.
    while let Some(extra) = b1.take() {
        let anchor = extra.cubic.anchor0();
        ret.push((
            extra.cubic,
            Cubic::straight_line(anchor[0], anchor[1], anchor[0], anchor[1]),
        ));
        b1 = bs1.cubics.get(i1).cloned();
        i1 += 1;
    }
    while let Some(extra) = b2.take() {
        let anchor = extra.cubic.anchor0();
        ret.push((
            Cubic::straight_line(anchor[0], anchor[1], anchor[0], anchor[1]),
            extra.cubic,
        ));
        b2 = bs2.cubics.get(i2).cloned();
        i2 += 1;
    }
    ret
}

/// A real polygon morph between two Material shapes.
#[derive(Clone, Debug)]
pub struct Morph {
    /// Source shape for the transition.
    pub from: MaterialShape,
    /// Target shape for the transition.
    pub to: MaterialShape,
    matched: Vec<(Cubic, Cubic)>,
}

impl Morph {
    /// Builds matched cubic curves between the source and target shapes.
    pub fn new(from: MaterialShape, to: MaterialShape) -> Self {
        let start = from.polygon();
        let end = to.polygon();
        let matched = match_polygons(&start, &end);
        Self { from, to, matched }
    }

    /// Returns interpolated cubic curves at the supplied progress.
    pub fn cubics(&self, progress: f32) -> Vec<Cubic> {
        let mut result = Vec::new();
        let mut first_cubic: Option<Cubic> = None;
        let mut last_cubic: Option<Cubic> = None;
        for (a, b) in &self.matched {
            let mut points = [0.0f32; 8];
            for i in 0..8 {
                points[i] = interpolate(a.points[i], b.points[i], progress);
            }
            let cubic = Cubic::new(points);
            if first_cubic.is_none() {
                first_cubic = Some(cubic);
            }
            if let Some(last) = last_cubic {
                result.push(last);
            }
            last_cubic = Some(cubic);
        }
        if let (Some(last), Some(first)) = (last_cubic, first_cubic) {
            result.push(Cubic::from_points(
                last.anchor0(),
                last.control0(),
                last.control1(),
                first.anchor0(),
            ));
        }
        if result.is_empty() {
            let p = [0.5, 0.5];
            result.push(Cubic::from_points(p, p, p, p));
        }
        result
    }

    /// Samples the morphed outline at `progress` (`0` = from, `1` = to;
    /// values slightly outside `[0,1]` extrapolate). `progress` is not
    /// clamped, matching AndroidX `Morph.asCubics`.
    pub fn outline(&self, progress: f32) -> ShapeGeometry {
        ShapeGeometry::new(self.cubics(progress), [0.5, 0.5])
    }

    /// Builds the morphed geometry at the supplied progress.
    pub fn sample(&self, progress: f32) -> ShapeGeometry {
        self.outline(progress)
    }

    /// Samples the morph and rotates the result by `start_angle` degrees.
    pub fn outline_rotated(&self, progress: f32, start_angle: f32) -> ShapeGeometry {
        self.outline(progress).rotated(start_angle)
    }

    /// Returns the matched source and target curve pairs.
    pub fn matched_pairs(&self) -> &[(Cubic, Cubic)] {
        &self.matched
    }
}

/// Convenience pure helper: morph two shapes and return a flattened outline.
pub fn morph_outline(a: MaterialShape, b: MaterialShape, progress: f32) -> Vec<[f32; 2]> {
    Morph::new(a, b).outline(progress).flatten(0.001)
}

/// Convenience pure helper: morph two shapes and tessellate the result.
pub fn morph_triangles(a: MaterialShape, b: MaterialShape, progress: f32) -> Vec<[[f32; 2]; 3]> {
    let outline = Morph::new(a, b).outline(progress);
    tessellate_triangles(&outline, ShapeStyle::default())
}

/// Pure morph state used by UI code to map press/select transitions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeMorphState {
    /// Source shape for the transition.
    pub from: MaterialShape,
    /// Target shape for the transition.
    pub to: MaterialShape,
    /// Transition progress from `0.0` to `1.0`.
    pub progress: f32,
}

impl ShapeMorphState {
    /// Creates a morph state between the two shapes.
    pub fn new(from: MaterialShape, to: MaterialShape) -> Self {
        Self {
            from,
            to,
            progress: 0.0,
        }
    }

    /// Creates a morph state at the supplied progress.
    pub fn at(from: MaterialShape, to: MaterialShape, progress: f32) -> Self {
        Self { from, to, progress }
    }

    /// Returns the outline at the current progress.
    pub fn outline(&self) -> ShapeGeometry {
        Morph::new(self.from, self.to).outline(self.progress)
    }

    /// Returns sampled radii around the current outline.
    pub fn radii(&self) -> [f32; RADIAL_SAMPLES] {
        morph_radii(self.from, self.to, self.progress)
    }
}
