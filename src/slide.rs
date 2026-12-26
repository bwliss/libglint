// SPDX-License-Identifier: Apache-2.0
//! Native horizontal and vertical slide views (pagers).

use std::ops::RangeInclusive;

use crate::motion::cubic_bezier_ease;
use crate::render::{Rect, Scene};

pub const SLIDE_DURATION_SECS: f32 = 0.32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SlideAxis {

    #[default]
    Horizontal,

    Vertical,
}

#[must_use]
pub fn slide_ease(t: f32) -> f32 {
    cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0)
}

#[derive(Clone, Copy, Debug)]
struct SlideDrag {
    start: f32,
    base_pos: f32,
    extent: f32,
    offset: f32,
}

#[derive(Clone, Debug)]
pub struct SlideView {

    pub axis: SlideAxis,

    pub duration: f32,

    pub reduced_motion: bool,
    page_count: usize,
    page: usize,
    position: f32,
    from: f32,
    elapsed: f32,
    animating: bool,
    drag: Option<SlideDrag>,
}

impl Default for SlideView {
    fn default() -> Self {
        Self::new(1)
    }
}

impl SlideView {

    pub fn new(page_count: usize) -> Self {
        Self::with_axis(page_count, SlideAxis::Horizontal)
    }

    pub fn horizontal(page_count: usize) -> Self {
        Self::with_axis(page_count, SlideAxis::Horizontal)
    }

    pub fn vertical(page_count: usize) -> Self {
        Self::with_axis(page_count, SlideAxis::Vertical)
    }

    pub fn with_axis(page_count: usize, axis: SlideAxis) -> Self {
        Self {
            axis,
            duration: SLIDE_DURATION_SECS,
            reduced_motion: false,
            page_count,
            page: 0,
            position: 0.0,
            from: 0.0,
            elapsed: 0.0,
            animating: false,
            drag: None,
        }
    }

    #[must_use]
    pub fn with_page(mut self, page: usize) -> Self {
        self.snap_to(page);
        self
    }

    #[must_use]
    pub fn with_duration(mut self, seconds: f32) -> Self {
        self.duration = seconds;
        self
    }

    #[must_use]
    pub fn with_reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    #[must_use]
    pub fn page_count(&self) -> usize {
        self.page_count
    }

    #[must_use]
    pub fn page(&self) -> usize {
        self.page
    }

    #[must_use]
    pub fn position(&self) -> f32 {
        self.position
    }

    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.animating || self.drag.is_some()
    }

    #[must_use]
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    #[must_use]
    pub fn drag_offset(&self) -> f32 {
        self.drag.map_or(0.0, |drag| drag.offset)
    }

    #[must_use]
    pub fn can_next(&self) -> bool {
        self.page + 1 < self.page_count
    }

    #[must_use]
    pub fn can_previous(&self) -> bool {
        self.page > 0
    }

    #[must_use]
    pub fn offset(&self, page: usize, extent: f32) -> f32 {
        (page as f32 - self.position) * extent
    }

    #[must_use]
    pub fn page_rect(&self, page: usize, viewport: Rect) -> Rect {
        let offset = self.offset(page, self.extent(viewport));
        match self.axis {
            SlideAxis::Horizontal => Rect {
                x: viewport.x + offset,
                ..viewport
            },
            SlideAxis::Vertical => Rect {
                y: viewport.y + offset,
                ..viewport
            },
        }
    }

    fn extent(&self, viewport: Rect) -> f32 {
        match self.axis {
            SlideAxis::Horizontal => viewport.w,
            SlideAxis::Vertical => viewport.h,
        }
    }

    #[must_use]
    pub fn visible_range(&self) -> RangeInclusive<usize> {
        if self.page_count == 0 {
            return 1..=0;
        }
        let max = (self.page_count - 1) as f32;
        let pos = if self.position.is_finite() {
            self.position.clamp(0.0, max)
        } else {
            self.page.min(self.page_count - 1) as f32
        };
        let first = pos.floor() as usize;
        let last = (pos.ceil() as usize).min(self.page_count - 1);
        first..=last
    }

    pub fn set_page(&mut self, page: usize) -> bool {
        if self.page_count == 0 {
            return false;
        }
        let target = page.min(self.page_count - 1);
        if target == self.page && self.drag.is_none() {

            if !self.animating && (self.position - target as f32).abs() > 0.001 {
                self.animate_to(target as f32);
            }
            return false;
        }
        let changed = target != self.page;
        self.page = target;
        self.drag = None;
        self.animate_to(target as f32);
        changed
    }

    pub fn next(&mut self) -> bool {
        self.set_page(self.page.saturating_add(1))
    }

    pub fn previous(&mut self) -> bool {
        self.set_page(self.page.saturating_sub(1))
    }

    pub fn snap_to(&mut self, page: usize) -> bool {
        let target = if self.page_count == 0 {
            0
        } else {
            page.min(self.page_count - 1)
        };
        let position = target as f32;
        let changed = target != self.page
            || self.position != position
            || self.animating
            || self.drag.is_some();
        self.page = target;
        self.drag = None;
        self.position = position;
        self.from = position;
        self.elapsed = 0.0;
        self.animating = false;
        changed
    }

    pub fn snap(&mut self) {
        self.drag = None;
        self.position = self.page as f32;
        self.from = self.position;
        self.elapsed = 0.0;
        self.animating = false;
    }

    pub fn seek(&mut self, position: f32) {
        if !position.is_finite() {
            return;
        }
        let max = self.page_count.saturating_sub(1) as f32;
        let pos = position.clamp(0.0, max);
        self.position = pos;
        self.from = pos;
        self.elapsed = 0.0;
        self.animating = false;
        self.drag = None;
        self.page = pos.round().clamp(0.0, max) as usize;
    }

    pub fn set_page_count(&mut self, count: usize) -> bool {
        if count == self.page_count {
            return false;
        }
        self.page_count = count;
        if count == 0 {
            let changed =
                self.page != 0 || self.position != 0.0 || self.animating || self.drag.is_some();
            self.page = 0;
            self.drag = None;
            self.position = 0.0;
            self.from = 0.0;
            self.elapsed = 0.0;
            self.animating = false;
            return changed;
        }
        if self.page >= count {
            self.page = count - 1;
            self.drag = None;
            self.position = self.page as f32;
            self.from = self.position;
            self.elapsed = 0.0;
            self.animating = false;
            return true;
        }
        let max = (count - 1) as f32;
        if self.position > max {
            self.position = max;
            self.from = self.from.clamp(0.0, max);
            if self.animating && (self.page as f32 - max).abs() > 0.001 {
                self.animating = false;
                self.position = self.page as f32;
                self.from = self.position;
            }
        }
        false
    }

    fn animate_to(&mut self, target: f32) {
        if self.reduced_motion
            || !self.duration.is_finite()
            || self.duration <= 0.0
            || (target - self.position).abs() <= 0.001
        {
            self.position = target;
            self.from = target;
            self.elapsed = 0.0;
            self.animating = false;
            return;
        }
        self.from = self.position;
        self.elapsed = 0.0;
        self.animating = true;
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        if self.reduced_motion {
            let target = self.page as f32;
            let changed = self.animating || self.position != target || self.from != target;
            self.position = target;
            self.from = target;
            self.elapsed = 0.0;
            self.animating = false;
            return changed;
        }
        if !self.animating {
            return false;
        }
        if !self.duration.is_finite() || self.duration <= 0.0 {
            self.position = self.page as f32;
            self.from = self.position;
            self.elapsed = 0.0;
            self.animating = false;
            return true;
        }
        if dt.is_finite() && dt > 0.0 {
            self.elapsed += dt;
        }
        let raw = (self.elapsed / self.duration).clamp(0.0, 1.0);
        let eased = slide_ease(raw);
        let target = self.page as f32;
        self.position = self.from + (target - self.from) * eased;
        if raw >= 1.0 {
            self.position = target;
            self.from = target;
            self.elapsed = 0.0;
            self.animating = false;
        }
        true
    }

    pub fn begin_drag(&mut self, pointer: f32, page_extent: f32) {
        if self.page_count == 0
            || !pointer.is_finite()
            || !page_extent.is_finite()
            || page_extent <= 0.0
        {
            return;
        }
        self.snap();
        let base_pos = self.page as f32;
        self.drag = Some(SlideDrag {
            start: pointer,
            base_pos,
            extent: page_extent,
            offset: 0.0,
        });
    }

    pub fn begin_drag_at(&mut self, x: f32, y: f32, viewport: Rect) {
        let (pointer, extent) = match self.axis {
            SlideAxis::Horizontal => (x, viewport.w),
            SlideAxis::Vertical => (y, viewport.h),
        };
        self.begin_drag(pointer, extent);
    }

    pub fn update_drag(&mut self, pointer: f32) -> bool {
        let Some(mut drag) = self.drag else {
            return false;
        };
        if !pointer.is_finite() {
            return false;
        }
        let old_offset = drag.offset;
        let old_pos = self.position;
        let next_offset = if self.reduced_motion {
            0.0
        } else {
            (pointer - drag.start).clamp(-drag.extent, drag.extent)
        };
        let max = self.page_count.saturating_sub(1) as f32;
        let raw_pos = drag.base_pos - next_offset / drag.extent;
        let pos = raw_pos.clamp(0.0, max);
        let effective = if (pos - raw_pos).abs() <= 1e-6 {
            next_offset
        } else {
            (drag.base_pos - pos) * drag.extent
        };
        self.position = pos;
        drag.offset = effective;
        self.drag = Some(drag);
        (effective - old_offset).abs() > 0.01 || (pos - old_pos).abs() > 1e-5
    }

    pub fn update_drag_at(&mut self, x: f32, y: f32) -> bool {
        let pointer = match self.axis {
            SlideAxis::Horizontal => x,
            SlideAxis::Vertical => y,
        };
        self.update_drag(pointer)
    }

    pub fn end_drag(&mut self, threshold: f32) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        let threshold = if threshold.is_finite() && threshold > 0.0 {
            threshold
        } else {
            0.0
        };
        let base = drag.base_pos.round() as isize;
        let target = if drag.offset < 0.0 && -drag.offset >= threshold {
            base + 1
        } else if drag.offset > 0.0 && drag.offset >= threshold {
            base - 1
        } else {
            base
        };
        let max = self.page_count.saturating_sub(1) as isize;
        let target = target.clamp(0, max.max(0)) as usize;
        let before = self.page;
        self.page = target;
        self.animate_to(target as f32);
        before != target
    }

    pub fn cancel_drag(&mut self) {
        if self.drag.take().is_some() {
            self.animate_to(self.page as f32);
        }
    }

    pub fn paint<F>(&self, viewport: Rect, build: F) -> Scene
    where
        F: FnMut(usize, Rect, &mut Scene),
    {
        let mut scene = Scene::new([0.0; 4]);
        self.paint_into(&mut scene, viewport, build);
        scene
    }

    pub fn paint_into<F>(&self, scene: &mut Scene, viewport: Rect, mut build: F)
    where
        F: FnMut(usize, Rect, &mut Scene),
    {
        if !(viewport.x.is_finite()
            && viewport.y.is_finite()
            && viewport.w.is_finite()
            && viewport.h.is_finite())
            || viewport.w <= 0.0
            || viewport.h <= 0.0
            || self.page_count == 0
        {
            return;
        }
        let extent = self.extent(viewport);
        if !extent.is_finite() || extent <= 0.0 {
            return;
        }
        scene.clip = Some([viewport.x, viewport.y, viewport.w, viewport.h]);
        for page in self.visible_range() {
            let offset = self.offset(page, extent);
            let rect = match self.axis {
                SlideAxis::Horizontal => Rect {
                    x: viewport.x + offset,
                    ..viewport
                },
                SlideAxis::Vertical => Rect {
                    y: viewport.y + offset,
                    ..viewport
                },
            };
            build(page, rect, scene);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::hex;

    #[test]
    fn navigation_clamps_and_returns_target_changes() {
        let mut slides = SlideView::horizontal(3);
        assert_eq!(slides.page(), 0);
        assert_eq!(slides.position(), 0.0);
        assert!(!slides.can_previous());
        assert!(slides.can_next());
        assert!(!slides.previous());
        assert!(slides.next());
        assert_eq!(slides.page(), 1);
        assert!(slides.next());
        assert_eq!(slides.page(), 2);
        assert!(!slides.can_next());
        assert!(!slides.next());
        assert!(slides.previous());
        assert!(slides.set_page(99));
        assert_eq!(slides.page(), 2);
        assert!(!slides.set_page(99));
        assert!(slides.snap_to(0));
        assert_eq!(slides.position(), 0.0);
        assert!(!slides.is_animating());

        let mut empty = SlideView::vertical(0);
        assert_eq!(empty.visible_range(), 1..=0);
        assert!(!empty.next());
        assert!(!empty.previous());
        assert!(!empty.set_page(2));
        assert_eq!(empty.page(), 0);
    }

    #[test]
    fn transition_eases_retargets_and_snaps_at_duration() {
        let mut slides = SlideView::horizontal(3).with_duration(0.3);
        slides.reduced_motion = true;
        assert!(slides.set_page(1));
        assert_eq!(slides.position(), 1.0, "reduced motion snaps");
        assert!(!slides.is_animating());
        slides.reduced_motion = false;

        assert!(slides.set_page(0));
        assert!(slides.is_animating());
        assert_eq!(slides.position(), 1.0);
        assert!(slides.advance(0.15));
        let mid = slides.position();
        assert!(mid > 0.0 && mid < 1.0, "mid {mid}");

        assert!(slides.set_page(2));
        assert!(slides.is_animating());
        assert!((slides.position() - mid).abs() < 1e-6);
        assert!(slides.advance(0.15));
        assert!(slides.position() > mid);
        assert!(slides.advance(0.15));
        assert_eq!(slides.position(), 2.0);
        assert!(!slides.is_animating());
        assert!(!slides.advance(0.1));
    }

    #[test]
    fn advance_ignores_invalid_steps_and_snaps_on_reduced_or_zero_duration() {
        let mut slides = SlideView::horizontal(2).with_duration(0.2);
        slides.set_page(1);
        for dt in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.1, 0.0] {
            assert!(slides.advance(dt));
            assert_eq!(slides.position(), 0.0);
            assert!(slides.is_animating());
        }
        slides.reduced_motion = true;
        assert!(slides.advance(0.05));
        assert_eq!(slides.position(), 1.0);
        assert!(!slides.is_animating());

        let mut zero = SlideView::horizontal(2).with_duration(0.0);
        zero.set_page(1);
        assert_eq!(zero.position(), 1.0);
        assert!(!zero.is_animating());

        let mut bad = SlideView::horizontal(2).with_duration(f32::NAN);
        bad.set_page(1);
        assert_eq!(bad.position(), 1.0);
        assert!(!bad.is_animating());
    }

    #[test]
    fn horizontal_drag_follows_clamps_and_settles_from_release() {
        let mut slides = SlideView::horizontal(3).with_duration(0.2);
        slides.begin_drag(500.0, 600.0);
        assert!(slides.is_dragging());
        assert!(slides.update_drag(380.0));
        assert_eq!(slides.drag_offset(), -120.0);
        assert!((slides.position() - 0.2).abs() < 1e-5);
        assert_eq!(slides.visible_range(), 0..=1);

        assert!(slides.end_drag(48.0));
        assert!(!slides.is_dragging());
        assert_eq!(slides.page(), 1);
        assert!((slides.position() - 0.2).abs() < 1e-5);
        assert!(slides.is_animating());
        assert!(slides.advance(0.1));
        assert!(slides.position() > 0.2 && slides.position() < 1.0);
        assert!(slides.advance(0.1));
        assert_eq!(slides.position(), 1.0);
        assert!(!slides.is_animating());

        slides.begin_drag(500.0, 600.0);
        slides.update_drag(530.0);
        assert!(!slides.end_drag(48.0));
        assert_eq!(slides.page(), 1);
        assert!(slides.position() > 0.9 && slides.position() < 1.0);
        assert!(slides.advance(0.2));
        assert_eq!(slides.position(), 1.0);

        slides.snap_to(0);
        slides.begin_drag(100.0, 600.0);
        assert!(!slides.update_drag(300.0));
        assert_eq!(slides.drag_offset(), 0.0);
        assert_eq!(slides.position(), 0.0);
        slides.cancel_drag();
        assert_eq!(slides.position(), 0.0);
        slides.snap_to(1);

        slides.begin_drag(500.0, 600.0);
        slides.update_drag(380.0);
        assert!(slides.position() > 1.1);
        slides.cancel_drag();
        assert!(slides.is_animating());
        assert!(slides.advance(0.2));
        assert_eq!(slides.position(), 1.0);
    }

    #[test]
    fn vertical_drag_uses_y_and_page_rects_stack_downward() {
        let mut slides = SlideView::vertical(3).with_duration(0.2);
        let viewport = Rect::new(20.0, 40.0, 300.0, 200.0);
        slides.begin_drag_at(0.0, 150.0, viewport);
        assert!(slides.is_dragging());
        assert!(slides.update_drag_at(0.0, 50.0));
        assert_eq!(slides.drag_offset(), -100.0);
        assert!((slides.position() - 0.5).abs() < 1e-5);
        let first = slides.page_rect(0, viewport);
        let second = slides.page_rect(1, viewport);
        assert_eq!((first.x, first.y), (20.0, 40.0 - 100.0));
        assert_eq!((second.x, second.y), (20.0, 40.0 + 100.0));
        assert!(slides.end_drag(40.0));
        assert_eq!(slides.page(), 1);
        assert!(slides.advance(0.2));
        assert_eq!(slides.position(), 1.0);
        let second = slides.page_rect(1, viewport);
        assert_eq!((second.x, second.y), (20.0, 40.0));

        slides.reduced_motion = true;
        slides.begin_drag_at(0.0, 100.0, viewport);
        assert!(!slides.update_drag_at(0.0, 20.0));
        assert_eq!(slides.drag_offset(), 0.0);
        assert_eq!(slides.position(), 1.0);
        slides.cancel_drag();
    }

    #[test]
    fn paint_into_clips_and_visits_visible_pages_in_both_axes() {
        let viewport = Rect::new(10.0, 20.0, 200.0, 100.0);
        let mut horizontal = SlideView::horizontal(3).with_duration(0.2);
        horizontal.set_page(1);
        horizontal.advance(0.1);
        let mut seen = Vec::new();
        let scene = horizontal.paint(viewport, |page, rect, scene| {
            seen.push((page, rect));
            scene.rect(rect.x, rect.y, 20.0, 10.0, hex(0xffffff, 1.0));
        });
        assert_eq!(scene.clip, Some([10.0, 20.0, 200.0, 100.0]));
        assert_eq!(scene.rects.len(), seen.len());
        assert!(seen.len() == 2, "mid-slide paints two pages: {seen:?}");
        assert_eq!(seen[0].0, 0);
        assert_eq!(seen[1].0, 1);
        assert!(seen[0].1.x < viewport.x && seen[1].1.x > viewport.x);

        let mut vertical = SlideView::vertical(3).with_duration(0.2);
        vertical.set_page(1);
        vertical.advance(0.1);
        let mut seen = Vec::new();
        let scene = vertical.paint(viewport, |page, rect, scene| {
            seen.push((page, rect));
            scene.rect(rect.x, rect.y, 20.0, 10.0, hex(0xffffff, 1.0));
        });
        assert_eq!(scene.clip, Some([10.0, 20.0, 200.0, 100.0]));
        assert!(seen.len() == 2);
        assert_eq!(seen[0].1.x, viewport.x);
        assert_eq!(seen[1].1.x, viewport.x);
        assert!(seen[0].1.y < viewport.y && seen[1].1.y > viewport.y);

        let mut target = Scene::new([0.0; 4]);
        horizontal.snap();
        horizontal.paint_into(&mut target, viewport, |page, rect, scene| {
            scene.rect(rect.x, rect.y, 10.0, 10.0, hex(0xffffff, 1.0));
            assert_eq!(page, 1);
        });
        assert_eq!(target.rects.len(), 1);
        assert_eq!(target.clip, Some([10.0, 20.0, 200.0, 100.0]));
    }

    #[test]
    fn page_count_changes_clamp_and_snap_and_seek_sets_continuous_position() {
        let mut slides = SlideView::horizontal(3).with_duration(0.2);
        slides.set_page(2);
        slides.advance(0.05);
        assert!(slides.set_page_count(2));
        assert_eq!(slides.page(), 1);
        assert_eq!(slides.position(), 1.0);
        assert!(!slides.is_animating());
        assert!(!slides.set_page_count(2));
        slides.set_page(1);
        slides.advance(0.05);
        slides.seek(0.25);
        assert_eq!(slides.position(), 0.25);
        assert_eq!(slides.page(), 0);
        assert!(!slides.is_animating());
        slides.seek(f32::NAN);
        assert_eq!(slides.position(), 0.25);
        assert!(slides.set_page_count(0));
        assert_eq!(slides.page(), 0);
        assert_eq!(slides.position(), 0.0);
        assert_eq!(slides.visible_range(), 1..=0);
    }
}
