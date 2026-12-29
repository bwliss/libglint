// SPDX-License-Identifier: Apache-2.0
//! wgpu GPU resources, pipeline creation and frame rendering.

use super::shaders::*;
use super::*;

struct Pipelines {
    rect: wgpu::RenderPipeline,
    shape: wgpu::RenderPipeline,
    image: wgpu::RenderPipeline,
    card3d: wgpu::RenderPipeline,
    mark: wgpu::RenderPipeline,
    text: wgpu::RenderPipeline,
    glow_text: wgpu::RenderPipeline,
    color_text: wgpu::RenderPipeline,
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
    card3d_shader: wgpu::ShaderModule,
    mark_shader: wgpu::ShaderModule,
    text_shader: wgpu::ShaderModule,
    glow_shader: wgpu::ShaderModule,
    rect_layout: wgpu::PipelineLayout,
    text_layout: wgpu::PipelineLayout,
    pipelines: HashMap<(wgpu::TextureFormat, u32), Pipelines>,

    rect_buffer: wgpu::Buffer,
    rect_capacity: usize,
    shape_buffer: wgpu::Buffer,
    shape_capacity: usize,
    image_buffer: wgpu::Buffer,
    image_capacity: usize,
    card3d_buffer: wgpu::Buffer,
    card3d_capacity: usize,
    mark_buffer: wgpu::Buffer,
    mark_capacity: usize,
    glyph_buffer: wgpu::Buffer,
    glyph_capacity: usize,
    glow_buffer: wgpu::Buffer,
    glow_capacity: usize,

    _mark_texture: Option<wgpu::Texture>,
    mark_bind_group: Option<wgpu::BindGroup>,
    _compact_texture: Option<wgpu::Texture>,
    compact_bind_group: Option<wgpu::BindGroup>,
    mark_sampler: wgpu::Sampler,
    compact_buffer: wgpu::Buffer,
    compact_capacity: usize,
    atlas_texture: wgpu::Texture,
    atlas_bind_group: wgpu::BindGroup,
    atlas_alloc: AtlasAlloc,
    glyph_cache: HashMap<cosmic_text::CacheKey, AtlasGlyph>,
    glow_glyph_cache: HashMap<(cosmic_text::CacheKey, u32), AtlasGlyph>,
    rond_glyph_cache: HashMap<(cosmic_text::CacheKey, u32), AtlasGlyph>,
    symbol_cache: SymbolCache,
    pub(super) shaped_cache: TextShapeCache,
    image_atlas_texture: wgpu::Texture,
    image_atlas_bind_group: wgpu::BindGroup,
    image_atlas_alloc: AtlasAlloc,
    image_cache: HashMap<(IconKey, u32), AtlasImage>,
    color_atlas_texture: wgpu::Texture,
    color_atlas_bind_group: wgpu::BindGroup,
    color_atlas_alloc: AtlasAlloc,
    color_glyph_cache: HashMap<cosmic_text::CacheKey, AtlasGlyph>,
    pub(super) atlas_generation: u64,
    pub(super) image_supersample: bool,
}

#[derive(Clone, Copy)]
struct SymbolCacheEntry {
    glyph: AtlasGlyph,
    last_used: u64,
}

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

    pub(super) fn new(
        adapter: wgpu::Adapter,
        info: wgpu::AdapterInfo,
    ) -> Result<Self, RenderError> {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("bwliss"),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|err| RenderError::new(format!("Vulkan device creation failed: {err}")))?;
        Self::from_device(adapter, device, queue, info)
    }

    pub(super) fn from_device(
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        info: wgpu::AdapterInfo,
    ) -> Result<Self, RenderError> {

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
        let glow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bwliss glow glyphs"),
            source: wgpu::ShaderSource::Wgsl(GLOW_TEXT_WGSL.into()),
        });
        let image_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bwliss images"),
            source: wgpu::ShaderSource::Wgsl(IMAGE_WGSL.into()),
        });
        let card3d_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bwliss card3d"),
            source: wgpu::ShaderSource::Wgsl(CARD3D_WGSL.into()),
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
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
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
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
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

        let color_atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bwliss color glyph atlas"),
            size: wgpu::Extent3d {
                width: COLOR_ATLAS_SIZE,
                height: COLOR_ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        clear_textures_gpu(
            &device,
            &queue,
            &[&atlas_texture, &image_atlas_texture, &color_atlas_texture],
        );
        let color_atlas_view =
            color_atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let color_atlas_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bwliss color glyph atlas bind group"),
            layout: &atlas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&color_atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let mark_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bwliss mark sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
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
        let card3d_capacity = 8;
        let card3d_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss card3d instances"),
            size: (card3d_capacity * CARD3D_INSTANCE_BYTES) as u64,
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
        let glow_capacity = 64;
        let glow_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss glow glyph instances"),
            size: (glow_capacity * GLOW_GLYPH_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut pipelines = HashMap::new();
        // compile Bgra8Unorm eagerly; Rgba8Unorm builds on demand via ensure_pipelines
        let format = wgpu::TextureFormat::Bgra8Unorm;
        pipelines.insert(
            (format, 1),
            create_pipelines(
                &device,
                format,
                1,
                &rect_shader,
                &shape_shader,
                &image_shader,
                &card3d_shader,
                &mark_shader,
                &text_shader,
                &glow_shader,
                &rect_layout,
                &text_layout,
            ),
        );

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
            card3d_shader,
            mark_shader,
            text_shader,
            glow_shader,
            rect_layout,
            text_layout,
            pipelines,
            rect_buffer,
            rect_capacity,
            shape_buffer,
            shape_capacity,
            image_buffer,
            image_capacity,
            card3d_buffer,
            card3d_capacity,
            mark_buffer,
            mark_capacity,
            glyph_buffer,
            glyph_capacity,
            glow_buffer,
            glow_capacity,
            _mark_texture: None,
            mark_bind_group: None,
            _compact_texture: None,
            compact_bind_group: None,
            mark_sampler,
            compact_buffer,
            compact_capacity: 8,
            atlas_texture,
            atlas_bind_group,
            atlas_alloc: AtlasAlloc::new(ATLAS_SIZE),
            glyph_cache: HashMap::new(),
            glow_glyph_cache: HashMap::new(),
            rond_glyph_cache: HashMap::new(),
            symbol_cache: SymbolCache::new(crate::icons::ICON_CACHE_CAPACITY),
            shaped_cache: TextShapeCache::default(),
            image_atlas_texture,
            atlas_layout,
            sampler,
            image_atlas_bind_group,
            image_atlas_alloc: AtlasAlloc::new(IMAGE_ATLAS_SIZE),
            image_cache: HashMap::new(),
            color_atlas_texture,
            color_atlas_bind_group,
            color_atlas_alloc: AtlasAlloc::new(COLOR_ATLAS_SIZE),
            color_glyph_cache: HashMap::new(),
            atlas_generation: 0,
            image_supersample: true,
        })
    }

    fn ensure_mark_bind_group(&mut self) -> Result<(), RenderError> {
        if self.mark_bind_group.is_some() {
            return Ok(());
        }
        let pixels = rasterize_mark(MARK_TEX_SIZE)?;
        let chain = mip_chain(&pixels, MARK_TEX_SIZE, MARK_TEX_SIZE);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bwliss mark texture"),
            size: wgpu::Extent3d {
                width: MARK_TEX_SIZE,
                height: MARK_TEX_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: chain.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        upload_mip_chain(&self.queue, &texture, &chain);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bwliss mark bind group"),
            layout: &self.atlas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.mark_sampler),
                },
            ],
        });
        self._mark_texture = Some(texture);
        self.mark_bind_group = Some(bind_group);
        Ok(())
    }

    fn ensure_compact_bind_group(&mut self) -> Result<(), RenderError> {
        if self.compact_bind_group.is_some() {
            return Ok(());
        }
        let pixels = rasterize_svg(
            COMPACT_SVG,
            COMPACT_TEX_W,
            COMPACT_TEX_H,
            "bwliss-compact.svg",
        )?;
        let chain = mip_chain(&pixels, COMPACT_TEX_W, COMPACT_TEX_H);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bwliss compact glyph texture"),
            size: wgpu::Extent3d {
                width: COMPACT_TEX_W,
                height: COMPACT_TEX_H,
                depth_or_array_layers: 1,
            },
            mip_level_count: chain.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        upload_mip_chain(&self.queue, &texture, &chain);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bwliss compact glyph bind group"),
            layout: &self.atlas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.mark_sampler),
                },
            ],
        });
        self._compact_texture = Some(texture);
        self.compact_bind_group = Some(bind_group);
        Ok(())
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
            &self.card3d_shader,
            &self.mark_shader,
            &self.text_shader,
            &self.glow_shader,
            &self.rect_layout,
            &self.text_layout,
        );
        self.pipelines.insert((format, samples), pipelines);
    }

    fn ensure_glow_capacity(&mut self, needed: usize) {
        if needed <= self.glow_capacity {
            return;
        }
        let capacity = needed.next_power_of_two().max(self.glow_capacity * 2);
        self.glow_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss glow glyph instances"),
            size: (capacity * GLOW_GLYPH_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.glow_capacity = capacity;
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

    fn ensure_card3d_capacity(&mut self, needed: usize) {
        if needed <= self.card3d_capacity {
            return;
        }
        let capacity = needed.next_power_of_two().max(self.card3d_capacity * 2);
        self.card3d_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bwliss card3d instances"),
            size: (capacity * CARD3D_INSTANCE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.card3d_capacity = capacity;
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
        mut fonts: Option<&mut Fonts>,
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

        self.prepare_images_and_cards(scene, scale, linear, &mut frame);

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
            frame.color_glyphs.clear();
            frame.glow_glyphs.clear();
            let Some(fonts) = fonts.as_deref_mut() else {
                break 'text_pass;
            };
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
                            fill: item.icon_fill.unwrap_or(if item.symbol_filled {
                                1.0
                            } else {
                                0.0
                            }),
                            grad: item.icon_grad,
                            opsz: item.icon_opsz,
                            weight: item.icon_weight,
                        }
                        .resolve(size, item.weight);
                        let size_px = size.round().clamp(1.0, 256.0) as u32;
                        let key =
                            symbols::SymbolKey::new(codepoint, item.icon_variant, axes, size_px);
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
                        let icon_size = size_px as f32;
                        let x = (item.x * scale
                            - match item.anchor {
                                TextAnchor::Start => 0.0,
                                TextAnchor::Center => icon_size * 0.5,
                                TextAnchor::End => icon_size,
                            })
                        .round();

                        let y = (item.y * scale).round();
                        frame.glyphs.push(GlyphInstance {
                            rect: [x, y, icon_size, icon_size],
                            uv: entry.uv,
                            color,
                            fade: [0.0; 4],
                        });
                        continue;
                    }
                    if !fonts.has_icons {
                        continue;
                    }
                    fonts.ensure_icon_variant_loaded(item.icon_variant);
                }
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
                let shaped = if let Some(shaped) = self.shaped_cache.get(&item.text, &params) {
                    shaped
                } else {
                    if item.family != FontFamily::Icons {
                        ensure_script_fallback(fonts, &item.text);
                    }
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
                    let gs = if item.scale.is_finite() && item.scale > 0.01 {
                        item.scale
                    } else {
                        1.0
                    };
                    let run_cx = line_x + run.line_w * 0.5;
                    let run_cy = if item.family == FontFamily::Icons {
                        line_y + size * 0.5
                    } else {
                        line_y + line_height(size) * 0.5
                    };
                    let map_fade_x = |v: f32| {
                        let px = (item.x + v) * scale;
                        if (gs - 1.0).abs() > 0.0005 {
                            run_cx + (px - run_cx) * gs
                        } else {
                            px
                        }
                    };
                    let (fade_l, fade_r) = (
                        item.fade_left
                            .map(|(start, end)| [map_fade_x(start), map_fade_x(end)])
                            .unwrap_or([0.0, 0.0]),
                        item.fade_right
                            .filter(|(_, end)| run.line_w > end * scale)
                            .map_or([0.0, 0.0], |(start, end)| {
                                [map_fade_x(start), map_fade_x(end)]
                            }),
                    );
                    let fade = [fade_l[0], fade_l[1], fade_r[0], fade_r[1]];
                    let rond = if item.rond > 0.0 {
                        let snapped = ((item.rond.clamp(0.0, 100.0) / 10.0).round() as u32) * 10;
                        (snapped > 0).then_some(snapped)
                    } else {
                        None
                    };
                    let glyph_count = run.glyphs.len().max(1) as f32;
                    for (glyph_idx, glyph) in run.glyphs.iter().enumerate() {
                        let physical_glyph = glyph.physical((line_x, line_y), 1.0);
                        let is_scaled = (gs - 1.0).abs() > 0.0005;
                        let mut key = physical_glyph.cache_key;

                        if is_scaled || item.pin_subpixel {
                            key.x_bin = cosmic_text::SubpixelBin::Zero;
                            key.y_bin = cosmic_text::SubpixelBin::Zero;
                        }
                        let (wave_lift, wave_glow_env) = if let Some(wave) = item.glyph_wave {
                            let frac = wave.frac.clamp(0.0, 1.0);
                            let t = (frac * 1.5 - (glyph_idx as f32 / glyph_count) * 0.5)
                                .clamp(0.0, 1.0);
                            let eased = t * t * (3.0 - 2.0 * t);
                            let env = (eased * std::f32::consts::PI).sin();
                            (env * wave.amp * scale, env * wave.glow_weight)
                        } else {
                            (0.0, 1.0)
                        };
                        let entry = match self.glyph_entry(fonts, key, rond) {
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
                        };

                        let (base_x, base_y) = if is_scaled || item.pin_subpixel {
                            (
                                line_x
                                    + glyph.x
                                    + glyph.font_size * glyph.x_offset
                                    + entry.left as f32,
                                line_y
                                    + glyph.y
                                    - glyph.font_size * glyph.y_offset
                                    - entry.top as f32,
                            )
                        } else {
                            (
                                (physical_glyph.x + entry.left) as f32,
                                (physical_glyph.y - entry.top) as f32,
                            )
                        };
                        let (x, y, gw, gh) = if is_scaled {

                            let cy = if run.glyphs.len() == 1 && item.family != FontFamily::Icons {
                                base_y + entry.h * 0.5
                            } else {
                                run_cy
                            };
                            (
                                run_cx + (base_x - run_cx) * gs,
                                cy + (base_y - cy) * gs - wave_lift,
                                entry.w * gs,
                                entry.h * gs,
                            )
                        } else {
                            (base_x, base_y - wave_lift, entry.w, entry.h)
                        };
                        if entry.color {
                            frame.color_glyphs.push(GlyphInstance {
                                rect: [x, y, gw, gh],
                                uv: entry.uv,

                                color: [1.0, 1.0, 1.0, color[3]],
                                fade,
                            });
                        } else {
                            frame.glyphs.push(GlyphInstance {
                                rect: [x, y, gw, gh],
                                uv: entry.uv,
                                color,
                                fade,
                            });
                            if let Some(glow) = item.glow {
                                let glow_color = transform(glow.color);
                                let radius = glow.radius * scale;
                                let glow_intensity = glow.intensity * wave_glow_env;
                                if radius > 0.05 && glow_intensity > 0.0001 && glow_color[3] > 0.0 {
                                    match self.glow_glyph_entry(fonts, key, radius) {
                                        GlyphRaster::Ready(glow_entry) => {
                                            let pad_x = (glow_entry.w - entry.w) * 0.5 * gs;
                                            let pad_y = (glow_entry.h - entry.h) * 0.5 * gs;
                                            frame.glow_glyphs.push(GlowGlyphInstance {
                                                rect: [
                                                    x - pad_x,
                                                    y - pad_y,
                                                    glow_entry.w * gs,
                                                    glow_entry.h * gs,
                                                ],
                                                uv: glow_entry.uv,
                                                color: glow_color,
                                                params: [radius * gs, glow_intensity, 0.0, 0.0],
                                                fade,
                                            });
                                        }
                                        GlyphRaster::AtlasFull => {
                                            if !atlas_reset_attempted {
                                                atlas_reset_attempted = true;
                                                self.reset_atlas();
                                                continue 'text_pass;
                                            }
                                        }
                                        GlyphRaster::Skip => {}
                                    }
                                }
                            }
                        }
                    }
                }
            }
            break;
        }

        Ok(frame)
    }

    fn prepare_images_and_cards(
        &mut self,
        scene: &Scene,
        scale: f32,
        linear: bool,
        frame: &mut FrameData,
    ) {
        if scene.images.is_empty() && scene.card3ds.is_empty() {
            return;
        }
        let mut reset_attempted = false;
        loop {
            if !self.prepare_images_pass(scene, scale, frame) {
                if reset_attempted {
                    break;
                }
                reset_attempted = true;
                self.reset_image_atlas();
                continue;
            }
            if !self.prepare_card3ds_pass(scene, scale, linear, frame) {
                if reset_attempted {
                    break;
                }
                reset_attempted = true;
                self.reset_image_atlas();
                continue;
            }
            break;
        }
    }

    fn upload_image_to_atlas(
        &mut self,
        asset: &IconAsset,
        bucket: u32,
    ) -> Option<Option<AtlasImage>> {
        let key = (asset.key.clone(), bucket);
        if let Some(entry) = self.image_cache.get(&key).copied() {
            return Some(Some(entry));
        }
        if asset.width == 0 || asset.height == 0 {
            return Some(None);
        }
        let needed = (asset.width as usize)
            .saturating_mul(asset.height as usize)
            .saturating_mul(4);
        if asset.pixels.len() < needed {
            return Some(None);
        }
        let source_max = asset.width.max(asset.height);

        let (width, height, pixels) = if source_max > bucket && source_max > 768 {
            let ratio = bucket as f32 / source_max as f32;
            let width = ((asset.width as f32 * ratio).round() as u32).max(1);
            let height = ((asset.height as f32 * ratio).round() as u32).max(1);
            let Some(image) = image::RgbaImage::from_raw(
                asset.width,
                asset.height,
                asset.pixels[..needed].to_vec(),
            ) else {
                return Some(None);
            };
            let pixels = image::imageops::resize(
                &image,
                width,
                height,
                image::imageops::FilterType::Triangle,
            )
            .into_raw();
            (width, height, std::borrow::Cow::Owned(pixels))
        } else {
            (
                asset.width,
                asset.height,
                std::borrow::Cow::Borrowed(&asset.pixels[..needed]),
            )
        };

        let pw = width.saturating_add(2);
        let ph = height.saturating_add(2);
        let Some((ax, ay)) = self.image_atlas_alloc.alloc(pw, ph) else {
            return None;
        };
        let row_bytes = (width as usize) * 4;
        let pad_row_bytes = (pw as usize) * 4;
        let mut padded = vec![0u8; pad_row_bytes * (ph as usize)];
        for row in 0..(height as usize) {
            let src_start = row * row_bytes;
            let dst_start = (row + 1) * pad_row_bytes + 4;
            padded[dst_start..dst_start + row_bytes]
                .copy_from_slice(&pixels[src_start..src_start + row_bytes]);
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.image_atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &padded,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pw * 4),
                rows_per_image: Some(ph),
            },
            wgpu::Extent3d {
                width: pw,
                height: ph,
                depth_or_array_layers: 1,
            },
        );
        let atlas = IMAGE_ATLAS_SIZE as f32;
        let ix = (ax + 1) as f32;
        let iy = (ay + 1) as f32;
        let entry = AtlasImage {
            uv: [
                (ix + 0.5) / atlas,
                (iy + 0.5) / atlas,
                (ix + width as f32 - 0.5) / atlas,
                (iy + height as f32 - 0.5) / atlas,
            ],
            _w: width,
            _h: height,
        };
        self.image_cache.insert(key, entry);
        Some(Some(entry))
    }

    fn prepare_images_pass(&mut self, scene: &Scene, scale: f32, frame: &mut FrameData) -> bool {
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
            let bucket = image_variant_bucket_for(item.w, item.h, scale, item.crop, self.image_supersample)
                .min(IMAGE_ATLAS_SIZE - 2);
            let atlas_entry = match self.upload_image_to_atlas(&item.asset, bucket) {
                Some(Some(entry)) => entry,
                Some(None) => continue,
                None => return false,
            };
            let uv = match item.crop {
                Some([u0, v0, u1, v1]) => {
                    let [eu0, ev0, eu1, ev1] = atlas_entry.uv;
                    let clamp01 = |v: f32| v.clamp(0.0, 1.0);
                    [
                        eu0 + (eu1 - eu0) * clamp01(u0),
                        ev0 + (ev1 - ev0) * clamp01(v0),
                        eu0 + (eu1 - eu0) * clamp01(u1),
                        ev0 + (ev1 - ev0) * clamp01(v1),
                    ]
                }
                None => atlas_entry.uv,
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
                uv,
                alpha: item.alpha.clamp(0.0, 1.0),
                radius: item.radius.clamp(0.0, item.w.min(item.h) * 0.5) * scale,
                monochrome: if item.monochrome { 1.0 } else { 0.0 },
                tint: item.tint,
                cutout_rect,
                cutout_radius,
                rotation: item.rotation,
            });
        }
        true
    }

    fn prepare_card3ds_pass(
        &mut self,
        scene: &Scene,
        scale: f32,
        linear: bool,
        frame: &mut FrameData,
    ) -> bool {
        frame.card3ds.clear();
        let transform = |color: Rgba| if linear { to_linear(color) } else { color };
        let transform_rgb = |rgb: [f32; 3]| {
            if linear {
                [
                    linear_channel(rgb[0]),
                    linear_channel(rgb[1]),
                    linear_channel(rgb[2]),
                ]
            } else {
                rgb
            }
        };
        for item in &scene.card3ds {
            let Some(bounds) = item.projected_bounds() else {
                continue;
            };
            let bucket = if item.asset.width.max(item.asset.height) <= 768 {
                0
            } else {
                image_variant_bucket_for(item.size[0], item.size[1], scale, item.crop, self.image_supersample)
                    .min(IMAGE_ATLAS_SIZE - 2)
            };
            let atlas_entry = match self.upload_image_to_atlas(&item.asset, bucket) {
                Some(Some(entry)) => entry,
                Some(None) => continue,
                None => return false,
            };
            let uv = match item.crop {
                Some([u0, v0, u1, v1]) => {
                    let [eu0, ev0, eu1, ev1] = atlas_entry.uv;
                    let clamp01 = |v: f32| v.clamp(0.0, 1.0);
                    [
                        eu0 + (eu1 - eu0) * clamp01(u0),
                        ev0 + (ev1 - ev0) * clamp01(v0),
                        eu0 + (eu1 - eu0) * clamp01(u1),
                        ev0 + (ev1 - ev0) * clamp01(v1),
                    ]
                }
                None => atlas_entry.uv,
            };
            let (right, down, normal) = item.basis();
            let hw = item.size[0] * 0.5 * scale;
            let hh = item.size[1] * 0.5 * scale;
            let rim = transform_rgb(item.rim_color);
            frame.card3ds.push(Card3dInstance {
                bounds: [
                    bounds[0] * scale,
                    bounds[1] * scale,
                    bounds[2] * scale,
                    bounds[3] * scale,
                ],
                center_focal: [
                    item.center[0] * scale,
                    item.center[1] * scale,
                    item.center[2] * scale,
                    item.focal.max(1.0) * scale,
                ],
                cam_radius_border: [
                    item.camera[0] * scale,
                    item.camera[1] * scale,
                    item.radius.max(0.0) * scale,
                    item.border_width.max(0.0) * scale,
                ],
                right_halfw: [right[0], right[1], right[2], hw],
                down_halfh: [down[0], down[1], down[2], hh],
                normal_alpha: [normal[0], normal[1], normal[2], item.alpha.clamp(0.0, 1.0)],
                uv,
                fx: [
                    item.blur.max(0.0) * scale,
                    item.dim_near.clamp(0.0, 1.0),
                    item.dim_far.clamp(0.0, 1.0),
                    item.grad_dir,
                ],
                fx2: [
                    item.desat.clamp(0.0, 1.0),
                    item.sheen.clamp(0.0, 1.0),
                    item.shadow_alpha.clamp(0.0, 1.0),
                    item.shadow_blur.max(0.0) * scale,
                ],
                border_color: transform(item.border_color),
                rim_shadowy: [rim[0], rim[1], rim[2], item.shadow_offset_y * scale],
                overlay: transform(item.overlay),
            });
        }
        true
    }

    pub(super) fn reset_image_atlas(&mut self) {
        self.atlas_generation = self.atlas_generation.wrapping_add(1);
        self.image_atlas_alloc = AtlasAlloc::new(IMAGE_ATLAS_SIZE);
        self.image_cache.clear();
    }

    fn reset_atlas(&mut self) {
        self.atlas_generation = self.atlas_generation.wrapping_add(1);
        clear_texture_gpu(&self.device, &self.queue, &self.atlas_texture);
        self.atlas_alloc = AtlasAlloc::new(ATLAS_SIZE);
        self.glyph_cache.clear();
        self.glow_glyph_cache.clear();
        self.rond_glyph_cache.clear();
        self.symbol_cache.clear();
    }

    fn font_has_rond(fonts: &mut Fonts, key: cosmic_text::CacheKey) -> bool {
        let Some(font) = fonts.system.get_font(key.font_id, key.font_weight) else {
            return false;
        };
        font.as_swash()
            .variations()
            .find_by_tag(swash::Tag::from_be_bytes(*b"ROND"))
            .is_some()
    }

    fn glyph_entry(
        &mut self,
        fonts: &mut Fonts,
        key: cosmic_text::CacheKey,
        rond: Option<u32>,
    ) -> GlyphRaster {
        if let Some(rond) = rond {
            if Self::font_has_rond(fonts, key) {
                if let Some(entry) = self.rond_glyph_cache.get(&(key, rond)) {
                    return GlyphRaster::Ready(*entry);
                }
                return match self.rasterize_glyph_rond(fonts, key, rond) {
                    GlyphRaster::Ready(entry) => {
                        self.rond_glyph_cache.insert((key, rond), entry);
                        GlyphRaster::Ready(entry)
                    }
                    other => other,
                };
            }
        }
        if let Some(entry) = self.color_glyph_cache.get(&key) {
            return GlyphRaster::Ready(*entry);
        }
        if let Some(entry) = self.glyph_cache.get(&key) {
            return GlyphRaster::Ready(*entry);
        }
        self.rasterize_glyph(fonts, key)
    }

    fn glow_glyph_entry(
        &mut self,
        fonts: &mut Fonts,
        key: cosmic_text::CacheKey,
        radius: f32,
    ) -> GlyphRaster {
        let cache_key = (key, radius.to_bits());
        if let Some(entry) = self.glow_glyph_cache.get(&cache_key) {
            return GlyphRaster::Ready(*entry);
        }
        let Some(image) = fonts.swash.get_image(&mut fonts.system, key).as_ref() else {
            return GlyphRaster::Skip;
        };
        if !matches!(image.content, SwashContent::Mask) {
            return GlyphRaster::Skip;
        }
        let placement = image.placement;
        let w = placement.width;
        let h = placement.height;
        if w == 0 || h == 0 || w >= ATLAS_SIZE || h >= ATLAS_SIZE {
            return GlyphRaster::Skip;
        }
        let mask_len = (w * h) as usize;
        if image.data.len() < mask_len {
            return GlyphRaster::Skip;
        }
        let sigma = (radius * 0.42).max(0.75);
        let kernel_radius = (sigma * 3.0).ceil().max(1.0) as i32;
        let pad = (kernel_radius as u32).saturating_add(1);
        let bw = w.saturating_add(pad * 2);
        let bh = h.saturating_add(pad * 2);
        if bw >= ATLAS_SIZE || bh >= ATLAS_SIZE {
            return GlyphRaster::Skip;
        }
        let (bw_usize, bh_usize) = (bw as usize, bh as usize);
        let mut source = vec![0.0f32; bw_usize * bh_usize];
        for gy in 0..h as usize {
            for gx in 0..w as usize {
                let index = (gy + pad as usize) * bw_usize + gx + pad as usize;
                source[index] = f32::from(image.data[gy * w as usize + gx]) / 255.0;
            }
        }
        let mut kernel = Vec::with_capacity((kernel_radius * 2 + 1) as usize);
        let mut sum = 0.0f32;
        for offset in -kernel_radius..=kernel_radius {
            let x = offset as f32;
            let weight = (-(x * x) / (2.0 * sigma * sigma)).exp();
            kernel.push(weight);
            sum += weight;
        }
        if sum > 0.0 {
            for weight in &mut kernel {
                *weight /= sum;
            }
        }
        let mut temp = vec![0.0f32; bw_usize * bh_usize];
        for y in 0..bh_usize {
            let row = y * bw_usize;
            for x in 0..bw_usize {
                let mut acc = 0.0f32;
                for (k, weight) in kernel.iter().enumerate() {
                    let sx = x as i32 + k as i32 - kernel_radius;
                    if sx >= 0 && (sx as usize) < bw_usize {
                        acc += source[row + sx as usize] * weight;
                    }
                }
                temp[row + x] = acc;
            }
        }
        let mut blurred = vec![0u8; bw_usize * bh_usize];
        for y in 0..bh_usize {
            for x in 0..bw_usize {
                let mut acc = 0.0f32;
                for (k, weight) in kernel.iter().enumerate() {
                    let sy = y as i32 + k as i32 - kernel_radius;
                    if sy >= 0 && (sy as usize) < bh_usize {
                        acc += temp[sy as usize * bw_usize + x] * weight;
                    }
                }
                blurred[y * bw_usize + x] = (acc.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        let Some((ax, ay)) = self.atlas_alloc.alloc(bw, bh) else {
            return GlyphRaster::AtlasFull;
        };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &blurred,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bw),
                rows_per_image: Some(bh),
            },
            wgpu::Extent3d {
                width: bw,
                height: bh,
                depth_or_array_layers: 1,
            },
        );
        let size = ATLAS_SIZE as f32;
        let entry = AtlasGlyph {
            uv: [
                ax as f32 / size,
                ay as f32 / size,
                (ax + bw) as f32 / size,
                (ay + bh) as f32 / size,
            ],
            left: 0,
            top: 0,
            w: bw as f32,
            h: bh as f32,
            color: false,
        };
        self.glow_glyph_cache.insert(cache_key, entry);
        GlyphRaster::Ready(entry)
    }

    fn rasterize_glyph_rond(
        &mut self,
        fonts: &mut Fonts,
        key: cosmic_text::CacheKey,
        rond: u32,
    ) -> GlyphRaster {
        use swash::scale::image::Content as SwashImageContent;
        use swash::scale::{Render, Source, StrikeWith};
        use swash::zeno::{Angle, Format, Transform, Vector};

        let Some(font) = fonts.system.get_font(key.font_id, key.font_weight) else {
            return GlyphRaster::Skip;
        };
        let font_ref = font.as_swash();
        let variations = font_ref.variations();
        let wght_tag = swash::Tag::from_be_bytes(*b"wght");
        let rond_tag = swash::Tag::from_be_bytes(*b"ROND");
        let Some(rond_axis) = variations.find_by_tag(rond_tag) else {
            return GlyphRaster::Skip;
        };
        let mut settings: Vec<swash::Setting<f32>> = Vec::with_capacity(2);
        if let Some(wght_axis) = variations.find_by_tag(wght_tag) {
            settings.push(swash::Setting {
                tag: wght_tag,
                value: f32::from(key.font_weight.0)
                    .clamp(wght_axis.min_value(), wght_axis.max_value()),
            });
        }
        settings.push(swash::Setting {
            tag: rond_tag,
            value: (rond as f32).clamp(rond_axis.min_value(), rond_axis.max_value()),
        });
        let mut builder = fonts
            .rond_scale
            .builder(font_ref)
            .size(f32::from_bits(key.font_size_bits))
            .hint(!key.flags.contains(CacheKeyFlags::DISABLE_HINTING));
        if !settings.is_empty() {
            builder = builder.variations(settings);
        }
        let mut scaler = builder.build();
        let offset = if key.flags.contains(CacheKeyFlags::PIXEL_FONT) {
            Vector::new(
                key.x_bin.as_float().round() + 1.0,
                key.y_bin.as_float().round(),
            )
        } else {
            Vector::new(key.x_bin.as_float(), key.y_bin.as_float())
        };
        let Some(image) = Render::new(&[
            Source::ColorOutline(0),
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::Outline,
        ])
        .format(Format::Alpha)
        .offset(offset)
        .transform(if key.flags.contains(CacheKeyFlags::FAKE_ITALIC) {
            Some(Transform::skew(
                Angle::from_degrees(14.0),
                Angle::from_degrees(0.0),
            ))
        } else {
            None
        })
        .render(&mut scaler, key.glyph_id) else {
            return GlyphRaster::Skip;
        };
        if image.content != SwashImageContent::Mask {
            return GlyphRaster::Skip;
        }
        let placement = image.placement;
        self.upload_glyph_mask(
            placement.width,
            placement.height,
            placement.left,
            placement.top,
            &image.data,
        )
    }

    fn rasterize_glyph(&mut self, fonts: &mut Fonts, key: cosmic_text::CacheKey) -> GlyphRaster {
        let Some(image) = fonts.swash.get_image(&mut fonts.system, key).as_ref() else {
            return GlyphRaster::Skip;
        };
        let placement = image.placement;
        match image.content {
            SwashContent::Mask => {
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

            SwashContent::Color => {
                let raster = self.upload_glyph_color(
                    placement.width,
                    placement.height,
                    placement.left,
                    placement.top,
                    &image.data,
                );
                if let GlyphRaster::Ready(entry) = raster {
                    self.color_glyph_cache.insert(key, entry);
                }
                raster
            }
            _ => GlyphRaster::Skip,
        }
    }

    fn reset_color_atlas(&mut self) {
        self.atlas_generation = self.atlas_generation.wrapping_add(1);
        clear_texture_gpu(&self.device, &self.queue, &self.color_atlas_texture);
        self.color_atlas_alloc = AtlasAlloc::new(COLOR_ATLAS_SIZE);
        self.color_glyph_cache.clear();
    }

    fn upload_glyph_color(
        &mut self,
        w: u32,
        h: u32,
        left: i32,
        top: i32,
        rgba: &[u8],
    ) -> GlyphRaster {
        if w == 0 || h == 0 || w >= COLOR_ATLAS_SIZE || h >= COLOR_ATLAS_SIZE {
            return GlyphRaster::Skip;
        }
        let needed = (w * h * 4) as usize;
        if rgba.len() < needed {
            return GlyphRaster::Skip;
        }

        let mut premultiplied = rgba[..needed].to_vec();
        premultiply_rgba(&mut premultiplied);
        let rgba = premultiplied.as_slice();
        let Some((ax, ay)) = self.color_atlas_alloc.alloc(w, h) else {

            self.reset_color_atlas();
            let Some((ax, ay)) = self.color_atlas_alloc.alloc(w, h) else {
                return GlyphRaster::Skip;
            };
            return self.write_glyph_color(ax, ay, w, h, left, top, &rgba[..needed]);
        };
        self.write_glyph_color(ax, ay, w, h, left, top, &rgba[..needed])
    }

    fn write_glyph_color(
        &mut self,
        ax: u32,
        ay: u32,
        w: u32,
        h: u32,
        left: i32,
        top: i32,
        rgba: &[u8],
    ) -> GlyphRaster {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.color_atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let size = COLOR_ATLAS_SIZE as f32;
        GlyphRaster::Ready(AtlasGlyph {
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
            color: true,
        })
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
            color: false,
        };
        GlyphRaster::Ready(entry)
    }

    pub(super) fn blur_layer(
        &self,
        (width, height): (u32, u32),
        format: wgpu::TextureFormat,
    ) -> BlurLayer {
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
            width,
            height,
            format,
            raw_view,
            raw_binding,
            h_view,
            h_binding,
        }
    }

    pub(super) fn set_viewport(&self, physical: (u32, u32)) {
        self.queue.write_buffer(
            &self.viewport_buffer,
            0,
            bytemuck::bytes_of(&ViewportUniform {
                size: [physical.0 as f32, physical.1 as f32],
                _pad: [0.0; 2],
            }),
        );
    }

    pub(super) fn blur_passes_batched(
        &mut self,
        layer: &BlurLayer,
        phys_radius: f32,
        rounds: usize,
    ) -> Result<(), RenderError> {
        let rounds = rounds.max(1);
        let pass_span = phys_radius / (rounds as f32).sqrt();
        let w = layer.width as f32;
        let h = layer.height as f32;
        let make_inst = |dx: f32, dy: f32| ImageInstance {
            rect: [0., 0., w, h],
            uv: [0., 0., 1., 1.],
            alpha: 1.,
            radius: 0.,
            monochrome: -pass_span,
            tint: [dx, dy, 0., 0.],
            cutout_rect: [0.0; 4],
            cutout_radius: 0.0,
            rotation: 0.0,
        };
        let mut instances = Vec::with_capacity(rounds * 2);
        for _ in 0..rounds {
            instances.push(make_inst(1., 0.));
            instances.push(make_inst(0., 1.));
        }
        self.ensure_pipelines(layer.format, 1);
        self.ensure_image_capacity(instances.len());
        self.queue
            .write_buffer(&self.image_buffer, 0, bytemuck::cast_slice(&instances));
        let pipelines = self
            .pipelines
            .get(&(layer.format, 1))
            .ok_or_else(|| RenderError::new("missing blur pipelines for format"))?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("bwliss blur batch"),
            });
        for round in 0..rounds {
            let h_idx = (round * 2) as u32;
            let v_idx = h_idx + 1;
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("bwliss blur h"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &layer.h_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&pipelines.image);
                pass.set_bind_group(0, &self.viewport_bind_group, &[]);
                pass.set_bind_group(1, &layer.raw_binding, &[]);
                pass.set_vertex_buffer(0, self.image_buffer.slice(..));
                pass.draw(0..6, h_idx..h_idx + 1);
            }
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("bwliss blur v"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &layer.raw_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&pipelines.image);
                pass.set_bind_group(0, &self.viewport_bind_group, &[]);
                pass.set_bind_group(1, &layer.h_binding, &[]);
                pass.set_vertex_buffer(0, self.image_buffer.slice(..));
                pass.draw(0..6, v_idx..v_idx + 1);
            }
        }
        {
            let _vk_lock = crate::shared_vk::acquire_lock();
            self.queue.submit(Some(encoder.finish()));
        }
        Ok(())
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
        if !frame.card3ds.is_empty() {
            self.ensure_card3d_capacity(frame.card3ds.len());
            self.queue.write_buffer(
                &self.card3d_buffer,
                0,
                bytemuck::cast_slice(&frame.card3ds),
            );
        }
        if !frame.marks.is_empty() {
            self.ensure_mark_bind_group()?;
            self.ensure_mark_capacity(frame.marks.len());
            self.queue
                .write_buffer(&self.mark_buffer, 0, bytemuck::cast_slice(&frame.marks));
        }
        if !frame.compact_marks.is_empty() {
            self.ensure_compact_bind_group()?;
            self.ensure_compact_capacity(frame.compact_marks.len());
            self.queue.write_buffer(
                &self.compact_buffer,
                0,
                bytemuck::cast_slice(&frame.compact_marks),
            );
        }
        if !frame.glow_glyphs.is_empty() {
            self.ensure_glow_capacity(frame.glow_glyphs.len());
            self.queue.write_buffer(
                &self.glow_buffer,
                0,
                bytemuck::cast_slice(&frame.glow_glyphs),
            );
        }
        if !frame.glyphs.is_empty() || !frame.color_glyphs.is_empty() {
            self.ensure_glyph_capacity(frame.glyphs.len() + frame.color_glyphs.len());
            self.queue
                .write_buffer(&self.glyph_buffer, 0, bytemuck::cast_slice(&frame.glyphs));
            if !frame.color_glyphs.is_empty() {
                self.queue.write_buffer(
                    &self.glyph_buffer,
                    (frame.glyphs.len() * GLYPH_INSTANCE_BYTES) as u64,
                    bytemuck::cast_slice(&frame.color_glyphs),
                );
            }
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
            if !frame.card3ds.is_empty() {
                pass.set_pipeline(&pipelines.card3d);
                pass.set_bind_group(1, &self.image_atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.card3d_buffer.slice(..));
                pass.draw(0..6, 0..frame.card3ds.len() as u32);
            }
            if !frame.marks.is_empty() {
                pass.set_pipeline(&pipelines.mark);
                pass.set_bind_group(1, self.mark_bind_group.as_ref().unwrap(), &[]);
                pass.set_vertex_buffer(0, self.mark_buffer.slice(..));
                pass.draw(0..6, 0..frame.marks.len() as u32);
            }
            if !frame.compact_marks.is_empty() {
                pass.set_pipeline(&pipelines.mark);
                pass.set_bind_group(1, self.compact_bind_group.as_ref().unwrap(), &[]);
                pass.set_vertex_buffer(0, self.compact_buffer.slice(..));
                pass.draw(0..6, 0..frame.compact_marks.len() as u32);
            }
            if !frame.glow_glyphs.is_empty() {
                pass.set_pipeline(&pipelines.glow_text);
                pass.set_bind_group(1, &self.atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.glow_buffer.slice(..));
                pass.draw(0..6, 0..frame.glow_glyphs.len() as u32);
            }
            if !frame.glyphs.is_empty() {
                pass.set_pipeline(&pipelines.text);
                pass.set_bind_group(1, &self.atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.glyph_buffer.slice(..));
                pass.draw(0..6, 0..frame.glyphs.len() as u32);
            }
            if !frame.color_glyphs.is_empty() {
                let first = frame.glyphs.len() as u32;
                pass.set_pipeline(&pipelines.color_text);
                pass.set_bind_group(1, &self.color_atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.glyph_buffer.slice(..));
                pass.draw(0..6, first..first + frame.color_glyphs.len() as u32);
            }
            if let Some(binding) = foreground {
                let index = image_count + u32::from(backdrop.is_some());
                pass.set_pipeline(&pipelines.image);
                pass.set_bind_group(1, binding, &[]);
                pass.set_vertex_buffer(0, self.image_buffer.slice(..));
                pass.draw(0..6, index..index + 1);
            }
        }
        {
            let _vk_lock = crate::shared_vk::acquire_lock();
            self.queue.submit(Some(encoder.finish()));
        }
        Ok(())
    }

    pub(super) fn render_frames_batched(
        &mut self,
        layers: &[BatchLayer<'_>],
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
    ) -> Result<(), RenderError> {
        if layers.is_empty() {
            return Ok(());
        }
        self.ensure_pipelines(format, 1);

        let mut total_rects = 0usize;
        let mut total_shapes = 0usize;
        let mut total_images = 0usize;
        let mut total_card3ds = 0usize;
        let mut total_marks = 0usize;
        let mut total_compact = 0usize;
        let mut total_glow = 0usize;
        let mut total_glyphs = 0usize;
        for layer in layers {
            let frame = layer.frame;
            total_rects += frame.rects.len();
            total_shapes += frame.shape_vertices.len();
            total_images += frame.images.len();
            total_card3ds += frame.card3ds.len();
            total_marks += frame.marks.len();
            total_compact += frame.compact_marks.len();
            total_glow += frame.glow_glyphs.len();
            total_glyphs += frame.glyphs.len() + frame.color_glyphs.len();
        }
        if total_rects > 0 {
            self.ensure_rect_capacity(total_rects);
        }
        if total_shapes > 0 {
            self.ensure_shape_capacity(total_shapes);
        }
        if total_images > 0 {
            self.ensure_image_capacity(total_images);
        }
        if total_card3ds > 0 {
            self.ensure_card3d_capacity(total_card3ds);
        }
        if total_marks > 0 {
            self.ensure_mark_bind_group()?;
            self.ensure_mark_capacity(total_marks);
        }
        if total_compact > 0 {
            self.ensure_compact_bind_group()?;
            self.ensure_compact_capacity(total_compact);
        }
        if total_glow > 0 {
            self.ensure_glow_capacity(total_glow);
        }
        if total_glyphs > 0 {
            self.ensure_glyph_capacity(total_glyphs);
        }

        #[derive(Clone, Copy)]
        struct Offsets {
            rect: u32,
            shape: u32,
            image: u32,
            card3d: u32,
            mark: u32,
            compact: u32,
            glow: u32,
            glyph: u32,
        }
        let mut offsets = Vec::with_capacity(layers.len());
        let (mut r_off, mut s_off, mut i_off, mut c_off, mut m_off, mut cm_off, mut gw_off, mut g_off) =
            (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        for layer in layers {
            let frame = layer.frame;
            offsets.push(Offsets {
                rect: r_off as u32,
                shape: s_off as u32,
                image: i_off as u32,
                card3d: c_off as u32,
                mark: m_off as u32,
                compact: cm_off as u32,
                glow: gw_off as u32,
                glyph: g_off as u32,
            });
            if !frame.rects.is_empty() {
                self.queue.write_buffer(
                    &self.rect_buffer,
                    (r_off * RECT_INSTANCE_BYTES) as u64,
                    bytemuck::cast_slice(&frame.rects),
                );
                r_off += frame.rects.len();
            }
            if !frame.shape_vertices.is_empty() {
                self.queue.write_buffer(
                    &self.shape_buffer,
                    (s_off * SHAPE_VERTEX_BYTES) as u64,
                    bytemuck::cast_slice(&frame.shape_vertices),
                );
                s_off += frame.shape_vertices.len();
            }
            if !frame.images.is_empty() {
                self.queue.write_buffer(
                    &self.image_buffer,
                    (i_off * IMAGE_INSTANCE_BYTES) as u64,
                    bytemuck::cast_slice(&frame.images),
                );
                i_off += frame.images.len();
            }
            if !frame.card3ds.is_empty() {
                self.queue.write_buffer(
                    &self.card3d_buffer,
                    (c_off * CARD3D_INSTANCE_BYTES) as u64,
                    bytemuck::cast_slice(&frame.card3ds),
                );
                c_off += frame.card3ds.len();
            }
            if !frame.marks.is_empty() {
                self.queue.write_buffer(
                    &self.mark_buffer,
                    (m_off * MARK_INSTANCE_BYTES) as u64,
                    bytemuck::cast_slice(&frame.marks),
                );
                m_off += frame.marks.len();
            }
            if !frame.compact_marks.is_empty() {
                self.queue.write_buffer(
                    &self.compact_buffer,
                    (cm_off * MARK_INSTANCE_BYTES) as u64,
                    bytemuck::cast_slice(&frame.compact_marks),
                );
                cm_off += frame.compact_marks.len();
            }
            if !frame.glow_glyphs.is_empty() {
                self.queue.write_buffer(
                    &self.glow_buffer,
                    (gw_off * GLOW_GLYPH_INSTANCE_BYTES) as u64,
                    bytemuck::cast_slice(&frame.glow_glyphs),
                );
                gw_off += frame.glow_glyphs.len();
            }
            if !frame.glyphs.is_empty() {
                self.queue.write_buffer(
                    &self.glyph_buffer,
                    (g_off * GLYPH_INSTANCE_BYTES) as u64,
                    bytemuck::cast_slice(&frame.glyphs),
                );
                g_off += frame.glyphs.len();
            }
            if !frame.color_glyphs.is_empty() {
                self.queue.write_buffer(
                    &self.glyph_buffer,
                    (g_off * GLYPH_INSTANCE_BYTES) as u64,
                    bytemuck::cast_slice(&frame.color_glyphs),
                );
                g_off += frame.color_glyphs.len();
            }
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("bwliss batched frame"),
            });
        let pipelines = self
            .pipelines
            .get(&(format, 1))
            .ok_or_else(|| RenderError::new("missing pipelines for surface format"))?;
        for (layer, off) in layers.iter().zip(offsets.iter()) {
            let frame = layer.frame;
            let clear = [
                (layer.clear[0] * layer.clear[3]) as f64,
                (layer.clear[1] * layer.clear[3]) as f64,
                (layer.clear[2] * layer.clear[3]) as f64,
                layer.clear[3] as f64,
            ];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bwliss ui layer"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if layer.load {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(wgpu::Color {
                                r: clear[0],
                                g: clear[1],
                                b: clear[2],
                                a: clear[3],
                            })
                        },
                        store: wgpu::StoreOp::Store,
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
                - u32::from(layer.backdrop.is_some())
                - u32::from(layer.foreground.is_some());
            if let Some(binding) = layer.backdrop {
                pass.set_pipeline(&pipelines.image);
                pass.set_bind_group(1, binding, &[]);
                pass.set_vertex_buffer(0, self.image_buffer.slice(..));
                pass.draw(0..6, (off.image + image_count)..(off.image + image_count + 1));
            }
            if !frame.rects.is_empty() {
                pass.set_pipeline(&pipelines.rect);
                pass.set_vertex_buffer(0, self.rect_buffer.slice(..));
                pass.draw(0..6, off.rect..(off.rect + frame.rects.len() as u32));
            }
            if !frame.shape_vertices.is_empty() {
                pass.set_pipeline(&pipelines.shape);
                pass.set_vertex_buffer(0, self.shape_buffer.slice(..));
                pass.draw(off.shape..(off.shape + frame.shape_vertices.len() as u32), 0..1);
            }
            if image_count > 0 {
                pass.set_pipeline(&pipelines.image);
                pass.set_bind_group(1, &self.image_atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.image_buffer.slice(..));
                pass.draw(0..6, off.image..(off.image + image_count));
            }
            if !frame.card3ds.is_empty() {
                pass.set_pipeline(&pipelines.card3d);
                pass.set_bind_group(1, &self.image_atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.card3d_buffer.slice(..));
                pass.draw(0..6, off.card3d..(off.card3d + frame.card3ds.len() as u32));
            }
            if !frame.marks.is_empty() {
                pass.set_pipeline(&pipelines.mark);
                pass.set_bind_group(1, self.mark_bind_group.as_ref().unwrap(), &[]);
                pass.set_vertex_buffer(0, self.mark_buffer.slice(..));
                pass.draw(0..6, off.mark..(off.mark + frame.marks.len() as u32));
            }
            if !frame.compact_marks.is_empty() {
                pass.set_pipeline(&pipelines.mark);
                pass.set_bind_group(1, self.compact_bind_group.as_ref().unwrap(), &[]);
                pass.set_vertex_buffer(0, self.compact_buffer.slice(..));
                pass.draw(0..6, off.compact..(off.compact + frame.compact_marks.len() as u32));
            }
            if !frame.glow_glyphs.is_empty() {
                pass.set_pipeline(&pipelines.glow_text);
                pass.set_bind_group(1, &self.atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.glow_buffer.slice(..));
                pass.draw(0..6, off.glow..(off.glow + frame.glow_glyphs.len() as u32));
            }
            if !frame.glyphs.is_empty() {
                pass.set_pipeline(&pipelines.text);
                pass.set_bind_group(1, &self.atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.glyph_buffer.slice(..));
                pass.draw(0..6, off.glyph..(off.glyph + frame.glyphs.len() as u32));
            }
            if !frame.color_glyphs.is_empty() {
                let first = off.glyph + frame.glyphs.len() as u32;
                pass.set_pipeline(&pipelines.color_text);
                pass.set_bind_group(1, &self.color_atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.glyph_buffer.slice(..));
                pass.draw(0..6, first..(first + frame.color_glyphs.len() as u32));
            }
            if let Some(binding) = layer.foreground {
                let index = off.image + image_count + u32::from(layer.backdrop.is_some());
                pass.set_pipeline(&pipelines.image);
                pass.set_bind_group(1, binding, &[]);
                pass.set_vertex_buffer(0, self.image_buffer.slice(..));
                pass.draw(0..6, index..index + 1);
            }
        }
        {
            let _vk_lock = crate::shared_vk::acquire_lock();
            self.queue.submit(Some(encoder.finish()));
        }
        Ok(())
    }
}

pub(super) struct BatchLayer<'a> {
    pub(super) frame: &'a FrameData,
    pub(super) clear: Rgba,
    pub(super) backdrop: Option<&'a wgpu::BindGroup>,
    pub(super) foreground: Option<&'a wgpu::BindGroup>,
    pub(super) load: bool,
}

pub(super) fn rasterize_mark(size: u32) -> Result<Vec<u8>, RenderError> {
    rasterize_svg(MARK_SVG, size, size, "bwliss-mark.svg")
}

pub(super) fn image_variant_bucket_for(
    w: f32,
    h: f32,
    scale: f32,
    crop: Option<[f32; 4]>,
    supersample: bool,
) -> u32 {
    let crop = crop.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let crop_w = (crop[2] - crop[0]).abs().clamp(0.01, 1.0);
    let crop_h = (crop[3] - crop[1]).abs().clamp(0.01, 1.0);
    let factor = if supersample { 2.0 } else { 1.0 };
    let desired = ((w / crop_w).max(h / crop_h) * scale * factor)
        .ceil()
        .clamp(1.0, IMAGE_ATLAS_SIZE as f32) as u32;
    desired.next_power_of_two().min(IMAGE_ATLAS_SIZE)
}

#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn image_variant_bucket(w: f32, h: f32, scale: f32, crop: Option<[f32; 4]>) -> u32 {
    image_variant_bucket_for(w, h, scale, crop, true)
}

#[derive(Clone, Debug)]
pub(super) struct MipLevel {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub(super) fn mip_level_count(width: u32, height: u32) -> u32 {
    let max_dim = width.max(height).max(1);
    32 - max_dim.leading_zeros()
}

pub(super) fn mip_chain(pixels: &[u8], width: u32, height: u32) -> Vec<MipLevel> {
    let levels = mip_level_count(width, height) as usize;
    let mut chain = Vec::with_capacity(levels);
    chain.push(MipLevel {
        width,
        height,
        pixels: pixels.to_vec(),
    });
    for _ in 1..levels {
        let prev = chain.last().expect("chain has a previous level");
        let (next_w, next_h, next_pixels) = downsample2x(&prev.pixels, prev.width, prev.height);
        chain.push(MipLevel {
            width: next_w,
            height: next_h,
            pixels: next_pixels,
        });
    }
    chain
}

fn downsample2x(src: &[u8], src_w: u32, src_h: u32) -> (u32, u32, Vec<u8>) {
    let dst_w = (src_w / 2).max(1);
    let dst_h = (src_h / 2).max(1);
    let mut dst = vec![0u8; (dst_w * dst_h * 4) as usize];
    for y in 0..dst_h {
        for x in 0..dst_w {
            let x0 = (x * 2).min(src_w - 1);
            let y0 = (y * 2).min(src_h - 1);
            let x1 = (x0 + 1).min(src_w - 1);
            let y1 = (y0 + 1).min(src_h - 1);
            let mut sum = [0u32; 4];
            for sy in y0..=y1 {
                for sx in x0..=x1 {
                    let i = ((sy * src_w + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += src[i + c] as u32;
                    }
                }
            }
            let count = ((x1 - x0 + 1) * (y1 - y0 + 1)) as u32;
            let half = count / 2;
            let o = ((y * dst_w + x) * 4) as usize;
            for c in 0..4 {
                dst[o + c] = ((sum[c] + half) / count) as u8;
            }
        }
    }
    (dst_w, dst_h, dst)
}

fn upload_mip_chain(queue: &wgpu::Queue, texture: &wgpu::Texture, chain: &[MipLevel]) {
    for (level, mip) in chain.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &mip.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(mip.width * 4),
                rows_per_image: Some(mip.height),
            },
            wgpu::Extent3d {
                width: mip.width,
                height: mip.height,
                depth_or_array_layers: 1,
            },
        );
    }
}

pub(super) fn premultiply_rgba(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = u32::from(px[3]);
        if a == 255 {
            continue;
        }
        px[0] = ((u32::from(px[0]) * a + 127) / 255) as u8;
        px[1] = ((u32::from(px[1]) * a + 127) / 255) as u8;
        px[2] = ((u32::from(px[2]) * a + 127) / 255) as u8;
    }
}

fn clear_textures_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    textures: &[&wgpu::Texture],
) {
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("bwliss atlas clear"),
    });
    for texture in textures {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("bwliss atlas clear pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
    }
    {
        let _vk_lock = crate::shared_vk::acquire_lock();
        queue.submit(Some(encoder.finish()));
    }
}

fn clear_texture_gpu(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) {
    clear_textures_gpu(device, queue, &[texture]);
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
    card3d_shader: &wgpu::ShaderModule,
    mark_shader: &wgpu::ShaderModule,
    text_shader: &wgpu::ShaderModule,
    glow_shader: &wgpu::ShaderModule,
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
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32,
                        offset: 80,
                        shader_location: 8,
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
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 48,
                        shader_location: 3,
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

    let glow_text = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("bwliss glow glyph pipeline"),
        layout: Some(text_layout),
        vertex: wgpu::VertexState {
            module: glow_shader,
            entry_point: Some("vs_glow_text"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: GLOW_GLYPH_INSTANCE_BYTES as u64,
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
            module: glow_shader,
            entry_point: Some("fs_glow_text"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: std::slice::from_ref(&target),
        }),
        multiview: None,
        cache: None,
    });

    let color_text = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("bwliss color glyph pipeline"),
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
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 48,
                        shader_location: 3,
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
            entry_point: Some("fs_color_text"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: std::slice::from_ref(&target),
        }),
        multiview: None,
        cache: None,
    });

    let card3d_attrs: [wgpu::VertexAttribute; 12] = [
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 1 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 2 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 3 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 64, shader_location: 4 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 80, shader_location: 5 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 96, shader_location: 6 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 112, shader_location: 7 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 128, shader_location: 8 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 144, shader_location: 9 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 160, shader_location: 10 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 176, shader_location: 11 },
    ];
    let card3d = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("bwliss card3d pipeline"),
        layout: Some(text_layout),
        vertex: wgpu::VertexState {
            module: card3d_shader,
            entry_point: Some("vs_card3d"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: CARD3D_INSTANCE_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &card3d_attrs,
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
            module: card3d_shader,
            entry_point: Some("fs_card3d"),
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
        card3d,
        mark,
        text,
        glow_text,
        color_text,
    }
}

#[cfg(test)]
mod symbol_cache_tests {
    use super::*;
    use crate::icons::{IconAxes, IconVariant, ResolvedIconAxes};

    fn key(
        codepoint: u32,
        variant: IconVariant,
        axes: ResolvedIconAxes,
        size: u32,
    ) -> symbols::SymbolKey {
        symbols::SymbolKey::new(codepoint, variant, axes, size)
    }

    fn glyph() -> AtlasGlyph {
        AtlasGlyph {
            uv: [0.0, 0.0, 1.0, 1.0],
            left: 0,
            top: 0,
            w: 8.0,
            h: 8.0,
            color: false,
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
            key(
                10,
                IconVariant::Rounded,
                IconAxes {
                    grad: 50.0,
                    ..IconAxes::default()
                }
                .resolve(48.0, 400),
                48,
            ),
            key(
                10,
                IconVariant::Rounded,
                IconAxes {
                    opsz: Some(30.0),
                    ..IconAxes::default()
                }
                .resolve(48.0, 400),
                48,
            ),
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
