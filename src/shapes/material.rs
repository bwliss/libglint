// SPDX-License-Identifier: Apache-2.0
//! The 35 Material 3 Expressive shape definitions and their AndroidX outlines.

use super::*;

use super::radii::radii_table;

// ---------------------------------------------------------------------------
// Material shape library (35 shapes)
// ---------------------------------------------------------------------------

/// All 35 Material 3 Expressive shapes from `MaterialShapes.kt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MaterialShape {
    /// Circular outline.
    Circle,
    /// Square outline.
    Square,
    /// Slanted-sided outline.
    Slanted,
    /// Arch-shaped outline.
    Arch,
    /// Fan-shaped outline.
    Fan,
    /// Arrow-shaped outline.
    Arrow,
    /// Half-circle outline.
    SemiCircle,
    /// Oval outline.
    Oval,
    /// Pill-shaped outline.
    Pill,
    /// Triangle outline.
    Triangle,
    /// Diamond outline.
    Diamond,
    /// Clamshell outline.
    ClamShell,
    /// Pentagon outline.
    Pentagon,
    /// Gem-shaped outline.
    Gem,
    /// Sunny outline.
    Sunny,
    /// Many-pointed sunny outline.
    VerySunny,
    /// Four-sided cookie outline.
    Cookie4Sided,
    /// Six-sided cookie outline.
    Cookie6Sided,
    /// Seven-sided cookie outline.
    Cookie7Sided,
    /// Nine-sided cookie outline.
    Cookie9Sided,
    /// Twelve-sided cookie outline.
    Cookie12Sided,
    /// Ghost-shaped outline.
    Ghostish,
    /// Four-leaf clover outline.
    Clover4Leaf,
    /// Eight-leaf clover outline.
    Clover8Leaf,
    /// Burst outline.
    Burst,
    /// Soft burst outline.
    SoftBurst,
    /// Boom-shaped outline.
    Boom,
    /// Soft boom outline.
    SoftBoom,
    /// Flower outline.
    Flower,
    /// Puffy outline.
    Puffy,
    /// Puffy diamond outline.
    PuffyDiamond,
    /// Pixelated circle outline.
    PixelCircle,
    /// Pixelated triangle outline.
    PixelTriangle,
    /// Bun-shaped outline.
    Bun,
    /// Heart outline.
    Heart,
}

impl MaterialShape {
    /// All supported material shape values.
    pub const ALL: [MaterialShape; 35] = [
        MaterialShape::Circle,
        MaterialShape::Square,
        MaterialShape::Slanted,
        MaterialShape::Arch,
        MaterialShape::Fan,
        MaterialShape::Arrow,
        MaterialShape::SemiCircle,
        MaterialShape::Oval,
        MaterialShape::Pill,
        MaterialShape::Triangle,
        MaterialShape::Diamond,
        MaterialShape::ClamShell,
        MaterialShape::Pentagon,
        MaterialShape::Gem,
        MaterialShape::Sunny,
        MaterialShape::VerySunny,
        MaterialShape::Cookie4Sided,
        MaterialShape::Cookie6Sided,
        MaterialShape::Cookie7Sided,
        MaterialShape::Cookie9Sided,
        MaterialShape::Cookie12Sided,
        MaterialShape::Ghostish,
        MaterialShape::Clover4Leaf,
        MaterialShape::Clover8Leaf,
        MaterialShape::Burst,
        MaterialShape::SoftBurst,
        MaterialShape::Boom,
        MaterialShape::SoftBoom,
        MaterialShape::Flower,
        MaterialShape::Puffy,
        MaterialShape::PuffyDiamond,
        MaterialShape::PixelCircle,
        MaterialShape::PixelTriangle,
        MaterialShape::Bun,
        MaterialShape::Heart,
    ];

    /// Stable id matching Lucid's `ShapeRadii.js` keys / AndroidX names.
    pub const fn id(self) -> &'static str {
        match self {
            MaterialShape::Circle => "circle",
            MaterialShape::Square => "square",
            MaterialShape::Slanted => "slanted",
            MaterialShape::Arch => "arch",
            MaterialShape::Fan => "fan",
            MaterialShape::Arrow => "arrow",
            MaterialShape::SemiCircle => "semiCircle",
            MaterialShape::Oval => "oval",
            MaterialShape::Pill => "pill",
            MaterialShape::Triangle => "triangle",
            MaterialShape::Diamond => "diamond",
            MaterialShape::ClamShell => "clamShell",
            MaterialShape::Pentagon => "pentagon",
            MaterialShape::Gem => "gem",
            MaterialShape::Sunny => "sunny",
            MaterialShape::VerySunny => "verySunny",
            MaterialShape::Cookie4Sided => "cookie4",
            MaterialShape::Cookie6Sided => "cookie6",
            MaterialShape::Cookie7Sided => "cookie7",
            MaterialShape::Cookie9Sided => "cookie9",
            MaterialShape::Cookie12Sided => "cookie12",
            MaterialShape::Ghostish => "ghostish",
            MaterialShape::Clover4Leaf => "clover4",
            MaterialShape::Clover8Leaf => "clover8",
            MaterialShape::Burst => "burst",
            MaterialShape::SoftBurst => "softBurst",
            MaterialShape::Boom => "boom",
            MaterialShape::SoftBoom => "softBoom",
            MaterialShape::Flower => "flower",
            MaterialShape::Puffy => "puffy",
            MaterialShape::PuffyDiamond => "puffyDiamond",
            MaterialShape::PixelCircle => "pixelCircle",
            MaterialShape::PixelTriangle => "pixelTriangle",
            MaterialShape::Bun => "bun",
            MaterialShape::Heart => "heart",
        }
    }

    /// Human-facing Material name.
    pub const fn label(self) -> &'static str {
        match self {
            MaterialShape::Circle => "Circle",
            MaterialShape::Square => "Square",
            MaterialShape::Slanted => "Slanted",
            MaterialShape::Arch => "Arch",
            MaterialShape::Fan => "Fan",
            MaterialShape::Arrow => "Arrow",
            MaterialShape::SemiCircle => "Semi-circle",
            MaterialShape::Oval => "Oval",
            MaterialShape::Pill => "Pill",
            MaterialShape::Triangle => "Triangle",
            MaterialShape::Diamond => "Diamond",
            MaterialShape::ClamShell => "Clam shell",
            MaterialShape::Pentagon => "Pentagon",
            MaterialShape::Gem => "Gem",
            MaterialShape::Sunny => "Sunny",
            MaterialShape::VerySunny => "Very sunny",
            MaterialShape::Cookie4Sided => "4-sided cookie",
            MaterialShape::Cookie6Sided => "6-sided cookie",
            MaterialShape::Cookie7Sided => "7-sided cookie",
            MaterialShape::Cookie9Sided => "9-sided cookie",
            MaterialShape::Cookie12Sided => "12-sided cookie",
            MaterialShape::Ghostish => "Ghostish",
            MaterialShape::Clover4Leaf => "4-leaf clover",
            MaterialShape::Clover8Leaf => "8-leaf clover",
            MaterialShape::Burst => "Burst",
            MaterialShape::SoftBurst => "Soft burst",
            MaterialShape::Boom => "Boom",
            MaterialShape::SoftBoom => "Soft boom",
            MaterialShape::Flower => "Flower",
            MaterialShape::Puffy => "Puffy",
            MaterialShape::PuffyDiamond => "Puffy diamond",
            MaterialShape::PixelCircle => "Pixel circle",
            MaterialShape::PixelTriangle => "Pixel triangle",
            MaterialShape::Bun => "Bun",
            MaterialShape::Heart => "Heart",
        }
    }

    /// Parses `id()` plus snake_case aliases (e.g. `semi_circle`, `clam_shell`).
    pub fn from_id(id: &str) -> Option<Self> {
        let normalized: String = id
            .chars()
            .filter(|c| *c != '_' && *c != '-' && *c != ' ')
            .flat_map(|c| c.to_lowercase())
            .collect();
        Self::ALL.iter().copied().find(|s| {
            s.id()
                .chars()
                .flat_map(|c| c.to_lowercase())
                .collect::<String>()
                == normalized
        })
    }

    /// Builds this shape's exact normalized AndroidX polygon.
    pub fn polygon(self) -> RoundedPolygon {
        material_polygon(self).normalized()
    }

    /// Exact normalized cubic outline from the AndroidX rounded polygon.
    pub fn outline(self) -> ShapeGeometry {
        self.polygon().outline()
    }

    /// Exact normalized cubic outline rotated around its centroid.
    pub fn outline_rotated(self, start_angle_deg: f32) -> ShapeGeometry {
        self.outline().rotated(start_angle_deg)
    }

    /// The authoritative 144-sample polar radii (half-size normalized).
    pub fn radii(self) -> [f32; RADIAL_SAMPLES] {
        *radii_table(self)
    }

    /// Lucid-compatible Catmull-Rom outline from the radial table.
    pub fn radial_outline(self, rotation_radians: f32) -> ShapeGeometry {
        radial_outline(&self.radii(), rotation_radians)
    }
}

pub(super) const R15: CornerRounding = CornerRounding::new(0.15, 0.0);
pub(super) const R20: CornerRounding = CornerRounding::new(0.2, 0.0);
pub(super) const R30: CornerRounding = CornerRounding::new(0.3, 0.0);
pub(super) const R50: CornerRounding = CornerRounding::new(0.5, 0.0);
pub(super) const R100: CornerRounding = CornerRounding::new(1.0, 0.0);

struct PointNRound {
    o: [f32; 2],
    r: CornerRounding,
}

impl PointNRound {
    fn new(x: f32, y: f32, r: CornerRounding) -> Self {
        Self { o: [x, y], r }
    }
    fn sharp(x: f32, y: f32) -> Self {
        Self::new(x, y, CornerRounding::UNROUNDED)
    }
}

fn to_radians(degrees: f32) -> f32 {
    degrees / 360.0 * TWO_PI
}

fn rotate_degrees(p: [f32; 2], angle_deg: f32, center: [f32; 2]) -> [f32; 2] {
    let a = to_radians(angle_deg);
    let off = sub(p, center);
    [
        off[0] * a.cos() - off[1] * a.sin() + center[0],
        off[0] * a.sin() + off[1] * a.cos() + center[1],
    ]
}

fn angle_degrees(p: [f32; 2]) -> f32 {
    p[1].atan2(p[0]) * 180.0 / FLOAT_PI
}

fn rotate_about_origin(p: [f32; 2], degrees: f32) -> [f32; 2] {
    let a = degrees.to_radians();
    let (s, c) = (a.sin(), a.cos());
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

fn material_rotate(p: [f32; 2], degrees: f32) -> [f32; 2] {
    rotate_about_origin(p, degrees)
}

fn material_scale_y(p: [f32; 2], scale_y: f32) -> [f32; 2] {
    [p[0], p[1] * scale_y]
}

fn do_repeat(
    points: &[PointNRound],
    reps: usize,
    center: [f32; 2],
    mirroring: bool,
) -> Vec<PointNRound> {
    let mut out = Vec::new();
    if mirroring {
        let angles: Vec<f32> = points
            .iter()
            .map(|p| angle_degrees(sub(p.o, center)))
            .collect();
        let distances: Vec<f32> = points
            .iter()
            .map(|p| {
                let d = sub(p.o, center);
                distance(d[0], d[1])
            })
            .collect();
        let actual_reps = reps * 2;
        let section_angle = 360.0 / actual_reps as f32;
        for it in 0..actual_reps {
            for index in 0..points.len() {
                let i = if it % 2 == 0 {
                    index
                } else {
                    points.len() - 1 - index
                };
                if i > 0 || it % 2 == 0 {
                    let angle_deg = section_angle * it as f32
                        + if it % 2 == 0 {
                            angles[i]
                        } else {
                            section_angle - angles[i] + 2.0 * angles[0]
                        };
                    let a = to_radians(angle_deg);
                    let final_point = add(scale([a.cos(), a.sin()], distances[i]), center);
                    out.push(PointNRound {
                        o: final_point,
                        r: points[i].r,
                    });
                }
            }
        }
    } else {
        let np = points.len();
        for it in 0..np * reps {
            let point = rotate_degrees(
                points[it % np].o,
                (it / np) as f32 * 360.0 / reps as f32,
                center,
            );
            out.push(PointNRound {
                o: point,
                r: points[it % np].r,
            });
        }
    }
    out
}

fn custom_polygon(
    points: &[PointNRound],
    reps: usize,
    center: [f32; 2],
    mirroring: bool,
) -> RoundedPolygon {
    let actual = do_repeat(points, reps, center, mirroring);
    let vertices: Vec<[f32; 2]> = actual.iter().map(|p| p.o).collect();
    let rounding: Vec<CornerRounding> = actual.iter().map(|p| p.r).collect();
    RoundedPolygon::from_vertices(&vertices, &rounding, Some(center))
}

fn pr(x: f32, y: f32, radius: f32) -> PointNRound {
    PointNRound::new(x, y, CornerRounding::new(radius, 0.0))
}
fn prs(x: f32, y: f32, radius: f32, smoothing: f32) -> PointNRound {
    PointNRound::new(x, y, CornerRounding::new(radius, smoothing))
}

fn material_polygon(shape: MaterialShape) -> RoundedPolygon {
    match shape {
        MaterialShape::Circle => RoundedPolygon::circle(10, 1.0, [0.0, 0.0]),
        MaterialShape::Square => RoundedPolygon::rectangle(1.0, 1.0, R30, None, [0.0, 0.0]),
        MaterialShape::Slanted => custom_polygon(
            &[
                prs(0.926, 0.970, 0.189, 0.811),
                prs(-0.021, 0.967, 0.187, 0.057),
            ],
            2,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::Arch => RoundedPolygon::from_num_vertices(
            4,
            1.0,
            [0.0, 0.0],
            CornerRounding::UNROUNDED,
            Some(&[R100, R100, R20, R20]),
        )
        .transformed(&|p| material_rotate(p, -135.0)),
        MaterialShape::Fan => custom_polygon(
            &[
                prs(1.004, 1.000, 0.148, 0.417),
                pr(0.000, 1.000, 0.151),
                pr(0.000, -0.003, 0.148),
                pr(0.978, 0.020, 0.803),
            ],
            1,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::Arrow => custom_polygon(
            &[
                pr(0.500, 0.892, 0.313),
                pr(-0.216, 1.050, 0.207),
                prs(0.499, -0.160, 0.215, 1.0),
                pr(1.225, 1.060, 0.211),
            ],
            1,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::SemiCircle => RoundedPolygon::rectangle(
            1.6,
            1.0,
            CornerRounding::UNROUNDED,
            Some(&[R20, R20, R100, R100]),
            [0.0, 0.0],
        ),
        MaterialShape::Oval => RoundedPolygon::circle(10, 1.0, [0.0, 0.0])
            .transformed(&|p| material_scale_y(p, 0.64))
            .transformed(&|p| material_rotate(p, -45.0)),
        MaterialShape::Pill => custom_polygon(
            &[
                pr(0.961, 0.039, 0.426),
                PointNRound::sharp(1.001, 0.428),
                pr(1.000, 0.609, 1.0),
            ],
            2,
            [0.5, 0.5],
            true,
        ),
        MaterialShape::Triangle => RoundedPolygon::from_num_vertices(3, 1.0, [0.0, 0.0], R20, None)
            .transformed(&|p| material_rotate(p, -90.0)),
        MaterialShape::Diamond => custom_polygon(
            &[prs(0.500, 1.096, 0.151, 0.524), pr(0.040, 0.500, 0.159)],
            2,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::ClamShell => custom_polygon(
            &[
                pr(0.171, 0.841, 0.159),
                pr(-0.020, 0.500, 0.140),
                pr(0.170, 0.159, 0.159),
            ],
            2,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::Pentagon => custom_polygon(
            &[
                pr(0.500, -0.009, 0.172),
                pr(1.030, 0.365, 0.164),
                pr(0.828, 0.970, 0.169),
            ],
            1,
            [0.5, 0.5],
            true,
        ),
        MaterialShape::Gem => custom_polygon(
            &[
                prs(0.499, 1.023, 0.241, 0.778),
                pr(-0.005, 0.792, 0.208),
                pr(0.073, 0.258, 0.228),
                pr(0.433, 0.000, 0.491),
            ],
            1,
            [0.5, 0.5],
            true,
        ),
        MaterialShape::Sunny => RoundedPolygon::star(8, 1.0, 0.8, R15, None, None, [0.0, 0.0]),
        MaterialShape::VerySunny => custom_polygon(
            &[pr(0.500, 1.080, 0.085), pr(0.358, 0.843, 0.085)],
            8,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::Cookie4Sided => custom_polygon(
            &[pr(1.237, 1.236, 0.258), pr(0.500, 0.918, 0.233)],
            4,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::Cookie6Sided => custom_polygon(
            &[pr(0.723, 0.884, 0.394), pr(0.500, 1.099, 0.398)],
            6,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::Cookie7Sided => {
            RoundedPolygon::star(7, 1.0, 0.75, R50, None, None, [0.0, 0.0])
                .transformed(&|p| material_rotate(p, -90.0))
        }
        MaterialShape::Cookie9Sided => {
            RoundedPolygon::star(9, 1.0, 0.8, R50, None, None, [0.0, 0.0])
                .transformed(&|p| material_rotate(p, -90.0))
        }
        MaterialShape::Cookie12Sided => {
            RoundedPolygon::star(12, 1.0, 0.8, R50, None, None, [0.0, 0.0])
                .transformed(&|p| material_rotate(p, -90.0))
        }
        MaterialShape::Ghostish => custom_polygon(
            &[
                pr(0.500, 0.000, 1.0),
                pr(1.000, 0.000, 1.0),
                prs(1.000, 1.140, 0.254, 0.106),
                pr(0.575, 0.906, 0.253),
            ],
            1,
            [0.5, 0.5],
            true,
        ),
        MaterialShape::Clover4Leaf => custom_polygon(
            &[PointNRound::sharp(0.500, 0.074), pr(0.725, -0.099, 0.476)],
            4,
            [0.5, 0.5],
            true,
        ),
        MaterialShape::Clover8Leaf => custom_polygon(
            &[PointNRound::sharp(0.500, 0.036), pr(0.758, -0.101, 0.209)],
            8,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::Burst => custom_polygon(
            &[pr(0.500, -0.006, 0.006), pr(0.592, 0.158, 0.006)],
            12,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::SoftBurst => custom_polygon(
            &[pr(0.193, 0.277, 0.053), pr(0.176, 0.055, 0.053)],
            10,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::Boom => custom_polygon(
            &[pr(0.457, 0.296, 0.007), pr(0.500, -0.051, 0.007)],
            15,
            [0.5, 0.5],
            false,
        ),
        MaterialShape::SoftBoom => custom_polygon(
            &[
                PointNRound::sharp(0.733, 0.454),
                pr(0.839, 0.437, 0.532),
                prs(0.949, 0.449, 0.439, 1.0),
                pr(0.998, 0.478, 0.174),
            ],
            16,
            [0.5, 0.5],
            true,
        ),
        MaterialShape::Flower => custom_polygon(
            &[
                PointNRound::sharp(0.370, 0.187),
                pr(0.416, 0.049, 0.381),
                pr(0.479, 0.001, 0.095),
            ],
            8,
            [0.5, 0.5],
            true,
        ),
        MaterialShape::Puffy => custom_polygon(
            &[
                PointNRound::sharp(0.500, 0.053),
                pr(0.545, -0.040, 0.405),
                pr(0.670, -0.035, 0.426),
                pr(0.717, 0.066, 0.574),
                PointNRound::sharp(0.722, 0.128),
                pr(0.777, 0.002, 0.360),
                pr(0.914, 0.149, 0.660),
                pr(0.926, 0.289, 0.660),
                PointNRound::sharp(0.881, 0.346),
                pr(0.940, 0.344, 0.126),
                pr(1.003, 0.437, 0.255),
            ],
            2,
            [0.5, 0.5],
            true,
        )
        .transformed(&|p| material_scale_y(p, 0.742)),
        MaterialShape::PuffyDiamond => custom_polygon(
            &[
                pr(0.870, 0.130, 0.146),
                PointNRound::sharp(0.818, 0.357),
                pr(1.000, 0.332, 0.853),
            ],
            4,
            [0.5, 0.5],
            true,
        ),
        MaterialShape::PixelCircle => custom_polygon(
            &[
                PointNRound::sharp(0.500, 0.000),
                PointNRound::sharp(0.704, 0.000),
                PointNRound::sharp(0.704, 0.065),
                PointNRound::sharp(0.843, 0.065),
                PointNRound::sharp(0.843, 0.148),
                PointNRound::sharp(0.926, 0.148),
                PointNRound::sharp(0.926, 0.296),
                PointNRound::sharp(1.000, 0.296),
            ],
            2,
            [0.5, 0.5],
            true,
        ),
        MaterialShape::PixelTriangle => custom_polygon(
            &[
                PointNRound::sharp(0.110, 0.500),
                PointNRound::sharp(0.113, 0.000),
                PointNRound::sharp(0.287, 0.000),
                PointNRound::sharp(0.287, 0.087),
                PointNRound::sharp(0.421, 0.087),
                PointNRound::sharp(0.421, 0.170),
                PointNRound::sharp(0.560, 0.170),
                PointNRound::sharp(0.560, 0.265),
                PointNRound::sharp(0.674, 0.265),
                PointNRound::sharp(0.675, 0.344),
                PointNRound::sharp(0.789, 0.344),
                PointNRound::sharp(0.789, 0.439),
                PointNRound::sharp(0.888, 0.439),
            ],
            1,
            [0.5, 0.5],
            true,
        ),
        MaterialShape::Bun => custom_polygon(
            &[
                PointNRound::sharp(0.796, 0.500),
                pr(0.853, 0.518, 1.0),
                pr(0.992, 0.631, 1.0),
                pr(0.968, 1.000, 1.0),
            ],
            2,
            [0.5, 0.5],
            true,
        ),
        MaterialShape::Heart => custom_polygon(
            &[
                pr(0.500, 0.268, 0.016),
                pr(0.792, -0.066, 0.958),
                pr(1.064, 0.276, 1.0),
                pr(0.501, 0.946, 0.129),
            ],
            1,
            [0.5, 0.5],
            true,
        ),
    }
}
