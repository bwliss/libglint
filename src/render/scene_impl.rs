// SPDX-License-Identifier: Apache-2.0
//! Inherent scene composition methods.

use super::*;

impl Scene {

    pub fn mirrored_y(mut self, height: f32) -> Self {
        for rect in &mut self.rects {
            rect.y = height - rect.y - rect.h;
            rect.radii = [rect.radii[3], rect.radii[2], rect.radii[1], rect.radii[0]];
            if let RectMask::Circle { center, .. } = &mut rect.mask {
                center.1 = rect.h - center.1;
            }
        }
        for shape in &mut self.shapes {
            shape.y = height - shape.y - shape.h;
        }
        for image in &mut self.images {
            image.y = height - image.y - image.h;
        }
        for card in &mut self.card3ds {
            card.center[1] = height - card.center[1];
            card.camera[1] = height - card.camera[1];
            card.rot_x = -card.rot_x;
            card.shadow_offset_y = -card.shadow_offset_y;
            if let Some(clip) = &mut card.clip {
                clip[1] = height - clip[1] - clip[3];
            }
        }
        for mark in &mut self.marks {
            mark.y = height - mark.y - mark.size;
        }
        for mark in &mut self.compact_marks {
            mark.y = height - mark.y - mark.height;
        }
        for text in &mut self.texts {
            let box_height = if text.family == FontFamily::Icons {
                text.size
            } else {
                line_height(text.size)
            };
            text.y = height - text.y - box_height;
        }
        self
    }

    pub fn blur_foreground(&mut self, content: Scene, radius: f32) {
        self.foreground_blur = Some((Box::new(content), radius, None, 0.0));
    }

    pub fn blurred_clipped(self, radius: f32, clip: BlurClip) -> Self {
        if radius <= 0.25 {
            return self;
        }
        let mut scene = Self::new([0.; 4]);
        scene.clip = self.clip;
        scene.foreground_blur = Some((Box::new(self), radius, Some(clip), 0.0));
        scene
    }

    pub fn frosted_clipped(mut self, radius: f32, clip: BlurClip, alpha: f32) -> Self {
        let strength = alpha.clamp(0.0, 1.0);
        if radius <= 0.25 || strength <= 0.001 {
            return self;
        }
        let mut content = self.clone();
        content.foreground_blur = None;
        self.foreground_blur = Some((Box::new(content), radius, Some(clip), strength));
        self
    }

    pub fn clipped_rounded(self, radius: f32, clip: BlurClip) -> Self {
        let mut scene = Self::new([0.; 4]);
        scene.clip = self.clip;
        scene.foreground_blur = Some((Box::new(self), radius.max(0.0), Some(clip), 0.0));
        scene
    }

    pub fn blurred(self, radius: f32) -> Self {
        if radius <= 0.25 {
            return self;
        }
        let mut scene = Self::new([0.; 4]);
        scene.clip = self.clip;
        scene.blur_foreground(self, radius);
        scene
    }

    pub fn new(clear: Rgba) -> Self {
        Self {
            foreground_blur: None,
            clear,
            clip: None,
            rects: Vec::new(),
            shapes: Vec::new(),
            images: Vec::new(),
            card3ds: Vec::new(),
            marks: Vec::new(),
            compact_marks: Vec::new(),
            texts: Vec::new(),
        }
    }

    pub fn with_clip(mut self, clip: Rect) -> Self {
        if clip.w > 0.0 && clip.h > 0.0 {
            self.clip = Some([clip.x, clip.y, clip.w, clip.h]);
        } else {
            self.clip = None;
        }
        self
    }

    #[allow(clippy::too_many_arguments)]
    pub fn vertical_fade_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radii: [f32; 4],
        color: Rgba,
        top_alpha: f32,
        middle_alpha: f32,
        bottom_alpha: f32,
    ) -> &mut Self {
        if w <= 0.0 || h <= 0.0 {
            return self;
        }
        self.rects.push(RectItem {
            x,
            y,
            w,
            h,
            radii,
            fill: color,
            border: None,
            mask: RectMask::VerticalAlpha([
                top_alpha.clamp(0.0, 1.0),
                middle_alpha.clamp(0.0, 1.0),
                bottom_alpha.clamp(0.0, 1.0),
            ]),
        });
        self
    }

    pub fn shape(&mut self, mut item: ShapeItem) -> &mut Self {
        if !valid_shape_box(item.x, item.y, item.w, item.h)
            || !item.rotation.is_finite()
            || !shape_item_visible(item.fill, item.border)
        {
            return self;
        }
        let progress_valid = match &item.source {
            ShapeSource::Morph { progress, .. } => progress.is_finite(),
            _ => true,
        };
        if !progress_valid {
            return self;
        }
        if let Some((width, color)) = item.border {
            let width = if width.is_finite() {
                width.max(0.0)
            } else {
                0.0
            };
            item.border = if width > 0.0 && color[3].is_finite() && color[3] > 0.0 {
                Some((width, color))
            } else {
                None
            };
        }
        self.shapes.push(item);
        self
    }

    pub fn material_shape(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        shape: MaterialShape,
        fill: Rgba,
    ) -> &mut Self {
        self.shape(ShapeItem {
            x,
            y,
            w,
            h,
            source: ShapeSource::Shape(shape),
            fill,
            border: None,
            rotation: 0.0,
        })
    }

    pub fn material_shape_rotated(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        shape: MaterialShape,
        rotation: f32,
        fill: Rgba,
    ) -> &mut Self {
        self.shape(ShapeItem {
            x,
            y,
            w,
            h,
            source: ShapeSource::Shape(shape),
            fill,
            border: None,
            rotation,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn shape_morph(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        from: MaterialShape,
        to: MaterialShape,
        progress: f32,
        fill: Rgba,
    ) -> &mut Self {
        self.shape(ShapeItem {
            x,
            y,
            w,
            h,
            source: ShapeSource::Morph { from, to, progress },
            fill,
            border: None,
            rotation: 0.0,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn shape_morph_rotated(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        from: MaterialShape,
        to: MaterialShape,
        progress: f32,
        rotation: f32,
        fill: Rgba,
    ) -> &mut Self {
        self.shape(ShapeItem {
            x,
            y,
            w,
            h,
            source: ShapeSource::Morph { from, to, progress },
            fill,
            border: None,
            rotation,
        })
    }

    pub fn loading_indicator(
        &mut self,
        cx: f32,
        cy: f32,
        size: f32,
        t: f32,
        color: Rgba,
        container: Option<Rgba>,
    ) -> &mut Self {
        const SEQUENCE: [MaterialShape; 7] = [
            MaterialShape::SoftBurst,
            MaterialShape::Cookie9Sided,
            MaterialShape::Pentagon,
            MaterialShape::Pill,
            MaterialShape::Sunny,
            MaterialShape::Cookie4Sided,
            MaterialShape::Oval,
        ];
        if let Some(fill) = container {
            self.circle(cx, cy, size * 0.5, fill);
        }
        let t = if t.is_finite() { t } else { 0.0 };
        let fit = 1.0
            / SEQUENCE
                .iter()
                .map(|shape| shape.radii().iter().cloned().fold(0.0f32, f32::max))
                .fold(0.0f32, f32::max)
                .max(1e-6);
        let scale = if container.is_some() { 0.62 } else { 0.84 };
        let sz = size * scale * fit;
        let frame = crate::loading::frame_at(t);
        let step = frame.step.rem_euclid(SEQUENCE.len() as i64) as usize;
        self.shape_morph_rotated(
            cx - sz * 0.5,
            cy - sz * 0.5,
            sz,
            sz,
            SEQUENCE[step],
            SEQUENCE[(step + 1) % SEQUENCE.len()],
            frame.morph,
            frame.rotation,
            color,
        )
    }

    pub fn shape_outline(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        outline: Arc<ShapeGeometry>,
        fill: Rgba,
    ) -> &mut Self {
        self.shape(ShapeItem {
            x,
            y,
            w,
            h,
            source: ShapeSource::Outline(outline),
            fill,
            border: None,
            rotation: 0.0,
        })
    }

    pub fn shape_outline_bordered(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        outline: Arc<ShapeGeometry>,
        fill: Rgba,
        border_width: f32,
        border_color: Rgba,
    ) -> &mut Self {
        self.shape(ShapeItem {
            x,
            y,
            w,
            h,
            source: ShapeSource::Outline(outline),
            fill,
            border: Some((border_width, border_color)),
            rotation: 0.0,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn material_shape_bordered(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        shape: MaterialShape,
        fill: Rgba,
        border_width: f32,
        border_color: Rgba,
    ) -> &mut Self {
        self.shape(ShapeItem {
            x,
            y,
            w,
            h,
            source: ShapeSource::Shape(shape),
            fill,
            border: Some((border_width, border_color)),
            rotation: 0.0,
        })
    }

    pub fn card3d(&mut self, item: Card3dItem) -> &mut Self {
        if item.alpha.is_finite()
            && item.alpha > 0.0
            && item.size[0].is_finite()
            && item.size[1].is_finite()
            && item.size[0] > 0.5
            && item.size[1] > 0.5
        {
            self.card3ds.push(item);
        }
        self
    }

    #[allow(dead_code)]
    pub fn image(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        asset: Arc<IconAsset>,
        alpha: f32,
    ) -> &mut Self {
        if x.is_finite()
            && y.is_finite()
            && w.is_finite()
            && h.is_finite()
            && w > 0.0
            && h > 0.0
            && alpha.is_finite()
        {
            let alpha = alpha.clamp(0.0, 1.0);
            if alpha > 0.0 {
                self.images.push(ImageItem {
                    x,
                    y,
                    w,
                    h,
                    asset,
                    alpha,
                    radius: 0.0,
                    rotation: 0.0,
                    tint: [0.0; 4],
                    monochrome: false,
                    crop: None,
                    cutout: None,
                });
            }
        }
        self
    }

    #[allow(clippy::too_many_arguments)]
    pub fn image_rounded(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        asset: Arc<IconAsset>,
        alpha: f32,
    ) -> &mut Self {
        let index = self.images.len();
        self.image(x, y, w, h, asset, alpha);
        if let Some(item) = self.images.get_mut(index) {
            item.radius = if radius.is_finite() && radius > 0.0 {
                radius.min(w.min(h) * 0.5)
            } else {
                0.0
            };
        }
        self
    }

    pub fn rotate_last_image(&mut self, radians: f32) {
        if let Some(image) = self.images.last_mut() {
            image.rotation = if radians.is_finite() { radians } else { 0.0 };
        }
    }

    pub fn crop_last_image(&mut self, crop: [f32; 4]) {
        if let Some(image) = self.images.last_mut() {
            image.crop = Some(crop);
        }
    }

    pub fn cover_crop_last_image(&mut self) {
        if let Some(image) = self.images.last_mut() {
            let aw = image.asset.width as f32;
            let ah = image.asset.height as f32;
            if aw > 0.0 && ah > 0.0 && image.w > 0.0 && image.h > 0.0 {
                let box_aspect = image.w / image.h;
                let asset_aspect = aw / ah;
                image.crop = Some(if asset_aspect > box_aspect {
                    let u_w = box_aspect / asset_aspect;
                    let u0 = (1.0 - u_w) * 0.5;
                    [u0, 0.0, u0 + u_w, 1.0]
                } else {
                    let v_h = asset_aspect / box_aspect;
                    let v0 = (1.0 - v_h) * 0.5;
                    [0.0, v0, 1.0, v0 + v_h]
                });
            }
        }
    }

    pub fn cover_crop_last_image_in(&mut self, frame: Rect) {
        if let Some(image) = self.images.last_mut() {
            let aw = image.asset.width as f32;
            let ah = image.asset.height as f32;
            if aw > 0.0
                && ah > 0.0
                && image.w > 0.0
                && image.h > 0.0
                && frame.w > 0.0
                && frame.h > 0.0
            {
                let box_aspect = frame.w / frame.h;
                let asset_aspect = aw / ah;
                let (u0, v0, u1, v1) = if asset_aspect > box_aspect {
                    let u_w = box_aspect / asset_aspect;
                    let u0 = (1.0 - u_w) * 0.5;
                    (u0, 0.0, u0 + u_w, 1.0)
                } else {
                    let v_h = asset_aspect / box_aspect;
                    let v0 = (1.0 - v_h) * 0.5;
                    (0.0, v0, 1.0, v0 + v_h)
                };
                let fu0 = ((image.x - frame.x) / frame.w).clamp(0.0, 1.0);
                let fu1 = ((image.x + image.w - frame.x) / frame.w).clamp(0.0, 1.0);
                let fv0 = ((image.y - frame.y) / frame.h).clamp(0.0, 1.0);
                let fv1 = ((image.y + image.h - frame.y) / frame.h).clamp(0.0, 1.0);
                image.crop = Some([
                    u0 + (u1 - u0) * fu0,
                    v0 + (v1 - v0) * fv0,
                    u0 + (u1 - u0) * fu1,
                    v0 + (v1 - v0) * fv1,
                ]);
            }
        }
    }

    pub fn tint_last_image(&mut self, color: Rgba, amount: f32, monochrome: bool) {
        if let Some(image) = self.images.last_mut() {
            image.tint = [color[0], color[1], color[2], amount.clamp(0.0, 1.0)];
            image.monochrome = monochrome;
        }
    }

    pub fn cutout_last_image(&mut self, cx: f32, cy: f32, w: f32, h: f32, radius: f32) {
        if w > 0.0 && h > 0.0 && cx.is_finite() && cy.is_finite() && w.is_finite() && h.is_finite()
        {
            if let Some(image) = self.images.last_mut() {
                let hw = w * 0.5;
                let hh = h * 0.5;
                let r = if radius.is_finite() {
                    radius.clamp(0.0, hw.min(hh))
                } else {
                    0.0
                };
                image.cutout = Some([cx, cy, hw, hh, r]);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn compact_mark(
        &mut self,
        x: f32,
        center_y: f32,
        height: f32,
        tint: [u8; 3],
        alpha: f32,
    ) -> &mut Self {
        if height > 0.0 && alpha > 0.0 {
            self.compact_marks.push(CompactMarkItem {
                x,
                y: center_y - height * 0.5,
                height,
                tint,
                alpha,
            });
        }
        self
    }

    pub fn compact_mark_aspect() -> f32 {
        COMPACT_ASPECT
    }

    pub fn mark(
        &mut self,
        x: f32,
        y: f32,
        size: f32,
        tint: Option<[u8; 3]>,
        alpha: f32,
    ) -> &mut Self {
        if size > 0.0 && alpha > 0.0 {
            self.marks.push(MarkItem {
                x,
                y,
                size,
                tint,
                alpha,
            });
        }
        self
    }

    #[allow(dead_code)]

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: Rgba) -> &mut Self {
        if w > 0.0 && h > 0.0 && fill[3] > 0.0 {
            self.rects.push(RectItem {
                x,
                y,
                w,
                h,
                radii: [0.0; 4],
                fill,
                border: None,
                mask: RectMask::None,
            });
        }
        self
    }

    pub fn round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: Rgba,
    ) -> &mut Self {
        self.round_rect_radii(x, y, w, h, [radius; 4], fill)
    }

    pub fn round_rect_radii(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radii: [f32; 4],
        fill: Rgba,
    ) -> &mut Self {
        let limit = (w.min(h) * 0.5).max(0.0);
        let radii = radii.map(|r| r.clamp(0.0, limit));
        if w > 0.0 && h > 0.0 && fill[3] > 0.0 {
            self.rects.push(RectItem {
                x,
                y,
                w,
                h,
                radii,
                fill,
                border: None,
                mask: RectMask::None,
            });
        }
        self
    }

    pub fn soft_shadow_round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        sigma: f32,
        fill: Rgba,
    ) -> &mut Self {
        let limit = (w.min(h) * 0.5).max(0.0);
        if w > 0.0
            && h > 0.0
            && x.is_finite()
            && y.is_finite()
            && w.is_finite()
            && h.is_finite()
            && sigma.is_finite()
            && sigma > 0.0
            && fill[3].is_finite()
            && fill[3] > 0.0
        {
            self.rects.push(RectItem {
                x,
                y,
                w,
                h,
                radii: [radius.clamp(0.0, limit); 4],
                fill,
                border: None,
                mask: RectMask::SoftShadow(sigma.min(256.0)),
            });
        }
        self
    }

    pub fn outlined_round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        width: f32,
        fill: Rgba,
        border: Rgba,
    ) -> &mut Self {
        let limit = (w.min(h) * 0.5).max(0.0);
        if w > 0.0 && h > 0.0 && (fill[3] > 0.0 || (width > 0.0 && border[3] > 0.0)) {
            self.rects.push(RectItem {
                x,
                y,
                w,
                h,
                radii: [radius.clamp(0.0, limit); 4],
                fill,
                border: Some((width.max(0.0), border)),
                mask: RectMask::None,
            });
        }
        self
    }

    pub fn outlined_round_rect_radii(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radii: [f32; 4],
        width: f32,
        fill: Rgba,
        border: Rgba,
    ) -> &mut Self {
        let limit = (w.min(h) * 0.5).max(0.0);
        if w > 0.0 && h > 0.0 && (fill[3] > 0.0 || (width > 0.0 && border[3] > 0.0)) {
            self.rects.push(RectItem {
                x,
                y,
                w,
                h,
                radii: radii.map(|radius| radius.clamp(0.0, limit)),
                fill,
                border: Some((width.max(0.0), border)),
                mask: RectMask::None,
            });
        }
        self
    }

    #[allow(clippy::too_many_arguments)]

    pub fn vignette(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill: Rgba,
        center_ratio: f32,
    ) -> &mut Self {
        if !(x.is_finite()
            && y.is_finite()
            && w.is_finite()
            && h.is_finite()
            && fill[3].is_finite())
            || w <= 0.0
            || h <= 0.0
            || fill[3] <= 0.0
        {
            return self;
        }
        let ratio = if center_ratio.is_finite() {
            center_ratio.clamp(0.0, 1.0)
        } else {
            0.80
        };
        self.rects.push(RectItem {
            x,
            y,
            w,
            h,
            radii: [0.0; 4],
            fill,
            border: None,
            mask: RectMask::RadialVignette {
                center_ratio: ratio,
            },
        });
        self
    }

    pub fn check_mark(
        &mut self,
        x: f32,
        y: f32,
        size: f32,
        thickness: f32,
        progress: f32,
        color: Rgba,
    ) -> &mut Self {
        if !(x.is_finite()
            && y.is_finite()
            && size.is_finite()
            && thickness.is_finite()
            && progress.is_finite()
            && color[3].is_finite())
            || size <= 0.0
            || thickness <= 0.0
            || progress <= 0.001
            || color[3] <= 0.0
        {
            return self;
        }
        self.rects.push(RectItem {
            x,
            y,
            w: size,
            h: size,
            radii: [0.0; 4],
            fill: color,
            border: Some((thickness, [0.0; 4])),
            mask: RectMask::CheckMark(progress.clamp(0.0, 1.0)),
        });
        self
    }

    pub fn ring_arc(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        thickness: f32,
        start: f32,
        sweep: f32,
        fill: Rgba,
    ) -> &mut Self {
        if !(x.is_finite()
            && y.is_finite()
            && w.is_finite()
            && h.is_finite()
            && thickness.is_finite()
            && start.is_finite()
            && sweep.is_finite()
            && fill[3].is_finite())
            || w <= 0.0
            || h <= 0.0
            || thickness <= 0.0
            || sweep <= 0.0
            || fill[3] <= 0.0
        {
            return self;
        }
        let limit = w.min(h) * 0.5;
        let thickness = thickness.min(limit);
        if thickness <= 0.0 {
            return self;
        }
        self.rects.push(RectItem {
            x,
            y,
            w,
            h,
            radii: [limit; 4],
            fill,

            border: Some((thickness, fill)),
            mask: RectMask::RingArc {
                start,
                sweep: sweep.min(std::f32::consts::TAU),
            },
        });
        self
    }

    pub fn circle(&mut self, cx: f32, cy: f32, radius: f32, fill: Rgba) -> &mut Self {
        self.round_rect(
            cx - radius,
            cy - radius,
            radius * 2.0,
            radius * 2.0,
            radius,
            fill,
        )
    }

    #[allow(clippy::too_many_arguments)]

    pub fn text(
        &mut self,
        x: f32,
        y: f32,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        family: FontFamily,
    ) -> &mut Self {
        self.texts.push(TextItem {
            x,
            y,
            text: text.into(),
            size,
            weight,
            color,
            family,
            anchor: TextAnchor::Start,
            max_width: None,
            symbol_filled: false,
            icon_variant: IconVariant::Rounded,
            icon_fill: None,
            icon_grad: 0.0,
            icon_opsz: None,
            icon_weight: None,
            tabular: false,
            tracking_em: None,
            fade_right: None,
            fade_left: None,
            rond: 0.0,
            scale: 1.0,
            pin_subpixel: false,
            glyph_wave: None,
            glow: None,
        });
        self
    }

    #[allow(clippy::too_many_arguments)]

    pub fn text_anchored(
        &mut self,
        x: f32,
        y: f32,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        family: FontFamily,
        anchor: TextAnchor,
    ) -> &mut Self {
        self.text_anchored_styled(x, y, text, size, weight, color, family, anchor, false, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_anchored_styled(
        &mut self,
        x: f32,
        y: f32,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        family: FontFamily,
        anchor: TextAnchor,
        tabular: bool,
        tracking_em: Option<f32>,
    ) -> &mut Self {
        self.texts.push(TextItem {
            x,
            y,
            text: text.into(),
            size,
            weight,
            color,
            family,
            anchor,
            max_width: None,
            symbol_filled: false,
            icon_variant: IconVariant::Rounded,
            icon_fill: None,
            icon_grad: 0.0,
            icon_opsz: None,
            icon_weight: None,
            tabular,
            tracking_em,
            fade_right: None,
            fade_left: None,
            rond: 0.0,
            scale: 1.0,
            pin_subpixel: false,
            glyph_wave: None,
            glow: None,
        });
        self
    }

    pub fn scale_last_text(&mut self, scale: f32) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.scale = if scale.is_finite() && scale > 0.01 {
                scale
            } else {
                1.0
            };
        }
        self
    }

    pub fn pin_last_text_subpixel(&mut self) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.pin_subpixel = true;
        }
        self
    }

    pub fn text_glyph_wave(&mut self, frac: f32, amp: f32, glow_weight: f32) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.pin_subpixel = true;
            item.glyph_wave = Some(TextGlyphWave {
                frac: if frac.is_finite() {
                    frac.clamp(0.0, 1.0)
                } else {
                    0.0
                },
                amp: if amp.is_finite() { amp.max(0.0) } else { 0.0 },
                glow_weight: if glow_weight.is_finite() {
                    glow_weight.clamp(0.0, 4.0)
                } else {
                    0.0
                },
            });
        }
        self
    }

    pub fn text_glow(&mut self, color: Rgba, radius: f32, intensity: f32) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.glow = Some(TextGlow {
                color,
                radius: if radius.is_finite() {
                    radius.max(0.0)
                } else {
                    0.0
                },
                intensity: if intensity.is_finite() {
                    intensity.clamp(0.0, 4.0)
                } else {
                    0.0
                },
            });
        }
        self
    }

    pub fn text_rond(&mut self, rond: f32) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.rond = if rond.is_finite() {
                rond.clamp(0.0, 100.0)
            } else {
                0.0
            };
        }
        self
    }

    pub fn icon_variant(&mut self, variant: IconVariant) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.icon_variant = variant;
        }
        self
    }

    pub fn icon_fill(&mut self, fill: f32) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.icon_fill = Some(if fill.is_finite() {
                fill.clamp(0.0, 1.0)
            } else {
                0.0
            });
        }
        self
    }

    pub fn icon_grad(&mut self, grad: f32) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.icon_grad = if grad.is_finite() {
                let clamped = grad.clamp(crate::icons::ICON_GRAD_MIN, crate::icons::ICON_GRAD_MAX);
                if clamped == 0.0 {
                    0.0
                } else {
                    clamped
                }
            } else {
                crate::icons::ICON_GRAD_DEFAULT
            };
        }
        self
    }

    pub fn icon_opsz(&mut self, opsz: f32) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.icon_opsz = if opsz.is_finite() {
                Some(opsz.clamp(crate::icons::ICON_OPSZ_MIN, crate::icons::ICON_OPSZ_MAX))
            } else {
                None
            };
        }
        self
    }

    pub fn icon_weight(&mut self, weight: u16) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.icon_weight =
                Some(weight.clamp(crate::icons::ICON_WEIGHT_MIN, crate::icons::ICON_WEIGHT_MAX));
        }
        self
    }

    pub fn icon_axes(&mut self, axes: IconAxes) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.icon_fill = Some(if axes.fill.is_finite() {
                axes.fill
                    .clamp(crate::icons::ICON_FILL_MIN, crate::icons::ICON_FILL_MAX)
            } else {
                crate::icons::ICON_FILL_DEFAULT
            });
            item.icon_grad = if axes.grad.is_finite() {
                let clamped = axes
                    .grad
                    .clamp(crate::icons::ICON_GRAD_MIN, crate::icons::ICON_GRAD_MAX);
                if clamped == 0.0 {
                    0.0
                } else {
                    clamped
                }
            } else {
                crate::icons::ICON_GRAD_DEFAULT
            };
            item.icon_opsz = axes.opsz.and_then(|value| {
                value
                    .is_finite()
                    .then(|| value.clamp(crate::icons::ICON_OPSZ_MIN, crate::icons::ICON_OPSZ_MAX))
            });
            item.icon_weight = axes.weight.map(|weight| {
                weight.clamp(crate::icons::ICON_WEIGHT_MIN, crate::icons::ICON_WEIGHT_MAX)
            });
        }
        self
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_icon(
        &mut self,
        x: f32,
        y: f32,
        icon: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        variant: IconVariant,
        fill: f32,
        anchor: TextAnchor,
    ) -> &mut Self {
        self.text_anchored(x, y, icon, size, weight, color, FontFamily::Icons, anchor);
        self.icon_variant(variant).icon_fill(fill)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_icon_axes(
        &mut self,
        x: f32,
        y: f32,
        icon: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        variant: IconVariant,
        axes: IconAxes,
        anchor: TextAnchor,
    ) -> &mut Self {
        self.text_anchored(x, y, icon, size, weight, color, FontFamily::Icons, anchor);
        self.icon_variant(variant).icon_axes(axes)
    }

    #[allow(clippy::too_many_arguments)]

    pub fn paragraph(
        &mut self,
        x: f32,
        y: f32,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        max_width: f32,
    ) -> &mut Self {
        self.texts.push(TextItem {
            x,
            y,
            text: text.into(),
            size,
            weight,
            color,
            family: FontFamily::Sans,
            anchor: TextAnchor::Start,
            max_width: Some(max_width),
            symbol_filled: false,
            icon_variant: IconVariant::Rounded,
            icon_fill: None,
            icon_grad: 0.0,
            icon_opsz: None,
            icon_weight: None,
            tabular: false,
            tracking_em: None,
            fade_right: None,
            fade_left: None,
            rond: 0.0,
            scale: 1.0,
            pin_subpixel: false,
            glyph_wave: None,
            glow: None,
        });
        self
    }

    pub fn append_transformed(&mut self, other: &Scene, offset: (f32, f32), alpha: f32) {
        let alpha = alpha.clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return;
        }
        for rect in &other.rects {
            let fill = with_alpha(rect.fill, rect.fill[3] * alpha);
            let border = rect
                .border
                .map(|(width, color)| (width, with_alpha(color, color[3] * alpha)));
            if fill[3] <= 0.0 && !border.is_some_and(|(_, color)| color[3] > 0.0) {
                continue;
            }
            self.rects.push(RectItem {
                x: rect.x + offset.0,
                y: rect.y + offset.1,
                w: rect.w,
                h: rect.h,
                radii: rect.radii,
                fill,
                border,
                mask: rect.mask,
            });
        }
        for shape in &other.shapes {
            let fill = with_alpha(shape.fill, shape.fill[3] * alpha);
            let border = shape
                .border
                .map(|(width, color)| (width, with_alpha(color, color[3] * alpha)));
            if !shape_item_visible(fill, border) {
                continue;
            }
            self.shapes.push(ShapeItem {
                x: shape.x + offset.0,
                y: shape.y + offset.1,
                w: shape.w,
                h: shape.h,
                source: shape.source.clone(),
                fill,
                border,
                rotation: shape.rotation,
            });
        }
        for image in &other.images {
            let a = (image.alpha * alpha).clamp(0.0, 1.0);
            if a > 0.0 && image.w > 0.0 && image.h > 0.0 {
                self.images.push(ImageItem {
                    x: image.x + offset.0,
                    y: image.y + offset.1,
                    w: image.w,
                    h: image.h,
                    asset: Arc::clone(&image.asset),
                    alpha: a,
                    radius: image.radius,
                    rotation: image.rotation,
                    tint: image.tint,
                    monochrome: image.monochrome,
                    crop: image.crop,
                    cutout: image.cutout,
                });
            }
        }
        for card in &other.card3ds {
            let a = (card.alpha * alpha).clamp(0.0, 1.0);
            if a > 0.0 {
                let mut moved = card.clone();
                moved.center[0] += offset.0;
                moved.center[1] += offset.1;
                moved.camera[0] += offset.0;
                moved.camera[1] += offset.1;
                moved.alpha = a;
                if let Some(clip) = &mut moved.clip {
                    clip[0] += offset.0;
                    clip[1] += offset.1;
                }
                self.card3ds.push(moved);
            }
        }
        for mark in &other.marks {
            let a = mark.alpha * alpha;
            if a > 0.0 {
                self.marks.push(MarkItem {
                    x: mark.x + offset.0,
                    y: mark.y + offset.1,
                    size: mark.size,
                    tint: mark.tint,
                    alpha: a,
                });
            }
        }
        for mark in &other.compact_marks {
            let a = mark.alpha * alpha;
            if a > 0.0 {
                self.compact_marks.push(CompactMarkItem {
                    x: mark.x + offset.0,
                    y: mark.y + offset.1,
                    height: mark.height,
                    tint: mark.tint,
                    alpha: a,
                });
            }
        }
        for text in &other.texts {
            let color = with_alpha(text.color, text.color[3] * alpha);
            if color[3] <= 0.0 {
                continue;
            }
            self.texts.push(TextItem {
                x: text.x + offset.0,
                y: text.y + offset.1,
                text: text.text.clone(),
                size: text.size,
                weight: text.weight,
                color,
                family: text.family,
                anchor: text.anchor,
                max_width: text.max_width,
                symbol_filled: text.symbol_filled,
                icon_variant: text.icon_variant,
                icon_fill: text.icon_fill,
                icon_grad: text.icon_grad,
                icon_opsz: text.icon_opsz,
                icon_weight: text.icon_weight,
                tabular: text.tabular,
                tracking_em: text.tracking_em,
                fade_right: text.fade_right,
                fade_left: text.fade_left,
                rond: text.rond,
                scale: text.scale,
                pin_subpixel: text.pin_subpixel,
                glyph_wave: text.glyph_wave,
                glow: text.glow.map(|glow| TextGlow {
                    color: with_alpha(glow.color, glow.color[3] * alpha),
                    radius: glow.radius,
                    intensity: glow.intensity,
                }),
            });
        }
    }

    pub fn append_scaled_transformed(
        &mut self,
        other: &Scene,
        origin: (f32, f32),
        scale: f32,
        offset: (f32, f32),
        alpha: f32,
    ) {
        let scale = if scale.is_finite() {
            scale.max(0.01)
        } else {
            1.0
        };
        let alpha = alpha.clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return;
        }
        let tx = |x: f32| origin.0 + (x - origin.0) * scale + offset.0;
        let ty = |y: f32| origin.1 + (y - origin.1) * scale + offset.1;
        for rect in &other.rects {
            let fill = with_alpha(rect.fill, rect.fill[3] * alpha);
            let border = rect
                .border
                .map(|(width, color)| (width * scale, with_alpha(color, color[3] * alpha)));
            if fill[3] <= 0.0 && !border.is_some_and(|(_, color)| color[3] > 0.0) {
                continue;
            }
            self.rects.push(RectItem {
                x: tx(rect.x),
                y: ty(rect.y),
                w: rect.w * scale,
                h: rect.h * scale,
                radii: rect.radii.map(|radius| radius * scale),
                fill,
                border,
                mask: match rect.mask {
                    RectMask::Circle {
                        center: (x, y),
                        radius,
                    } => RectMask::Circle {
                        center: (x * scale, y * scale),
                        radius: radius * scale,
                    },
                    RectMask::SoftShadow(sigma) => RectMask::SoftShadow(sigma * scale),
                    RectMask::EdgeVignette(reach) => RectMask::EdgeVignette(reach * scale),
                    mask => mask,
                },
            });
        }
        for shape in &other.shapes {
            let fill = with_alpha(shape.fill, shape.fill[3] * alpha);
            let border = shape
                .border
                .map(|(width, color)| (width * scale, with_alpha(color, color[3] * alpha)));
            if !shape_item_visible(fill, border) {
                continue;
            }
            self.shapes.push(ShapeItem {
                x: tx(shape.x),
                y: ty(shape.y),
                w: shape.w * scale,
                h: shape.h * scale,
                source: shape.source.clone(),
                fill,
                border,
                rotation: shape.rotation,
            });
        }
        for image in &other.images {
            let a = (image.alpha * alpha).clamp(0.0, 1.0);
            if a > 0.0 && image.w > 0.0 && image.h > 0.0 {
                self.images.push(ImageItem {
                    x: tx(image.x),
                    y: ty(image.y),
                    w: image.w * scale,
                    h: image.h * scale,
                    asset: Arc::clone(&image.asset),
                    alpha: a,
                    radius: image.radius * scale,
                    rotation: image.rotation,
                    tint: image.tint,
                    monochrome: image.monochrome,
                    crop: image.crop,
                    cutout: image.cutout.map(|[cx, cy, hw, hh, r]| {
                        [cx * scale, cy * scale, hw * scale, hh * scale, r * scale]
                    }),
                });
            }
        }
        for card in &other.card3ds {
            let a = (card.alpha * alpha).clamp(0.0, 1.0);
            if a > 0.0 {
                let mut scaled = card.clone();
                scaled.center = [tx(card.center[0]), ty(card.center[1]), card.center[2] * scale];
                scaled.size = [card.size[0] * scale, card.size[1] * scale];
                scaled.camera = [tx(card.camera[0]), ty(card.camera[1])];
                scaled.focal *= scale;
                scaled.radius *= scale;
                scaled.blur *= scale;
                scaled.shadow_blur *= scale;
                scaled.shadow_offset_y *= scale;
                scaled.border_width *= scale;
                scaled.alpha = a;
                scaled.clip = card
                    .clip
                    .map(|[cx, cy, cw, ch]| [tx(cx), ty(cy), cw * scale, ch * scale]);
                self.card3ds.push(scaled);
            }
        }
        for mark in &other.marks {
            let a = mark.alpha * alpha;
            if a > 0.0 {
                self.marks.push(MarkItem {
                    x: tx(mark.x),
                    y: ty(mark.y),
                    size: mark.size * scale,
                    tint: mark.tint,
                    alpha: a,
                });
            }
        }
        for mark in &other.compact_marks {
            let a = mark.alpha * alpha;
            if a > 0.0 {
                self.compact_marks.push(CompactMarkItem {
                    x: tx(mark.x),
                    y: ty(mark.y),
                    height: mark.height * scale,
                    tint: mark.tint,
                    alpha: a,
                });
            }
        }
        for text in &other.texts {
            let color = with_alpha(text.color, text.color[3] * alpha);
            if color[3] <= 0.0 {
                continue;
            }
            self.texts.push(TextItem {
                x: tx(text.x),
                y: ty(text.y),
                text: text.text.clone(),
                size: text.size * scale,
                weight: text.weight,
                color,
                family: text.family,
                anchor: text.anchor,
                max_width: text.max_width.map(|width| width * scale),
                symbol_filled: text.symbol_filled,
                icon_variant: text.icon_variant,
                icon_fill: text.icon_fill,
                icon_grad: text.icon_grad,
                icon_opsz: text.icon_opsz,
                icon_weight: text.icon_weight,
                tabular: text.tabular,
                tracking_em: text.tracking_em,
                fade_right: text
                    .fade_right
                    .map(|(start, end)| (start * scale, end * scale)),
                fade_left: text
                    .fade_left
                    .map(|(start, end)| (start * scale, end * scale)),
                rond: text.rond,
                scale: text.scale,
                pin_subpixel: text.pin_subpixel,
                glyph_wave: text.glyph_wave.map(|wave| TextGlyphWave {
                    frac: wave.frac,
                    amp: wave.amp * scale,
                    glow_weight: wave.glow_weight,
                }),
                glow: text.glow.map(|glow| TextGlow {
                    color: with_alpha(glow.color, glow.color[3] * alpha),
                    radius: glow.radius * scale,
                    intensity: glow.intensity,
                }),
            });
        }
    }
}
