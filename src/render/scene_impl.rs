// SPDX-License-Identifier: Apache-2.0
//! Inherent scene composition methods.

use super::*;

impl Scene {
    /// Mirrors the scene vertically around `height / 2` while keeping text
    /// upright. Shapes keep their upright orientation and only move; rounded
    /// rectangle corner radii swap top and bottom so hanging shapes stay on
    /// the correct side. Used by Lucid's bottom bar (`barBottom`).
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

    /// Adds foreground content with a blur radius to the scene.
    pub fn blur_foreground(&mut self, content: Scene, radius: f32) {
        self.foreground_blur = Some((Box::new(content), radius, None, 0.0));
    }

    /// Like [`Scene::blurred`] but the blurred composite is masked to
    /// `clip` (logical `x, y, w, h` + corner `radius`), so the blur
    /// cannot bleed outside the panel it backs.
    pub fn blurred_clipped(self, radius: f32, clip: BlurClip) -> Self {
        if radius <= 0.25 {
            return self;
        }
        let mut scene = Self::new([0.; 4]);
        scene.clip = self.clip;
        scene.foreground_blur = Some((Box::new(self), radius, Some(clip), 0.0));
        scene
    }

    /// Frosts this scene's own content behind `clip`: the scene keeps
    /// painting sharp, and a Gaussian-blurred copy of it is composited
    /// over the top masked to `clip` (with `clip.feather` softening
    /// the boundary). Unlike [`Self::blurred_clipped`], which replaces
    /// the scene with the masked composite — leaving everything
    /// outside the clip transparent — this stays opaque everywhere:
    /// outside the clip the sharp content shows, inside it reads as
    /// frosted glass. Use for modal backdrops over a live window.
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

    /// Like [`Self::blurred_clipped`] but always wraps, even at radius
    /// 0: the composite is rendered to a texture and drawn back
    /// masked to `clip`'s rounded shape, giving arbitrary scene
    /// content (text, images, shapes) a true rounded-rect clip —
    /// the scissor `clip` alone is rectangular and leaks content
    /// into the panel's corner cutouts during morphs. A nonzero
    /// `radius` additionally Gaussian-blurs the composite.
    pub fn clipped_rounded(self, radius: f32, clip: BlurClip) -> Self {
        let mut scene = Self::new([0.; 4]);
        scene.clip = self.clip;
        scene.foreground_blur = Some((Box::new(self), radius.max(0.0), Some(clip), 0.0));
        scene
    }

    /// Returns a copy of the scene with foreground content blurred.
    pub fn blurred(self, radius: f32) -> Self {
        if radius <= 0.25 {
            return self;
        }
        let mut scene = Self::new([0.; 4]);
        scene.clip = self.clip;
        scene.blur_foreground(self, radius);
        scene
    }

    /// Creates an empty scene with the given background color.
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

    /// Sets the scene's hardware scissor clip rectangle in logical pixels.
    pub fn with_clip(mut self, clip: Rect) -> Self {
        if clip.w > 0.0 && clip.h > 0.0 {
            self.clip = Some([clip.x, clip.y, clip.w, clip.h]);
        } else {
            self.clip = None;
        }
        self
    }

    /// Draws a rounded rectangle whose alpha fades vertically from `top_alpha`
    /// through `middle_alpha` (at 45% height) to `bottom_alpha`.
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

    /// Pushes a pre-built shape item, validating geometry and visibility.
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

    /// Draws one Material shape with a flat fill.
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

    /// Draws a Material shape with rotation (degrees, clockwise on screen).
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

    /// Draws a real shape morph from `from` to `to` at `progress` with fill.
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

    /// Draws a rotated shape morph.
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

    /// Material 3 expressive loading indicator: one shape morphing through
    /// the sequence while it turns (`t` in shape steps, 650ms each). The
    /// AndroidX motion is evaluated by [`crate::loading`] — an underdamped
    /// `spring(0.6, 200, visibilityThreshold = 0.1)` per step with a settle
    /// hold, plus the continuous 4666ms global rotation and a 90° turn per
    /// step. The clamped morph drives the shape; the raw spring value drives
    /// the rotation overshoot. With `contained`, it sits on a
    /// primary-container disc at 62% size.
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

    /// Draws a caller-provided normalized outline.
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

    /// Draws a caller-provided normalized outline with an optional
    /// border stroke (centered on the outline path).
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

    /// Draws a filled Material shape with an optional border.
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

    /// Adds a perspective-projected 3D card drawn in exact painter order.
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

    /// Draws a cached native icon into `(x, y, w, h)` with `alpha` in `0..=1`.
    /// Invalid (non-positive/non-finite) geometry or zero alpha is ignored.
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

    /// Draws a raster image clipped to a rounded rectangle. The radius is
    /// clamped to half the shorter edge; `0` is equivalent to [`Scene::image`].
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

    /// Rotates the most recently drawn image around its center, in radians.
    pub fn rotate_last_image(&mut self, radians: f32) {
        if let Some(image) = self.images.last_mut() {
            image.rotation = if radians.is_finite() { radians } else { 0.0 };
        }
    }

    /// Overrides the UV crop rectangle `[u0, v0, u1, v1]` of the last image.
    pub fn crop_last_image(&mut self, crop: [f32; 4]) {
        if let Some(image) = self.images.last_mut() {
            image.crop = Some(crop);
        }
    }

    /// Centre-crops the most recently pushed image to its box aspect
    /// (`PreserveAspectCrop`): the sampled asset sub-rect matches the
    /// box's aspect, so the image fills the box without stretching.
    /// Use after [`Scene::image`] / [`Scene::image_rounded`].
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

    /// Cover-crops the last image as [`Self::cover_crop_last_image`], but
    /// for an image whose painted rect is only the *visible part* of
    /// `frame` (e.g. a horizontally scrolling tile clipped at a viewport
    /// edge): the uv window is the sub-window of the frame's cover crop
    /// that the visible rect covers, so the image shows the correct slice
    /// of the full-tile picture instead of squeezing into the sliver.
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

    /// Tints the most recently added image.
    pub fn tint_last_image(&mut self, color: Rgba, amount: f32, monochrome: bool) {
        if let Some(image) = self.images.last_mut() {
            image.tint = [color[0], color[1], color[2], amount.clamp(0.0, 1.0)];
            image.monochrome = monochrome;
        }
    }

    /// Cuts a rounded transparent region from the most recently added image.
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

    /// Draws the compact glyph centred vertically on `center_y`, using the
    /// supplied SVG's native portrait aspect ratio.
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

    /// Returns the width-to-height ratio of the compact mark.
    pub fn compact_mark_aspect() -> f32 {
        COMPACT_ASPECT
    }

    /// Adds the application mark to the scene.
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
    /// Adds a filled rectangle and returns the scene for chaining.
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

    /// Adds a rounded rectangle and returns the scene for chaining.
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

    /// Adds a rounded rectangle with per-corner radii.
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

    /// Draws one analytic Gaussian-blurred shadow layer: the blurred
    /// silhouette of the `(x, y, w, h)` rect at `radius`, with coverage
    /// falling off as `0.5 * erfc(sdf / (sigma * sqrt(2)))` outside it and
    /// plateauing at `fill` alpha inside. `sigma` is in logical pixels and
    /// is clamped to `256`; non-finite/non-positive sigma or geometry (or
    /// a non-visible fill) draws nothing. The caller positions the rect
    /// (typically the cast surface shifted by the light offset) and draws
    /// the surface itself afterwards so it occludes the plateau.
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

    /// Adds a rounded rectangle with a border.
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

    /// Like [`outlined_round_rect`](Self::outlined_round_rect) with per-corner
    /// radii `[top-left, top-right, bottom-right, bottom-left]`.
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

    /// Draws an analytic circular arc with round caps inside `(x, y, w, h)`.
    /// The outer radius fills the rect's inscribed circle and `thickness`
    /// runs inward, so an arc and an `outlined_round_rect` track with the
    /// same bounds and thickness line up exactly. `start` and `sweep` are
    /// radians clockwise from +x (screen coordinates, so `-FRAC_PI_2` is
    /// 12 o'clock); a sweep of `TAU` or more draws a closed ring with no
    /// caps. Coverage comes from the rect shader's analytic SDF, giving
    /// smooth antialiased curves at any size.
    #[allow(clippy::too_many_arguments)]
    /// Aspect-matched elliptical radial vignette scrim: `fill.a * center_ratio`
    /// at the center, smoothly ramping to `fill.a` toward the edges/corners.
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

    /// Analytic SDF round-cap Material checkmark drawn progressively from
    /// `0.0` (hidden) to `1.0` (fully written).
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

    /// Adds an analytic ring arc with round caps.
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
            // Thickness rides in border_width for the RingArc shader mode;
            // the fill carries the arc colour.
            border: Some((thickness, fill)),
            mask: RectMask::RingArc {
                start,
                sweep: sweep.min(std::f32::consts::TAU),
            },
        });
        self
    }

    /// Adds a filled circle and returns the scene for chaining.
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
    /// Adds left-aligned text to the scene.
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
    /// Adds text aligned to the supplied anchor.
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

    /// Anchored text with Lucid tabular/tracking overrides (see
    /// [`TextItem::tabular`]). Widget painting uses this for clock
    /// figures and metric values; other callers keep the heuristic.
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

    /// Sets the GPU quad scale around the run center for the most recently
    /// added text item (default `1.0`). Prevents re-rasterization and
    /// hinting jumps during smooth scale animations.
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

    /// Pins glyph raster subpixel bins to `Zero` for the most recently added
    /// text item so continuous translation animations stay free of bitmap-swap
    /// shimmer.
    pub fn pin_last_text_subpixel(&mut self) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.pin_subpixel = true;
        }
        self
    }

    /// Applies a per-glyph vertical wave lift (and synced glow envelope)
    /// directly on the shaped `cosmic_text` run of the most recently added
    /// text item, preserving exact kerning and advance widths.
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

    /// Sets the glow used by subsequent text items.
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

    /// Sets the Flex `ROND` axis (`0..=100`) on the most recently added text
    /// item. Text faces without a `ROND` axis ignore it.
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

    /// Sets the Material Symbols face on the most recently added text item.
    pub fn icon_variant(&mut self, variant: IconVariant) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.icon_variant = variant;
        }
        self
    }

    /// Sets the Material Symbols FILL axis (`0..=1`) on the most recent text
    /// item, overriding `symbol_filled`.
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

    /// Sets the Material Symbols GRAD axis (`-50..=200`) on the most recent
    /// text item.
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

    /// Sets an explicit Material Symbols opsz override (`20..=48`) on the most
    /// recent text item. `None`/NaN clears the override and follows pixel size.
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

    /// Sets an explicit Material Symbols wght override (`100..=700`) on the
    /// most recent text item.
    pub fn icon_weight(&mut self, weight: u16) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.icon_weight =
                Some(weight.clamp(crate::icons::ICON_WEIGHT_MIN, crate::icons::ICON_WEIGHT_MAX));
        }
        self
    }

    /// Applies a full [`IconAxes`] override to the most recently added text
    /// item. This explicitly sets FILL (overriding `symbol_filled`), GRAD,
    /// opsz and wght according to the axes' clamped values.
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

    /// Draws a Material Symbols icon with explicit face, fill and anchor.
    ///
    /// `y` follows the Icons-family em-box convention (top of the square icon
    /// box, not a text line-box top); use [`crate::render::icon_vcenter`] or
    /// [`crate::layout::centered_icon_y`] to centre it on a point.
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

    /// Draws a Material Symbols icon with explicit face, full variable axes and
    /// anchor. `y` is the em-box top (use [`crate::render::icon_vcenter`]);
    /// `axes.weight: None` uses `weight`; `axes.opsz: None` follows the
    /// rendered pixel size.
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
    /// Adds wrapped text lines to the scene.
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
    /// Appends another scene's items translated by `offset` and multiplied by
    /// `alpha`. Used for slide/fade page and launcher transitions when the
    /// renderer has no per-layer transform.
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

    /// Appends another scene scaled around `origin`, translated by `offset`
    /// and multiplied by `alpha`. Text sizes and corner radii scale with the
    /// geometry so Material pop-in transitions stay proportional.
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
