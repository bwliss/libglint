// SPDX-License-Identifier: Apache-2.0
//! Inherent renderer methods.

use super::gpu::BatchLayer;
use super::*;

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

fn push_blur_composite(
    frame: &mut FrameData,
    width: u32,
    height: u32,
    scale: f32,
    radius: f32,
    clip: Option<BlurClip>,
    frost: f32,
) {
    let (cutout_rect, cutout_radius) = blur_clip_cutout(clip, scale, width, height);
    frame.images.push(ImageInstance {
        rect: [0., 0., width as f32, height as f32],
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

impl Renderer {

    #[cfg(feature = "client")]
    pub fn new() -> Result<Self, RenderError> {
        let geometry = EffectsGeometry::from_env()?;
        if let Some(abi) = geometry.abi_version() {
            atomical::log_prod!("glint: shared libglint ABI {abi} active");
        }
        Self::with_geometry(geometry, false)
    }

    #[cfg(not(feature = "client"))]
    pub fn new() -> Result<Self, RenderError> {
        Self::new_embedded()
    }

    pub fn new_embedded() -> Result<Self, RenderError> {
        Self::with_geometry(EffectsGeometry::in_process(), false)
    }

    /// Creates a standalone offscreen renderer that can use a software Vulkan driver.
    pub fn new_embedded_with_software_fallback() -> Result<Self, RenderError> {
        Self::with_geometry(EffectsGeometry::in_process(), true)
    }

    fn blur_downsample(dimensions: (u32, u32), phys_radius: f32) -> u32 {
        if dimensions.0 < 32 || dimensions.1 < 32 || phys_radius <= 12.0 {
            1
        } else if phys_radius > 48.0 {
            4
        } else {
            2
        }
    }

    fn prepare_blur_layer<'a>(
        blur_slot: &'a mut Option<BlurLayer>,
        gpu: &mut Gpu,
        fonts: Option<&mut Fonts>,
        geometry: &EffectsGeometry,
        content: &Scene,
        radius: f32,
        scale: f32,
        dimensions: (u32, u32),
        format: wgpu::TextureFormat,
        linear: bool,
    ) -> Result<(&'a wgpu::BindGroup, f32), RenderError> {
        let phys_radius = (radius * scale).max(0.0);
        let div = Self::blur_downsample(dimensions, phys_radius);
        let blur_dims = ((dimensions.0 / div).max(1), (dimensions.1 / div).max(1));
        let blur_scale = scale / div as f32;
        let needs_alloc = blur_slot
            .as_ref()
            .is_none_or(|l| l.width != blur_dims.0 || l.height != blur_dims.1 || l.format != format);
        if needs_alloc {
            *blur_slot = Some(gpu.blur_layer(blur_dims, format));
        }
        let layer = blur_slot.as_ref().expect("blur layer initialized");
        let frame = gpu.prepare_frame(fonts, content, geometry, blur_scale, blur_dims, linear)?;
        gpu.render_frame(
            &frame,
            &layer.raw_view,
            blur_clear(content, linear),
            format,
            None,
            None,
            None,
            false,
        )?;
        let scaled_radius = phys_radius / div as f32;
        if scaled_radius > 0.05 {
            let rounds = if scaled_radius > 40.0 {
                3
            } else if scaled_radius > 14.0 {
                2
            } else {
                1
            };
            gpu.blur_passes_batched(layer, scaled_radius, rounds)?;
        }

        Ok((&layer.raw_binding, 0.01))
    }

    fn prepare_blur_layers<'a>(
        blur_slot: &'a mut Option<BlurLayer>,
        gpu: &mut Gpu,
        mut fonts: Option<&mut Fonts>,
        geometry: &EffectsGeometry,
        under: &[&Scene],
        radius: f32,
        scale: f32,
        dimensions: (u32, u32),
        format: wgpu::TextureFormat,
        linear: bool,
    ) -> Result<(&'a wgpu::BindGroup, f32), RenderError> {
        let phys_radius = (radius * scale).max(0.0);
        let div = Self::blur_downsample(dimensions, phys_radius);
        let blur_dims = ((dimensions.0 / div).max(1), (dimensions.1 / div).max(1));
        let blur_scale = scale / div as f32;
        let needs_alloc = blur_slot
            .as_ref()
            .is_none_or(|l| l.width != blur_dims.0 || l.height != blur_dims.1 || l.format != format);
        if needs_alloc {
            *blur_slot = Some(gpu.blur_layer(blur_dims, format));
        }
        let layer = blur_slot.as_ref().expect("blur layer initialized");
        for (idx, content) in under.iter().enumerate() {
            let frame = gpu.prepare_frame(
                fonts.as_deref_mut(),
                content,
                geometry,
                blur_scale,
                blur_dims,
                linear,
            )?;
            let clear = if idx == 0 {
                blur_clear(content, linear)
            } else {
                [0.0; 4]
            };
            gpu.render_frame(
                &frame,
                &layer.raw_view,
                clear,
                format,
                None,
                None,
                None,
                idx > 0,
            )?;
        }
        let scaled_radius = phys_radius / div as f32;
        if scaled_radius > 0.05 {
            let rounds = if scaled_radius > 40.0 {
                3
            } else if scaled_radius > 14.0 {
                2
            } else {
                1
            };
            gpu.blur_passes_batched(layer, scaled_radius, rounds)?;
        }
        Ok((&layer.raw_binding, 0.01))
    }

    #[cfg(feature = "client")]
    pub fn new_with_shared_vulkan(
        desc: &crate::shared_vk::SharedVulkanDesc,
    ) -> Result<Self, RenderError> {
        let geometry = EffectsGeometry::from_env()?;
        if let Some(abi) = geometry.abi_version() {
            atomical::log_prod!("glint: shared libglint ABI {abi} active");
        }
        Self::with_shared_vulkan(geometry, desc)
    }

    pub fn new_embedded_with_shared_vulkan(
        desc: &crate::shared_vk::SharedVulkanDesc,
    ) -> Result<Self, RenderError> {
        Self::with_shared_vulkan(EffectsGeometry::in_process(), desc)
    }

    fn known_instance_ext(name: &std::ffi::CStr) -> Option<&'static std::ffi::CStr> {
        const KNOWN: &[&std::ffi::CStr] = &[
            ash::khr::surface::NAME,
            ash::khr::wayland_surface::NAME,
            ash::khr::get_physical_device_properties2::NAME,
            ash::khr::get_surface_capabilities2::NAME,
            ash::ext::surface_maintenance1::NAME,
            ash::ext::debug_utils::NAME,
        ];
        KNOWN.iter().copied().find(|&ext| ext == name)
    }

    fn known_device_ext(name: &std::ffi::CStr) -> Option<&'static std::ffi::CStr> {
        const KNOWN: &[&std::ffi::CStr] = &[
            ash::khr::swapchain::NAME,
            ash::khr::swapchain_mutable_format::NAME,
            ash::ext::memory_budget::NAME,
            ash::khr::external_memory_fd::NAME,
            ash::ext::external_memory_dma_buf::NAME,
            ash::ext::image_drm_format_modifier::NAME,
            ash::ext::queue_family_foreign::NAME,
            ash::khr::external_semaphore_fd::NAME,
            ash::ext::swapchain_maintenance1::NAME,
        ];
        KNOWN.iter().copied().find(|&ext| ext == name)
    }

    fn with_shared_vulkan(
        geometry: EffectsGeometry,
        desc: &crate::shared_vk::SharedVulkanDesc,
    ) -> Result<Self, RenderError> {
        use ash::vk::Handle as _;
        if desc.abi != crate::shared_vk::SHARED_VK_ABI {
            return Err(RenderError::new(format!(
                "shared Vulkan ABI mismatch: expected {}, got {}",
                crate::shared_vk::SHARED_VK_ABI,
                desc.abi
            )));
        }
        if desc.vk_instance == 0 || desc.vk_physical_device == 0 || desc.vk_device == 0 {
            return Err(RenderError::new("shared Vulkan descriptor has null handles"));
        }
        let instance_exts: Vec<&'static std::ffi::CStr> = if desc.instance_exts.is_null() {
            Vec::new()
        } else {
            let slice = unsafe {
                std::slice::from_raw_parts(desc.instance_exts, desc.instance_ext_count)
            };
            slice
                .iter()
                .filter(|p| !p.is_null())
                .filter_map(|&p| Self::known_instance_ext(unsafe { std::ffi::CStr::from_ptr(p) }))
                .collect()
        };
        let device_exts: Vec<&'static std::ffi::CStr> = if desc.device_exts.is_null() {
            Vec::new()
        } else {
            let slice =
                unsafe { std::slice::from_raw_parts(desc.device_exts, desc.device_ext_count) };
            slice
                .iter()
                .filter(|p| !p.is_null())
                .filter_map(|&p| Self::known_device_ext(unsafe { std::ffi::CStr::from_ptr(p) }))
                .collect()
        };
        let (lock_ctx, lock_fn, unlock_fn) = (desc.lock_ctx, desc.lock_fn, desc.unlock_fn);
        crate::shared_vk::set_shared_lock(lock_ctx, lock_fn, unlock_fn);
        let _vk_lock = crate::shared_vk::acquire_lock();
        let (fonts, instance, gpu) = std::thread::scope(|scope| {
            let fonts_handle = scope.spawn(Fonts::new);
            let entry = unsafe { ash::Entry::load() }
                .map_err(|err| RenderError::new(format!("failed to load libvulkan: {err}")))?;
            let raw_instance = unsafe {
                ash::Instance::load(
                    entry.static_fn(),
                    ash::vk::Instance::from_raw(desc.vk_instance),
                )
            };
            let raw_physical_device = ash::vk::PhysicalDevice::from_raw(desc.vk_physical_device);
            let raw_device = unsafe {
                ash::Device::load(
                    raw_instance.fp_v1_0(),
                    ash::vk::Device::from_raw(desc.vk_device),
                )
            };
            let hal_instance = unsafe {
                wgpu::hal::vulkan::Instance::from_raw(
                    entry,
                    raw_instance,
                    desc.api_version,
                    0,
                    None,
                    instance_exts,
                    wgpu::InstanceFlags::empty(),
                    wgpu::MemoryBudgetThresholds::default(),
                    false,
                    Some(Box::new(|| ())),
                )
            }
            .map_err(|err| RenderError::new(format!("wgpu hal instance wrap failed: {err}")))?;
            let exposed = hal_instance
                .expose_adapter(raw_physical_device)
                .ok_or_else(|| RenderError::new("wgpu hal could not expose shared VkPhysicalDevice"))?;
            let hal_device = unsafe {
                exposed.adapter.device_from_raw(
                    raw_device,
                    Some(Box::new(|| ())),
                    &device_exts,
                    wgpu::Features::empty(),
                    &wgpu::MemoryHints::MemoryUsage,
                    desc.queue_family_index,
                    desc.queue_index,
                )
            }
            .map_err(|err| RenderError::new(format!("wgpu hal device wrap failed: {err}")))?;
            let instance = unsafe { wgpu::Instance::from_hal::<wgpu::hal::api::Vulkan>(hal_instance) };
            let adapter = unsafe {
                instance.create_adapter_from_hal::<wgpu::hal::api::Vulkan>(exposed)
            };
            let info = adapter.get_info();
            log_adapter(&info);
            atomical::log_prod!(
                "glint: sharing compositor VkDevice (family={}, queue={})",
                desc.queue_family_index,
                desc.queue_index
            );
            let (device, queue) = unsafe {
                adapter.create_device_from_hal::<wgpu::hal::api::Vulkan>(
                    hal_device,
                    &wgpu::DeviceDescriptor {
                        label: Some("bwliss-shared"),
                        memory_hints: wgpu::MemoryHints::MemoryUsage,
                        ..Default::default()
                    },
                )
            }
            .map_err(|err| RenderError::new(format!("wgpu shared device init failed: {err}")))?;
            let gpu = Gpu::from_device(adapter, device, queue, info)?;
            let fonts = fonts_handle
                .join()
                .map_err(|_| RenderError::new("font initialization thread panicked"))?;
            Ok::<_, RenderError>((fonts, instance, gpu))
        })?;
        Ok(Self {
            instance,
            gpu,
            fonts: Some(fonts),
            warmup_rx: None,
            warmup_pending: None,
            geometry,
        })
    }

    fn with_geometry(geometry: EffectsGeometry, allow_software: bool) -> Result<Self, RenderError> {
        let (fonts, instance, gpu) = std::thread::scope(|scope| {
            // load fontconfig fallbacks concurrently with Vulkan instance and pipeline setup
            let fonts_handle = scope.spawn(Fonts::new);
            let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends: wgpu::Backends::VULKAN,
                flags: wgpu::InstanceFlags::empty(),
                ..Default::default()
            });
            let adapter = pick_adapter(&instance, None).or_else(|error| {
                if !allow_software {
                    return Err(error);
                }
                instance
                    .enumerate_adapters(wgpu::Backends::VULKAN)
                    .into_iter()
                    .next()
                    .ok_or(error)
            })?;
            let info = adapter.get_info();
            log_adapter(&info);
            let gpu = Gpu::new(adapter, info)?;
            let fonts = fonts_handle
                .join()
                .map_err(|_| RenderError::new("font initialization thread panicked"))?;
            Ok::<_, RenderError>((fonts, instance, gpu))
        })?;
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

    pub fn poll_text_warmup(&mut self) {
        let Some(rx) = self.warmup_rx.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(payload) => self.apply_warmup_payload(payload),
            Err(std::sync::mpsc::TryRecvError::Empty) => self.warmup_rx = Some(rx),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                atomical::log_warn_ii!("glint: text warmup thread disconnected unexpectedly");
                self.warmup_pending = None;
                self.fonts = Some(Fonts::new());
            }
        }
    }

    pub fn is_text_warming_up(&mut self) -> bool {
        self.poll_text_warmup();
        self.warmup_rx.is_some()
    }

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
        let spawned = atomical::spawn_named("glint-text-warmup", move || {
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
                        FontFamily::Display if fonts.has_sans => Family::Name("Allo Variable"),
                        FontFamily::Display if fonts.has_ui => Family::Name("Figtree"),
                        FontFamily::Display => Family::SansSerif,
                        FontFamily::Mono if mono_family.is_some() => {
                            Family::Name(mono_family.as_deref().unwrap())
                        }
                        FontFamily::Mono => Family::Monospace,
                        FontFamily::Sans if sans_family.is_some() => {
                            Family::Name(sans_family.as_deref().unwrap())
                        }
                        FontFamily::Sans if fonts.has_sans => Family::Name("Allo Variable"),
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
                atomical::log_warn_ii!("glint: could not spawn text warmup thread: {err}");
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

    pub fn create_offscreen_target(
        &self,
        width: u32,
        height: u32,
    ) -> Result<OffscreenTarget, RenderError> {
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
        let unpadded = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded.div_ceil(align) * align;
        let readback = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glint offscreen readback"),
            size: (padded_bytes_per_row as u64) * (height as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Ok(OffscreenTarget {
            texture,
            view,
            blur: None,
            readback,
            padded_bytes_per_row,
            width,
            height,
            format,
        })
    }

    pub fn render_layers_offscreen(
        &mut self,
        target: &mut OffscreenTarget,
        scenes: &[&Scene],
    ) -> Result<RenderedImage, RenderError> {
        let width = target.width;
        let height = target.height;
        let dimensions = (width, height);
        let format = target.format;
        let linear = true;
        let _ = self.ensure_fonts();
        let fallback = Scene::new([0.0; 4]);
        let iter: Vec<&Scene> = if scenes.is_empty() {
            vec![&fallback]
        } else {
            scenes.to_vec()
        };
        let msaa_supported = self
            .gpu
            .adapter
            .get_texture_format_features(format)
            .flags
            .contains(
                wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                    | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
            );
        for (idx, scene) in iter.iter().enumerate() {
            let load = idx > 0;
            let mut layer_blurred = None;
            if let Some((content, radius, clip, frost)) = &scene.foreground_blur {
                let (binding, composite_span) = Self::prepare_blur_layer(
                    &mut target.blur,
                    &mut self.gpu,
                    self.fonts.as_mut(),
                    &self.geometry,
                    content,
                    *radius,
                    1.0,
                    dimensions,
                    format,
                    linear,
                )?;
                layer_blurred = Some((binding, composite_span, *clip, *frost));
            }
            let mut frame = self.gpu.prepare_frame(
                self.fonts.as_mut(),
                scene,
                &self.geometry,
                1.0,
                dimensions,
                linear,
            )?;
            if let Some((_, radius, clip, frost)) = layer_blurred {
                push_blur_composite(&mut frame, width, height, 1.0, radius, clip, frost);
            }
            let clear = if load {
                [0.0; 4]
            } else {
                let mut c = to_linear(scene.clear);
                let alpha = c[3];
                c[..3].iter_mut().for_each(|v| *v *= alpha);
                c
            };
            let use_msaa = !load && msaa_supported && !frame.shape_vertices.is_empty();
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
                &target.view,
                clear,
                format,
                multisampled.as_ref(),
                None,
                layer_blurred.map(|(binding, _, _, _)| binding),
                load,
            )?;
        }
        let unpadded = width * 4;
        let padded = target.padded_bytes_per_row;
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &target.readback,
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
        {
            let _vk_lock = crate::shared_vk::acquire_lock();
            self.gpu.queue.submit(Some(encoder.finish()));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        target
            .readback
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
        let mapped = target.readback.slice(..).get_mapped_range();
        let mut rgba = Vec::with_capacity((unpadded as usize) * (height as usize));
        for row in 0..height as usize {
            let start = row * padded as usize;
            rgba.extend_from_slice(&mapped[start..start + unpadded as usize]);
        }
        drop(mapped);
        target.readback.unmap();
        Ok(RenderedImage {
            width,
            height,
            rgba,
        })
    }

    pub fn render_layers_to_image(
        &mut self,
        scenes: &[&Scene],
        width: u32,
        height: u32,
    ) -> Result<RenderedImage, RenderError> {
        let mut target = self.create_offscreen_target(width, height)?;
        self.render_layers_offscreen(&mut target, scenes)
    }

    pub fn render_to_image(
        &mut self,
        scene: &Scene,
        width: u32,
        height: u32,
    ) -> Result<RenderedImage, RenderError> {
        self.render_layers_to_image(&[scene], width, height)
    }

    pub fn adapter_summary(&self) -> AdapterSummary {
        self.gpu.summary.clone()
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.gpu.device
    }

    pub fn icon_render_stats(&self) -> IconRenderStats {
        self.gpu.icon_render_stats()
    }

    pub fn reset_icon_render_stats(&mut self) {
        self.gpu.reset_icon_render_stats();
    }

    pub fn set_font_family(&mut self, name: &str) {

        let has_sans = self.ensure_fonts().has_sans;
        let resolved = crate::typography::resolve_sans_family(name, has_sans);
        let effective = self.find_installed_family(&resolved).unwrap_or_else(|| {

            atomical::log_warn_ii!(
                "glint: configured font family {resolved:?} is not installed; text will fall back to the platform sans"
            );
            resolved.clone()
        });
        let fonts = self.ensure_fonts();
        register_variable_weights_for_family(fonts, &effective);
        if fonts.sans_family.as_deref() != Some(effective.as_str()) {
            fonts.sans_family = Some(effective);
            self.gpu.shaped_cache = TextShapeCache::default();
        }
    }

    pub fn set_mono_family(&mut self, name: &str) {
        let lookup = name.trim();
        let found = self.find_installed_family(lookup);
        let fonts = self.ensure_fonts();
        if let Some(family) = found.as_deref() {
            register_variable_weights_for_family(fonts, family);
        }
        if fonts.mono_family != found {
            fonts.mono_family = found;
            self.gpu.shaped_cache = TextShapeCache::default();
        }
    }

    pub fn set_type_scale(&mut self, type_scale: f32) {
        let fonts = self.ensure_fonts();
        if type_scale.is_finite() && type_scale > 0.0 && fonts.type_scale != type_scale {
            fonts.type_scale = type_scale;
            self.gpu.shaped_cache = TextShapeCache::default();
        }
    }

    pub fn set_image_supersample(&mut self, enabled: bool) {
        if self.gpu.image_supersample != enabled {
            self.gpu.image_supersample = enabled;
            self.gpu.reset_image_atlas();
        }
    }

    fn find_installed_family(&mut self, lookup: &str) -> Option<String> {
        if lookup.is_empty() || lookup.eq_ignore_ascii_case("Default") {
            return None;
        }

        let mut candidates = crate::typography::family_candidates(lookup);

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
        // lazy-load just the requested family from fontconfig since we skip db.load_system_fonts()
        for candidate in &candidates {
            let matches = query_fc_list_files(candidate);
            let mut loaded_family: Option<String> = None;
            let prefix = format!("{} ", candidate.trim());
            for (fam, path) in matches {
                let exact = fam.eq_ignore_ascii_case(candidate);
                let prefixed = fam.len() > prefix.len()
                    && fam[..prefix.len()].eq_ignore_ascii_case(&prefix);
                if exact || prefixed {
                    let db = fonts.system.db_mut();
                    load_font_file_once(db, &mut fonts.loaded_font_files, &path);
                    if loaded_family.is_none() || exact {
                        loaded_family = Some(fam);
                    }
                }
            }
            if loaded_family.is_some() {
                return loaded_family;
            }
        }
        None
    }

    pub fn create_surface(
        &self,
        display: RawDisplayHandle,
        window: RawWindowHandle,
    ) -> Result<wgpu::Surface<'static>, RenderError> {

        unsafe {
            self.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: display,
                    raw_window_handle: window,
                })
        }
        .map_err(|err| RenderError::new(format!("Vulkan surface creation failed: {err}")))
    }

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
        let image_supersample = self.gpu.image_supersample;
        self.gpu = Gpu::new(adapter, info)?;
        self.gpu.image_supersample = image_supersample;
        Ok(true)
    }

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

            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };

        let scale = if scale.is_finite() && scale > 0.0 {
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
            desired_maximum_frame_latency: 1,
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
            let (binding, composite_span) = Self::prepare_blur_layer(
                &mut target.blur,
                &mut self.gpu,
                self.fonts.as_mut(),
                &self.geometry,
                content,
                *radius,
                scale,
                dimensions,
                target.config.format,
                linear,
            )?;
            blurred = Some((binding, composite_span, *clip, *frost));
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
            push_blur_composite(
                &mut frame,
                target.config.width,
                target.config.height,
                scale,
                radius,
                clip,
                frost,
            );
        }
        let mut clear = if linear {
            to_linear(scene.clear)
        } else {
            scene.clear
        };
        let alpha = clear[3];
        clear[..3].iter_mut().for_each(|channel| *channel *= alpha);
        // skip 4x MSAA on large overlays where analytic AA fringes already cover shapes (saves ~33 MiB per 1080p layer)
        let use_msaa = !frame.shape_vertices.is_empty()
            && dimensions.0.saturating_mul(dimensions.1) <= 512 * 512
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
            let (binding, composite_span) = Self::prepare_blur_layer(
                &mut target.blur,
                &mut self.gpu,
                self.fonts.as_mut(),
                &self.geometry,
                content,
                *radius,
                scale,
                dimensions,
                target.config.format,
                linear,
            )?;
            blurred = Some((binding, composite_span, *clip, *frost));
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
            push_blur_composite(
                &mut frame,
                target.config.width,
                target.config.height,
                scale,
                radius,
                clip,
                frost,
            );
        }
        let mut clear = if linear {
            to_linear(base.clear)
        } else {
            base.clear
        };
        let alpha = clear[3];
        clear[..3].iter_mut().for_each(|channel| *channel *= alpha);
        let upper_has_blur = scenes[1..].iter().any(|s| s.foreground_blur.is_some());
        if !upper_has_blur {
            // submit all non-blurred overlay layers in one command buffer when upper layers don't reuse target.blur
            let gen_after_base = self.gpu.atlas_generation;
            let mut frames = Vec::with_capacity(scenes.len());
            frames.push(frame);
            for scene in &scenes[1..] {
                frames.push(self.gpu.prepare_frame(
                    self.fonts.as_mut(),
                    *scene,
                    &self.geometry,
                    scale,
                    dimensions,
                    linear,
                )?);
            }
            if self.gpu.atlas_generation != gen_after_base {
                // an upper layer reset an atlas; re-prepare once so every layer references live UVs
                let gen_retry = self.gpu.atlas_generation;
                frames.clear();
                for scene in scenes {
                    frames.push(self.gpu.prepare_frame(
                        self.fonts.as_mut(),
                        *scene,
                        &self.geometry,
                        scale,
                        dimensions,
                        linear,
                    )?);
                }
                if self.gpu.atlas_generation == gen_retry {
                    if target.backdrop.is_some() {
                        let (rect, radius) = backdrop_draw_rect(
                            target.config.width,
                            target.config.height,
                            target.scale,
                            target.backdrop_rect,
                        );
                        frames[0].images.push(ImageInstance {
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
                        push_blur_composite(
                            &mut frames[0],
                            target.config.width,
                            target.config.height,
                            scale,
                            radius,
                            clip,
                            frost,
                        );
                    }
                } else {
                    for (idx, scene) in scenes.iter().enumerate() {
                        let mut f = self.gpu.prepare_frame(
                            self.fonts.as_mut(),
                            *scene,
                            &self.geometry,
                            scale,
                            dimensions,
                            linear,
                        )?;
                        if idx == 0 {
                            if target.backdrop.is_some() {
                                let (rect, radius) = backdrop_draw_rect(
                                    target.config.width,
                                    target.config.height,
                                    target.scale,
                                    target.backdrop_rect,
                                );
                                f.images.push(ImageInstance {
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
                                push_blur_composite(
                                    &mut f,
                                    target.config.width,
                                    target.config.height,
                                    scale,
                                    radius,
                                    clip,
                                    frost,
                                );
                            }
                        }
                        self.gpu.render_frame(
                            &f,
                            &view,
                            if idx == 0 { clear } else { [0.0; 4] },
                            target.config.format,
                            None,
                            if idx == 0 { target.backdrop.as_ref() } else { None },
                            if idx == 0 { blurred.map(|(binding, _, _, _)| binding) } else { None },
                            idx > 0,
                        )?;
                    }
                    frame_texture.present();
                    return Ok(RenderOutcome::Presented);
                }
            }
            let base_fg = blurred.map(|(binding, _, _, _)| binding);
            let mut batch = Vec::with_capacity(frames.len());
            for (idx, f) in frames.iter().enumerate() {
                batch.push(BatchLayer {
                    frame: f,
                    clear: if idx == 0 { clear } else { [0.0; 4] },
                    backdrop: if idx == 0 {
                        target.backdrop.as_ref()
                    } else {
                        None
                    },
                    foreground: if idx == 0 { base_fg } else { None },
                    load: idx > 0,
                });
            }
            self.gpu
                .render_frames_batched(&batch, &view, target.config.format)?;
            frame_texture.present();
            return Ok(RenderOutcome::Presented);
        }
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
                let (binding, composite_span) = Self::prepare_blur_layer(
                    &mut target.blur,
                    &mut self.gpu,
                    self.fonts.as_mut(),
                    &self.geometry,
                    content,
                    *radius,
                    scale,
                    dimensions,
                    target.config.format,
                    linear,
                )?;
                layer_blurred = Some((binding, composite_span, *clip, *frost));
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
                push_blur_composite(
                    &mut frame,
                    target.config.width,
                    target.config.height,
                    scale,
                    radius,
                    clip,
                    frost,
                );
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

    /// Render layered scenes, compositing a real opaque blurred copy of `scenes[..layer_idx]`
    /// inside each rounded clip in `frost_groups` before drawing `scenes[layer_idx]`.
    pub fn render_layers_with_frost(
        &mut self,
        target: &mut SurfaceTarget,
        scenes: &[&Scene],
        frost_groups: &[(usize, f32, &[BlurClip])],
    ) -> Result<RenderOutcome, RenderError> {
        if scenes.is_empty() {
            return Ok(RenderOutcome::Presented);
        }
        self.poll_text_warmup();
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
        for (idx, scene) in scenes.iter().enumerate() {
            if let Some((_, radius, clips)) = frost_groups.iter().find(|(i, _, _)| *i == idx) {
                if idx > 0 && !clips.is_empty() {
                    let (binding, comp_radius) = Self::prepare_blur_layers(
                        &mut target.blur,
                        &mut self.gpu,
                        self.fonts.as_mut(),
                        &self.geometry,
                        &scenes[..idx],
                        *radius,
                        scale,
                        dimensions,
                        target.config.format,
                        linear,
                    )?;
                    self.gpu.set_viewport(dimensions);
                    for clip in *clips {
                        let mut quad = FrameData::default();
                        push_blur_composite(
                            &mut quad,
                            dimensions.0,
                            dimensions.1,
                            scale,
                            comp_radius,
                            Some(*clip),
                            0.0,
                        );
                        self.gpu.render_frame(
                            &quad,
                            &view,
                            [0.0; 4],
                            target.config.format,
                            None,
                            None,
                            Some(binding),
                            true,
                        )?;
                    }
                }
            }
            let frame = self.gpu.prepare_frame(
                self.fonts.as_mut(),
                scene,
                &self.geometry,
                scale,
                dimensions,
                linear,
            )?;
            let clear = if idx == 0 {
                let mut c = if linear { to_linear(scene.clear) } else { scene.clear };
                let a = c[3];
                c[..3].iter_mut().for_each(|v| *v *= a);
                c
            } else {
                [0.0; 4]
            };
            self.gpu.render_frame(
                &frame,
                &view,
                clear,
                target.config.format,
                None,
                None,
                None,
                idx > 0,
            )?;
        }
        frame_texture.present();
        Ok(RenderOutcome::Presented)
    }

    /// Offscreen PNG/image twin of `render_layers_with_frost`.
    pub fn render_layers_with_frost_to_image(
        &mut self,
        scenes: &[&Scene],
        frost_groups: &[(usize, f32, &[BlurClip])],
        width: u32,
        height: u32,
    ) -> Result<RenderedImage, RenderError> {
        let mut target = self.create_offscreen_target(width, height)?;
        let width = target.width;
        let height = target.height;
        let dimensions = (width, height);
        let format = target.format;
        let linear = true;
        let _ = self.ensure_fonts();
        for (idx, scene) in scenes.iter().enumerate() {
            if let Some((_, radius, clips)) = frost_groups.iter().find(|(i, _, _)| *i == idx) {
                if idx > 0 && !clips.is_empty() {
                    let (binding, comp_radius) = Self::prepare_blur_layers(
                        &mut target.blur,
                        &mut self.gpu,
                        self.fonts.as_mut(),
                        &self.geometry,
                        &scenes[..idx],
                        *radius,
                        1.0,
                        dimensions,
                        format,
                        linear,
                    )?;
                    self.gpu.set_viewport(dimensions);
                    for clip in *clips {
                        let mut quad = FrameData::default();
                        push_blur_composite(
                            &mut quad,
                            width,
                            height,
                            1.0,
                            comp_radius,
                            Some(*clip),
                            0.0,
                        );
                        self.gpu.render_frame(
                            &quad,
                            &target.view,
                            [0.0; 4],
                            format,
                            None,
                            None,
                            Some(binding),
                            true,
                        )?;
                    }
                }
            }
            let frame = self.gpu.prepare_frame(
                self.fonts.as_mut(),
                scene,
                &self.geometry,
                1.0,
                dimensions,
                linear,
            )?;
            let clear = if idx == 0 {
                let mut c = to_linear(scene.clear);
                let a = c[3];
                c[..3].iter_mut().for_each(|v| *v *= a);
                c
            } else {
                [0.0; 4]
            };
            self.gpu.render_frame(
                &frame,
                &target.view,
                clear,
                format,
                None,
                None,
                None,
                idx > 0,
            )?;
        }
        let unpadded = width * 4;
        let padded = target.padded_bytes_per_row;
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &target.readback,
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
        {
            let _vk_lock = crate::shared_vk::acquire_lock();
            self.gpu.queue.submit(Some(encoder.finish()));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        target
            .readback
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
        let mapped = target.readback.slice(..).get_mapped_range();
        let mut rgba = Vec::with_capacity((unpadded as usize) * (height as usize));
        for row in 0..height as usize {
            let start = row * padded as usize;
            rgba.extend_from_slice(&mapped[start..start + unpadded as usize]);
        }
        drop(mapped);
        target.readback.unmap();
        Ok(RenderedImage {
            width,
            height,
            rgba,
        })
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
