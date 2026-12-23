// SPDX-License-Identifier: Apache-2.0
//! Material 3 Expressive shapes and real polygon morphing.
//!
//! # Provenance
//!
//! The rounded-polygon model is a direct Rust port of AndroidX
//! `androidx.graphics.shapes` at commit
//! `76d3cab9d8df4fbe186c49e98319aa6c94dcd5e0` (2026-12-18), Apache-2.0:
//! `RoundedPolygon.kt`, `CornerRounding.kt`, `Shapes.kt`, `Cubic.kt`,
//! `Morph.kt`, `Features.kt`, `FeatureMapping.kt`, `FloatMapping.kt`,
//! `PolygonMeasure.kt`, `Point.kt` and `Utils.kt`. The 35 shape definitions
//! are ported from Material 3's `MaterialShapes.kt` at the same commit.
//!
//! For the 28 shapes present in the frozen Lucid reference
//! (`lucidui/ShapeRadii.js`, generated from the same AndroidX outlines at
//! 144 equally spaced angles), the exact sampled radii table is embedded
//! below and is authoritative for [`MaterialShape::radii`] /
//! [`morph_radii`]. The seven remaining shapes (`Boom`, `SoftBoom`,
//! `PuffyDiamond`, `PixelCircle`, `PixelTriangle`, `Bun`, `Heart`) are
//! sampled from their ported AndroidX cubic outlines with the same 144-ray
//! polar formula, so all 35 shapes expose the same radial interface.
//!
//! Two geometry paths are available:
//!
//! * [`RoundedPolygon`] / [`ShapeGeometry`] — exact AndroidX cubic Beziers,
//!   normalized into the unit square (`(0,0)..(1,1)`), used by the renderer
//!   and by [`Morph`] (AndroidX feature-matching morph).
//! * [`MaterialShape::radii`] / [`morph_radii`] / [`radial_outline`] —
//!   Lucid-compatible 144-sample polar radii and linear radial morph with a
//!   closed Catmull-Rom cubic outline.
//!
//! `Morph` implements the real AndroidX `Morph` algorithm (feature mapping,
//! measured outline progress, cubic splitting and matched cubic
//! interpolation), not a radius or bounding-box fake.
//!
//! # Renderer order
//!
//! [`crate::shapes`] is consumed by `src/render.rs`; shape items draw after
//! rounded rectangles and before images, marks and text:
//! `rects -> shapes -> images -> marks -> compact_marks -> text`.

use std::sync::OnceLock;

use lyon::path::Path;
use lyon::tessellation::{
    BuffersBuilder, FillOptions, FillTessellator, FillVertex, StrokeOptions, StrokeTessellator,
    StrokeVertex, VertexBuffers,
};

/// Number of radial samples used for rounded shape outlines.
pub const RADIAL_SAMPLES: usize = 144;

const DISTANCE_EPSILON: f32 = 1e-4;
const ANGLE_EPSILON: f32 = 1e-6;
const FLOAT_PI: f32 = std::f32::consts::PI;
const TWO_PI: f32 = 2.0 * std::f32::consts::PI;

// ---------------------------------------------------------------------------
// Core math / AndroidX.graphics.shapes port
// ---------------------------------------------------------------------------

#[inline]
fn distance(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

#[inline]
fn distance_sq(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

#[inline]
fn interpolate(a: f32, b: f32, f: f32) -> f32 {
    (1.0 - f) * a + f * b
}

#[inline]
fn interpolate_point(a: [f32; 2], b: [f32; 2], f: f32) -> [f32; 2] {
    [interpolate(a[0], b[0], f), interpolate(a[1], b[1], f)]
}

#[inline]
fn positive_modulo(num: f32, m: f32) -> f32 {
    ((num % m) + m) % m
}

#[inline]
fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

#[inline]
fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

#[inline]
fn scale(a: [f32; 2], s: f32) -> [f32; 2] {
    [a[0] * s, a[1] * s]
}

#[inline]
fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

#[inline]
fn rotate90(a: [f32; 2]) -> [f32; 2] {
    [-a[1], a[0]]
}

#[inline]
fn clockwise(a: [f32; 2], b: [f32; 2]) -> bool {
    a[0] * b[1] - a[1] * b[0] > 0.0
}

fn direction(x: f32, y: f32) -> [f32; 2] {
    let d = distance(x, y);
    assert!(d > 0.0, "Can't get the direction of a 0-length vector");
    [x / d, y / d]
}

#[inline]
fn direction_of(a: [f32; 2]) -> [f32; 2] {
    direction(a[0], a[1])
}

fn radial_to_cartesian(radius: f32, angle: f32) -> [f32; 2] {
    [radius * angle.cos(), radius * angle.sin()]
}

fn convex(previous: [f32; 2], current: [f32; 2], next: [f32; 2]) -> bool {
    clockwise(sub(current, previous), sub(next, current))
}


mod geometry;
mod material;
mod morph;
mod radii;

pub use geometry::*;
pub use material::*;
pub use morph::*;
pub use radii::*;

#[cfg(test)]
mod tests;

/// Linear radial morph matching Lucid `Shapes.mix()`.
pub fn morph_radii(from: MaterialShape, to: MaterialShape, progress: f32) -> [f32; RADIAL_SAMPLES] {
    let a = from.radii();
    let b = to.radii();
    let mut out = [0.0f32; RADIAL_SAMPLES];
    for i in 0..RADIAL_SAMPLES {
        out[i] = names::mix(a[i], b[i], progress);
    }
    out
}

mod names {
    #[inline]
    pub fn mix(a: f32, b: f32, f: f32) -> f32 {
        a + (b - a) * f
    }
}
