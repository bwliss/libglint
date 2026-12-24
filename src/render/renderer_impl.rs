// SPDX-License-Identifier: Apache-2.0
//! Inherent renderer methods.

use super::*;

/// Converts a logical-px [`BlurClip`] into the fullscreen blur
/// instance's local-space cutout (centre relative to the fullscreen
/// rect centre, physical px). `tint.b = 1` inverts the shader cutout
/// into this keep-inside mask.
fn blur_clip_cutout(
    clip: Option<BlurClip>,
    scale: f32,
    width: u32,
    height: u32,
) -> ([f32; 4], f32) {
    let Some(clip) = clip else {
        return ([0.0; 4], 0.0);
    };
    let cx = (clip.rect[0] + clip.rect[2] * 0.5) * scale - width as f32 * 0.5;
    let cy = (clip.rect[1] + clip.rect[3] * 0.5) * scale - height as f32 * 0.5;
    (
        [
            cx,
            cy,
            clip.rect[2] * 0.5 * scale,
            clip.rect[3] * 0.5 * scale,
        ],
        clip.radius * scale,
    )
}

/// Clear colour for rendering blur content into the layer: mirrors
/// the main frame's clear transform (sRGB linearisation + premultiply
/// by alpha) so a translucent scene clear frosts over its own colour
/// instead of transparent black.
fn blur_clear(content: &Scene, linear: bool) -> Rgba {
    let mut clear = if linear {
        to_linear(content.clear)
    } else {
        content.clear
    };
    let alpha = clear[3];
    clear[..3].iter_mut().for_each(|channel| *channel *= alpha);
    clear
}

impl Renderer {
    /// Creates the Vulkan instance, selects the best hardware GPU and builds the
    /// shared UI pipelines. Fails rather than falling back to a CPU adapter.
    pub fn new() -> Result<Self, RenderError> {
        let geometry = EffectsGeometry::from_env()?;
        if let Some(abi) = geometry.abi_version() {
            eprintln!("Glint: shared libglint ABI {abi} active");
        }
        Self::with_geometry(geometry)
    }

    /// Creates a renderer that fits effect radii in process. This is the
    /// convenient constructor for standalone tools, demos and tests that do
    /// not install `libglint.so`.
    pub fn new_embedded() -> Result<Self, RenderError> {
        Self::with_geometry(EffectsGeometry::in_process())
    }

    /// Separable foreground-blur passes over `layer` (content already
    /// rendered into `raw_view`): one horizontal pass, ping-ponging
    /// extra H/V rounds at larger radii. A single 25-tap pass at a
    /// wide radius taps sparsely and truncates the kernel (visible
    /// banding on static backdrops like the lockscreen wallpaper), so
    /// the total span is split across rounds — each pass uses
    /// `phys_radius / sqrt(rounds)`, keeping the effective sigma at
    /// the caller's radius while sampling each pass's kernel densely.
    /// Returns the per-pass span; the final vertical pass in the
    /// composite shader must use the same span. Final vertical pass
    /// runs in the composite shader, sampling `h_view`.
    fn blur_foreground_passes(
        &mut self,
        layer: &BlurLayer,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        phys_radius: f32,
    ) -> Result<f32, RenderError> {
        let rounds = if phys_radius > 56.0 {
            3
        } else if phys_radius > 10.0 {
            2
        } else {
            1
        };
        let pass_span = phys_radius / (rounds as f32).sqrt();
        let pass_frame = |dir: [f32; 4]| FrameData {
            images: vec![ImageInstance {
                rect: [0., 0., width as f32, height as f32],
                uv: [0., 0., 1., 1.],
                alpha: 1.,
                radius: 0.,
                monochrome: -pass_span,
                tint: dir,
                cutout_rect: [0.0; 4],
                cutout_radius: 0.0,
                rotation: 0.0,
            }],
            ..FrameData::default()
        };
        // Horizontal: raw -> h.
        self.gpu.render_frame(
            &pass_frame([1., 0., 0., 0.]),
            &layer.h_view,
            [0.; 4],
            format,
            None,
            Some(&layer.raw_binding),
            None,
            false,
        )?;
        for _ in 1..rounds {
            // Vertical: h -> raw, then horizontal again: raw -> h.
            self.gpu.render_frame(
                &pass_frame([0., 1., 0., 0.]),
                &layer.raw_view,
                [0.; 4],
                format,
                None,
                Some(&layer.h_binding),
                None,
                false,
            )?;
            self.gpu.render_frame(
                &pass_frame([1., 0., 0., 0.]),
                &layer.h_view,
                [0.; 4],
                format,
                None,
                Some(&layer.raw_binding),
                None,
                false,
            )?;
        }
        Ok(pass_span)
    }

    fn with_geometry(geometry: EffectsGeometry) -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let adapter = pick_adapter(&instance, None)?;
        let info = adapter.get_info();
        log_adapter(&info);
        let gpu = Gpu::new(adapter, info)?;
        let fonts = Fonts::new();
        Ok(Self {
            instance,
            gpu,
            fonts: Some(fonts),
            warmup_rx: None,
            warmup_pending: None,
            geometry,
        })
    }

    fn apply_warmup_payload(&mut self, (fonts, shaped): TextWarmupPayload) {
        self.fonts = Some(fonts);
        for (text, params, runs) in shaped {
            self.gpu.shaped_cache.insert(text, params, runs);
        }
        if let Some((texts, scale)) = self.warmup_pending.take() {
            let mut scene = Scene::new([0.0; 4]);
            scene.texts = texts;
            if let Some(fonts) = self.fonts.as_mut() {
                let _ = self.gpu.prepare_frame(
                    Some(fonts),
                    &scene,
                    &self.geometry,
                    scale,
                    (800, 1024),
                    false,
                );
            }
        }
    }

    /// Completes an in-flight background text warmup if its worker finished.
    pub fn poll_text_warmup(&mut self) {
        let Some(rx) = self.warmup_rx.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(payload) => self.apply_warmup_payload(payload),
            Err(std::sync::mpsc::TryRecvError::Empty) => self.warmup_rx = Some(rx),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                eprintln!("glint: text warmup thread disconnected unexpectedly");
                self.warmup_pending = None;
                self.fonts = Some(Fonts::new());
            }
        }
    }

    /// Returns true while background text shaping/fallback warmup is running.
    pub fn is_text_warming_up(&mut self) -> bool {
        self.poll_text_warmup();
        self.warmup_rx.is_some()
    }

    /// Pre-shapes `scene.texts` (including font-fallback scans and CPU glyph
    /// masks) on a background thread so exotic glyph fallbacks never freeze the
    /// UI thread. Textless scenes (e.g. loading spinner) keep rendering live.
    pub fn spawn_text_warmup(&mut self, scene: &Scene, scale: f32) {
        self.poll_text_warmup();
        if self.warmup_rx.is_some() {
            return;
        }
        let texts: Vec<TextItem> = scene
            .texts
            .iter()
            .filter(|item| !item.text.is_empty() && item.color[3] > 0.0)
            .cloned()
            .collect();
        if texts.is_empty() {
            return;
        }
        let Some(mut fonts) = self.fonts.take() else {
            return;
        };
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let worker_texts = texts.clone();
        let spawned = std::thread::Builder::new()
            .name("glint-text-warmup".to_owned())
            .spawn(move || {
                let mut shaped = Vec::new();
                let sans_family = fonts.sans_family.clone();
                let mono_family = fonts.mono_family.clone();
                for item in &worker_texts {
                    if item.family == FontFamily::Icons {
                        continue;
                    }
                    let size = (item.size * scale).max(1.0);
                    let family = match item.family {
                        FontFamily::Icons => Family::Name(item.icon_variant.family_name()),
                        FontFamily::Display if sans_family.is_some() => {
                            Family::Name(sans_family.as_deref().unwrap())
                        }
                        FontFamily::Display if fonts.has_display => Family::Name("Fredoka"),
                        FontFamily::Display if fonts.has_ui => Family::Name("Figtree"),
                        FontFamily::Display => Family::SansSerif,
                        FontFamily::Mono if mono_family.is_some() => {
                            Family::Name(mono_family.as_deref().unwrap())
                        }
                        FontFamily::Mono if fonts.has_mono => Family::Name("Google Sans Code"),
                        FontFamily::Mono => Family::Monospace,
                        FontFamily::Sans if sans_family.is_some() => {
                            Family::Name(sans_family.as_deref().unwrap())
                        }
                        FontFamily::Sans if fonts.has_sans => Family::Name("Google Sans Flex"),
                        FontFamily::Sans if fonts.has_ui => Family::Name("Figtree"),
                        FontFamily::Sans => Family::SansSerif,
                    };
                    let wrap_width = match item.max_width {
                        Some(width) if item.anchor == TextAnchor::Start => Some(width * scale),
                        _ => None,
                    };
                    let params = ShapeParams {
                        size_bits: size.to_bits(),
                        scale_bits: scale.to_bits(),
                        weight: item.weight,
                        family: item.family,
                        anchor: item.anchor,
                        wrap_width_bits: wrap_width.map(f32::to_bits),
                        tabular: item.tabular,
                        tracking_bits: item.tracking_em.map(f32::to_bits),
                    };
                    let runs: Arc<[ShapedRun]> = Arc::from(shape_text(
                        &mut fonts,
                        &item.text,
                        size,
                        item.weight,
                        item.family,
                        family,
                        scale,
                        wrap_width,
                        item.tabular,
                        item.tracking_em,
                    ));
                    for run in runs.iter() {
                        for glyph in &run.glyphs {
                            let physical_glyph = glyph.physical((0.0, run.line_y), 1.0);
                            let _ = fonts
                                .swash
                                .get_image(&mut fonts.system, physical_glyph.cache_key);
                        }
                    }
                    shaped.push((item.text.clone(), params, runs));
                }
                let _ = tx.send((fonts, shaped));
            });
        match spawned {
            Ok(_) => {
                self.warmup_rx = Some(rx);
                self.warmup_pending = Some((texts, scale));
            }
            Err(err) => {
                eprintln!("glint: could not spawn text warmup thread: {err}");
                self.fonts = Some(Fonts::new());
            }
        }
    }

    pub(super) fn ensure_fonts(&mut self) -> &mut Fonts {
        self.poll_text_warmup();
        if let Some(rx) = self.warmup_rx.take() {
            match rx.recv() {
                Ok(payload) => self.apply_warmup_payload(payload),
                Err(_) => {
                    self.warmup_pending = None;
                    self.fonts = Some(Fonts::new());
                }
            }
        }
        self.fonts.as_mut().expect("fonts restored")
    }

    /// Renders a scene into an offscreen RGBA8 image of `width` by `height`
    /// logical pixels at scale 1.0. Useful for snapshots, documentation and
    /// deterministic visual tests without a Wayland compositor.
    pub fn render_to_image(
        &mut self,
        scene: &Scene,
        width: u32,
        height: u32,
    ) -> Result<RenderedImage, RenderError> {
        if width == 0 || height == 0 {
            return Err(RenderError::new(
                "offscreen image dimensions must be non-zero",
            ));
        }
        let limit = self.gpu.device.limits().max_texture_dimension_2d;
        if width > limit || height > limit {
            return Err(RenderError::new(format!(
                "offscreen image {width}x{height} exceeds GPU limit {limit}"
            )));
        }
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glint offscreen target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let linear = true;
        let _ = self.ensure_fonts();
        let mut frame = self.gpu.prepare_frame(
            self.fonts.as_mut(),
            scene,
            &self.geometry,
            1.0,
            (width, height),
            linear,
        )?;
        // The offscreen path does not implement the Wayland foreground-blur
        // compositor pass; flatten any foreground blur content in order.
        if let Some((content, _radius, _clip, _fused)) = &scene.foreground_blur {
            let mut flat = self.gpu.prepare_frame(
                self.fonts.as_mut(),
                content,
                &self.geometry,
                1.0,
                (width, height),
                linear,
            )?;
            frame.rects.splice(0..0, flat.rects.drain(..));
            frame
                .shape_vertices
                .splice(0..0, flat.shape_vertices.drain(..));
            frame.images.splice(0..0, flat.images.drain(..));
            frame.marks.splice(0..0, flat.marks.drain(..));
            frame
                .compact_marks
                .splice(0..0, flat.compact_marks.drain(..));
            frame.glyphs.splice(0..0, flat.glyphs.drain(..));
            frame.glow_glyphs.splice(0..0, flat.glow_glyphs.drain(..));
        }
        let mut clear = to_linear(scene.clear);
        let alpha = clear[3];
        clear[..3].iter_mut().for_each(|c| *c *= alpha);
        let use_msaa = !frame.shape_vertices.is_empty()
            && self
                .gpu
                .adapter
                .get_texture_format_features(format)
                .flags
                .contains(
                    wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                        | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
                );
        let multisampled = use_msaa.then(|| {
            self.gpu
                .device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("glint shape antialiasing"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 4,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        });
        self.gpu.render_frame(
            &frame,
            &view,
            clear,
            format,
            multisampled.as_ref(),
            None,
            None,
            false,
        )?;
        let unpadded = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = unpadded.div_ceil(align) * align;
        let buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glint offscreen readback"),
            size: (padded as u64) * (height as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.gpu.queue.submit(Some(encoder.finish()));
        let (tx, rx) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        self.gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|err| RenderError::new(format!("offscreen GPU poll failed: {err}")))?;
        rx.recv()
            .map_err(|err| RenderError::new(format!("offscreen readback channel closed: {err}")))?
            .map_err(|err| RenderError::new(format!("offscreen readback failed: {err}")))?;
        let mapped = buffer.slice(..).get_mapped_range();
        let mut rgba = Vec::with_capacity((unpadded as usize) * (height as usize));
        for row in 0..height as usize {
            let start = row * padded as usize;
            rgba.extend_from_slice(&mapped[start..start + unpadded as usize]);
        }
        drop(mapped);
        buffer.unmap();
        Ok(RenderedImage {
            width,
            height,
            rgba,
        })
    }

    /// Returns details for the selected GPU adapter.
    pub fn adapter_summary(&self) -> AdapterSummary {
        self.gpu.summary.clone()
    }

    /// Returns the underlying GPU device.
    pub fn device(&self) -> &wgpu::Device {
        &self.gpu.device
    }

    /// Returns Material Symbols cache/rasterization instrumentation for this
    /// renderer since creation or the last [`Self::reset_icon_render_stats`].
    pub fn icon_render_stats(&self) -> IconRenderStats {
        self.gpu.icon_render_stats()
    }

    /// Resets request/hit/miss/rasterization/eviction counters while keeping
    /// cached glyph masks warm.
    pub fn reset_icon_render_stats(&mut self) {
        self.gpu.reset_icon_render_stats();
    }

    /// Selects the sans-serif family used by subsequent text.
    pub fn set_font_family(&mut self, name: &str) {
        // Lucid Theme.qml: "" or the legacy "Google Sans" selects the
        // bundled Google Sans Flex brand; any other configured family
        // (e.g. the live "Allo Variable") is used verbatim.
        let has_sans = self.ensure_fonts().has_sans;
        let resolved = crate::typography::resolve_sans_family(name, has_sans);
        let effective = self.find_installed_family(&resolved).unwrap_or_else(|| {
            // Surface the miss instead of silently shaping in the
            // platform fallback font.
            eprintln!(
                "glint: configured font family {resolved:?} is not installed; \
                     text will fall back to the platform sans"
            );
            resolved.clone()
        });
        let fonts = self.ensure_fonts();
        if fonts.sans_family.as_deref() != Some(effective.as_str()) {
            fonts.sans_family = Some(effective);
            self.gpu.shaped_cache = TextShapeCache::default();
        }
    }

    /// Selects the monospaced family used by subsequent text.
    pub fn set_mono_family(&mut self, name: &str) {
        let lookup = name.trim();
        let found = self.find_installed_family(lookup);
        let fonts = self.ensure_fonts();
        if fonts.mono_family != found {
            fonts.mono_family = found;
            self.gpu.shaped_cache = TextShapeCache::default();
        }
    }

    /// Pushes Lucid's effective type scale (`LookConfig::type_scale`)
    /// so shaping can recover authored role sizes for LText tracking.
    pub fn set_type_scale(&mut self, type_scale: f32) {
        let fonts = self.ensure_fonts();
        if type_scale.is_finite() && type_scale > 0.0 && fonts.type_scale != type_scale {
            fonts.type_scale = type_scale;
            self.gpu.shaped_cache = TextShapeCache::default();
        }
    }

    fn find_installed_family(&mut self, lookup: &str) -> Option<String> {
        if lookup.is_empty() || lookup.eq_ignore_ascii_case("Default") {
            return None;
        }
        // Exact family first, then style-suffixed forms such as
        // "Geist Mono Medium" (family + style, as fontconfig accepts).
        let mut candidates = crate::typography::family_candidates(lookup);
        // Variable-font naming drift: configs variously write "Allo" and
        // "Allo Variable" for the same installed face. Try both spellings
        // before giving up — a miss here silently falls back to the
        // platform sans (Noto Sans) at shaping time.
        for candidate in candidates.clone() {
            if candidate.to_ascii_lowercase().ends_with(" variable") {
                candidates.push(candidate[..candidate.len() - " Variable".len()].to_owned());
            } else {
                candidates.push(format!("{candidate} Variable"));
            }
        }
        let fonts = self.ensure_fonts();
        for candidate in &candidates {
            if let Some(family) = fonts
                .system
                .db()
                .faces()
                .flat_map(|face| &face.families)
                .find(|(family, _)| family.eq_ignore_ascii_case(candidate))
                .map(|(family, _)| family.clone())
            {
                return Some(family);
            }
        }
        // Prefix scan: a configured stem ("Allo") matching the installed
        // family ("Allo Variable") the way fontconfig accepts it.
        for candidate in &candidates {
            let prefix = format!("{} ", candidate.trim());
            if let Some(family) = fonts
                .system
                .db()
                .faces()
                .flat_map(|face| &face.families)
                .find(|(family, _)| {
                    family.len() > prefix.len()
                        && family[..prefix.len()].eq_ignore_ascii_case(&prefix)
                })
                .map(|(family, _)| family.clone())
            {
                return Some(family);
            }
        }
        None
    }

    /// Raw Wayland handles for a `wl_surface` and its connection.
    pub fn create_surface(
        &self,
        display: RawDisplayHandle,
        window: RawWindowHandle,
    ) -> Result<wgpu::Surface<'static>, RenderError> {
        // SAFETY: the caller keeps both the wl_display and wl_surface alive for
        // longer than the returned surface (owned by the Wayland state).
        unsafe {
            self.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: display,
                    raw_window_handle: window,
                })
        }
        .map_err(|err| RenderError::new(format!("Vulkan surface creation failed: {err}")))
    }

    /// Makes sure the active device can present to `surface`. If the preferred
    /// GPU cannot, another hardware GPU is selected; software is still refused.
    /// Returns true when the device was replaced.
    pub fn ensure_adapter_for_surface(
        &mut self,
        surface: &wgpu::Surface<'static>,
    ) -> Result<bool, RenderError> {
        if self.gpu.adapter.is_surface_supported(surface) {
            return Ok(false);
        }
        let adapter = pick_adapter(&self.instance, Some(surface))?;
        let info = adapter.get_info();
        log_adapter(&info);
        self.gpu = Gpu::new(adapter, info)?;
        Ok(true)
    }

    /// Wraps a wgpu surface in a configured presentation target.
    pub fn create_target(
        &self,
        surface: wgpu::Surface<'static>,
        transparent: bool,
        logical_w: u32,
        logical_h: u32,
        scale: f64,
    ) -> Result<SurfaceTarget, RenderError> {
        let caps = surface.get_capabilities(&self.gpu.adapter);
        let format = [
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureFormat::Bgra8UnormSrgb,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        ]
        .into_iter()
        .find(|f| caps.formats.contains(f))
        .or_else(|| caps.formats.first().copied())
        .ok_or_else(|| RenderError::new("Wayland surface reports no supported formats"))?;

        let alpha_mode = if transparent {
            [
                wgpu::CompositeAlphaMode::PreMultiplied,
                wgpu::CompositeAlphaMode::PostMultiplied,
                wgpu::CompositeAlphaMode::Inherit,
                wgpu::CompositeAlphaMode::Opaque,
            ]
            .into_iter()
            .find(|mode| caps.alpha_modes.contains(mode))
            .unwrap_or(wgpu::CompositeAlphaMode::Auto)
        } else if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            wgpu::CompositeAlphaMode::Auto
        };

        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            // Wayland presents are mailbox-like; don't stall the UI loop on vsync.
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };

        let scale = if scale.is_finite() && scale >= 1.0 {
            scale
        } else {
            1.0
        };
        let physical_w = physical_dim(logical_w, scale);
        let physical_h = physical_dim(logical_h, scale);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: physical_w,
            height: physical_h,
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![format],
        };
        surface.configure(&self.gpu.device, &config);
        Ok(SurfaceTarget {
            backdrop: None,
            backdrop_rect: None,
            blur: None,
            surface,
            config,
            multisampled: None,
            logical_w: logical_w.max(1),
            logical_h: logical_h.max(1),
            scale,
        })
    }

    /// Clears the cached backdrop for a surface target.
    pub fn clear_backdrop(&self, target: &mut SurfaceTarget) {
        target.backdrop = None;
        target.backdrop_rect = None;
    }

    /// Places the backdrop texture inside a logical rect (with a corner
    /// radius in logical pixels) instead of stretching it over the whole
    /// target. `None` restores the full-target placement. Used by the
    /// screenshot markup preview, where the capture sits centred over a
    /// dimmed screen at its native resolution.
    pub fn set_backdrop_placement(
        &self,
        target: &mut SurfaceTarget,
        placement: Option<([f32; 4], f32)>,
    ) {
        target.backdrop_rect = placement;
    }

    /// Sets the backdrop image and tone for a surface target.
    pub fn set_backdrop(
        &self,
        target: &mut SurfaceTarget,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) -> Result<(), String> {
        let limit = self.gpu.device.limits().max_texture_dimension_2d;
        if w == 0 || h == 0 || w > limit || h > limit || rgba.len() != w as usize * h as usize * 4 {
            return Err(format!("unsupported backdrop size {w}×{h}"));
        }
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bwliss frozen backdrop"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: if target.config.format.is_srgb() {
                wgpu::TextureFormat::Rgba8UnormSrgb
            } else {
                wgpu::TextureFormat::Rgba8Unorm
            },
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.gpu.queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            size,
        );
        let view = texture.create_view(&Default::default());
        target.backdrop = Some(
            self.gpu
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bwliss backdrop binding"),
                    layout: &self.gpu.atlas_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.gpu.sampler),
                        },
                    ],
                }),
        );
        target.backdrop_rect = None;
        Ok(())
    }

    /// Draws `scene` into the surface target. A deferred acquire keeps the
    /// caller's frame pending so the next event-loop tick retries it.
    pub fn render(
        &mut self,
        target: &mut SurfaceTarget,
        scene: &Scene,
    ) -> Result<RenderOutcome, RenderError> {
        self.poll_text_warmup();
        if self.fonts.is_none()
            && (!scene.texts.is_empty()
                || scene
                    .foreground_blur
                    .as_ref()
                    .is_some_and(|(content, _, _, _)| !content.texts.is_empty()))
        {
            return Ok(RenderOutcome::Deferred);
        }
        let frame_texture = match target.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                target.surface.configure(&self.gpu.device, &target.config);
                match target.surface.get_current_texture() {
                    Ok(frame) => frame,
                    Err(wgpu::SurfaceError::Timeout) => return Ok(RenderOutcome::Deferred),
                    Err(err) => {
                        return Err(RenderError::new(format!("surface acquire failed: {err}")))
                    }
                }
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(RenderOutcome::Deferred),
            Err(err) => return Err(RenderError::new(format!("surface acquire failed: {err}"))),
        };

        let view = frame_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let scale = target.scale as f32;
        let linear = target.config.format.is_srgb();
        let dimensions = (target.config.width, target.config.height);
        let mut blurred = None;
        if let Some((content, radius, clip, frost)) = &scene.foreground_blur {
            let layer = target
                .blur
                .get_or_insert_with(|| self.gpu.blur_layer(dimensions, target.config.format));
            let frame = self.gpu.prepare_frame(
                self.fonts.as_mut(),
                content,
                &self.geometry,
                scale,
                dimensions,
                linear,
            )?;
            self.gpu.render_frame(
                &frame,
                &layer.raw_view,
                blur_clear(content, linear),
                target.config.format,
                None,
                None,
                None,
                false,
            )?;
            let phys_radius = (radius * scale).max(0.0);
            if phys_radius > 0.05 {
                let _pass_span = self.blur_foreground_passes(
                    layer,
                    target.config.width,
                    target.config.height,
                    target.config.format,
                    phys_radius,
                )?;
                blurred = Some((&layer.h_binding, _pass_span, *clip, *frost));
            } else {
                blurred = Some((&layer.raw_binding, 0.0, *clip, *frost));
            }
        }
        let mut frame = self.gpu.prepare_frame(
            self.fonts.as_mut(),
            scene,
            &self.geometry,
            scale,
            (target.config.width, target.config.height),
            linear,
        )?;
        if target.backdrop.is_some() {
            let (rect, radius) = backdrop_draw_rect(
                target.config.width,
                target.config.height,
                target.scale,
                target.backdrop_rect,
            );
            frame.images.push(ImageInstance {
                rect,
                uv: [0., 0., 1., 1.],
                alpha: 1.,
                radius,
                monochrome: 0.,
                tint: [0., 0., 0., 0.],
                cutout_rect: [0.0; 4],
                cutout_radius: 0.0,
                rotation: 0.0,
            });
        }
        if let Some((_, radius, clip, frost)) = blurred {
            frame.images.push(ImageInstance {
                rect: [
                    0.,
                    0.,
                    target.config.width as f32,
                    target.config.height as f32,
                ],
                uv: [0., 0., 1., 1.],
                alpha: if frost > 0.0 { frost } else { 1.0 },
                radius: 0.,
                monochrome: -radius,
                tint: [
                    0.,
                    1.,
                    if frost > 0.0 {
                        2.0
                    } else if clip.is_some() {
                        1.0
                    } else {
                        0.0
                    },
                    clip.map_or(0.0, |c| (c.feather * scale).max(0.0)),
                ],
                cutout_rect: blur_clip_cutout(
                    clip,
                    scale,
                    target.config.width,
                    target.config.height,
                )
                .0,
                cutout_radius: blur_clip_cutout(
                    clip,
                    scale,
                    target.config.width,
                    target.config.height,
                )
                .1,
                rotation: 0.0,
            });
        }
        let mut clear = if linear {
            to_linear(scene.clear)
        } else {
            scene.clear
        };
        let alpha = clear[3];
        clear[..3].iter_mut().for_each(|channel| *channel *= alpha);
        let use_msaa = !frame.shape_vertices.is_empty()
            && self
                .gpu
                .adapter
                .get_texture_format_features(target.config.format)
                .flags
                .contains(
                    wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                        | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
                );
        let multisampled = use_msaa.then(|| {
            target.multisampled.get_or_insert_with(|| {
                self.gpu
                    .device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("bwliss shape antialiasing"),
                        size: wgpu::Extent3d {
                            width: target.config.width,
                            height: target.config.height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 4,
                        dimension: wgpu::TextureDimension::D2,
                        format: target.config.format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                        view_formats: &[],
                    })
                    .create_view(&wgpu::TextureViewDescriptor::default())
            })
        });
        self.gpu.render_frame(
            &frame,
            &view,
            clear,
            target.config.format,
            multisampled.map(|view| &*view),
            target.backdrop.as_ref(),
            blurred.map(|(binding, _, _, _)| binding),
            false,
        )?;
        frame_texture.present();
        Ok(RenderOutcome::Presented)
    }

    /// Draws several scenes into the same target without clearing between
    /// them. Each scene's `clip` scissor-rects its own primitives, which lets
    /// one surface composite a panel, a clipped scrolling list, and chrome.
    pub fn render_layers(
        &mut self,
        target: &mut SurfaceTarget,
        scenes: &[&Scene],
    ) -> Result<RenderOutcome, RenderError> {
        if scenes.is_empty() {
            return Ok(RenderOutcome::Presented);
        }
        if scenes.len() == 1 {
            return self.render(target, scenes[0]);
        }
        self.poll_text_warmup();
        if self.fonts.is_none()
            && scenes.iter().any(|scene| {
                !scene.texts.is_empty()
                    || scene
                        .foreground_blur
                        .as_ref()
                        .is_some_and(|(content, _, _, _)| !content.texts.is_empty())
            })
        {
            return Ok(RenderOutcome::Deferred);
        }
        let frame_texture = match target.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                target.surface.configure(&self.gpu.device, &target.config);
                match target.surface.get_current_texture() {
                    Ok(frame) => frame,
                    Err(wgpu::SurfaceError::Timeout) => return Ok(RenderOutcome::Deferred),
                    Err(err) => {
                        return Err(RenderError::new(format!("surface acquire failed: {err}")))
                    }
                }
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(RenderOutcome::Deferred),
            Err(err) => return Err(RenderError::new(format!("surface acquire failed: {err}"))),
        };
        let view = frame_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let scale = target.scale as f32;
        let linear = target.config.format.is_srgb();
        let dimensions = (target.config.width, target.config.height);
        let mut blurred = None;
        let base = scenes[0];
        if let Some((content, radius, clip, frost)) = &base.foreground_blur {
            let layer = target
                .blur
                .get_or_insert_with(|| self.gpu.blur_layer(dimensions, target.config.format));
            let frame = self.gpu.prepare_frame(
                self.fonts.as_mut(),
                content,
                &self.geometry,
                scale,
                dimensions,
                linear,
            )?;
            self.gpu.render_frame(
                &frame,
                &layer.raw_view,
                blur_clear(content, linear),
                target.config.format,
                None,
                None,
                None,
                false,
            )?;
            let phys_radius = (radius * scale).max(0.0);
            if phys_radius > 0.05 {
                let _pass_span = self.blur_foreground_passes(
                    layer,
                    target.config.width,
                    target.config.height,
                    target.config.format,
                    phys_radius,
                )?;
                blurred = Some((&layer.h_binding, _pass_span, *clip, *frost));
            } else {
                blurred = Some((&layer.raw_binding, 0.0, *clip, *frost));
            }
        }
        let mut frame = self.gpu.prepare_frame(
            self.fonts.as_mut(),
            base,
            &self.geometry,
            scale,
            dimensions,
            linear,
        )?;
        if target.backdrop.is_some() {
            let (rect, radius) = backdrop_draw_rect(
                target.config.width,
                target.config.height,
                target.scale,
                target.backdrop_rect,
            );
            frame.images.push(ImageInstance {
                rect,
                uv: [0., 0., 1., 1.],
                alpha: 1.,
                radius,
                monochrome: 0.,
                tint: [0., 0., 0., 0.],
                cutout_rect: [0.0; 4],
                cutout_radius: 0.0,
                rotation: 0.0,
            });
        }
        if let Some((_, radius, clip, frost)) = blurred {
            frame.images.push(ImageInstance {
                rect: [
                    0.,
                    0.,
                    target.config.width as f32,
                    target.config.height as f32,
                ],
                uv: [0., 0., 1., 1.],
                alpha: if frost > 0.0 { frost } else { 1.0 },
                radius: 0.,
                monochrome: -radius,
                tint: [
                    0.,
                    1.,
                    if frost > 0.0 {
                        2.0
                    } else if clip.is_some() {
                        1.0
                    } else {
                        0.0
                    },
                    clip.map_or(0.0, |c| (c.feather * scale).max(0.0)),
                ],
                cutout_rect: blur_clip_cutout(
                    clip,
                    scale,
                    target.config.width,
                    target.config.height,
                )
                .0,
                cutout_radius: blur_clip_cutout(
                    clip,
                    scale,
                    target.config.width,
                    target.config.height,
                )
                .1,
                rotation: 0.0,
            });
        }
        let mut clear = if linear {
            to_linear(base.clear)
        } else {
            base.clear
        };
        let alpha = clear[3];
        clear[..3].iter_mut().for_each(|channel| *channel *= alpha);
        self.gpu.render_frame(
            &frame,
            &view,
            clear,
            target.config.format,
            None,
            target.backdrop.as_ref(),
            blurred.map(|(binding, _, _, _)| binding),
            false,
        )?;
        for scene in &scenes[1..] {
            let mut layer_blurred = None;
            if let Some((content, radius, clip, frost)) = &scene.foreground_blur {
                let layer = target
                    .blur
                    .get_or_insert_with(|| self.gpu.blur_layer(dimensions, target.config.format));
                let prep = self.gpu.prepare_frame(
                    self.fonts.as_mut(),
                    content,
                    &self.geometry,
                    scale,
                    dimensions,
                    linear,
                )?;
                self.gpu.render_frame(
                    &prep,
                    &layer.raw_view,
                    blur_clear(content, linear),
                    target.config.format,
                    None,
                    None,
                    None,
                    false,
                )?;
                let phys_radius = (radius * scale).max(0.0);
                if phys_radius > 0.05 {
                    let pass_span = self.blur_foreground_passes(
                        layer,
                        target.config.width,
                        target.config.height,
                        target.config.format,
                        phys_radius,
                    )?;
                    layer_blurred = Some((&layer.h_binding, pass_span, *clip, *frost));
                } else {
                    layer_blurred = Some((&layer.raw_binding, 0.0, *clip, *frost));
                }
            }
            let mut frame = self.gpu.prepare_frame(
                self.fonts.as_mut(),
                *scene,
                &self.geometry,
                scale,
                dimensions,
                linear,
            )?;
            if let Some((_, radius, clip, frost)) = layer_blurred {
                let (cutout_rect, cutout_radius) =
                    blur_clip_cutout(clip, scale, target.config.width, target.config.height);
                frame.images.push(ImageInstance {
                    rect: [
                        0.,
                        0.,
                        target.config.width as f32,
                        target.config.height as f32,
                    ],
                    uv: [0., 0., 1., 1.],
                    alpha: if frost > 0.0 { frost } else { 1.0 },
                    radius: 0.,
                    monochrome: -radius,
                    tint: [
                        0.,
                        1.,
                        if frost > 0.0 {
                            2.0
                        } else if clip.is_some() {
                            1.0
                        } else {
                            0.0
                        },
                        clip.map_or(0.0, |c| (c.feather * scale).max(0.0)),
                    ],
                    cutout_rect,
                    cutout_radius,
                    rotation: 0.0,
                });
            }
            self.gpu.render_frame(
                &frame,
                &view,
                [0.; 4],
                target.config.format,
                None,
                None,
                layer_blurred.map(|(binding, _, _, _)| binding),
                true,
            )?;
        }
        frame_texture.present();
        Ok(RenderOutcome::Presented)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_clip_cutout_uses_half_extents_and_handles_none() {
        assert_eq!(blur_clip_cutout(None, 1.5, 1920, 1080), ([0.0; 4], 0.0));
        let clip = BlurClip {
            rect: [100.0, 50.0, 400.0, 240.0],
            radius: 28.0,
            feather: 0.0,
        };
        let (cutout, radius) = blur_clip_cutout(Some(clip), 1.5, 1920, 1080);
        assert!((cutout[0] - ((100.0 + 200.0) * 1.5 - 960.0)).abs() < 1e-4);
        assert!((cutout[1] - ((50.0 + 120.0) * 1.5 - 540.0)).abs() < 1e-4);
        assert!((cutout[2] - 300.0).abs() < 1e-4);
        assert!((cutout[3] - 180.0).abs() < 1e-4);
        assert!((radius - 42.0).abs() < 1e-4);
    }
}
