// SPDX-License-Identifier: Apache-2.0
//! wgpu GPU resources, pipeline creation and frame rendering.

use super::*;
use super::shaders::*;

struct Pipelines {
    rect: wgpu::RenderPipeline,
    shape: wgpu::RenderPipeline,
    image: wgpu::RenderPipeline,
    mark: wgpu::RenderPipeline,
    text: wgpu::RenderPipeline,
}

pub(super) struct Gpu {
    pub(super) atlas_layout: wgpu::BindGroupLayout,
    pub(super) sampler: wgpu::Sampler,
    pub(super) adapter: wgpu::Adapter,
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) summary: AdapterSummary,

    viewport_buffer: wgpu::Buffer,
    viewport_bind_group: wgpu::BindGroup,

    rect_shader: wgpu::ShaderModule,
    shape_shader: wgpu::ShaderModule,
    image_shader: wgpu::ShaderModule,
    mark_shader: wgpu::ShaderModule,
    text_shader: wgpu::ShaderModule,
    rect_layout: wgpu::PipelineLayout,
    text_layout: wgpu::PipelineLayout,
    pipelines: HashMap<(wgpu::TextureFormat, u32), Pipelines>,

    rect_buffer: wgpu::Buffer,
    rect_capacity: usize,
    shape_buffer: wgpu::Buffer,
    shape_capacity: usize,
    image_buffer: wgpu::Buffer,
    image_capacity: usize,
    mark_buffer: wgpu::Buffer,
    mark_capacity: usize,
    glyph_buffer: wgpu::Buffer,
    glyph_capacity: usize,

    _mark_texture: wgpu::Texture,
    mark_bind_group: wgpu::BindGroup,
    _compact_texture: wgpu::Texture,
    compact_bind_group: wgpu::BindGroup,
    compact_buffer: wgpu::Buffer,
    compact_capacity: usize,
    atlas_texture: wgpu::Texture,
    atlas_bind_group: wgpu::BindGroup,
    atlas_alloc: AtlasAlloc,
    glyph_cache: HashMap<cosmic_text::CacheKey, AtlasGlyph>,
    symbol_cache: SymbolCache,
    pub(super) shaped_cache: TextShapeCache,
    image_atlas_texture: wgpu::Texture,
    image_atlas_bind_group: wgpu::BindGroup,
    image_atlas_alloc: AtlasAlloc,
    image_cache: HashMap<IconKey, AtlasImage>,
}

#[derive(Clone, Copy)]
struct SymbolCacheEntry {
    glyph: AtlasGlyph,
    last_used: u64,
}

/// Bounded LRU cache for rasterized Material Symbols masks, with stats.
struct SymbolCache {
    entries: HashMap<symbols::SymbolKey, SymbolCacheEntry>,
    clock: u64,
    capacity: usize,
    requests: u64,
    hits: u64,
    misses: u64,
    rasterized: u64,
    evictions: u64,
    clears: u64,
}

impl SymbolCache {
    fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            clock: 0,
            capacity: capacity.max(1),
            requests: 0,
            hits: 0,
            misses: 0,
            rasterized: 0,
            evictions: 0,
            clears: 0,
        }
    }

    fn get(&mut self, key: &symbols::SymbolKey) -> Option<AtlasGlyph> {
        self.requests = self.requests.saturating_add(1);
        self.clock = self.clock.wrapping_add(1);
        if let Some(entry) = self.entries.get_mut(key) {
            self.hits = self.hits.saturating_add(1);
            entry.last_used = self.clock;
            Some(entry.glyph)
        } else {
            self.misses = self.misses.saturating_add(1);
            None
        }
    }

    fn insert(&mut self, key: symbols::SymbolKey, glyph: AtlasGlyph) {
        self.rasterized = self.rasterized.saturating_add(1);
        if !self.entries.contains_key(&key) && self.entries.len() >= self.capacity {
            if let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| *key)
            {
                self.entries.remove(&oldest);
                self.evictions = self.evictions.saturating_add(1);
            }
        }
        self.clock = self.clock.wrapping_add(1);
        self.entries.insert(
            key,
            SymbolCacheEntry {
                glyph,
                last_used: self.clock,
            },
        );
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.clears = self.clears.saturating_add(1);
    }

    fn reset_stats(&mut self) {
        self.requests = 0;
        self.hits = 0;
        self.misses = 0;
        self.rasterized = 0;
        self.evictions = 0;
        self.clears = 0;
    }

    fn stats(&self) -> IconRenderStats {
        IconRenderStats {
            requests: self.requests,
            hits: self.hits,
            misses: self.misses,
            rasterized: self.rasterized,
            evictions: self.evictions,
            clears: self.clears,
            cache_entries: self.entries.len(),
            cache_capacity: self.capacity,
        }
    }
}

impl Gpu {
    pub(super) fn icon_render_stats(&self) -> IconRenderStats {
        self.symbol_cache.stats()
    }

    pub(super) fn reset_icon_render_stats(&mut self) {
        self.symbol_cache.reset_stats();
    }

    pub(super) fn new(adapter: wgpu::Adapter, info: wgpu::AdapterInfo) -> Result<Self, RenderError> {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("bwliss"),
            ..Default::default()
        }))
        .map_err(|err| RenderError::new(format!("Vulkan device creation failed: {err}")))?;

        let summary = AdapterSummary {
            name: info.name,
            device_type: info.device_type,
            driver: info.driver,
            driver_info: info.driver_info,
        };

        let viewport_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss viewport"),
            size: std::mem::size_of::<ViewportUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let viewport_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bwliss viewport layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let viewport_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bwliss viewport bind group"),
            layout: &viewport_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: viewport_buffer.as_entire_binding(),
            }],
        });

        let atlas_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bwliss glyph atlas layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let rect_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bwliss rounded rects"),
            source: wgpu::ShaderSource::Wgsl(RECT_WGSL.into()),
        });
        let shape_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bwliss shapes"),
            source: wgpu::ShaderSource::Wgsl(SHAPE_WGSL.into()),
        });
        let mark_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bwliss mark"),
            source: wgpu::ShaderSource::Wgsl(MARK_WGSL.into()),
        });
        let text_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bwliss glyphs"),
            source: wgpu::ShaderSource::Wgsl(TEXT_WGSL.into()),
        });
        let image_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bwliss images"),
            source: wgpu::ShaderSource::Wgsl(IMAGE_WGSL.into()),
        });

        let rect_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bwliss rect pipeline layout"),
            bind_group_layouts: &[&viewport_layout],
            push_constant_ranges: &[],
        });
        let text_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bwliss text pipeline layout"),
            bind_group_layouts: &[&viewport_layout, &atlas_layout],
            push_constant_ranges: &[],
        });

        let atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bwliss glyph atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bwliss glyph sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let atlas_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bwliss glyph atlas bind group"),
            layout: &atlas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        // Native application icons use a dedicated 1024² RGBA8 atlas. Texels
        // are premultiplied sRGB bytes uploaded as Rgba8Unorm, matching the
        // mark path and the non-sRGB surface targets Bwliss requests.
        let image_atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bwliss image atlas"),
            size: wgpu::Extent3d {
                width: IMAGE_ATLAS_SIZE,
                height: IMAGE_ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        clear_rgba_atlas(&queue, &image_atlas_texture, IMAGE_ATLAS_SIZE);
        let image_atlas_view =
            image_atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let image_atlas_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bwliss image atlas bind group"),
            layout: &atlas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&image_atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        // The mark is rasterized once from the embedded SVG. resvg emits
        // premultiplied RGBA; tinting reads only its alpha, Original samples
        // the exact gradient.
        let mark_pixels = rasterize_mark(MARK_TEX_SIZE)?;
        let mark_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bwliss mark texture"),
            size: wgpu::Extent3d {
                width: MARK_TEX_SIZE,
                height: MARK_TEX_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &mark_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &mark_pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(MARK_TEX_SIZE * 4),
                rows_per_image: Some(MARK_TEX_SIZE),
            },
            wgpu::Extent3d {
                width: MARK_TEX_SIZE,
                height: MARK_TEX_SIZE,
                depth_or_array_layers: 1,
            },
        );
        let mark_view = mark_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mark_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bwliss mark bind group"),
            layout: &atlas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&mark_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let compact_pixels = rasterize_svg(
            COMPACT_SVG,
            COMPACT_TEX_W,
            COMPACT_TEX_H,
            "bwliss-compact.svg",
        )?;
        let compact_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bwliss compact glyph texture"),
            size: wgpu::Extent3d {
                width: COMPACT_TEX_W,
                height: COMPACT_TEX_H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &compact_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &compact_pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(COMPACT_TEX_W * 4),
                rows_per_image: Some(COMPACT_TEX_H),
            },
            wgpu::Extent3d {
                width: COMPACT_TEX_W,
                height: COMPACT_TEX_H,
                depth_or_array_layers: 1,
            },
        );
        let compact_view = compact_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let compact_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bwliss compact glyph bind group"),
            layout: &atlas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&compact_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let compact_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss compact glyph instances"),
            size: (8 * MARK_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let rect_capacity = 64;
        let rect_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss rect instances"),
            size: (rect_capacity * RECT_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shape_capacity = 256;
        let shape_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss shape vertices"),
            size: (shape_capacity * SHAPE_VERTEX_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let image_capacity = 16;
        let image_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss image instances"),
            size: (image_capacity * IMAGE_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mark_capacity = 8;
        let mark_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss mark instances"),
            size: (mark_capacity * MARK_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let glyph_capacity = 512;
        let glyph_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss glyph instances"),
            size: (glyph_capacity * GLYPH_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Compile pipelines for the two common non-sRGB swapchain formats right
        // away so shader or layout errors surface during renderer bring-up, not
        // on the first frame the compositor asks for.
        let mut pipelines = HashMap::new();
        for format in [
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureFormat::Rgba8Unorm,
        ] {
            pipelines.insert(
                (format, 1),
                create_pipelines(
                    &device,
                    format,
                    1,
                    &rect_shader,
                    &shape_shader,
                    &image_shader,
                    &mark_shader,
                    &text_shader,
                    &rect_layout,
                    &text_layout,
                ),
            );
        }

        Ok(Self {
            adapter,
            device,
            queue,
            summary,
            viewport_buffer,
            viewport_bind_group,
            rect_shader,
            shape_shader,
            image_shader,
            mark_shader,
            text_shader,
            rect_layout,
            text_layout,
            pipelines,
            rect_buffer,
            rect_capacity,
            shape_buffer,
            shape_capacity,
            image_buffer,
            image_capacity,
            mark_buffer,
            mark_capacity,
            glyph_buffer,
            glyph_capacity,
            _mark_texture: mark_texture,
            mark_bind_group,
            _compact_texture: compact_texture,
            compact_bind_group,
            compact_buffer,
            compact_capacity: 8,
            atlas_texture,
            atlas_bind_group,
            atlas_alloc: AtlasAlloc::new(ATLAS_SIZE),
            glyph_cache: HashMap::new(),
            symbol_cache: SymbolCache::new(crate::icons::ICON_CACHE_CAPACITY),
            shaped_cache: TextShapeCache::default(),
            image_atlas_texture,
            atlas_layout,
            sampler,
            image_atlas_bind_group,
            image_atlas_alloc: AtlasAlloc::new(IMAGE_ATLAS_SIZE),
            image_cache: HashMap::new(),
        })
    }

    fn ensure_pipelines(&mut self, format: wgpu::TextureFormat, samples: u32) {
        if self.pipelines.contains_key(&(format, samples)) {
            return;
        }
        let pipelines = create_pipelines(
            &self.device,
            format,
            samples,
            &self.rect_shader,
            &self.shape_shader,
            &self.image_shader,
            &self.mark_shader,
            &self.text_shader,
            &self.rect_layout,
            &self.text_layout,
        );
        self.pipelines.insert((format, samples), pipelines);
    }

    fn ensure_mark_capacity(&mut self, needed: usize) {
        if needed <= self.mark_capacity {
            return;
        }
        let capacity = needed.next_power_of_two().max(self.mark_capacity * 2);
        self.mark_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss mark instances"),
            size: (capacity * MARK_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.mark_capacity = capacity;
    }

    fn ensure_compact_capacity(&mut self, needed: usize) {
        if needed <= self.compact_capacity {
            return;
        }
        let capacity = needed.next_power_of_two().max(self.compact_capacity * 2);
        self.compact_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss compact glyph instances"),
            size: (capacity * MARK_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.compact_capacity = capacity;
    }

    fn ensure_rect_capacity(&mut self, needed: usize) {
        if needed <= self.rect_capacity {
            return;
        }
        let capacity = needed.next_power_of_two().max(self.rect_capacity * 2);
        self.rect_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss rect instances"),
            size: (capacity * RECT_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.rect_capacity = capacity;
    }

    fn ensure_shape_capacity(&mut self, needed: usize) {
        if needed <= self.shape_capacity {
            return;
        }
        let capacity = needed.next_power_of_two().max(self.shape_capacity * 2);
        self.shape_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss shape vertices"),
            size: (capacity * SHAPE_VERTEX_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.shape_capacity = capacity;
    }

    fn ensure_image_capacity(&mut self, needed: usize) {
        if needed <= self.image_capacity {
            return;
        }
        let capacity = needed.next_power_of_two().max(self.image_capacity * 2);
        self.image_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss image instances"),
            size: (capacity * IMAGE_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.image_capacity = capacity;
    }

    fn ensure_glyph_capacity(&mut self, needed: usize) {
        if needed <= self.glyph_capacity {
            return;
        }
        let capacity = needed.next_power_of_two().max(self.glyph_capacity * 2);
        self.glyph_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss glyph instances"),
            size: (capacity * GLYPH_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.glyph_capacity = capacity;
    }

    pub(super) fn prepare_frame(
        &mut self,
        fonts: &mut Fonts,
        scene: &Scene,
        geometry: &EffectsGeometry,
        scale: f32,
        physical: (u32, u32),
        linear: bool,
    ) -> Result<FrameData, RenderError> {
        let mut frame = FrameData::default();
        if let Some([cx, cy, cw, ch]) = scene.clip {
            if cx.is_finite()
                && cy.is_finite()
                && cw.is_finite()
                && ch.is_finite()
                && cw > 0.0
                && ch > 0.0
            {
                let x0 = (cx * scale).floor().clamp(0.0, physical.0 as f32) as u32;
                let y0 = (cy * scale).floor().clamp(0.0, physical.1 as f32) as u32;
                let x1 = ((cx + cw) * scale).ceil().clamp(0.0, physical.0 as f32) as u32;
                let y1 = ((cy + ch) * scale).ceil().clamp(0.0, physical.1 as f32) as u32;
                if x1 > x0 && y1 > y0 {
                    frame.clip = Some([x0, y0, x1 - x0, y1 - y0]);
                }
            }
        }
        let transform = |color: Rgba| if linear { to_linear(color) } else { color };

        self.queue.write_buffer(
            &self.viewport_buffer,
            0,
            bytemuck::bytes_of(&ViewportUniform {
                size: [physical.0 as f32, physical.1 as f32],
                _pad: [0.0; 2],
            }),
        );

        for rect in &scene.rects {
            let w = rect.w * scale;
            let h = rect.h * scale;
            let logical = geometry.fit_radii(rect.radii, rect.w, rect.h)?;
            let radii = logical.map(|radius| radius * scale);
            let (border_color, border_width) = match rect.border {
                Some((width, color)) => (transform(color), width * scale),
                None => (transform(rect.fill), 0.0),
            };
            frame.rects.push(RectInstance {
                rect: [rect.x * scale, rect.y * scale, w, h],
                radii,
                color: transform(rect.fill),
                border_color,
                border_width,
                mask: rect.mask.shader_values(rect.w, rect.h, scale),
            });
        }

        frame.shape_vertices = build_shape_vertices(&scene.shapes, scale, linear);

        self.prepare_images(scene, scale, &mut frame);

        for mark in &scene.marks {
            let size = mark.size * scale;
            let (color, mode) = match mark.tint {
                Some([r, g, b]) => {
                    let rgb = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0];
                    let rgb = if linear {
                        [
                            linear_channel(rgb[0]),
                            linear_channel(rgb[1]),
                            linear_channel(rgb[2]),
                        ]
                    } else {
                        rgb
                    };
                    ([rgb[0], rgb[1], rgb[2], mark.alpha], 0.0)
                }
                None => ([1.0, 1.0, 1.0, mark.alpha], 1.0),
            };
            frame.marks.push(MarkInstance {
                rect: [mark.x * scale, mark.y * scale, size, size],
                color,
                mode,
                _pad: [0.0; 3],
            });
        }

        for mark in &scene.compact_marks {
            let height = mark.height * scale;
            let width = height * COMPACT_ASPECT;
            let rgb = [
                linear_channel(mark.tint[0] as f32 / 255.0),
                linear_channel(mark.tint[1] as f32 / 255.0),
                linear_channel(mark.tint[2] as f32 / 255.0),
            ];
            let rgb = if linear {
                rgb
            } else {
                [
                    mark.tint[0] as f32 / 255.0,
                    mark.tint[1] as f32 / 255.0,
                    mark.tint[2] as f32 / 255.0,
                ]
            };
            frame.compact_marks.push(MarkInstance {
                rect: [mark.x * scale, mark.y * scale, width, height],
                color: [rgb[0], rgb[1], rgb[2], mark.alpha],
                mode: 0.0,
                _pad: [0.0; 3],
            });
        }

        let mut atlas_reset_attempted = false;
        'text_pass: loop {
            frame.glyphs.clear();
            let sans_family = fonts.sans_family.clone();
            let mono_family = fonts.mono_family.clone();
            for item in &scene.texts {
                if item.text.is_empty() || item.color[3] <= 0.0 {
                    continue;
                }
                let size = (item.size * scale).max(1.0);
                let color = transform(item.color);
                if item.family == FontFamily::Icons {
                    if let Some(codepoint) = symbols::codepoint(&item.text) {
                        let axes = crate::icons::IconAxes {
                            fill: item
                                .icon_fill
                                .unwrap_or(if item.symbol_filled { 1.0 } else { 0.0 }),
                            grad: item.icon_grad,
                            opsz: item.icon_opsz,
                            weight: item.icon_weight,
                        }
                        .resolve(size, item.weight);
                        let size_px = size.ceil().clamp(1.0, 256.0) as u32;
                        let key = symbols::SymbolKey::new(
                            codepoint,
                            item.icon_variant,
                            axes,
                            size_px,
                        );
                        let entry = if let Some(entry) = self.symbol_cache.get(&key) {
                            entry
                        } else {
                            let Some(mask) = symbols::mask(key) else {
                                continue;
                            };
                            match self.upload_glyph_mask(key.size, key.size, 0, 0, &mask) {
                                GlyphRaster::Ready(entry) => {
                                    self.symbol_cache.insert(key, entry);
                                    entry
                                }
                                GlyphRaster::Skip => continue,
                                GlyphRaster::AtlasFull if !atlas_reset_attempted => {
                                    atlas_reset_attempted = true;
                                    self.reset_atlas();
                                    continue 'text_pass;
                                }
                                GlyphRaster::AtlasFull => continue,
                            }
                        };
                        let x = item.x * scale
                            - match item.anchor {
                                TextAnchor::Start => 0.0,
                                TextAnchor::Center => size * 0.5,
                                TextAnchor::End => size,
                            };
                        // Icons-family y is the em-box top (see TextItem):
                        // Material Symbols glyphs are centred in the em,
                        // so the instance box sits at y with no line-height
                        // inset. Text families keep the line-box convention
                        // via cosmic-text shaping below.
                        let y = item.y * scale;
                        frame.glyphs.push(GlyphInstance {
                            rect: [x, y, size, size],
                            uv: entry.uv,
                            color,
                        });
                        continue;
                    }
                    if !fonts.has_icons {
                        continue;
                    }
                }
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
                    // Unconfigured Sans is Lucid's Flex brand, not
                    // Figtree: Theme.qml's default fontFamily (and
                    // every ""/"Google Sans" alias) resolves there.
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
                let shaped = if let Some(shaped) = self.shaped_cache.get(&item.text, &params) {
                    shaped
                } else {
                    let runs: Arc<[ShapedRun]> = Arc::from(shape_text(
                        fonts,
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
                    self.shaped_cache
                        .insert(item.text.clone(), params, Arc::clone(&runs));
                    runs
                };

                for run in shaped.iter() {
                    let line_x = match item.anchor {
                        TextAnchor::Start => item.x * scale,
                        TextAnchor::Center => item.x * scale - run.line_w * 0.5,
                        TextAnchor::End => item.x * scale - run.line_w,
                    };
                    let line_y = item.y * scale + run.line_y;
                    for glyph in &run.glyphs {
                        let physical_glyph = glyph.physical((line_x, line_y), 1.0);
                        let key = physical_glyph.cache_key;
                        let entry = if let Some(entry) = self.glyph_cache.get(&key) {
                            *entry
                        } else {
                            match self.rasterize_glyph(fonts, key) {
                                GlyphRaster::Ready(entry) => entry,
                                GlyphRaster::Skip => continue,
                                GlyphRaster::AtlasFull => {
                                    if atlas_reset_attempted {
                                        continue;
                                    }
                                    atlas_reset_attempted = true;
                                    self.reset_atlas();
                                    continue 'text_pass;
                                }
                            }
                        };
                        let x = (physical_glyph.x + entry.left) as f32;
                        let y = (physical_glyph.y - entry.top) as f32;
                        frame.glyphs.push(GlyphInstance {
                            rect: [x, y, entry.w, entry.h],
                            uv: entry.uv,
                            color,
                        });
                    }
                }
            }
            break;
        }

        Ok(frame)
    }

    /// Uploads any new icon assets into the fixed-size image atlas and builds
    /// this frame's image instances. If the atlas is full, it is cleared once
    /// and the current frame's images are repacked from scratch; if a single
    /// frame's images still do not fit, the overflowing items are skipped
    /// rather than looping forever.
    fn prepare_images(&mut self, scene: &Scene, scale: f32, frame: &mut FrameData) {
        if scene.images.is_empty() {
            return;
        }
        let mut reset_attempted = false;
        'image_pass: loop {
            frame.images.clear();
            for item in &scene.images {
                if !item.alpha.is_finite()
                    || item.alpha <= 0.0
                    || item.w <= 0.0
                    || item.h <= 0.0
                    || !item.x.is_finite()
                    || !item.y.is_finite()
                    || !item.w.is_finite()
                    || !item.h.is_finite()
                {
                    continue;
                }
                let key = &item.asset.key;
                let atlas_entry = if let Some(entry) = self.image_cache.get(key).copied() {
                    entry
                } else {
                    let asset = &item.asset;
                    if asset.width == 0
                        || asset.height == 0
                        || asset.width > IMAGE_ATLAS_SIZE
                        || asset.height > IMAGE_ATLAS_SIZE
                    {
                        continue;
                    }
                    let needed = (asset.width as usize)
                        .saturating_mul(asset.height as usize)
                        .saturating_mul(4);
                    if asset.pixels.len() < needed {
                        continue;
                    }
                    let Some((ax, ay)) = self.image_atlas_alloc.alloc(asset.width, asset.height)
                    else {
                        if reset_attempted {
                            continue;
                        }
                        reset_attempted = true;
                        self.reset_image_atlas();
                        continue 'image_pass;
                    };
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.image_atlas_texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                            aspect: wgpu::TextureAspect::All,
                        },
                        &asset.pixels[..needed],
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(asset.width * 4),
                            rows_per_image: Some(asset.height),
                        },
                        wgpu::Extent3d {
                            width: asset.width,
                            height: asset.height,
                            depth_or_array_layers: 1,
                        },
                    );
                    let atlas = IMAGE_ATLAS_SIZE as f32;
                    let entry = AtlasImage {
                        uv: [
                            ax as f32 / atlas,
                            ay as f32 / atlas,
                            (ax + asset.width) as f32 / atlas,
                            (ay + asset.height) as f32 / atlas,
                        ],
                        _w: asset.width,
                        _h: asset.height,
                    };
                    self.image_cache.insert(key.clone(), entry);
                    entry
                };
                let (cutout_rect, cutout_radius) = match item.cutout {
                    Some([cx, cy, hw, hh, r]) => {
                        ([cx * scale, cy * scale, hw * scale, hh * scale], r * scale)
                    }
                    None => ([0.0; 4], 0.0),
                };
                frame.images.push(ImageInstance {
                    rect: [
                        item.x * scale,
                        item.y * scale,
                        item.w * scale,
                        item.h * scale,
                    ],
                    uv: atlas_entry.uv,
                    alpha: item.alpha.clamp(0.0, 1.0),
                    radius: item.radius.clamp(0.0, item.w.min(item.h) * 0.5) * scale,
                    monochrome: if item.monochrome { 1.0 } else { 0.0 },
                    tint: item.tint,
                    cutout_rect,
                    cutout_radius,
                });
            }
            break;
        }
    }

    fn reset_image_atlas(&mut self) {
        clear_rgba_atlas(&self.queue, &self.image_atlas_texture, IMAGE_ATLAS_SIZE);
        self.image_atlas_alloc = AtlasAlloc::new(IMAGE_ATLAS_SIZE);
        self.image_cache.clear();
    }

    fn reset_atlas(&mut self) {
        let zeros = vec![0u8; (ATLAS_SIZE as usize) * (ATLAS_SIZE as usize)];
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &zeros,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ATLAS_SIZE),
                rows_per_image: Some(ATLAS_SIZE),
            },
            wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
        );
        self.atlas_alloc = AtlasAlloc::new(ATLAS_SIZE);
        self.glyph_cache.clear();
        self.symbol_cache.clear();
    }

    fn rasterize_glyph(&mut self, fonts: &mut Fonts, key: cosmic_text::CacheKey) -> GlyphRaster {
        let Some(image) = fonts.swash.get_image(&mut fonts.system, key).as_ref() else {
            return GlyphRaster::Skip;
        };
        if image.content != SwashContent::Mask {
            return GlyphRaster::Skip;
        }
        let placement = image.placement;
        let raster = self.upload_glyph_mask(
            placement.width,
            placement.height,
            placement.left,
            placement.top,
            &image.data,
        );
        if let GlyphRaster::Ready(entry) = raster {
            self.glyph_cache.insert(key, entry);
        }
        raster
    }

    fn upload_glyph_mask(
        &mut self,
        w: u32,
        h: u32,
        left: i32,
        top: i32,
        mask: &[u8],
    ) -> GlyphRaster {
        if w == 0 || h == 0 || w >= ATLAS_SIZE || h >= ATLAS_SIZE || mask.len() < (w * h) as usize {
            return GlyphRaster::Skip;
        }
        let Some((ax, ay)) = self.atlas_alloc.alloc(w, h) else {
            return GlyphRaster::AtlasFull;
        };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &mask[..(w * h) as usize],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let size = ATLAS_SIZE as f32;
        let entry = AtlasGlyph {
            uv: [
                ax as f32 / size,
                ay as f32 / size,
                (ax + w) as f32 / size,
                (ay + h) as f32 / size,
            ],
            left,
            top,
            w: w as f32,
            h: h as f32,
        };
        GlyphRaster::Ready(entry)
    }

    pub(super) fn blur_layer(&self, (width, height): (u32, u32), format: wgpu::TextureFormat) -> BlurLayer {
        let make = |label, bind_label| {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let binding = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(bind_label),
                layout: &self.atlas_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            (view, binding)
        };
        let (raw_view, raw_binding) = make(
            "bwliss transition content",
            "bwliss transition content binding",
        );
        let (h_view, h_binding) = make(
            "bwliss transition blur h",
            "bwliss transition blur h binding",
        );
        BlurLayer {
            raw_view,
            raw_binding,
            h_view,
            h_binding,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_frame(
        &mut self,
        frame: &FrameData,
        view: &wgpu::TextureView,
        clear: Rgba,
        format: wgpu::TextureFormat,
        multisampled: Option<&wgpu::TextureView>,
        backdrop: Option<&wgpu::BindGroup>,
        foreground: Option<&wgpu::BindGroup>,
        load: bool,
    ) -> Result<(), RenderError> {
        let samples = if multisampled.is_some() { 4 } else { 1 };
        self.ensure_pipelines(format, samples);

        if !frame.rects.is_empty() {
            self.ensure_rect_capacity(frame.rects.len());
            self.queue
                .write_buffer(&self.rect_buffer, 0, bytemuck::cast_slice(&frame.rects));
        }
        if !frame.shape_vertices.is_empty() {
            self.ensure_shape_capacity(frame.shape_vertices.len());
            self.queue.write_buffer(
                &self.shape_buffer,
                0,
                bytemuck::cast_slice(&frame.shape_vertices),
            );
        }
        if !frame.images.is_empty() {
            self.ensure_image_capacity(frame.images.len());
            self.queue
                .write_buffer(&self.image_buffer, 0, bytemuck::cast_slice(&frame.images));
        }
        if !frame.marks.is_empty() {
            self.ensure_mark_capacity(frame.marks.len());
            self.queue
                .write_buffer(&self.mark_buffer, 0, bytemuck::cast_slice(&frame.marks));
        }
        if !frame.compact_marks.is_empty() {
            self.ensure_compact_capacity(frame.compact_marks.len());
            self.queue.write_buffer(
                &self.compact_buffer,
                0,
                bytemuck::cast_slice(&frame.compact_marks),
            );
        }
        if !frame.glyphs.is_empty() {
            self.ensure_glyph_capacity(frame.glyphs.len());
            self.queue
                .write_buffer(&self.glyph_buffer, 0, bytemuck::cast_slice(&frame.glyphs));
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("bwliss frame"),
            });
        {
            let pipelines = self
                .pipelines
                .get(&(format, samples))
                .ok_or_else(|| RenderError::new("missing pipelines for surface format"))?;
            let clear = [
                (clear[0] * clear[3]) as f64,
                (clear[1] * clear[3]) as f64,
                (clear[2] * clear[3]) as f64,
                clear[3] as f64,
            ];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bwliss ui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: multisampled.unwrap_or(view),
                    depth_slice: None,
                    resolve_target: multisampled.map(|_| view),
                    ops: wgpu::Operations {
                        load: if load {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(wgpu::Color {
                                r: clear[0],
                                g: clear[1],
                                b: clear[2],
                                a: clear[3],
                            })
                        },
                        store: if multisampled.is_some() && !load {
                            wgpu::StoreOp::Discard
                        } else {
                            wgpu::StoreOp::Store
                        },
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_bind_group(0, &self.viewport_bind_group, &[]);
            if let Some([cx, cy, cw, ch]) = frame.clip {
                pass.set_scissor_rect(cx, cy, cw, ch);
            }
            let image_count = frame.images.len() as u32
                - u32::from(backdrop.is_some())
                - u32::from(foreground.is_some());
            if let Some(binding) = backdrop {
                pass.set_pipeline(&pipelines.image);
                pass.set_bind_group(1, binding, &[]);
                pass.set_vertex_buffer(0, self.image_buffer.slice(..));
                pass.draw(0..6, image_count..image_count + 1);
            }
            if !frame.rects.is_empty() {
                pass.set_pipeline(&pipelines.rect);
                pass.set_vertex_buffer(0, self.rect_buffer.slice(..));
                pass.draw(0..6, 0..frame.rects.len() as u32);
            }
            if !frame.shape_vertices.is_empty() {
                pass.set_pipeline(&pipelines.shape);
                pass.set_vertex_buffer(0, self.shape_buffer.slice(..));
                pass.draw(0..frame.shape_vertices.len() as u32, 0..1);
            }
            if image_count > 0 {
                pass.set_pipeline(&pipelines.image);
                pass.set_bind_group(1, &self.image_atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.image_buffer.slice(..));
                pass.draw(0..6, 0..image_count);
            }
            if !frame.marks.is_empty() {
                pass.set_pipeline(&pipelines.mark);
                pass.set_bind_group(1, &self.mark_bind_group, &[]);
                pass.set_vertex_buffer(0, self.mark_buffer.slice(..));
                pass.draw(0..6, 0..frame.marks.len() as u32);
            }
            if !frame.compact_marks.is_empty() {
                pass.set_pipeline(&pipelines.mark);
                pass.set_bind_group(1, &self.compact_bind_group, &[]);
                pass.set_vertex_buffer(0, self.compact_buffer.slice(..));
                pass.draw(0..6, 0..frame.compact_marks.len() as u32);
            }
            if !frame.glyphs.is_empty() {
                pass.set_pipeline(&pipelines.text);
                pass.set_bind_group(1, &self.atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.glyph_buffer.slice(..));
                pass.draw(0..6, 0..frame.glyphs.len() as u32);
            }
            if let Some(binding) = foreground {
                let index = image_count + u32::from(backdrop.is_some());
                pass.set_pipeline(&pipelines.image);
                pass.set_bind_group(1, binding, &[]);
                pass.set_vertex_buffer(0, self.image_buffer.slice(..));
                pass.draw(0..6, index..index + 1);
            }
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }
}

pub(super) fn rasterize_mark(size: u32) -> Result<Vec<u8>, RenderError> {
    rasterize_svg(MARK_SVG, size, size, "bwliss-mark.svg")
}

fn clear_rgba_atlas(queue: &wgpu::Queue, texture: &wgpu::Texture, size: u32) {
    let bytes = (size as usize) * (size as usize) * 4;
    let zeros = vec![0u8; bytes];
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &zeros,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size * 4),
            rows_per_image: Some(size),
        },
        wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
    );
}

fn rasterize_svg(
    source: &[u8],
    width: u32,
    height: u32,
    name: &str,
) -> Result<Vec<u8>, RenderError> {
    let tree = resvg::usvg::Tree::from_data(source, &resvg::usvg::Options::default())
        .map_err(|err| RenderError::new(format!("embedded {name} is invalid: {err}")))?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| RenderError::new("could not allocate the mark raster"))?;
    let tree_size = tree.size();
    let scale_x = width as f32 / tree_size.width();
    let scale_y = height as f32 / tree_size.height();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale_x, scale_y),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap.data().to_vec())
}

fn create_pipelines(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    samples: u32,
    rect_shader: &wgpu::ShaderModule,
    shape_shader: &wgpu::ShaderModule,
    image_shader: &wgpu::ShaderModule,
    mark_shader: &wgpu::ShaderModule,
    text_shader: &wgpu::ShaderModule,
    rect_layout: &wgpu::PipelineLayout,
    text_layout: &wgpu::PipelineLayout,
) -> Pipelines {
    let multisample = wgpu::MultisampleState {
        count: samples,
        ..Default::default()
    };
    let blend = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    };
    let target = Some(wgpu::ColorTargetState {
        format,
        blend: Some(blend),
        write_mask: wgpu::ColorWrites::ALL,
    });

    let rect = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("bwliss rounded rect pipeline"),
        layout: Some(rect_layout),
        vertex: wgpu::VertexState {
            module: rect_shader,
            entry_point: Some("vs_rect"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: RECT_INSTANCE_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 0,
                        shader_location: 0,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 16,
                        shader_location: 1,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 32,
                        shader_location: 2,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 48,
                        shader_location: 3,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 64,
                        shader_location: 4,
                    },
                ],
            }],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: None,
        multisample,
        fragment: Some(wgpu::FragmentState {
            module: rect_shader,
            entry_point: Some("fs_rect"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: std::slice::from_ref(&target),
        }),
        multiview: None,
        cache: None,
    });

    let shape = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("bwliss shape pipeline"),
        layout: Some(rect_layout),
        vertex: wgpu::VertexState {
            module: shape_shader,
            entry_point: Some("vs_shape"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: SHAPE_VERTEX_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x2,
                        offset: 0,
                        shader_location: 0,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 8,
                        shader_location: 1,
                    },
                ],
            }],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: None,
        multisample,
        fragment: Some(wgpu::FragmentState {
            module: shape_shader,
            entry_point: Some("fs_shape"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: std::slice::from_ref(&target),
        }),
        multiview: None,
        cache: None,
    });

    let image = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("bwliss image pipeline"),
        layout: Some(text_layout),
        vertex: wgpu::VertexState {
            module: image_shader,
            entry_point: Some("vs_image"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: IMAGE_INSTANCE_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 0,
                        shader_location: 0,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 16,
                        shader_location: 1,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32,
                        offset: 32,
                        shader_location: 2,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32,
                        offset: 36,
                        shader_location: 3,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32,
                        offset: 40,
                        shader_location: 4,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 44,
                        shader_location: 5,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 60,
                        shader_location: 6,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32,
                        offset: 76,
                        shader_location: 7,
                    },
                ],
            }],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: None,
        multisample,
        fragment: Some(wgpu::FragmentState {
            module: image_shader,
            entry_point: Some("fs_image"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: std::slice::from_ref(&target),
        }),
        multiview: None,
        cache: None,
    });

    let mark = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("bwliss mark pipeline"),
        layout: Some(text_layout),
        vertex: wgpu::VertexState {
            module: mark_shader,
            entry_point: Some("vs_mark"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: MARK_INSTANCE_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 0,
                        shader_location: 0,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 16,
                        shader_location: 1,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32,
                        offset: 32,
                        shader_location: 2,
                    },
                ],
            }],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: None,
        multisample,
        fragment: Some(wgpu::FragmentState {
            module: mark_shader,
            entry_point: Some("fs_mark"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: std::slice::from_ref(&target),
        }),
        multiview: None,
        cache: None,
    });

    let text = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("bwliss glyph pipeline"),
        layout: Some(text_layout),
        vertex: wgpu::VertexState {
            module: text_shader,
            entry_point: Some("vs_text"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: GLYPH_INSTANCE_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 0,
                        shader_location: 0,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 16,
                        shader_location: 1,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 32,
                        shader_location: 2,
                    },
                ],
            }],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: None,
        multisample,
        fragment: Some(wgpu::FragmentState {
            module: text_shader,
            entry_point: Some("fs_text"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: std::slice::from_ref(&target),
        }),
        multiview: None,
        cache: None,
    });

    Pipelines {
        rect,
        shape,
        image,
        mark,
        text,
    }
}


#[cfg(test)]
mod symbol_cache_tests {
    use super::*;
    use crate::icons::{IconAxes, IconVariant, ResolvedIconAxes};

    fn key(codepoint: u32, variant: IconVariant, axes: ResolvedIconAxes, size: u32) -> symbols::SymbolKey {
        symbols::SymbolKey::new(codepoint, variant, axes, size)
    }

    fn glyph() -> AtlasGlyph {
        AtlasGlyph {
            uv: [0.0, 0.0, 1.0, 1.0],
            left: 0,
            top: 0,
            w: 8.0,
            h: 8.0,
        }
    }

    #[test]
    fn symbol_cache_tracks_hits_misses_and_bounds_lru() {
        let mut cache = SymbolCache::new(2);
        let axes = IconAxes::default().resolve(24.0, 400);
        let k1 = key(1, IconVariant::Rounded, axes, 24);
        let k2 = key(2, IconVariant::Rounded, axes, 24);
        let k3 = key(3, IconVariant::Rounded, axes, 24);

        assert!(cache.get(&k1).is_none());
        cache.insert(k1, glyph());
        assert!(cache.get(&k1).is_some());
        assert!(cache.get(&k2).is_none());
        cache.insert(k2, glyph());
        // Touching k1 makes k2 the least-recently-used entry.
        assert!(cache.get(&k1).is_some());
        assert!(cache.get(&k3).is_none());
        cache.insert(k3, glyph());

        let stats = cache.stats();
        assert_eq!(stats.requests, 5);
        assert_eq!(stats.hits, 2);
        assert_eq!(stats.misses, 3);
        assert_eq!(stats.rasterized, 3);
        assert_eq!(stats.evictions, 1);
        assert_eq!(stats.cache_entries, 2);
        assert_eq!(stats.cache_capacity, 2);
        assert!((stats.hit_rate() - 0.4).abs() < 1e-6);
        assert!(cache.get(&k2).is_none(), "k2 should have been evicted");
        assert!(cache.get(&k1).is_some());
        assert!(cache.get(&k3).is_some());

        cache.reset_stats();
        let reset = cache.stats();
        assert_eq!(reset.requests, 0);
        assert_eq!(reset.hits, 0);
        assert_eq!(reset.cache_entries, 2, "reset_stats keeps cached glyphs");
        cache.clear();
        assert_eq!(cache.stats().cache_entries, 0);
        assert_eq!(cache.stats().clears, 1);
    }

    #[test]
    fn symbol_cache_differentiates_axes_and_clamps_canonically() {
        let base_axes = IconAxes::default().resolve(48.0, 400);
        let base = key(10, IconVariant::Rounded, base_axes, 48);
        let changed = [
            key(10, IconVariant::Rounded, IconAxes { grad: 50.0, ..IconAxes::default() }.resolve(48.0, 400), 48),
            key(10, IconVariant::Rounded, IconAxes { opsz: Some(30.0), ..IconAxes::default() }.resolve(48.0, 400), 48),
            key(10, IconVariant::Sharp, base_axes, 48),
        ];
        for other in changed {
            assert_ne!(base, other);
        }
        let clamped = IconAxes {
            fill: 9.0,
            grad: 999.0,
            opsz: Some(999.0),
            weight: Some(9999),
        }
        .resolve(48.0, 400);
        let bounded = IconAxes {
            fill: 1.0,
            grad: 200.0,
            opsz: Some(48.0),
            weight: Some(700),
        }
        .resolve(48.0, 400);
        assert_eq!(clamped, bounded);
        assert_eq!(
            key(10, IconVariant::Rounded, clamped, 48),
            key(10, IconVariant::Rounded, bounded, 48)
        );
    }
}
