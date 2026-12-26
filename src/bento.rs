// SPDX-License-Identifier: Apache-2.0
//! Spring-animated Bento grid layout, hit-testing, collision reflow, and
//! drag/resize interaction primitives for interactive layout editors.

use std::collections::HashMap;

use crate::motion::{MotionRole, MotionScheme, Spring};

/// Logical cell slot in a Bento grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BentoSlot {
    /// Stable caller-chosen identifier for the block.
    pub id: u64,
    /// Zero-based starting column.
    pub col: u16,
    /// Zero-based starting row.
    pub row: u16,
    /// Width in grid columns.
    pub w: u16,
    /// Height in grid rows.
    pub h: u16,
    /// Minimum allowed column span.
    pub min_w: u16,
    /// Minimum allowed row span.
    pub min_h: u16,
}

impl BentoSlot {
    /// Returns `true` if two slots overlap in grid space.
    #[must_use]
    pub const fn overlaps(&self, other: &Self) -> bool {
        self.col < other.col.saturating_add(other.w)
            && other.col < self.col.saturating_add(self.w)
            && self.row < other.row.saturating_add(other.h)
            && other.row < self.row.saturating_add(self.h)
    }

    /// Clamps column, width, and height into `[0..cols]` and minimum spans.
    #[must_use]
    pub fn clamped(self, cols: u16, max_rows: u16) -> Self {
        let min_w = self.min_w.max(1).min(cols.max(1));
        let min_h = self.min_h.max(1).min(max_rows.max(1));
        let w = self.w.clamp(min_w, cols.max(1));
        let h = self.h.clamp(min_h, max_rows.max(1));
        let col = self.col.min(cols.saturating_sub(w));
        let row = self.row.min(max_rows.saturating_sub(1));
        Self {
            col,
            row,
            w,
            h,
            min_w,
            min_h,
            ..self
        }
    }
}

/// Which handle of a Bento card is being dragged to resize.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BentoResizeEdge {
    /// Right edge (changes width only).
    Right,
    /// Bottom edge (changes height only).
    Bottom,
    /// Bottom-right corner (changes width and height together).
    BottomRight,
}

/// Active pointer gesture on a Bento grid card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BentoDragMode {
    /// Dragging the card body to a new `(col, row)` with grab offset inside the card.
    Move {
        /// Pointer X offset relative to the card's left edge at drag start.
        grab_dx: f32,
        /// Pointer Y offset relative to the card's top edge at drag start.
        grab_dy: f32,
    },
    /// Dragging a resize edge or corner.
    Resize(BentoResizeEdge),
}

/// Live drag/resize interaction state for a single Bento card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BentoDragState {
    /// Identifier of the block currently grabbed.
    pub id: u64,
    /// Move or resize mode.
    pub mode: BentoDragMode,
    /// Latest pointer X in canvas coordinates.
    pub pointer_x: f32,
    /// Latest pointer Y in canvas coordinates.
    pub pointer_y: f32,
    /// Starting grid geometry before the drag began.
    pub start_col: u16,
    /// Starting row before the drag began.
    pub start_row: u16,
    /// Starting width before the drag began.
    pub start_w: u16,
    /// Starting height before the drag began.
    pub start_h: u16,
    /// Live snapped target column.
    pub preview_col: u16,
    /// Live snapped target row.
    pub preview_row: u16,
    /// Live snapped target width.
    pub preview_w: u16,
    /// Live snapped target height.
    pub preview_h: u16,
    /// Whether pointer movement crossed the drag activation threshold.
    pub activated: bool,
    /// Pointer X when the press began.
    pub origin_x: f32,
    /// Pointer Y when the press began.
    pub origin_y: f32,
}

/// Pixel geometry of a Bento grid canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BentoGridMetrics {
    /// Canvas left edge in logical pixels.
    pub x: f32,
    /// Canvas top edge in logical pixels.
    pub y: f32,
    /// Canvas width in logical pixels.
    pub w: f32,
    /// Canvas height in logical pixels.
    pub h: f32,
    /// Number of columns across the canvas.
    pub cols: u16,
    /// Number of visible rows in the canvas.
    pub rows: u16,
    /// Gutter spacing between adjacent cards.
    pub gap: f32,
}

impl BentoGridMetrics {
    /// Width of one column cell including its trailing gap share.
    #[must_use]
    pub fn cell_w(&self) -> f32 {
        self.w / f32::from(self.cols.max(1))
    }

    /// Height of one row cell including its trailing gap share.
    #[must_use]
    pub fn cell_h(&self) -> f32 {
        self.h / f32::from(self.rows.max(1))
    }

    /// Pixel rectangle `[x, y, w, h]` for a grid span, inset by half-gap on each side.
    #[must_use]
    pub fn slot_rect(&self, col: u16, row: u16, w: u16, h: u16) -> [f32; 4] {
        let cw = self.cell_w();
        let ch = self.cell_h();
        let inset = (self.gap * 0.5).min(cw * 0.25).min(ch * 0.25);
        let rx = self.x + f32::from(col) * cw + inset;
        let ry = self.y + f32::from(row) * ch + inset;
        let rw = (f32::from(w.max(1)) * cw - inset * 2.0).max(8.0);
        let rh = (f32::from(h.max(1)) * ch - inset * 2.0).max(8.0);
        [rx, ry, rw, rh]
    }

    /// Maps a canvas-space pointer point to a clamped `(col, row)` cell coordinate.
    #[must_use]
    pub fn point_to_cell(&self, px: f32, py: f32) -> (u16, u16) {
        let cw = self.cell_w().max(1.0);
        let ch = self.cell_h().max(1.0);
        let col = ((px - self.x) / cw).floor().clamp(0.0, f32::from(self.cols.saturating_sub(1))) as u16;
        let row = ((py - self.y) / ch).floor().clamp(0.0, f32::from(self.rows.saturating_add(4))) as u16;
        (col, row)
    }

    /// Computes live target `(col, row, w, h)` for a drag gesture given minimum spans.
    #[must_use]
    pub fn compute_drag_target(
        &self,
        drag: &BentoDragState,
        min_w: u16,
        min_h: u16,
        max_rows: u16,
    ) -> (u16, u16, u16, u16) {
        let cw = self.cell_w().max(1.0);
        let ch = self.cell_h().max(1.0);
        match drag.mode {
            BentoDragMode::Move { grab_dx, grab_dy } => {
                let left = drag.pointer_x - grab_dx;
                let top = drag.pointer_y - grab_dy;
                let max_col = self.cols.saturating_sub(drag.start_w);
                let col = ((left - self.x) / cw).round().clamp(0.0, f32::from(max_col)) as u16;
                let row = ((top - self.y) / ch)
                    .round()
                    .clamp(0.0, f32::from(max_rows.saturating_sub(1))) as u16;
                (col, row, drag.start_w, drag.start_h)
            }
            BentoDragMode::Resize(edge) => {
                let start_rect = self.slot_rect(drag.start_col, drag.start_row, drag.start_w, drag.start_h);
                let mut w = drag.start_w;
                let mut h = drag.start_h;
                if matches!(edge, BentoResizeEdge::Right | BentoResizeEdge::BottomRight) {
                    let desired_px = (drag.pointer_x - start_rect[0]).max(cw);
                    let max_w = self.cols.saturating_sub(drag.start_col).max(min_w);
                    w = (desired_px / cw).round().clamp(f32::from(min_w), f32::from(max_w)) as u16;
                }
                if matches!(edge, BentoResizeEdge::Bottom | BentoResizeEdge::BottomRight) {
                    let desired_px = (drag.pointer_y - start_rect[1]).max(ch);
                    let max_h = max_rows.saturating_sub(drag.start_row).clamp(min_h, 12);
                    h = (desired_px / ch).round().clamp(f32::from(min_h), f32::from(max_h)) as u16;
                }
                (drag.start_col, drag.start_row, w, h)
            }
        }
    }

    /// Tests whether `(px, py)` hits a resize handle on a rendered card `[x, y, w, h]`.
    #[must_use]
    pub fn hit_resize_edge(rect: [f32; 4], px: f32, py: f32, handle: f32) -> Option<BentoResizeEdge> {
        let [x, y, w, h] = rect;
        if px < x || px > x + w || py < y || py > y + h {
            return None;
        }
        let grip = handle.clamp(6.0, 20.0).min(w * 0.35).min(h * 0.45);
        let near_right = px >= x + w - grip;
        let near_bottom = py >= y + h - grip;
        match (near_right, near_bottom) {
            (true, true) => Some(BentoResizeEdge::BottomRight),
            (true, false) => Some(BentoResizeEdge::Right),
            (false, true) => Some(BentoResizeEdge::Bottom),
            (false, false) => None,
        }
    }
}

/// Resolves grid overlaps by pushing colliding blocks downward, keeping an
/// optional `anchor_id` fixed at its requested coordinates.
pub fn resolve_overlaps(slots: &mut [BentoSlot], cols: u16, anchor_id: Option<u64>) {
    for slot in slots.iter_mut() {
        *slot = slot.clamped(cols, 64);
    }
    let mut order: Vec<usize> = (0..slots.len()).collect();
    order.sort_by(|&a, &b| {
        let a_anchor = anchor_id == Some(slots[a].id);
        let b_anchor = anchor_id == Some(slots[b].id);
        b_anchor
            .cmp(&a_anchor)
            .then_with(|| slots[a].row.cmp(&slots[b].row))
            .then_with(|| slots[a].col.cmp(&slots[b].col))
            .then_with(|| a.cmp(&b))
    });

    let mut placed: Vec<BentoSlot> = Vec::with_capacity(slots.len());
    for idx in order {
        let mut slot = slots[idx];
        let is_anchor = anchor_id == Some(slot.id);
        if !is_anchor {
            loop {
                let mut push_to = None;
                for other in &placed {
                    if slot.overlaps(other) {
                        let candidate = other.row.saturating_add(other.h);
                        push_to = Some(push_to.map_or(candidate, |cur: u16| cur.max(candidate)));
                    }
                }
                match push_to {
                    Some(next_row) if next_row <= 63 => slot.row = next_row,
                    Some(_) => {
                        // The bottom row is occupied. Find the nearest free
                        // span above it instead of retrying row 63 forever.
                        for row in (0..=63).rev() {
                            slot.row = row;
                            if !placed.iter().any(|other| slot.overlaps(other)) {
                                break;
                            }
                        }
                        break;
                    }
                    None => break,
                }
            }
        }
        slots[idx] = slot;
        placed.push(slot);
    }
}

/// Animated geometry and elevation springs for one card on a [`BentoSpringBoard`].
#[derive(Clone, Copy, Debug)]
struct BentoCardSpring {
    x: Spring,
    y: Spring,
    w: Spring,
    h: Spring,
    lift: Spring,
    select: Spring,
}

impl BentoCardSpring {
    fn new(rect: [f32; 4], selected: bool, dragging: bool) -> Self {
        Self {
            x: Spring::spatial(rect[0], MotionScheme::Expressive, MotionRole::FastSpatial),
            y: Spring::spatial(rect[1], MotionScheme::Expressive, MotionRole::FastSpatial),
            w: Spring::spatial(rect[2], MotionScheme::Expressive, MotionRole::FastSpatial),
            h: Spring::spatial(rect[3], MotionScheme::Expressive, MotionRole::FastSpatial),
            lift: Spring::effects(
                if dragging { 1.0 } else { 0.0 },
                MotionScheme::Expressive,
                MotionRole::FastEffects,
            ),
            select: Spring::effects(
                if selected { 1.0 } else { 0.0 },
                MotionScheme::Expressive,
                MotionRole::FastEffects,
            ),
        }
    }

    fn retarget(&mut self, rect: [f32; 4], selected: bool, dragging: bool, reduced: bool) {
        self.x.retarget(rect[0]);
        self.y.retarget(rect[1]);
        self.w.retarget(rect[2]);
        self.h.retarget(rect[3]);
        self.lift.retarget(if dragging { 1.0 } else { 0.0 });
        self.select.retarget(if selected { 1.0 } else { 0.0 });
        if reduced {
            self.snap();
        }
    }

    fn snap(&mut self) {
        self.x.snap();
        self.y.snap();
        self.w.snap();
        self.h.snap();
        self.lift.snap();
        self.select.snap();
    }

    fn step(&mut self, dt: f32) -> bool {
        self.x.step(dt);
        self.y.step(dt);
        self.w.step(dt);
        self.h.step(dt);
        self.lift.step(dt);
        self.select.step(dt);
        self.is_animating()
    }

    fn is_animating(&self) -> bool {
        !self.x.is_settled()
            || !self.y.is_settled()
            || !self.w.is_settled()
            || !self.h.is_settled()
            || !self.lift.is_settled()
            || !self.select.is_settled()
    }

    fn rect(&self) -> [f32; 4] {
        [
            self.x.value,
            self.y.value,
            self.w.value.max(4.0),
            self.h.value.max(4.0),
        ]
    }
}

/// Manages per-block spatial and elevation springs across a Bento grid.
#[derive(Clone, Debug, Default)]
pub struct BentoSpringBoard {
    cards: HashMap<u64, BentoCardSpring>,
}

impl BentoSpringBoard {
    /// Creates an empty spring board.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Synchronizes spring targets with the latest laid-out card rectangles.
    /// Newly added cards appear at their target rect immediately; existing cards
    /// spring smoothly to their new bounds (or snap when `reduced_motion` is set).
    pub fn sync_targets(
        &mut self,
        targets: &[(u64, [f32; 4])],
        selected: Option<u64>,
        dragging: Option<u64>,
        reduced_motion: bool,
    ) {
        self.cards
            .retain(|id, _| targets.iter().any(|(tid, _)| tid == id));
        for &(id, rect) in targets {
            let is_sel = selected == Some(id);
            let is_drag = dragging == Some(id);
            match self.cards.get_mut(&id) {
                Some(card) => card.retarget(rect, is_sel, is_drag, reduced_motion),
                None => {
                    self.cards
                        .insert(id, BentoCardSpring::new(rect, is_sel, is_drag));
                }
            }
        }
    }

    /// Advances all card springs by `dt` seconds. Returns `true` if any card is still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        let mut active = false;
        for card in self.cards.values_mut() {
            if card.step(dt) {
                active = true;
            }
        }
        active
    }

    /// Returns whether any spring on the board is still unsettled.
    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.cards.values().any(BentoCardSpring::is_animating)
    }

    /// Returns the current animated rectangle `[x, y, w, h]` for `id`.
    #[must_use]
    pub fn rect_for(&self, id: u64) -> Option<[f32; 4]> {
        self.cards.get(&id).map(BentoCardSpring::rect)
    }

    /// Returns the current drag-lift elevation factor (`0.0..=1.0`) for `id`.
    #[must_use]
    pub fn lift_for(&self, id: u64) -> f32 {
        self.cards
            .get(&id)
            .map_or(0.0, |card| card.lift.value.clamp(0.0, 1.0))
    }

    /// Returns the current selection highlight factor (`0.0..=1.0`) for `id`.
    #[must_use]
    pub fn select_for(&self, id: u64) -> f32 {
        self.cards
            .get(&id)
            .map_or(0.0, |card| card.select.value.clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_overlaps_anchors_dragged_block_and_pushes_neighbors_down() {
        let mut slots = vec![
            BentoSlot { id: 1, col: 0, row: 0, w: 6, h: 2, min_w: 3, min_h: 1 },
            BentoSlot { id: 2, col: 0, row: 0, w: 6, h: 1, min_w: 3, min_h: 1 },
            BentoSlot { id: 3, col: 6, row: 0, w: 6, h: 1, min_w: 3, min_h: 1 },
        ];
        resolve_overlaps(&mut slots, 16, Some(2));
        // Anchor 2 stays at row 0; colliding block 1 pushes below row 1; non-colliding block 3 stays at row 0.
        assert_eq!(slots[1].row, 0);
        assert_eq!(slots[0].row, 1);
        assert_eq!(slots[2].row, 0);
    }

    #[test]
    fn reflow_at_the_row_limit_uses_space_above() {
        let slot = BentoSlot { id: 1, col: 0, row: 63, w: 6, h: 2, min_w: 1, min_h: 1 };
        let mut slots = [slot, BentoSlot { id: 2, ..slot }];
        resolve_overlaps(&mut slots, 16, Some(1));
        assert_eq!(slots[0].row, 63);
        assert_eq!(slots[1].row, 61);
        assert!(!slots[0].overlaps(&slots[1]));
    }

    #[test]
    fn spring_board_interpolates_and_settles() {
        let mut board = BentoSpringBoard::new();
        board.sync_targets(&[(1, [0.0, 0.0, 100.0, 40.0])], None, None, false);
        assert!(!board.is_animating());

        board.sync_targets(&[(1, [80.0, 40.0, 140.0, 60.0])], Some(1), Some(1), false);
        assert!(board.is_animating());
        board.step(0.016);
        let mid = board.rect_for(1).unwrap();
        assert!(mid[0] > 0.0 && mid[0] < 95.0);
        assert!(board.lift_for(1) > 0.0);

        for _ in 0..120 {
            board.step(0.016);
        }
        assert!(!board.is_animating());
        assert_eq!(board.rect_for(1).unwrap(), [80.0, 40.0, 140.0, 60.0]);
        assert!((board.lift_for(1) - 1.0).abs() < 0.01);
        assert!((board.select_for(1) - 1.0).abs() < 0.01);
    }

    #[test]
    fn metrics_resize_edge_hit_and_drag_snap() {
        let metrics = BentoGridMetrics {
            x: 20.0,
            y: 40.0,
            w: 320.0,
            h: 160.0,
            cols: 16,
            rows: 4,
            gap: 4.0,
        };
        let r = metrics.slot_rect(0, 0, 6, 1);
        assert_eq!(
            BentoGridMetrics::hit_resize_edge(r, r[0] + r[2] - 2.0, r[1] + r[3] - 2.0, 10.0),
            Some(BentoResizeEdge::BottomRight)
        );
        assert_eq!(
            BentoGridMetrics::hit_resize_edge(r, r[0] + r[2] - 2.0, r[1] + 5.0, 10.0),
            Some(BentoResizeEdge::Right)
        );
        assert_eq!(
            BentoGridMetrics::hit_resize_edge(r, r[0] + 15.0, r[1] + r[3] - 2.0, 10.0),
            Some(BentoResizeEdge::Bottom)
        );
        assert_eq!(
            BentoGridMetrics::hit_resize_edge(r, r[0] + 20.0, r[1] + 12.0, 10.0),
            None
        );

        let drag = BentoDragState {
            id: 1,
            mode: BentoDragMode::Resize(BentoResizeEdge::BottomRight),
            pointer_x: r[0] + 200.0,
            pointer_y: r[1] + 120.0,
            start_col: 0,
            start_row: 0,
            start_w: 6,
            start_h: 1,
            preview_col: 0,
            preview_row: 0,
            preview_w: 6,
            preview_h: 1,
            activated: true,
            origin_x: r[0] + r[2],
            origin_y: r[1] + r[3],
        };
        let (col, row, w, h) = metrics.compute_drag_target(&drag, 3, 1, 8);
        assert_eq!((col, row, w, h), (0, 0, 10, 3));
    }
}
