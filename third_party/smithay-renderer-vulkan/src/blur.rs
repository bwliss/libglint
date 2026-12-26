//! Native dual-Kawase blur with reusable intermediate images.

use std::sync::Arc;

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::sync::SyncPoint;
use smithay::backend::renderer::{Bind, Color32F, ContextId, Frame, Offscreen, Renderer, Texture};
use smithay::utils::{Buffer, Rectangle, Size, Transform};

use super::native::{NativeError, NativeFrame, NativeRenderer};
use super::VulkanTexture;
use crate::render_helpers::blur::BlurOptions;

const MAX_RETAINED_OUTPUTS: usize = 8;
const MAX_RETAINED_OUTPUT_BYTES: u64 = 256 * 1024 * 1024;

const MAX_SPARE_CHAINS: usize = 12;

fn output_pool_evictions(
    mut allocation_sizes: impl ExactSizeIterator<Item = u64> + Clone,
    incoming: u64,
) -> Option<usize> {
    if incoming > MAX_RETAINED_OUTPUT_BYTES {
        return None;
    }
    let mut count = allocation_sizes.len();
    let mut bytes: u128 = allocation_sizes.clone().map(u128::from).sum();
    let mut evictions = 0;
    while count >= MAX_RETAINED_OUTPUTS
        || bytes + u128::from(incoming) > u128::from(MAX_RETAINED_OUTPUT_BYTES)
    {
        bytes -= u128::from(allocation_sizes.next()?);
        count -= 1;
        evictions += 1;
    }
    Some(evictions)
}

#[derive(Debug, Default)]
pub struct NativeBlur {
    context: Option<ContextId<VulkanTexture>>,
    downsample: bool,

    textures: Vec<VulkanTexture>,

    output_pool: Vec<VulkanTexture>,

    spare_chains: Vec<(Size<i32, Buffer>, bool, Vec<VulkanTexture>)>,
}

pub(crate) fn pass_regions(
    size: Size<i32, Buffer>,
    options: BlurOptions,
    visible: Rectangle<i32, Buffer>,
) -> Vec<Rectangle<i32, Buffer>> {
    let passes = usize::from(options.passes.clamp(1, 31));
    let mut sizes = Vec::with_capacity(passes + 1);
    sizes.push(size);
    for _ in 0..passes {
        let last = *sizes.last().unwrap();
        sizes.push(if options.downsample {
            Size::from(((last.w / 2).max(1), (last.h / 2).max(1)))
        } else {
            last
        });
    }
    let mut regions = vec![Rectangle::default(); 2 * passes];
    let Some(mut needed) = visible.intersection(Rectangle::from_size(size)) else {
        return regions;
    };

    let offset = f64::from(options.offset as f32);
    for step in (0..regions.len()).rev() {
        let up = step >= passes;
        let target = if up { 2 * passes - 1 - step } else { step + 1 };
        let source = if up { target + 1 } else { target - 1 };
        let input = sizes[source];
        let output = sizes[target];
        regions[step] = needed;

        let ratio_x = f64::from(input.w) / f64::from(output.w);
        let ratio_y = f64::from(input.h) / f64::from(output.h);
        let radius_x = if up { offset } else { offset * 0.5 * ratio_x } + 2.;
        let radius_y = if up { offset } else { offset * 0.5 * ratio_y } + 2.;
        let left = (f64::from(needed.loc.x) * ratio_x - radius_x)
            .floor()
            .max(0.) as i32;
        let top = (f64::from(needed.loc.y) * ratio_y - radius_y)
            .floor()
            .max(0.) as i32;
        let right = (f64::from(needed.loc.x + needed.size.w) * ratio_x + radius_x)
            .ceil()
            .min(f64::from(input.w)) as i32;
        let bottom = (f64::from(needed.loc.y + needed.size.h) * ratio_y + radius_y)
            .ceil()
            .min(f64::from(input.h)) as i32;
        needed = Rectangle::from_extremities((left, top), (right, bottom));
    }
    regions
}

impl NativeBlur {
    fn retain_output(&mut self, texture: VulkanTexture) {
        let Some(evictions) = output_pool_evictions(
            self.output_pool.iter().map(|t| t.inner.allocation_size),
            texture.inner.allocation_size,
        ) else {
            return;
        };
        drop(self.output_pool.drain(..evictions));
        self.output_pool.push(texture);
    }

    fn prepare_textures(
        &mut self,
        id: ContextId<VulkanTexture>,
        size: Size<i32, Buffer>,
        passes: usize,
        downsample: bool,
        color: crate::color::ColorDescription,
        format: Fourcc,
        mut create: impl FnMut(Size<i32, Buffer>) -> Result<VulkanTexture, NativeError>,
    ) -> Result<(), NativeError> {

        let epoch_reference = self
            .textures
            .first()
            .or_else(|| self.output_pool.first())
            .or_else(|| {
                self.spare_chains
                    .iter()
                    .find_map(|(_, _, chain)| chain.first())
            });
        let epoch_changed = self.context.as_ref() != Some(&id)
            || epoch_reference
                .is_some_and(|t| t.color.description != color || t.format() != Some(format))
            || (self.downsample != downsample && !self.textures.is_empty());
        if epoch_changed {
            self.textures.clear();
            self.output_pool.clear();
            self.spare_chains.clear();
            self.context = Some(id);
        } else if self.textures.first().is_some_and(|t| t.size() != size) {
            let old_size = self.textures[0].size();
            let old = std::mem::take(&mut self.textures);
            if self.spare_chains.len() >= MAX_SPARE_CHAINS {
                self.spare_chains.remove(0);
            }
            self.spare_chains.push((old_size, self.downsample, old));
        }
        self.downsample = downsample;
        if self.textures.is_empty() {
            if let Some(index) =
                self.spare_chains
                    .iter()
                    .position(|(spare_size, spare_downsample, _)| {
                        *spare_size == size && *spare_downsample == downsample
                    })
            {
                let (_, _, chain) = self.spare_chains.swap_remove(index);
                self.textures = chain;
            }
        }
        let mut level_size = size;
        for i in 0..=passes {
            if i == self.textures.len() {
                self.textures.push(create(level_size)?);
            }
            if downsample {
                level_size.w = (level_size.w / 2).max(1);
                level_size.h = (level_size.h / 2).max(1);
            }
        }
        self.textures.truncate(passes + 1);

        if Arc::strong_count(&self.textures[0].inner) != 1 {
            let replacement = match self
                .output_pool
                .iter()
                .position(|t| Arc::strong_count(&t.inner) == 1 && t.size() == size)
            {
                Some(index) => self.output_pool.remove(index),
                None => create(size)?,
            };
            let previous = std::mem::replace(&mut self.textures[0], replacement);
            self.retain_output(previous);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn retained_output_allocations(&self) -> Vec<u64> {
        self.output_pool
            .iter()
            .map(|t| t.inner.allocation_size)
            .collect()
    }

    pub fn render(
        &mut self,
        renderer: &mut NativeRenderer,
        source: &VulkanTexture,
        options: BlurOptions,
    ) -> Result<(VulkanTexture, SyncPoint), NativeError> {
        let _latency =
            crate::utils::latency::Span::new(crate::utils::latency::Operation::NativeBlur);
        let job = self.prepare_in_frame(renderer, source, options)?;
        let mut output = job.textures[0].clone();
        let size = output.size();
        let mut target = renderer.bind(&mut output)?;
        let mut frame = renderer.render(
            &mut target,
            size.to_logical(1, Transform::Normal).to_physical(1),
            Transform::Normal,
        )?;
        let last = job.render_intermediates(&mut frame)?;
        frame.clear(
            Color32F::TRANSPARENT,
            &[Rectangle::from_size(frame.output_size())],
        )?;
        let noise_intensity = if options.noise.is_finite() {
            options.noise.clamp(0.0, 1.0)
        } else {
            0.0
        };
        frame.draw_blur(
            last,
            [
                0.5 * job.offset / last.width() as f32,
                0.5 * job.offset / last.height() as f32,
            ],
            true,
            [
                noise_intensity,
                if options.noise_mono { 1.0 } else { 0.0 },
                0.0,
                0.0,
            ],
        )?;
        let done = frame.finish()?;
        Ok((job.textures[0].clone(), done))
    }

    fn prepare(
        &mut self,
        renderer: &mut NativeRenderer,
        source: &VulkanTexture,
        options: BlurOptions,
    ) -> Result<(), NativeError> {
        if !options.offset.is_finite()
            || options.offset < 0.
            || options.offset > f64::from(f32::MAX)
        {
            return Err(NativeError::Other("invalid blur sample offset".into()));
        }
        let context = renderer
            .vulkan()
            .ctx
            .as_ref()
            .ok_or_else(|| NativeError::Other("missing Vulkan context".into()))?;
        if !Arc::ptr_eq(context, &source.inner.ctx) {
            return Err(NativeError::Other(
                "blur source belongs to another Vulkan device".into(),
            ));
        }
        renderer.retire_completed()?;
        let id = renderer.context_id();
        let passes = usize::from(options.passes.clamp(1, 31));
        self.prepare_textures(
            id,
            source.size(),
            passes,
            options.downsample,
            renderer.scene_color_description(),
            renderer.scene_buffer_format(Fourcc::Abgr8888),
            |size| renderer.create_buffer(Fourcc::Abgr8888, size),
        )
    }

    pub fn prepare_in_frame(
        &mut self,
        renderer: &mut NativeRenderer,
        source: &VulkanTexture,
        options: BlurOptions,
    ) -> Result<PreparedBlur, NativeError> {
        self.prepare(renderer, source, options)?;
        let noise_intensity = if options.noise.is_finite() {
            options.noise.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Ok(PreparedBlur {
            source: source.clone(),
            textures: self.textures.clone(),
            offset: options.offset as f32,
            downsample: options.downsample,
            noise: [
                noise_intensity,
                if options.noise_mono { 1.0 } else { 0.0 },
                0.0,
                0.0,
            ],
        })
    }

    pub fn prepare_in_native_frame(
        &mut self,
        frame: &NativeFrame<'_>,
        source: &VulkanTexture,
        options: BlurOptions,
    ) -> Result<PreparedBlur, NativeError> {
        if !options.offset.is_finite()
            || options.offset < 0.
            || options.offset > f64::from(f32::MAX)
        {
            return Err(NativeError::Other("invalid blur sample offset".into()));
        }
        if !Arc::ptr_eq(&frame.context(), &source.inner.ctx) {
            return Err(NativeError::Other(
                "blur source belongs to another Vulkan device".into(),
            ));
        }
        let id = frame.context_id();
        let passes = usize::from(options.passes.clamp(1, 31));
        self.prepare_textures(
            id,
            source.size(),
            passes,
            options.downsample,
            frame.scene_color_description(),
            frame.scene_buffer_format(),
            |size| frame.create_buffer(Fourcc::Abgr8888, size),
        )?;
        let noise_intensity = if options.noise.is_finite() {
            options.noise.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Ok(PreparedBlur {
            source: source.clone(),
            textures: self.textures.clone(),
            offset: options.offset as f32,
            downsample: options.downsample,
            noise: [
                noise_intensity,
                if options.noise_mono { 1.0 } else { 0.0 },
                0.0,
                0.0,
            ],
        })
    }
}

pub struct PreparedBlur {
    source: VulkanTexture,
    textures: Vec<VulkanTexture>,
    offset: f32,
    downsample: bool,
    noise: [f32; 4],
}

impl PreparedBlur {
    fn render_intermediates<'a>(
        &'a self,
        frame: &mut NativeFrame<'_>,
    ) -> Result<&'a VulkanTexture, NativeError> {
        let passes = self.textures.len() - 1;
        for i in 1..=passes {
            let input = if i == 1 {
                &self.source
            } else {
                &self.textures[i - 1]
            };
            frame.blur_pass(input, &self.textures[i], self.offset, false)?;
        }
        for i in (1..passes).rev() {
            frame.blur_pass(&self.textures[i + 1], &self.textures[i], self.offset, true)?;
        }
        Ok(&self.textures[1])
    }

    pub fn render(self, frame: &mut NativeFrame<'_>) -> Result<VulkanTexture, NativeError> {
        let last = self.render_intermediates(frame)?;
        frame.blur_pass_noise(last, &self.textures[0], self.offset, true, self.noise)?;
        Ok(self.textures[0].clone())
    }

    pub fn render_region(
        self,
        frame: &mut NativeFrame<'_>,
        visible: Rectangle<i32, Buffer>,
    ) -> Result<VulkanTexture, NativeError> {

        if visible == Rectangle::from_size(self.source.size()) {
            return self.render(frame);
        }
        let passes = self.textures.len() - 1;
        let regions = pass_regions(
            self.source.size(),
            BlurOptions {
                passes: passes as u8,
                offset: f64::from(self.offset),
                downsample: self.downsample,
                noise: 0.0,
                noise_mono: true,
            },
            visible,
        );
        for (step, region) in regions.into_iter().enumerate() {
            if region.is_empty() {
                continue;
            }
            let up = step >= passes;
            let target = if up { 2 * passes - 1 - step } else { step + 1 };
            let source = if step == 0 {
                &self.source
            } else if up {
                &self.textures[target + 1]
            } else {
                &self.textures[target - 1]
            };
            let pass_noise = if target == 0 { self.noise } else { [0.0; 4] };
            frame.blur_pass_region_noise(
                source,
                &self.textures[target],
                self.offset,
                up,
                region,
                pass_noise,
            )?;
        }
        Ok(self.textures[0].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_pool_bounds_driver_padded_allocations_and_oversized_outputs() {
        let mib = 1024 * 1024;

        let padded = MAX_RETAINED_OUTPUT_BYTES * 3 / 8;
        assert_eq!(
            output_pool_evictions([padded, padded].into_iter(), padded),
            Some(1)
        );
        assert_eq!(
            output_pool_evictions([8 * mib; MAX_RETAINED_OUTPUTS].into_iter(), 8 * mib),
            Some(1)
        );
        assert_eq!(
            output_pool_evictions([1].into_iter(), MAX_RETAINED_OUTPUT_BYTES),
            Some(1)
        );
        assert_eq!(
            output_pool_evictions([1].into_iter(), MAX_RETAINED_OUTPUT_BYTES + 1),
            None
        );

        assert_eq!(
            output_pool_evictions([u64::MAX, u64::MAX].into_iter(), 1),
            Some(2)
        );

        let mut retained = Vec::<u64>::new();
        for incoming in [1, 24 * mib, 24 * mib, 24 * mib, 65 * mib, 1]
            .into_iter()
            .chain(std::iter::repeat_n(1, 12))
        {
            let Some(evictions) = output_pool_evictions(retained.iter().copied(), incoming) else {
                assert!(incoming > MAX_RETAINED_OUTPUT_BYTES);
                continue;
            };
            if evictions > 0 {

                let fewer = &retained[evictions - 1..];
                assert!(
                    fewer.len() + 1 > MAX_RETAINED_OUTPUTS
                        || fewer.iter().sum::<u64>() + incoming > MAX_RETAINED_OUTPUT_BYTES
                );
            }
            drop(retained.drain(..evictions));
            retained.push(incoming);
            assert!(retained.len() <= MAX_RETAINED_OUTPUTS);
            assert!(retained.iter().sum::<u64>() <= MAX_RETAINED_OUTPUT_BYTES);
        }
        assert_eq!(retained, [1; MAX_RETAINED_OUTPUTS]);
    }

    #[test]
    fn regional_blur_passes_cover_all_bilinear_taps() {
        for size in [(1, 1), (1, 97), (101, 1), (127, 93), (128, 96)] {
            for passes in [1, 3, 31] {
                for offset in [0., 1.25, 8.] {
                    let size: Size<i32, Buffer> = size.into();
                    let options = BlurOptions {
                        passes,
                        offset,
                        downsample: true,
                        ..Default::default()
                    };
                    let visible = Rectangle::new((size.w / 3, size.h / 3).into(), (3, 7).into());
                    let regions = pass_regions(size, options, visible);
                    let mut sizes = vec![size];
                    for _ in 0..passes {
                        let previous = *sizes.last().unwrap();
                        sizes.push(Size::from((
                            (previous.w / 2).max(1),
                            (previous.h / 2).max(1),
                        )));
                    }
                    let passes = usize::from(passes);
                    for step in 1..regions.len() {
                        let up = step >= passes;
                        let target = if up { 2 * passes - 1 - step } else { step + 1 };
                        let source = if up { target + 1 } else { target - 1 };
                        let r = regions[step];
                        let dependency = regions[step - 1];
                        for (lo, len, input, output, dep_lo, dep_len) in [
                            (
                                r.loc.x,
                                r.size.w,
                                sizes[source].w,
                                sizes[target].w,
                                dependency.loc.x,
                                dependency.size.w,
                            ),
                            (
                                r.loc.y,
                                r.size.h,
                                sizes[source].h,
                                sizes[target].h,
                                dependency.loc.y,
                                dependency.size.h,
                            ),
                        ] {
                            for pixel in lo..lo + len {
                                for sign in [-1., 0., 1.] {
                                    let uv = (pixel as f32 + 0.5) / output as f32;
                                    let tap = if up {
                                        offset as f32 / input as f32
                                    } else {
                                        0.5 * offset as f32 / output as f32
                                    };
                                    let sample = (uv + sign * tap) * input as f32 - 0.5;
                                    for neighbour in
                                        [sample.floor() as i32, sample.floor() as i32 + 1]
                                    {
                                        let neighbour = neighbour.clamp(0, input - 1);
                                        assert!((dep_lo..dep_lo + dep_len).contains(&neighbour),
                                            "missing tap: size={size:?} passes={passes} offset={offset} step={step}");
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn regional_blur_empty_and_full_plans_and_menu_bar_work() {
        let size: Size<i32, Buffer> = (1920, 1080).into();
        let options = BlurOptions {
            passes: 3,
            offset: 2.,
            downsample: true,
            ..Default::default()
        };
        let empty = pass_regions(size, options, Rectangle::default());
        assert!(empty.iter().all(Rectangle::is_empty));
        let full = pass_regions(size, options, Rectangle::from_size(size));
        let bar = pass_regions(size, options, Rectangle::from_size((1920, 24).into()));
        let area = |regions: &[Rectangle<i32, Buffer>]| {
            regions
                .iter()
                .map(|r| r.size.w as usize * r.size.h as usize)
                .sum::<usize>()
        };
        assert_eq!(area(&full), 3_402_000);
        eprintln!(
            "WORK: 1080p/24px bar/3 passes/offset2 blur fragment area {} -> {}",
            area(&full),
            area(&bar)
        );
        assert!(
            area(&bar) * 8 < area(&full),
            "bar={} full={}",
            area(&bar),
            area(&full)
        );
    }
}
