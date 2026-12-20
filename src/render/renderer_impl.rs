// SPDX-License-Identifier: Apache-2.0
//! Inherent renderer methods.

use super::*;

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
            fonts,
            geometry,
        })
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
            return Err(RenderError::new("offscreen image dimensions must be non-zero"));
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
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let linear = true;
        let mut frame = self.gpu.prepare_frame(
            &mut self.fonts,
            scene,
            &self.geometry,
            1.0,
            (width, height),
            linear,
        )?;
        // The offscreen path does not implement the Wayland foreground-blur
        // compositor pass; flatten any foreground blur content in order.
        if let Some((content, _radius)) = &scene.foreground_blur {
            let mut flat = self.gpu.prepare_frame(
                &mut self.fonts,
                content,
                &self.geometry,
                1.0,
                (width, height),
                linear,
            )?;
            frame.rects.splice(0..0, flat.rects.drain(..));
            frame.shape_vertices.splice(0..0, flat.shape_vertices.drain(..));
            frame.images.splice(0..0, flat.images.drain(..));
            frame.marks.splice(0..0, flat.marks.drain(..));
            frame.compact_marks.splice(0..0, flat.compact_marks.drain(..));
            frame.glyphs.splice(0..0, flat.glyphs.drain(..));
        }
        let mut clear = to_linear(scene.clear);
        let alpha = clear[3];
        clear[..3].iter_mut().for_each(|c| *c *= alpha);
        let use_msaa = !frame.shape_vertices.is_empty()
            && self.gpu.adapter.get_texture_format_features(format).flags.contains(
                wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                    | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
            );
        let multisampled = use_msaa.then(|| {
            self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("glint shape antialiasing"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 4,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            }).create_view(&Default::default())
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
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        self.gpu.queue.submit(Some(encoder.finish()));
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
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
        Ok(RenderedImage { width, height, rgba })
    }

    pub fn adapter_summary(&self) -> AdapterSummary {
        self.gpu.summary.clone()
    }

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

    pub fn set_font_family(&mut self, name: &str) {
        // Lucid Theme.qml: "" or the legacy "Google Sans" selects the
        // bundled Google Sans Flex brand; any other configured family
        // (e.g. the live "Allo Variable") is used verbatim.
        let resolved = crate::typography::resolve_sans_family(name, self.fonts.has_sans);
        let effective = self
            .find_installed_family(&resolved)
            .unwrap_or_else(|| resolved.clone());
        if self.fonts.sans_family.as_deref() != Some(effective.as_str()) {
            self.fonts.sans_family = Some(effective);
            self.gpu.shaped_cache = TextShapeCache::default();
        }
    }

    pub fn set_mono_family(&mut self, name: &str) {
        let lookup = name.trim();
        let found = self.find_installed_family(lookup);
        if self.fonts.mono_family != found {
            self.fonts.mono_family = found;
            self.gpu.shaped_cache = TextShapeCache::default();
        }
    }

    /// Pushes Lucid's effective type scale (`LookConfig::type_scale`)
    /// so shaping can recover authored role sizes for LText tracking.
    pub fn set_type_scale(&mut self, type_scale: f32) {
        if type_scale.is_finite() && type_scale > 0.0 && self.fonts.type_scale != type_scale {
            self.fonts.type_scale = type_scale;
            self.gpu.shaped_cache = TextShapeCache::default();
        }
    }

    fn find_installed_family(&self, lookup: &str) -> Option<String> {
        if lookup.is_empty() || lookup.eq_ignore_ascii_case("Default") {
            return None;
        }
        // Exact family first, then style-suffixed forms such as
        // "Geist Mono Medium" (family + style, as fontconfig accepts).
        for candidate in crate::typography::family_candidates(lookup) {
            if let Some(family) = self
                .fonts
                .system
                .db()
                .faces()
                .flat_map(|face| &face.families)
                .find(|(family, _)| family.eq_ignore_ascii_case(&candidate))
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
        if let Some((content, radius)) = &scene.foreground_blur {
            let layer = target
                .blur
                .get_or_insert_with(|| self.gpu.blur_layer(dimensions, target.config.format));
            let frame = self.gpu.prepare_frame(
                &mut self.fonts,
                content,
                &self.geometry,
                scale,
                dimensions,
                linear,
            )?;
            self.gpu.render_frame(
                &frame,
                &layer.raw_view,
                [0.; 4],
                target.config.format,
                None,
                None,
                None,
                false,
            )?;
            let phys_radius = (radius * scale).max(0.0);
            if phys_radius > 0.05 {
                let h_frame = FrameData {
                    images: vec![ImageInstance {
                        rect: [
                            0.,
                            0.,
                            target.config.width as f32,
                            target.config.height as f32,
                        ],
                        uv: [0., 0., 1., 1.],
                        alpha: 1.,
                        radius: 0.,
                        monochrome: -phys_radius,
                        tint: [1., 0., 0., 0.],
                        cutout_rect: [0.0; 4],
                        cutout_radius: 0.0,
                    }],
                    ..FrameData::default()
                };
                self.gpu.render_frame(
                    &h_frame,
                    &layer.h_view,
                    [0.; 4],
                    target.config.format,
                    None,
                    Some(&layer.raw_binding),
                    None,
                    false,
                )?;
                blurred = Some((&layer.h_binding, phys_radius));
            } else {
                blurred = Some((&layer.raw_binding, 0.0));
            }
        }
        let mut frame = self.gpu.prepare_frame(
            &mut self.fonts,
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
            });
        }
        if let Some((_, radius)) = blurred {
            frame.images.push(ImageInstance {
                rect: [
                    0.,
                    0.,
                    target.config.width as f32,
                    target.config.height as f32,
                ],
                uv: [0., 0., 1., 1.],
                alpha: 1.,
                radius: 0.,
                monochrome: -radius,
                tint: [0., 1., 0., 0.],
                cutout_rect: [0.0; 4],
                cutout_radius: 0.0,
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
            blurred.map(|(binding, _)| binding),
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
        if let Some((content, radius)) = &base.foreground_blur {
            let layer = target
                .blur
                .get_or_insert_with(|| self.gpu.blur_layer(dimensions, target.config.format));
            let frame = self.gpu.prepare_frame(
                &mut self.fonts,
                content,
                &self.geometry,
                scale,
                dimensions,
                linear,
            )?;
            self.gpu.render_frame(
                &frame,
                &layer.raw_view,
                [0.; 4],
                target.config.format,
                None,
                None,
                None,
                false,
            )?;
            let phys_radius = (radius * scale).max(0.0);
            if phys_radius > 0.05 {
                let h_frame = FrameData {
                    images: vec![ImageInstance {
                        rect: [
                            0.,
                            0.,
                            target.config.width as f32,
                            target.config.height as f32,
                        ],
                        uv: [0., 0., 1., 1.],
                        alpha: 1.,
                        radius: 0.,
                        monochrome: -phys_radius,
                        tint: [1., 0., 0., 0.],
                        cutout_rect: [0.0; 4],
                        cutout_radius: 0.0,
                    }],
                    ..FrameData::default()
                };
                self.gpu.render_frame(
                    &h_frame,
                    &layer.h_view,
                    [0.; 4],
                    target.config.format,
                    None,
                    Some(&layer.raw_binding),
                    None,
                    false,
                )?;
                blurred = Some((&layer.h_binding, phys_radius));
            } else {
                blurred = Some((&layer.raw_binding, 0.0));
            }
        }
        let mut frame = self.gpu.prepare_frame(
            &mut self.fonts,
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
            });
        }
        if let Some((_, radius)) = blurred {
            frame.images.push(ImageInstance {
                rect: [
                    0.,
                    0.,
                    target.config.width as f32,
                    target.config.height as f32,
                ],
                uv: [0., 0., 1., 1.],
                alpha: 1.,
                radius: 0.,
                monochrome: -radius,
                tint: [0., 1., 0., 0.],
                cutout_rect: [0.0; 4],
                cutout_radius: 0.0,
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
            blurred.map(|(binding, _)| binding),
            false,
        )?;
        for scene in &scenes[1..] {
            let frame = self.gpu.prepare_frame(
                &mut self.fonts,
                *scene,
                &self.geometry,
                scale,
                dimensions,
                linear,
            )?;
            self.gpu.render_frame(
                &frame,
                &view,
                [0.; 4],
                target.config.format,
                None,
                None,
                None,
                true,
            )?;
        }
        frame_texture.present();
        Ok(RenderOutcome::Presented)
    }
}

