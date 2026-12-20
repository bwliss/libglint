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
            rect.radii = [
                rect.radii[3],
                rect.radii[2],
                rect.radii[1],
                rect.radii[0],
            ];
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
        self.foreground_blur = Some((Box::new(content), radius));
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
            marks: Vec::new(),
            compact_marks: Vec::new(),
            texts: Vec::new(),
        }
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

    /// Lucid's Material 3 expressive loading indicator: one shape morphing
    /// through the sequence while it turns (`t` in shape steps, 650ms each).
    /// With `contained`, it sits on a primary-container disc at 62% size.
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
        let step = (t.floor() as i64).rem_euclid(SEQUENCE.len() as i64) as usize;
        let f = t - t.floor();
        let e = 1.0 - (1.0 - (f * 1.6).min(1.0)).powi(3);
        let rotation = t * 140.0 + e * 50.0;
        self.shape_morph_rotated(
            cx - sz * 0.5,
            cy - sz * 0.5,
            sz,
            sz,
            SEQUENCE[step],
            SEQUENCE[(step + 1) % SEQUENCE.len()],
            e,
            rotation,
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
                    tint: [0.0; 4],
                    monochrome: false,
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
        });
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
            item.icon_fill = Some(if fill.is_finite() { fill.clamp(0.0, 1.0) } else { 0.0 });
        }
        self
    }

    /// Sets the Material Symbols GRAD axis (`-50..=200`) on the most recent
    /// text item.
    pub fn icon_grad(&mut self, grad: f32) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.icon_grad = if grad.is_finite() {
                let clamped = grad.clamp(
                    crate::icons::ICON_GRAD_MIN,
                    crate::icons::ICON_GRAD_MAX,
                );
                if clamped == 0.0 { 0.0 } else { clamped }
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
                Some(opsz.clamp(
                    crate::icons::ICON_OPSZ_MIN,
                    crate::icons::ICON_OPSZ_MAX,
                ))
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
            item.icon_weight = Some(weight.clamp(
                crate::icons::ICON_WEIGHT_MIN,
                crate::icons::ICON_WEIGHT_MAX,
            ));
        }
        self
    }

    /// Applies a full [`IconAxes`] override to the most recently added text
    /// item. This explicitly sets FILL (overriding `symbol_filled`), GRAD,
    /// opsz and wght according to the axes' clamped values.
    pub fn icon_axes(&mut self, axes: IconAxes) -> &mut Self {
        if let Some(item) = self.texts.last_mut() {
            item.icon_fill = Some(if axes.fill.is_finite() {
                axes.fill.clamp(crate::icons::ICON_FILL_MIN, crate::icons::ICON_FILL_MAX)
            } else {
                crate::icons::ICON_FILL_DEFAULT
            });
            item.icon_grad = if axes.grad.is_finite() {
                let clamped = axes.grad.clamp(
                    crate::icons::ICON_GRAD_MIN,
                    crate::icons::ICON_GRAD_MAX,
                );
                if clamped == 0.0 { 0.0 } else { clamped }
            } else {
                crate::icons::ICON_GRAD_DEFAULT
            };
            item.icon_opsz = axes.opsz.and_then(|value| {
                value.is_finite().then(|| {
                    value.clamp(crate::icons::ICON_OPSZ_MIN, crate::icons::ICON_OPSZ_MAX)
                })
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
                    tint: image.tint,
                    monochrome: image.monochrome,
                    cutout: image.cutout,
                });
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
                    RectMask::Circle { center: (x, y), radius } => RectMask::Circle {
                        center: (x * scale, y * scale),
                        radius: radius * scale,
                    },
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
                    tint: image.tint,
                    monochrome: image.monochrome,
                    cutout: image.cutout.map(|[cx, cy, hw, hh, r]| {
                        [cx * scale, cy * scale, hw * scale, hh * scale, r * scale]
                    }),
                });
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
            });
        }
    }
}

