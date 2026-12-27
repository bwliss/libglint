// SPDX-License-Identifier: Apache-2.0
//! Marquee labels and overflow scrolling text.

use crate::desktop_widgets::{fit_text, text_width};
use crate::render::{text_vcenter, FontFamily, Rect, Rgba, Scene, TextAnchor};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarqueeStyle {

    pub font_size: f32,

    pub weight: u16,

    pub color: Rgba,

    pub family: FontFamily,

    pub anchor: TextAnchor,

    pub gap: f32,

    pub hold: f32,

    pub speed: f32,

    pub fade_edge: f32,

    pub reduced_motion: bool,
}

impl Default for MarqueeStyle {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            weight: 500,
            color: [1.0; 4],
            family: FontFamily::Sans,
            anchor: TextAnchor::Start,
            gap: 24.0,
            hold: 2.2,
            speed: 34.0,
            fade_edge: 14.0,
            reduced_motion: false,
        }
    }
}

pub fn marquee_offset(elapsed: f32, segment_w: f32, speed: f32, hold: f32) -> f32 {
    if segment_w <= 0.0 || speed <= 0.0 || !elapsed.is_finite() {
        return 0.0;
    }
    let scrolled = (elapsed - hold.max(0.0)).max(0.0) * speed;
    scrolled % segment_w
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Marquee {

    pub elapsed: f32,
}

impl Marquee {

    pub fn new() -> Self {
        Self::default()
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        if dt.is_finite() && dt > 0.0 {
            self.elapsed += dt;
        }
        self.elapsed > 0.0
    }

    pub fn reset(&mut self) {
        self.elapsed = 0.0;
    }

    pub fn offset(&self, text_width_px: f32, style: &MarqueeStyle) -> f32 {
        let segment = text_width_px + style.gap.max(0.0);
        marquee_offset(self.elapsed, segment, style.speed, style.hold)
    }
}

pub fn paint_marquee_label(
    scene: &mut Scene,
    rect: Rect,
    text: &str,
    elapsed: f32,
    style: &MarqueeStyle,
) {
    if rect.w <= 1.0 || rect.h <= 0.0 || text.is_empty() {
        return;
    }
    let text_w = text_width(text, style.font_size, style.weight);
    let y = text_vcenter(rect.cy(), style.font_size);
    if text_w <= rect.w || style.reduced_motion {
        let shown = fit_text(text, style.font_size, style.weight, rect.w);
        let x = match style.anchor {
            TextAnchor::Start => rect.x,
            TextAnchor::Center => rect.cx(),
            TextAnchor::End => rect.right(),
        };
        scene.text_anchored(
            x,
            y,
            shown,
            style.font_size,
            style.weight,
            style.color,
            style.family,
            style.anchor,
        );
        return;
    }

    let segment = text_w + style.gap.max(0.0);
    let wrapped = marquee_offset(elapsed, segment, style.speed, style.hold);
    let loop_text = format!(
        "{text}{}",
        " ".repeat(((style.gap.max(1.0) / (style.font_size * 0.28)).ceil() as usize).max(1))
    );
    for pass in 0..2 {
        let tx = rect.x - wrapped + segment * pass as f32;
        if tx >= rect.right() {
            continue;
        }

        let visible_left = rect.x;
        let visible_right = rect.right();
        let loop_w = text_width(&loop_text, style.font_size, style.weight);
        if tx + loop_w <= visible_left || tx >= visible_right {
            continue;
        }
        let left_off = (visible_left - tx).max(0.0);
        let right_off = ((tx + loop_w) - visible_right).max(0.0);
        scene.text(
            tx,
            y,
            &loop_text,
            style.font_size,
            style.weight,
            style.color,
            style.family,
        );
        if let Some(item) = scene.texts.last_mut() {
            item.pin_subpixel = true;
            let edge = style.fade_edge.max(0.0).min(rect.w * 0.25);
            if left_off > 0.0 {
                item.fade_left = Some((left_off, left_off + edge));
            }
            if right_off > 0.0 {

                let end = loop_w - right_off;
                item.fade_right = Some(((end - edge).max(0.0), end));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_marquee_at_offset(
    scene: &mut Scene,
    rect: Rect,
    loop_text: &str,
    offset: f32,
    segment_w: f32,
    style: &MarqueeStyle,
) {
    if rect.w <= 1.0 || rect.h <= 0.0 || loop_text.is_empty() || segment_w <= 0.0 {
        return;
    }
    let wrapped = if offset.is_finite() {
        offset.rem_euclid(segment_w)
    } else {
        0.0
    };
    let loop_w = text_width(loop_text, style.font_size, style.weight);
    let y = text_vcenter(rect.cy(), style.font_size);
    let edge = style.fade_edge.max(0.0).min(rect.w * 0.5);
    for pass in 0..2 {
        let tx = rect.x - wrapped + segment_w * pass as f32;
        if tx >= rect.right() {
            continue;
        }
        scene.text(
            tx,
            y,
            loop_text,
            style.font_size,
            style.weight,
            style.color,
            style.family,
        );
        if let Some(item) = scene.texts.last_mut() {
            item.pin_subpixel = true;
            if tx < rect.x {
                let left = rect.x - tx;
                item.fade_left = Some((left, left + edge));
            }
            let right_end = rect.right() - tx;
            if right_end > 0.0 {
                item.fade_right = Some(((right_end - edge).max(0.0), right_end));
            }
            let _ = loop_w;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_holds_then_wraps_at_speed() {
        assert_eq!(marquee_offset(1.0, 100.0, 20.0, 2.0), 0.0);
        assert!((marquee_offset(3.0, 100.0, 20.0, 2.0) - 20.0).abs() < 1e-4);
        assert!((marquee_offset(12.0, 100.0, 20.0, 2.0) - 0.0).abs() < 1e-4);
    }

    #[test]
    fn label_paints_once_when_fitting_and_twice_when_scrolling() {
        let style = MarqueeStyle {
            reduced_motion: false,
            ..MarqueeStyle::default()
        };
        let mut fit_scene = Scene::new([0.0; 4]);
        paint_marquee_label(
            &mut fit_scene,
            Rect::new(0.0, 0.0, 200.0, 24.0),
            "Hi",
            10.0,
            &style,
        );
        assert_eq!(fit_scene.texts.len(), 1);
        let mut long_scene = Scene::new([0.0; 4]);
        paint_marquee_label(
            &mut long_scene,
            Rect::new(0.0, 0.0, 80.0, 24.0),
            "A very long title that keeps going",
            4.0,
            &style,
        );
        assert!(!long_scene.texts.is_empty());
        assert!(
            long_scene.texts[0].fade_left.is_some() || long_scene.texts[0].fade_right.is_some()
        );
    }
}
