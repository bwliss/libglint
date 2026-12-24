// SPDX-License-Identifier: Apache-2.0
//! Lightweight logical-pixel layout helpers for building Glint interfaces.

use crate::render::Rect;

/// Insets from the four edges of a box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    /// Top inset in logical pixels.
    pub top: f32,
    /// Right inset in logical pixels.
    pub right: f32,
    /// Bottom inset in logical pixels.
    pub bottom: f32,
    /// Left inset in logical pixels.
    pub left: f32,
}

impl Insets {
    /// Creates insets from each edge.
    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }
    /// Uniform inset on all edges.
    pub const fn all(value: f32) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }
    /// Horizontal and vertical insets.
    pub const fn symmetric(horizontal: f32, vertical: f32) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }
    /// Inset a rectangle, clamping to non-negative dimensions.
    pub fn inset(&self, rect: Rect) -> Rect {
        let w = (rect.w - self.left - self.right).max(0.0);
        let h = (rect.h - self.top - self.bottom).max(0.0);
        Rect::new(rect.x + self.left, rect.y + self.top, w, h)
    }
}

/// Align a child size inside a parent rect on each axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    /// Place the child at the leading edge.
    Start,
    /// Center the child on the axis.
    Center,
    /// Place the child at the trailing edge.
    End,
    /// Expand the child to fill the available axis.
    Stretch,
}

/// Returns a child rect of `width` by `height` aligned within `area`.
pub fn align_rect(area: Rect, width: f32, height: f32, horizontal: Align, vertical: Align) -> Rect {
    let x = match horizontal {
        Align::Start => area.x,
        Align::Center => area.x + (area.w - width) * 0.5,
        Align::End => area.x + area.w - width,
        Align::Stretch => area.x,
    };
    let y = match vertical {
        Align::Start => area.y,
        Align::Center => area.y + (area.h - height) * 0.5,
        Align::End => area.y + area.h - height,
        Align::Stretch => area.y,
    };
    let w = if horizontal == Align::Stretch {
        area.w
    } else {
        width
    };
    let h = if vertical == Align::Stretch {
        area.h
    } else {
        height
    };
    Rect::new(x, y, w, h)
}

/// Splits `area` into rows from top to bottom with fixed heights and gaps.
pub fn column(area: Rect, heights: &[f32], gap: f32) -> Vec<Rect> {
    let mut out = Vec::with_capacity(heights.len());
    let mut y = area.y;
    for &height in heights {
        out.push(Rect::new(area.x, y, area.w, height));
        y += height + gap;
    }
    out
}

/// Splits `area` into columns from left to right with fixed widths and gaps.
pub fn row(area: Rect, widths: &[f32], gap: f32) -> Vec<Rect> {
    let mut out = Vec::with_capacity(widths.len());
    let mut x = area.x;
    for &width in widths {
        out.push(Rect::new(x, area.y, width, area.h));
        x += width + gap;
    }
    out
}

/// Splits `area` into equal-width flex children with `gap` between them.
pub fn flex_row(area: Rect, count: usize, gap: f32) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let total_gap = gap * count.saturating_sub(1) as f32;
    let width = ((area.w - total_gap) / count as f32).max(0.0);
    row(area, &vec![width; count], gap)
}

/// Splits `area` into equal-height flex children with `gap` between them.
pub fn flex_column(area: Rect, count: usize, gap: f32) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let total_gap = gap * count.saturating_sub(1) as f32;
    let height = ((area.h - total_gap) / count as f32).max(0.0);
    column(area, &vec![height; count], gap)
}

/// Splits `area` into a uniform grid of `columns` by `rows` cells.
pub fn grid(area: Rect, columns: usize, rows: usize, gap: f32) -> Vec<Rect> {
    if columns == 0 || rows == 0 {
        return Vec::new();
    }
    let cell_w = ((area.w - gap * columns.saturating_sub(1) as f32) / columns as f32).max(0.0);
    let cell_h = ((area.h - gap * rows.saturating_sub(1) as f32) / rows as f32).max(0.0);
    let mut out = Vec::with_capacity(columns * rows);
    for r in 0..rows {
        for c in 0..columns {
            out.push(Rect::new(
                area.x + c as f32 * (cell_w + gap),
                area.y + r as f32 * (cell_h + gap),
                cell_w,
                cell_h,
            ));
        }
    }
    out
}

/// A measured width/height pair in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    /// Width in logical pixels.
    pub width: f32,
    /// Height in logical pixels.
    pub height: f32,
}

impl Size {
    /// Creates a logical size with the supplied width and height.
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Min/max width and height constraints for intrinsic responsive layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constraints {
    /// Minimum width in logical pixels.
    pub min_width: f32,
    /// Maximum width in logical pixels.
    pub max_width: f32,
    /// Minimum height in logical pixels.
    pub min_height: f32,
    /// Maximum height in logical pixels.
    pub max_height: f32,
}

impl Constraints {
    /// Creates explicit bounds (values are sanitized/normalized).
    pub fn new(min_width: f32, max_width: f32, min_height: f32, max_height: f32) -> Self {
        let min_width = if min_width.is_finite() {
            min_width.max(0.0)
        } else {
            0.0
        };
        let min_height = if min_height.is_finite() {
            min_height.max(0.0)
        } else {
            0.0
        };
        let max_width = if max_width.is_finite() {
            max_width.max(min_width)
        } else {
            min_width
        };
        let max_height = if max_height.is_finite() {
            max_height.max(min_height)
        } else {
            min_height
        };
        Self {
            min_width,
            max_width,
            min_height,
            max_height,
        }
    }

    /// Tight constraints forcing exactly `width` by `height`.
    pub fn tight(width: f32, height: f32) -> Self {
        Self::new(width, width, height, height)
    }

    /// Loose constraints allowing up to `max_width` by `max_height`.
    pub fn loose(max_width: f32, max_height: f32) -> Self {
        Self::new(0.0, max_width, 0.0, max_height)
    }

    /// Clamps a desired size into these bounds.
    pub fn constrain(&self, size: Size) -> Size {
        Size::new(
            size.width.clamp(self.min_width, self.max_width),
            size.height.clamp(self.min_height, self.max_height),
        )
    }

    /// Whether a single column layout can satisfy both minimum widths.
    pub fn fits_two_columns(&self, min_left: f32, min_right: f32, gap: f32) -> bool {
        self.max_width >= min_left + min_right + gap
    }
}

/// Approximate text width using the same conservative advance heuristic as
/// layout estimates (0.56em per character). Useful for intrinsic chip/button
/// sizing before shaping; exact shaping belongs to the renderer.
pub fn estimate_text_width(text: &str, size: f32) -> f32 {
    let size = if size.is_finite() && size > 0.0 {
        size
    } else {
        0.0
    };
    text.chars().count() as f32 * size * 0.56
}

/// Vertical offset for a single line of text visually centred on `center_y`.
pub fn centered_text_y(center_y: f32, size: f32) -> f32 {
    center_y - size * 1.32 * 0.5
}

/// Top-left y for a square Material Symbols icon box centred on `center_y`.
///
/// [`crate::render::FontFamily::Icons`] items use the em-box convention:
/// `TextItem.y` is the top of the em box, and the bundled Material Symbols
/// variable fonts centre their glyphs in the em (UPEM 960, ascender 1056 and
/// descender -96, so the typographic midpoint is 480 = UPEM/2). Pass
/// `center_y - size / 2` rather than the line-box top from
/// [`centered_text_y`]; `size` must already include any UI/font scaling.
pub fn centered_icon_y(center_y: f32, size: f32) -> f32 {
    center_y - size * 0.5
}

/// Splits `area` into two responsive columns when both minimum widths fit;
/// otherwise returns a single full-width column. Returns `(columns, stacked)`.
pub fn responsive_columns(
    area: Rect,
    left_fraction: f32,
    min_left: f32,
    min_right: f32,
    gap: f32,
) -> (Vec<Rect>, bool) {
    let fraction = if left_fraction.is_finite() {
        left_fraction.clamp(0.0, 1.0)
    } else {
        0.5
    };
    if area.w >= min_left + min_right + gap {
        let left_w = ((area.w - gap) * fraction)
            .max(min_left)
            .min(area.w - gap - min_right);
        (
            vec![
                Rect::new(area.x, area.y, left_w, area.h),
                Rect::new(area.x + left_w + gap, area.y, area.w - left_w - gap, area.h),
            ],
            false,
        )
    } else {
        (vec![Rect::new(area.x, area.y, area.w, area.h)], true)
    }
}

/// Distributes fixed-height children down `area`, spreading leftover space
/// evenly between them (space-between) up to `max_gap`. When space is
/// insufficient the gap compresses toward zero.
pub fn space_between_column(area: Rect, heights: &[f32], max_gap: f32) -> Vec<Rect> {
    if heights.is_empty() {
        return Vec::new();
    }
    let total_h: f32 = heights.iter().copied().sum();
    let gap = if heights.len() > 1 {
        let available = area.h - total_h;
        ((available / (heights.len() - 1) as f32).min(max_gap)).max(0.0)
    } else {
        0.0
    };
    let mut y = area.y;
    if heights.len() == 1 && area.h > total_h {
        y = area.y + (area.h - total_h) * 0.5;
    }
    let mut out = Vec::with_capacity(heights.len());
    for &height in heights {
        out.push(Rect::new(area.x, y, area.w, height));
        y += height + gap;
    }
    out
}

/// Wraps items of the given widths into rows within `area.w`, returning one
/// rect per item. Items wider than the row are clamped to the row width.
pub fn wrap_row(
    area: Rect,
    widths: &[f32],
    gap: f32,
    line_height: f32,
    line_gap: f32,
) -> Vec<Rect> {
    let mut out = Vec::with_capacity(widths.len());
    let mut x = area.x;
    let mut y = area.y;
    let mut row_index = 0usize;
    for &raw_width in widths {
        let width = raw_width.clamp(0.0, area.w.max(0.0));
        if x > area.x && x + width > area.right() + 0.01 {
            row_index += 1;
            x = area.x;
            y += line_height + line_gap;
        }
        out.push(Rect::new(x, y, width, line_height));
        x += width + gap;
    }
    let _ = row_index;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insets_and_alignment_work() {
        let area = Rect::new(10.0, 20.0, 200.0, 100.0);
        let inset = Insets::symmetric(10.0, 5.0).inset(area);
        assert_eq!(inset, Rect::new(20.0, 25.0, 180.0, 90.0));
        let centered = align_rect(area, 80.0, 40.0, Align::Center, Align::Center);
        assert_eq!((centered.x, centered.y), (70.0, 50.0));
        let stretched = align_rect(area, 80.0, 40.0, Align::Stretch, Align::End);
        assert_eq!(
            (stretched.x, stretched.y, stretched.w, stretched.h),
            (10.0, 80.0, 200.0, 40.0)
        );
    }

    #[test]
    fn row_column_grid_and_flex_layouts_are_stable() {
        let area = Rect::new(0.0, 0.0, 300.0, 200.0);
        let rows = column(area, &[20.0, 30.0], 10.0);
        assert_eq!(rows[1], Rect::new(0.0, 30.0, 300.0, 30.0));
        let cols = row(area, &[50.0, 70.0], 5.0);
        assert_eq!(cols[1], Rect::new(55.0, 0.0, 70.0, 200.0));
        let flex = flex_row(area, 3, 15.0);
        assert!((flex[0].w - 90.0).abs() < 1e-5);
        assert!((flex[2].x - 210.0).abs() < 1e-5);
        let cells = grid(area, 2, 2, 10.0);
        assert_eq!(cells.len(), 4);
        assert_eq!(cells[3], Rect::new(155.0, 105.0, 145.0, 95.0));
    }
    #[test]
    fn constraints_and_text_measure_are_normalized() {
        let c = Constraints::new(100.0, 50.0, 40.0, 20.0);
        assert_eq!(c.max_width, 100.0);
        assert_eq!(c.max_height, 40.0);
        assert_eq!(c.constrain(Size::new(200.0, 10.0)), Size::new(100.0, 40.0));
        assert!(c.fits_two_columns(40.0, 40.0, 10.0));
        assert!(!c.fits_two_columns(60.0, 60.0, 10.0));
        assert!((estimate_text_width("Hello", 10.0) - 28.0).abs() < 1e-5);
        assert!((centered_text_y(100.0, 20.0) - (100.0 - 13.2)).abs() < 1e-5);
        assert!((centered_icon_y(100.0, 20.0) - 90.0).abs() < 1e-5);
    }

    #[test]
    fn responsive_columns_stack_below_breakpoint() {
        let wide = Rect::new(0.0, 0.0, 900.0, 400.0);
        let (cols, stacked) = responsive_columns(wide, 0.57, 480.0, 320.0, 16.0);
        assert!(!stacked);
        assert_eq!(cols.len(), 2);
        assert!((cols[0].w + cols[1].w + 16.0 - 900.0).abs() < 1e-4);
        let narrow = Rect::new(0.0, 0.0, 700.0, 400.0);
        let (cols, stacked) = responsive_columns(narrow, 0.57, 480.0, 320.0, 16.0);
        assert!(stacked);
        assert_eq!(cols.len(), 1);
        assert_eq!(cols[0].w, 700.0);
    }

    #[test]
    fn space_between_and_wrap_row_behave() {
        let area = Rect::new(0.0, 0.0, 300.0, 200.0);
        let rects = space_between_column(area, &[20.0, 30.0, 50.0], 100.0);
        assert_eq!(rects.len(), 3);
        let gap = rects[1].y - rects[0].bottom();
        assert!((gap - (200.0 - 100.0) / 2.0).abs() < 1e-4);
        let wrapped = wrap_row(
            Rect::new(0.0, 0.0, 100.0, 100.0),
            &[50.0, 43.0, 37.0],
            5.0,
            20.0,
            4.0,
        );
        assert_eq!(wrapped.len(), 3);
        assert_eq!(wrapped[1].y, 0.0);
        assert_eq!(wrapped[2].y, 24.0);
        assert_eq!(wrapped[2].x, 0.0);
    }
}
