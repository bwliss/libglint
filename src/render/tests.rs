// SPDX-License-Identifier: Apache-2.0

    use super::*;
use super::gpu::{mip_chain, mip_level_count, premultiply_rgba, rasterize_mark};

    #[test]
    fn image_variants_keep_detail_and_account_for_crop_and_scale() {
        use super::gpu::image_variant_bucket;
        assert_eq!(image_variant_bucket(20.0, 20.0, 1.0, None), 64);
        assert_eq!(image_variant_bucket(20.0, 20.0, 2.0, None), 128);
        assert_eq!(image_variant_bucket(20.0, 20.0, 1.0, Some([0.25, 0.0, 0.75, 1.0])), 128);
        assert_eq!(image_variant_bucket(21.0, 20.0, 1.0, None), 64);
    }

    #[test]
    fn text_shader_with_fade_validates() {
        let module = wgpu::naga::front::wgsl::parse_str(super::shaders::TEXT_WGSL).unwrap();
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        ).validate(&module).unwrap();
    }

    #[test]
    fn glow_text_shader_validates() {
        let module = wgpu::naga::front::wgsl::parse_str(super::shaders::GLOW_TEXT_WGSL).unwrap();
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        ).validate(&module).unwrap();
    }

    #[test]
    fn embedded_mark_rasterizes_with_transparency_and_cutouts() {
        let pixels = rasterize_mark(128).unwrap();
        assert_eq!(pixels.len(), 128 * 128 * 4);
        let opaque = pixels.chunks_exact(4).filter(|p| p[3] > 200).count();
        let clear = pixels.chunks_exact(4).filter(|p| p[3] == 0).count();
        assert!(opaque > 500, "mark has almost no opaque coverage: {opaque}");
        assert!(clear > 1000, "mark background is not transparent: {clear}");
        let mut colors = std::collections::HashSet::new();
        for p in pixels.chunks_exact(4) {
            if p[3] > 250 {
                colors.insert([p[0], p[1], p[2]]);
            }
        }
        assert!(
            colors.len() > 20,
            "original gradient collapsed to {} colours",
            colors.len()
        );
    }

    #[test]
    fn mip_chain_halves_to_one_by_one_with_wgpu_level_extents() {
        // Power-of-two mark raster: 128 -> 1 in 8 levels.
        let pixels = rasterize_mark(128).unwrap();
        let chain = mip_chain(&pixels, 128, 128);
        assert_eq!(chain.len(), 8);
        assert_eq!(chain.len() as u32, mip_level_count(128, 128));
        for (level, mip) in chain.iter().enumerate() {
            let expect = (128 >> level).max(1);
            assert_eq!((mip.width, mip.height), (expect, expect), "level {level}");
            assert_eq!(mip.pixels.len(), (expect * expect * 4) as usize);
        }
        // Compact glyph raster size: 440x520 follows max(1, base >> level).
        assert_eq!(mip_level_count(COMPACT_TEX_W, COMPACT_TEX_H), 10);
        let odd = vec![255u8; (440 * 520 * 4) as usize];
        let chain = mip_chain(&odd, COMPACT_TEX_W, COMPACT_TEX_H);
        assert_eq!(chain.len(), 10);
        for (level, mip) in chain.iter().enumerate() {
            assert_eq!(mip.width, (COMPACT_TEX_W >> level).max(1), "level {level} w");
            assert_eq!(mip.height, (COMPACT_TEX_H >> level).max(1), "level {level} h");
            assert!(mip.pixels.iter().all(|&v| v == 255), "solid fill stays solid");
        }
    }

    #[test]
    fn mip_chain_preserves_premultiplied_coverage() {
        // Alpha mass (coverage) is conserved by box filtering: each level
        // holds ~1/4^(level) of the previous level's mass, and the tiny
        // levels sampled at bar size carry smooth partial coverage
        // instead of the binary aliasing of the base level.
        let pixels = rasterize_mark(128).unwrap();
        let alpha_mass = |data: &[u8]| -> u64 {
            data.chunks_exact(4).map(|p| p[3] as u64).sum()
        };
        let chain = mip_chain(&pixels, 128, 128);
        let base = alpha_mass(&chain[0].pixels) as f64;
        assert!(base > 0.0);
        for (level, mip) in chain.iter().enumerate() {
            let mass = alpha_mass(&mip.pixels) as f64;
            let expected = base / (4.0f64.powi(level as i32));
            let tolerance = (chain[0].pixels.len() as f64 * 0.02).max(expected * 0.05);
            assert!(
                (mass - expected).abs() <= tolerance,
                "level {level} mass {mass} vs expected {expected}"
            );
            // Premultiplied invariant survives averaging.
            for p in mip.pixels.chunks_exact(4) {
                let a = p[3] as u16 + 1;
                assert!(
                    (p[0] as u16) <= a && (p[1] as u16) <= a && (p[2] as u16) <= a,
                    "level {level} broke premultiplication: {p:?}"
                );
            }
        }
        // At the 16x16 level the stroke edges are graded, not binary:
        // a good share of texels sit strictly between 0 and 255 alpha.
        let tiny = &chain[3];
        assert_eq!((tiny.width, tiny.height), (16, 16));
        let graded = tiny
            .pixels
            .chunks_exact(4)
            .filter(|p| p[3] > 0 && p[3] < 255)
            .count();
        assert!(graded >= 8, "expected graded edge coverage, got {graded}");
        // The 1x1 level is the mark's average coverage.
        let last = &chain[7];
        assert_eq!((last.width, last.height), (1, 1));
        assert!(last.pixels[3] > 0 && last.pixels[3] < 255);
    }

    #[test]
    fn hardware_rank_rejects_cpu_and_software_names() {
        let mut info = wgpu::AdapterInfo {
            name: "NVIDIA GeForce GTX 1650 Ti".into(),
            vendor: 0,
            device: 0,
            device_type: wgpu::DeviceType::DiscreteGpu,
            driver: "NVIDIA".into(),
            driver_info: "550".into(),
            backend: wgpu::Backend::Vulkan,
        };
        assert_eq!(hardware_rank(&info), Some(0));

        info.device_type = wgpu::DeviceType::IntegratedGpu;
        info.name = "Intel(R) UHD Graphics".into();
        assert_eq!(hardware_rank(&info), Some(1));

        info.device_type = wgpu::DeviceType::Cpu;
        info.name = "llvmpipe (LLVM 20.1.8, 256 bits)".into();
        assert_eq!(hardware_rank(&info), None);

        info.device_type = wgpu::DeviceType::Other;
        info.name = "SwiftShader Device".into();
        assert_eq!(hardware_rank(&info), None);

        info.device_type = wgpu::DeviceType::DiscreteGpu;
        info.backend = wgpu::Backend::Gl;
        info.name = "NVIDIA GeForce GTX 1650 Ti".into();
        assert_eq!(hardware_rank(&info), None);
    }

    #[test]
    fn atlas_allocator_wraps_rows_and_reports_full() {
        let mut alloc = AtlasAlloc::new(ATLAS_SIZE);
        let (x, y) = alloc.alloc(ATLAS_SIZE - 1, 10).unwrap();
        assert_eq!((x, y), (0, 0));
        let (x, y) = alloc.alloc(10, 10).unwrap();
        assert_eq!((x, y), (0, 11));
        assert!(alloc.alloc(ATLAS_SIZE, 1).is_none());
    }

    #[test]
    fn image_atlas_allocator_fits_15x15_128px_icons_and_rejects_overflow() {
        let mut alloc = AtlasAlloc::new(IMAGE_ATLAS_SIZE);
        for index in 0..225 {
            let (x, y) = alloc.alloc(128, 128).expect("225 128px icons fit");
            let col = (index % 15) as u32;
            let row = (index / 15) as u32;
            assert_eq!((x, y), (col * 129, row * 129));
            assert!(x + 128 <= IMAGE_ATLAS_SIZE && y + 128 <= IMAGE_ATLAS_SIZE);
        }
        assert!(alloc.alloc(128, 128).is_none());

        // A single oversized asset cannot fit at all.
        let mut too_big = AtlasAlloc::new(IMAGE_ATLAS_SIZE);
        assert!(too_big.alloc(IMAGE_ATLAS_SIZE, 8).is_none());

        // Small icons pack many per row with one-pixel padding.
        let mut small = AtlasAlloc::new(IMAGE_ATLAS_SIZE);
        assert_eq!(small.alloc(32, 32), Some((0, 0)));
        assert_eq!(small.alloc(32, 32), Some((33, 0)));
    }

    #[test]
    fn backdrop_draw_rect_scales_placement_and_defaults_to_full_target() {
        // No placement: the frozen frame covers the whole physical target.
        assert_eq!(
            backdrop_draw_rect(3840, 2160, 2.0, None),
            ([0.0, 0.0, 3840.0, 2160.0], 0.0)
        );
        // A logical placement is multiplied by the output scale, and the
        // radius follows (clamped to half the shorter side).
        assert_eq!(
            backdrop_draw_rect(3840, 2160, 2.0, Some(([240.0, 120.0, 800.0, 400.0], 16.0))),
            ([480.0, 240.0, 1600.0, 800.0], 32.0)
        );
        assert_eq!(
            backdrop_draw_rect(3840, 2160, 1.0, Some(([0.0, 0.0, 100.0, 40.0], 99.0))),
            ([0.0, 0.0, 100.0, 40.0], 20.0)
        );
        // Degenerate placements fall back to the full target.
        assert_eq!(
            backdrop_draw_rect(1920, 1080, 1.0, Some(([0.0, 0.0, 0.0, 10.0], 4.0))),
            ([0.0, 0.0, 1920.0, 1080.0], 0.0)
        );
    }

    fn test_icon_asset() -> Arc<IconAsset> {
        Arc::new(IconAsset {
            width: 8,
            height: 8,
            pixels: vec![255u8; 8 * 8 * 4].into(),
            key: IconKey {
                path: std::path::PathBuf::from("/fixture/icon.svg"),
                size: 8,
                mtime_ns: 1,
                hash: 2,
            },
        })
    }

    #[test]
    fn scene_image_builder_validates_and_clamps_alpha() {
        let asset = test_icon_asset();
        let mut scene = Scene::new(hex(0x000000, 0.0));
        scene.image(4.0, 5.0, 12.0, 12.0, Arc::clone(&asset), 0.5);
        scene.image(0.0, 0.0, 0.0, 12.0, Arc::clone(&asset), 1.0);
        scene.image(0.0, 0.0, 12.0, 0.0, Arc::clone(&asset), 1.0);
        scene.image(0.0, 0.0, 12.0, 12.0, Arc::clone(&asset), 0.0);
        scene.image(f32::NAN, 0.0, 12.0, 12.0, Arc::clone(&asset), 1.0);
        scene.image(0.0, 0.0, 12.0, 12.0, Arc::clone(&asset), 4.0);
        assert_eq!(scene.images.len(), 2);
        assert_eq!((scene.images[0].x, scene.images[0].y), (4.0, 5.0));
        assert_eq!((scene.images[0].w, scene.images[0].h), (12.0, 12.0));
        assert!(Arc::ptr_eq(&scene.images[0].asset, &asset));
        assert!((scene.images[0].alpha - 0.5).abs() < 1e-6);
        assert!((scene.images[1].alpha - 1.0).abs() < 1e-6);
    }

    #[test]
    fn shape_cache_reuses_and_bounds_entries() {
        let mut cache = TextShapeCache::default();
        let params = ShapeParams {
            size_bits: 16.0_f32.to_bits(),
            scale_bits: 1.0_f32.to_bits(),
            weight: 400,
            family: FontFamily::Sans,
            anchor: TextAnchor::Start,
            wrap_width_bits: None,
            tabular: false,
            tracking_bits: None,
        };
        let runs: Arc<[ShapedRun]> = Arc::from(vec![ShapedRun {
            line_w: 42.0,
            line_y: 3.0,
            glyphs: Vec::new(),
        }]);
        assert!(cache.get("hello", &params).is_none());
        cache.insert("hello".into(), params, Arc::clone(&runs));

        let hit = cache.get("hello", &params).unwrap();
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].line_w, 42.0);
        assert_eq!(hit[0].line_y, 3.0);

        let mut other = params;
        other.weight = 500;
        assert!(cache.get("hello", &other).is_none());
        assert!(cache.get("hell", &params).is_none());

        let empty: Arc<[ShapedRun]> = Arc::from(Vec::new());
        for index in 0..(SHAPED_CACHE_MAX_ENTRIES - 1) {
            cache.insert(format!("t{index}"), params, Arc::clone(&empty));
        }
        assert_eq!(cache.entries, SHAPED_CACHE_MAX_ENTRIES);
        assert!(cache.get("hello", &params).is_some());

        cache.insert("overflow".into(), params, empty);
        assert_eq!(cache.entries, 1);
        assert!(cache.get("hello", &params).is_none());
        assert!(cache.get("overflow", &params).is_some());
    }

    #[test]
    fn configured_system_font_is_used_for_shaping() {
        let mut fonts = Fonts::new();
        if !fonts.system.db().faces().any(|face| face.families.iter().any(|(name, _)| name == "Allo Variable")) { return; }
        for weight in [400, 500, 600, 700] {
            let runs = shape_text(&mut fonts, "Hello 12:34", 16.0, weight, FontFamily::Sans,
                Family::Name("Allo Variable"), 1.0, None, false, None);
            let glyphs: Vec<_> = runs.iter().flat_map(|run| &run.glyphs).collect();
            assert!(!glyphs.is_empty());
            assert!(glyphs.iter().all(|glyph| fonts.system.db().face(glyph.font_id)
                .is_some_and(|face| face.families.iter().any(|(name, _)| name == "Allo Variable"))),
                "configured family fell back at {weight}");
        }
    }

    #[test]
    fn variable_flex_family_keeps_requested_weights() {
        let mut fonts = Fonts::new();
        for weight in [400, 550, 625, 700] {
            let runs = shape_text(&mut fonts, "Hello", 16.0, weight, FontFamily::Sans,
                Family::Name("Google Sans Flex"), 1.0, None, false, None);
            assert!(runs.iter().flat_map(|run| &run.glyphs).all(|glyph|
                fonts.system.db().face(glyph.font_id).is_some_and(|face|
                    face.families.iter().any(|(name, _)| name == "Google Sans Flex"))),
                "Flex family fell back at {weight}");
        }
    }

    #[test]
    fn shape_text_produces_glyphs_and_wraps() {
        let mut fonts = Fonts::new();
        assert!(fonts.has_sans, "bundled Google Sans Flex did not load");
        assert!(fonts.has_display, "bundled Fredoka did not load");
        assert!(fonts.has_ui, "bundled Figtree did not load");
        assert!(fonts.has_mono, "bundled Google Sans Code did not load");
        for (role, name) in [
            (FontFamily::Display, "Fredoka"),
            (FontFamily::Sans, "Figtree"),
            (FontFamily::Mono, "Google Sans Code"),
            (FontFamily::Sans, "Google Sans Flex"),
        ] {
            let runs = shape_text(
                &mut fonts,
                "Hello 12:34",
                16.0,
                500,
                role,
                Family::Name(name),
                1.0,
                None,
                false,
                None,
            );
            assert_eq!(runs.len(), 1);
            let glyph_count: usize = runs.iter().map(|run| run.glyphs.len()).sum();
            assert!(glyph_count >= 9, "{name} shaped only {glyph_count} glyphs");
            assert!(runs[0].line_w > 0.0);
        }

        let wrapped = shape_text(
            &mut fonts,
            "one two three four",
            16.0,
            400,
            FontFamily::Sans,
            Family::Name("Figtree"),
            1.0,
            Some(48.0),
            false,
            None,
        );
        assert!(
            wrapped.len() >= 2,
            "narrow width should wrap onto multiple lines"
        );
    }

    #[test]
    fn emoji_shaping_resolves_to_a_color_glyph() {
        let mut fonts = Fonts::new();
        let runs = shape_text(
            &mut fonts,
            "A\u{1F600}B",
            16.0,
            400,
            FontFamily::Sans,
            Family::Name("Google Sans Flex"),
            1.0,
            None,
            false,
            None,
        );
        let glyphs: Vec<_> = runs.iter().flat_map(|run| &run.glyphs).collect();
        assert!(glyphs.len() >= 3, "emoji text shaped only {} glyphs", glyphs.len());
        // The emoji cluster starts at byte 1 (after ASCII 'A').
        let emoji = glyphs
            .iter()
            .find(|glyph| glyph.start == 1)
            .expect("emoji glyph");
        let families: Vec<String> = fonts
            .system
            .db()
            .face(emoji.font_id)
            .map(|face| face.families.iter().map(|(name, _)| name.clone()).collect())
            .unwrap_or_default();
        let expected_emoji = system_emoji_fontconfig()
            .preferred_families
            .into_iter()
            .next();
        if let Some(expected) = expected_emoji {
            let expected_loaded = fonts.system.db().faces().any(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(&expected))
            });
            if expected_loaded {
                assert!(
                    families.iter().any(|name| name.eq_ignore_ascii_case(&expected)),
                    "emoji resolved to {families:?}, expected fontconfig emoji family {expected:?}"
                );
            }
        }
        let cfg = system_emoji_fontconfig();
        for rejected in &cfg.rejected_families {
            assert!(
                !families
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(rejected)),
                "emoji resolved to rejected family {families:?} (fontconfig rejected {rejected})"
            );
        }
        let key = emoji.physical((0.0, 0.0), 1.0).cache_key;
        let Some(image) = fonts.swash.get_image(&mut fonts.system, key) else {
            panic!("emoji glyph image missing");
        };
        assert_eq!(
            image.content,
            SwashContent::Color,
            "emoji glyph from {families:?} is not a colour bitmap"
        );
        // Inspect premultiplication: count texels where a channel
        // exceeds alpha (impossible in premultiplied data), split by
        // alpha=0 (padding/garbage) vs partial alpha (real edges).
        let mut colored = 0usize;
        let mut over_opaque = 0usize;
        let mut over_partial = 0usize;
        let mut over_clear = 0usize;
        for px in image.data.chunks_exact(4) {
            let [r, g, b, a] = [px[0], px[1], px[2], px[3]];
            if u16::from(r) > u16::from(a) + 1
                || u16::from(g) > u16::from(a) + 1
                || u16::from(b) > u16::from(a) + 1
            {
                if a == 0 {
                    over_clear += 1;
                } else if a < 250 {
                    over_partial += 1;
                } else {
                    over_opaque += 1;
                }
            }
            if a > 200 && (r > 10 || g > 10 || b > 10) {
                colored += 1;
            }
        }
        assert!(colored > 20, "emoji bitmap has almost no colour: {colored}px");
        // Swash hands us straight alpha (partial-coverage texels
        // exceed alpha); the upload path premultiplies, after which
        // no channel may exceed alpha by more than rounding.
        assert!(
            over_partial > 0 || over_opaque > 0,
            "expected straight-alpha swash data (over_clear={over_clear})"
        );
        let mut converted = image.data.clone();
        premultiply_rgba(&mut converted);
        for px in converted.chunks_exact(4) {
            let [r, g, b, a] = [px[0], px[1], px[2], px[3]];
            assert!(
                u16::from(r) <= u16::from(a) + 1
                    && u16::from(g) <= u16::from(a) + 1
                    && u16::from(b) <= u16::from(a) + 1,
                "premultiplied texel exceeds alpha: {px:?}"
            );
        }
    }

    #[test]
    fn emoji_fontconfig_substitution_and_reject_are_respected() {
        let cfg = resolve_emoji_fontconfig_with(
            |pattern| match pattern {
                "emoji" | "Noto Color Emoji" | "Noto Sans Emoji" => Some(FontconfigMatch {
                    family: "Apple Color Emoji".to_owned(),
                    file: Some("/fonts/AppleColorEmoji-Linux.ttf".to_owned()),
                }),
                other => Some(FontconfigMatch {
                    family: other.to_owned(),
                    file: None,
                }),
            },
            |family| !family.eq_ignore_ascii_case("Noto Color Emoji"),
        );

        assert_eq!(cfg.preferred_families, vec!["Apple Color Emoji".to_owned()]);
        assert!(cfg.rejected_families.contains("noto color emoji"));
        assert_eq!(
            cfg.family_aliases.get("noto sans emoji").map(String::as_str),
            Some("Apple Color Emoji")
        );
        assert_eq!(
            cfg.family_aliases.get("noto color emoji").map(String::as_str),
            Some("Apple Color Emoji")
        );
        assert_eq!(
            cfg.family_aliases.get("emoji").map(String::as_str),
            Some("Apple Color Emoji")
        );

        let fallback = build_emoji_fallback_names(&cfg);
        assert_eq!(fallback[0], "Noto Sans");
        assert_eq!(fallback[1], "Apple Color Emoji");
        assert!(
            !fallback.iter().any(|name| name.eq_ignore_ascii_case("Noto Color Emoji")),
            "rejected Noto Color Emoji leaked into fallback: {fallback:?}"
        );
    }

    #[test]
    fn emoji_fontconfig_ignores_non_emoji_fallback_for_unknown_alias() {
        let cfg = resolve_emoji_fontconfig_with(
            |pattern| match pattern {
                "emoji" => Some(FontconfigMatch {
                    family: "Noto Color Emoji".to_owned(),
                    file: Some("/usr/share/fonts/noto/NotoColorEmoji.ttf".to_owned()),
                }),
                "Noto Sans Emoji" => Some(FontconfigMatch {
                    family: "Google Sans Flex".to_owned(),
                    file: None,
                }),
                _ => None,
            },
            |family| family.eq_ignore_ascii_case("Noto Color Emoji"),
        );
        assert_eq!(cfg.preferred_families, vec!["Noto Color Emoji".to_owned()]);
        assert!(!cfg.family_aliases.contains_key("noto sans emoji"));
        assert!(!cfg.rejected_families.contains("noto color emoji"));
        let fallback = build_emoji_fallback_names(&cfg);
        assert_eq!(fallback[1], "Noto Color Emoji");
    }

    #[test]
    fn emoji_explicit_alias_shapes_with_substituted_family() {
        let mut fonts = Fonts::new();
        let cfg = system_emoji_fontconfig();
        let Some(target) = cfg.preferred_families.first().cloned() else {
            return;
        };
        fonts
            .emoji_aliases
            .insert("noto sans emoji".to_owned(), target.clone());
        let runs = shape_text(
            &mut fonts,
            "\u{1F600}",
            24.0,
            400,
            FontFamily::Sans,
            Family::Name("Noto Sans Emoji"),
            1.0,
            None,
            false,
            None,
        );
        let glyph = runs
            .iter()
            .flat_map(|run| &run.glyphs)
            .next()
            .expect("aliased emoji glyph");
        let families: Vec<String> = fonts
            .system
            .db()
            .face(glyph.font_id)
            .map(|face| face.families.iter().map(|(name, _)| name.clone()).collect())
            .unwrap_or_default();
        assert!(
            families.iter().any(|name| name.eq_ignore_ascii_case(&target)),
            "Noto Sans Emoji alias resolved to {families:?}, expected {target:?}"
        );
    }

    #[test]
    fn cover_crop_samples_the_centre_subrect_matching_box_aspect() {
        use crate::icons::IconAsset;
        let wide = Arc::new(
            IconAsset::from_premultiplied_rgba(200, 100, vec![0u8; 200 * 100 * 4])
                .expect("wide asset"),
        );
        let mut scene = Scene::default();
        scene.image_rounded(0.0, 0.0, 50.0, 50.0, 0.0, Arc::clone(&wide), 1.0);
        scene.cover_crop_last_image();
        // Square box, 2:1 asset: sample the centred half-width slice.
        assert_eq!(scene.images[0].crop, Some([0.25, 0.0, 0.75, 1.0]));

        let tall = Arc::new(
            IconAsset::from_premultiplied_rgba(100, 200, vec![0u8; 100 * 200 * 4])
                .expect("tall asset"),
        );
        let mut scene = Scene::default();
        scene.image_rounded(0.0, 0.0, 50.0, 50.0, 0.0, tall, 1.0);
        scene.cover_crop_last_image();
        assert_eq!(scene.images[0].crop, Some([0.0, 0.25, 1.0, 0.75]));
    }

    #[test]
    fn cover_crop_in_frame_samples_the_visible_slice_of_the_full_tile() {
        use crate::icons::IconAsset;
        let wide = Arc::new(
            IconAsset::from_premultiplied_rgba(200, 100, vec![0u8; 200 * 100 * 4])
                .expect("wide asset"),
        );
        // Full tile 100x50; only its right half (x 50..100) is visible.
        let mut scene = Scene::default();
        scene.image_rounded(50.0, 0.0, 50.0, 50.0, 0.0, Arc::clone(&wide), 1.0);
        scene.cover_crop_last_image_in(Rect::new(0.0, 0.0, 100.0, 50.0));
        // Frame cover window is the full 2:1 asset; visible right half.
        assert_eq!(scene.images[0].crop, Some([0.5, 0.0, 1.0, 1.0]));

        // Left sliver of a wide tile: frame 100x50, visible x -60..0 of a
        // tile at x=-60 (40px showing).
        let mut scene = Scene::default();
        scene.image_rounded(-60.0, 0.0, 40.0, 50.0, 0.0, wide, 1.0);
        scene.cover_crop_last_image_in(Rect::new(-60.0, 0.0, 100.0, 50.0));
        assert_eq!(scene.images[0].crop, Some([0.0, 0.0, 0.4, 1.0]));
    }

    #[test]
    fn edge_vignette_mask_scales_and_encodes() {
        let mask = RectMask::EdgeVignette(120.0);
        assert_eq!(mask.shader_values(100.0, 80.0, 2.0), [240.0, 0.0, -20.0]);
        let mut scene = Scene::new(hex(0x000000, 0.0));
        scene.round_rect(10.0, 20.0, 100.0, 80.0, 12.0, hex(0xffffff, 0.6));
        scene.rects[0].mask = mask;
        let mut scaled_scene = Scene::new(hex(0x000000, 0.0));
        scaled_scene.append_scaled_transformed(&scene, (0.0, 0.0), 0.5, (0.0, 0.0), 1.0);
        assert!(matches!(scaled_scene.rects[0].mask, RectMask::EdgeVignette(reach) if (reach - 60.0).abs() < 1e-6));
    }

    #[test]
    fn ring_arc_builder_encodes_mask_and_scales_stroke() {
        use std::f32::consts::FRAC_PI_2;
        let mask = RectMask::RingArc { start: -FRAC_PI_2, sweep: 1.5 };
        assert_eq!(mask.shader_values(100.0, 80.0, 2.0), [-FRAC_PI_2, 1.5, -30.0]);
        let mut scene = Scene::new(hex(0x000000, 0.0));
        scene.ring_arc(10.0, 20.0, 40.0, 40.0, 6.0, -FRAC_PI_2, 1.5, hex(0xffffff, 1.0));
        assert_eq!(scene.rects.len(), 1);
        let rect = &scene.rects[0];
        assert!(matches!(rect.mask, RectMask::RingArc { .. }));
        assert_eq!(rect.border, Some((6.0, hex(0xffffff, 1.0))));
        assert_eq!(rect.radii, [20.0; 4]);
        // Invalid geometry/angles/colour draw nothing.
        scene.ring_arc(0.0, 0.0, 0.0, 10.0, 2.0, 0.0, 1.0, hex(0xffffff, 1.0));
        scene.ring_arc(0.0, 0.0, 10.0, 10.0, 0.0, 0.0, 1.0, hex(0xffffff, 1.0));
        scene.ring_arc(0.0, 0.0, 10.0, 10.0, 2.0, 0.0, f32::NAN, hex(0xffffff, 1.0));
        scene.ring_arc(0.0, 0.0, 10.0, 10.0, 2.0, 0.0, 1.0, hex(0xffffff, 0.0));
        assert_eq!(scene.rects.len(), 1);
        // Scaled append scales the stroke width and keeps the angles.
        let mut scaled = Scene::new(hex(0x000000, 0.0));
        scaled.append_scaled_transformed(&scene, (0.0, 0.0), 0.5, (0.0, 0.0), 1.0);
        assert!(matches!(scaled.rects[0].border, Some((w, _)) if (w - 3.0).abs() < 1e-6));
        assert!(matches!(scaled.rects[0].mask, RectMask::RingArc { start, sweep } if (start + FRAC_PI_2).abs() < 1e-6 && (sweep - 1.5).abs() < 1e-6));
    }

    #[test]
    fn ring_arc_renders_antialiased_and_matches_track() {
        use std::f32::consts::{FRAC_PI_2, TAU};
        let mut renderer = match Renderer::new_embedded() {
            Ok(renderer) => renderer,
            Err(err) => {
                eprintln!("skip: renderer unavailable: {err}");
                return;
            }
        };
        let rect = Rect::new(8.3, 8.3, 48.7, 48.7);
        let thickness = 6.0;
        let mut arc_scene = Scene::new([0.0, 0.0, 0.0, 1.0]);
        arc_scene.ring_arc(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            thickness,
            -FRAC_PI_2,
            TAU,
            [1.0, 1.0, 1.0, 1.0],
        );
        let arc = renderer.render_to_image(&arc_scene, 64, 64).expect("render arc");
        let mut track_scene = Scene::new([0.0, 0.0, 0.0, 1.0]);
        track_scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            rect.w * 0.5,
            thickness,
            [0.0; 4],
            [1.0, 1.0, 1.0, 1.0],
        );
        let track = renderer
            .render_to_image(&track_scene, 64, 64)
            .expect("render track");
        let mut partial = 0usize;
        let mut max_diff = 0i32;
        for (a, b) in arc.rgba.chunks_exact(4).zip(track.rgba.chunks_exact(4)) {
            let av = i32::from(a[0]);
            let bv = i32::from(b[0]);
            max_diff = max_diff.max((av - bv).abs());
            if av > 20 && av < 235 {
                partial += 1;
            }
        }
        assert!(partial > 80, "expected antialiased arc edge pixels, got {partial}");
        assert!(max_diff <= 8, "arc must align with rounded-rect track; max diff {max_diff}");
    }

    #[test]
    fn scene_builders_clamp_radii_and_skip_invisible_shapes() {
        let mut scene = Scene::new(hex(0x000000, 0.0));
        scene.round_rect(0.0, 0.0, 20.0, 10.0, 99.0, hex(0xffffff, 1.0));
        scene.rect(0.0, 0.0, 0.0, 10.0, hex(0xffffff, 1.0));
        scene.round_rect(0.0, 0.0, 10.0, 10.0, 4.0, hex(0xffffff, 0.0));
        assert_eq!(scene.rects.len(), 1);
        assert_eq!(scene.rects[0].radii, [5.0; 4]);
    }

    #[test]
    fn soft_shadow_builder_validates_scales_and_mirrors() {
        let mut scene = Scene::new(hex(0x000000, 0.0));
        scene.soft_shadow_round_rect(10.0, 20.0, 100.0, 80.0, 12.0, 8.0, hex(0x000000, 0.24));
        // Invalid sigma/geometry/fill draws nothing; huge sigma clamps.
        scene.soft_shadow_round_rect(0.0, 0.0, 10.0, 10.0, 4.0, 0.0, hex(0x000000, 0.5));
        scene.soft_shadow_round_rect(0.0, 0.0, 10.0, 10.0, 4.0, f32::NAN, hex(0x000000, 0.5));
        scene.soft_shadow_round_rect(0.0, 0.0, 0.0, 10.0, 4.0, 4.0, hex(0x000000, 0.5));
        scene.soft_shadow_round_rect(0.0, 0.0, 10.0, 10.0, 4.0, 4.0, hex(0x000000, 0.0));
        scene.soft_shadow_round_rect(0.0, 0.0, 10.0, 10.0, 99.0, 9999.0, hex(0x000000, 0.5));
        assert_eq!(scene.rects.len(), 2);
        assert!(matches!(scene.rects[0].mask, RectMask::SoftShadow(s) if (s - 8.0).abs() < 1e-6));
        assert!(matches!(scene.rects[1].mask, RectMask::SoftShadow(s) if (s - 256.0).abs() < 1e-6));
        assert_eq!(scene.rects[1].radii, [5.0; 4]);
        // Shader encoding: scaled sigma in x, sentinel -10 in z.
        let [sx, sy, sz] = scene.rects[0].mask.shader_values(100.0, 80.0, 2.0);
        assert_eq!((sx, sy, sz), (16.0, 0.0, -10.0));
        // Scaled append scales sigma with geometry; plain append keeps it.
        let mut scaled = Scene::new(hex(0x000000, 0.0));
        scaled.append_scaled_transformed(&scene, (10.0, 20.0), 0.5, (0.0, 0.0), 1.0);
        assert!(matches!(scaled.rects[0].mask, RectMask::SoftShadow(s) if (s - 4.0).abs() < 1e-6));
        // Mirroring moves the rect (flipping the shadow offset with the
        // card) and keeps sigma.
        let mirrored = scene.clone().mirrored_y(200.0);
        assert!(matches!(mirrored.rects[0].mask, RectMask::SoftShadow(s) if (s - 8.0).abs() < 1e-6));
        assert_eq!(mirrored.rects[0].y, 200.0 - 20.0 - 80.0);
    }

    #[test]
    fn scene_append_transformed_translates_and_fades_every_item_kind() {
        let mut source = Scene::new(hex(0x000000, 0.0));
        source.round_rect(10.0, 20.0, 30.0, 40.0, 4.0, hex(0xffffff, 0.8));
        source.material_shape(
            11.0,
            21.0,
            22.0,
            22.0,
            MaterialShape::Slanted,
            hex(0xff0000, 0.9),
        );
        source.material_shape_bordered(
            12.0,
            22.0,
            18.0,
            18.0,
            MaterialShape::Heart,
            hex(0x00ff00, 0.5),
            2.0,
            hex(0x0000ff, 0.7),
        );
        source.mark(5.0, 6.0, 12.0, None, 0.5);
        source.compact_mark(7.0, 8.0, 9.0, [1, 2, 3], 0.4);
        source.text(
            1.0,
            2.0,
            "hi",
            12.0,
            400,
            hex(0xff0000, 0.6),
            FontFamily::Sans,
        );
        let icon = test_icon_asset();
        source.image(2.0, 3.0, 10.0, 10.0, Arc::clone(&icon), 0.8);
        let mut target = Scene::new(hex(0x000000, 0.0));
        target.append_transformed(&source, (3.0, 4.0), 0.5);
        assert_eq!(target.rects.len(), 1);
        assert_eq!((target.rects[0].x, target.rects[0].y), (13.0, 24.0));
        assert!((target.rects[0].fill[3] - 0.4).abs() < 1e-6);
        assert_eq!(target.shapes.len(), 2);
        assert_eq!((target.shapes[0].x, target.shapes[0].y), (14.0, 25.0));
        assert_eq!((target.shapes[0].w, target.shapes[0].h), (22.0, 22.0));
        assert!(matches!(
            target.shapes[0].source,
            ShapeSource::Shape(MaterialShape::Slanted)
        ));
        assert!((target.shapes[0].fill[3] - 0.45).abs() < 1e-6);
        assert_eq!((target.shapes[1].x, target.shapes[1].y), (15.0, 26.0));
        let (bw, bc) = target.shapes[1].border.unwrap();
        assert!((bw - 2.0).abs() < 1e-6);
        assert!((bc[3] - 0.35).abs() < 1e-6);
        assert!((target.shapes[1].fill[3] - 0.25).abs() < 1e-6);
        assert_eq!(target.images.len(), 1);
        assert_eq!((target.images[0].x, target.images[0].y), (5.0, 7.0));
        assert_eq!((target.images[0].w, target.images[0].h), (10.0, 10.0));
        assert!(Arc::ptr_eq(&target.images[0].asset, &icon));
        assert!((target.images[0].alpha - 0.4).abs() < 1e-6);
        assert_eq!((target.marks[0].x, target.marks[0].y), (8.0, 10.0));
        assert!((target.marks[0].alpha - 0.25).abs() < 1e-6);
        assert_eq!(
            (target.compact_marks[0].x, target.compact_marks[0].y),
            (10.0, 7.5)
        );
        assert_eq!(target.texts[0].text, "hi");
        assert_eq!((target.texts[0].x, target.texts[0].y), (4.0, 6.0));
        assert!((target.texts[0].color[3] - 0.3).abs() < 1e-6);
        target.append_transformed(&source, (0.0, 0.0), 0.0);
        assert_eq!(target.rects.len(), 1);
        assert_eq!(target.shapes.len(), 2);
        assert_eq!(target.images.len(), 1);
        assert_eq!(target.marks.len(), 1);
        assert_eq!(target.compact_marks.len(), 1);
        assert_eq!(target.texts.len(), 1);
    }

    #[test]
    fn scene_append_scaled_transformed_scales_geometry_text_and_alpha() {
        let mut source = Scene::new(hex(0x000000, 0.0));
        source.round_rect(10.0, 20.0, 30.0, 40.0, 4.0, hex(0xffffff, 0.8));
        source.text(
            12.0,
            24.0,
            "hi",
            12.0,
            400,
            hex(0xffffff, 0.6),
            FontFamily::Sans,
        );
        let mut target = Scene::new(hex(0x000000, 0.0));
        target.append_scaled_transformed(&source, (10.0, 20.0), 0.5, (2.0, 3.0), 0.5);
        let rect = &target.rects[0];
        assert_eq!((rect.x, rect.y), (12.0, 23.0));
        assert_eq!((rect.w, rect.h), (15.0, 20.0));
        assert_eq!(rect.radii[0], 2.0);
        assert!((rect.fill[3] - 0.4).abs() < 1e-6);
        let text = &target.texts[0];
        assert_eq!((text.x, text.y), (13.0, 25.0));
        assert_eq!(text.size, 6.0);
        assert!((text.color[3] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn scene_shape_builders_validate_and_source_morphs() {
        let mut scene = Scene::new(hex(0x000000, 0.0));
        scene.material_shape(
            1.0,
            2.0,
            30.0,
            30.0,
            MaterialShape::Circle,
            hex(0xff0000, 1.0),
        );
        scene.shape_morph(
            10.0,
            20.0,
            40.0,
            40.0,
            MaterialShape::Circle,
            MaterialShape::Square,
            0.5,
            hex(0x00ff00, 0.5),
        );
        // Invalid boxes, alpha, progress and non-finite values are dropped.
        scene.material_shape(
            0.0,
            0.0,
            0.0,
            10.0,
            MaterialShape::Circle,
            hex(0xffffff, 1.0),
        );
        scene.material_shape(
            0.0,
            0.0,
            10.0,
            10.0,
            MaterialShape::Circle,
            hex(0xffffff, 0.0),
        );
        scene.material_shape(
            f32::NAN,
            0.0,
            10.0,
            10.0,
            MaterialShape::Circle,
            hex(0xffffff, 1.0),
        );
        scene.shape_morph(
            0.0,
            0.0,
            10.0,
            10.0,
            MaterialShape::Circle,
            MaterialShape::Square,
            f32::NAN,
            hex(0xffffff, 1.0),
        );
        assert_eq!(scene.shapes.len(), 2);
        assert!(matches!(
            scene.shapes[1].source,
            ShapeSource::Morph {
                from: MaterialShape::Circle,
                to: MaterialShape::Square,
                progress,
            } if (progress - 0.5).abs() < 1e-6
        ));
        let mid = scene.shapes[1].source.geometry();
        let expected =
            shapes::Morph::new(MaterialShape::Circle, MaterialShape::Square).outline(0.5);
        assert_eq!(mid.cubics, expected.cubics);
        // Out-of-range progress is allowed for spring overshoot.
        let mut overshoot = Scene::new(hex(0x000000, 0.0));
        overshoot.shape_morph(
            0.0,
            0.0,
            20.0,
            20.0,
            MaterialShape::Circle,
            MaterialShape::Square,
            1.2,
            hex(0xffffff, 1.0),
        );
        assert_eq!(overshoot.shapes.len(), 1);
        let mut extras = Scene::new(hex(0x000000, 0.0));
        extras.material_shape_rotated(
            0.0,
            0.0,
            20.0,
            20.0,
            MaterialShape::Slanted,
            30.0,
            hex(0xffffff, 1.0),
        );
        extras.shape_morph_rotated(
            0.0,
            0.0,
            20.0,
            20.0,
            MaterialShape::Circle,
            MaterialShape::Heart,
            0.25,
            -15.0,
            hex(0xffffff, 1.0),
        );
        extras.shape_outline(
            0.0,
            0.0,
            20.0,
            20.0,
            Arc::new(MaterialShape::Oval.outline()),
            hex(0xffffff, 1.0),
        );
        assert_eq!(extras.shapes.len(), 3);
        assert_eq!(extras.shapes[0].rotation, 30.0);
        assert_eq!(extras.shapes[1].rotation, -15.0);
        assert!(matches!(extras.shapes[2].source, ShapeSource::Outline(_)));
        // Border on an invisible fill is retained; border width zero is dropped.
        let mut border_only = Scene::new(hex(0x000000, 0.0));
        border_only.material_shape_bordered(
            0.0,
            0.0,
            10.0,
            10.0,
            MaterialShape::Circle,
            hex(0xffffff, 0.0),
            1.0,
            hex(0x000000, 1.0),
        );
        border_only.material_shape_bordered(
            0.0,
            0.0,
            10.0,
            10.0,
            MaterialShape::Circle,
            hex(0xffffff, 1.0),
            0.0,
            hex(0x000000, 1.0),
        );
        assert_eq!(border_only.shapes.len(), 2);
        assert!(border_only.shapes[0].border.is_some());
        assert!(border_only.shapes[1].border.is_none());
    }

    #[test]
    fn shape_items_tessellate_to_pixels_and_linearize_colors() {
        let mut scene = Scene::new(hex(0x000000, 0.0));
        scene.material_shape(
            10.0,
            20.0,
            100.0,
            100.0,
            MaterialShape::Circle,
            [0.5, 0.5, 0.5, 0.5],
        );
        let srgb = build_shape_vertices(&scene.shapes, 2.0, false);
        assert!(srgb.len() >= 9, "expected triangles, got {}", srgb.len());
        assert_eq!(srgb.len() % 3, 0);
        assert!(srgb.iter().all(|v| (v.color[0] - 0.5).abs() < 1e-6));
        for v in &srgb {
            assert!(v.pos[0] >= 19.0 && v.pos[0] <= 221.0, "{:?}", v.pos);
            assert!(v.pos[1] >= 39.0 && v.pos[1] <= 241.0, "{:?}", v.pos);
        }
        let linear = build_shape_vertices(&scene.shapes, 2.0, true);
        let expected = to_linear([0.5, 0.5, 0.5, 0.5]);
        assert!(linear
            .iter()
            .all(|v| (v.color[0] - expected[0]).abs() < 1e-6));
        assert!((((0.5f32 + 0.055) / 1.055).powf(2.4) - expected[0]).abs() < 1e-6);

        // Border adds stroke triangles after fill vertices.
        let mut bordered = Scene::new(hex(0x000000, 0.0));
        bordered.material_shape_bordered(
            0.0,
            0.0,
            20.0,
            20.0,
            MaterialShape::Circle,
            hex(0xffffff, 1.0),
            2.0,
            hex(0xff0000, 1.0),
        );
        let with_border = build_shape_vertices(&bordered.shapes, 1.0, false);
        let border_start = with_border
            .iter()
            .position(|v| v.color[0] > 0.9 && v.color[1] < 0.1)
            .expect("border vertices missing");
        assert!(border_start > 0);
        assert!(with_border[border_start..]
            .iter()
            .all(|v| v.color[0] > 0.9 && v.color[1] < 0.1));

        // Morph progress changes the tessellated geometry, endpoints differ.
        let mut morph0 = Scene::new(hex(0x000000, 0.0));
        morph0.shape_morph(
            0.0,
            0.0,
            50.0,
            50.0,
            MaterialShape::Circle,
            MaterialShape::Square,
            0.0,
            hex(0xffffff, 1.0),
        );
        let mut morph1 = Scene::new(hex(0x000000, 0.0));
        morph1.shape_morph(
            0.0,
            0.0,
            50.0,
            50.0,
            MaterialShape::Circle,
            MaterialShape::Square,
            1.0,
            hex(0xffffff, 1.0),
        );
        let a = build_shape_vertices(&morph0.shapes, 1.0, false);
        let b = build_shape_vertices(&morph1.shapes, 1.0, false);
        assert!(!a.is_empty() && !b.is_empty());
        let opaque_bounds = |vs: &[ShapeVertex]| {
            let mut mx = 0.0f32;
            let mut my = 0.0f32;
            for v in vs.iter().filter(|v| v.color[3] > 0.0) {
                mx = mx.max(v.pos[0]);
                my = my.max(v.pos[1]);
            }
            (mx, my)
        };
        assert!(opaque_bounds(&a) != opaque_bounds(&b));
        assert!((opaque_bounds(&b).0 - 50.0).abs() < 1e-3);
        assert!((opaque_bounds(&b).1 - 50.0).abs() < 1e-3);
        let outer_bounds = b.iter().fold((0.0f32, 0.0f32), |(mx, my), v| {
            (mx.max(v.pos[0]), my.max(v.pos[1]))
        });
        assert!(outer_bounds.0 <= 50.76 && outer_bounds.1 <= 50.76);

        // Invisible / invalid items are skipped by the frame builder too.
        let mut hidden = Scene::new(hex(0x000000, 0.0));
        hidden.shapes.push(ShapeItem {
            x: 0.0,
            y: 0.0,
            w: 10.0,
            h: 10.0,
            source: ShapeSource::Shape(MaterialShape::Circle),
            fill: hex(0xffffff, 0.0),
            border: None,
            rotation: 0.0,
        });
        assert!(build_shape_vertices(&hidden.shapes, 1.0, false).is_empty());
    }
#[test]
fn icon_scene_builder_sets_variant_and_fill() {
    let mut scene = Scene::new(hex(0x000000, 0.0));
    scene.text_icon(
        10.0,
        20.0,
        "wifi",
        24.0,
        600,
        hex(0xffffff, 1.0),
        crate::icons::IconVariant::Sharp,
        1.0,
        TextAnchor::Center,
    );
    scene.text_anchored(0.0, 0.0, "home", 24.0, 400, hex(0xffffff, 1.0), FontFamily::Icons, TextAnchor::Start)
        .icon_variant(crate::icons::IconVariant::Outlined)
        .icon_fill(0.25);
    assert_eq!(scene.texts[0].family, FontFamily::Icons);
    assert_eq!(scene.texts[0].icon_variant, crate::icons::IconVariant::Sharp);
    assert_eq!(scene.texts[0].icon_fill, Some(1.0));
    assert_eq!(scene.texts[0].icon_grad, 0.0);
    assert_eq!(scene.texts[0].icon_opsz, None);
    assert_eq!(scene.texts[0].icon_weight, None);
    assert_eq!(scene.texts[1].icon_variant, crate::icons::IconVariant::Outlined);
    assert_eq!(scene.texts[1].icon_fill, Some(0.25));

    scene.text_icon_axes(
        10.0,
        80.0,
        "battery_full",
        28.0,
        400,
        hex(0xffffff, 1.0),
        crate::icons::IconVariant::Rounded,
        crate::icons::IconAxes {
            fill: 2.0,
            grad: 999.0,
            opsz: Some(30.0),
            weight: Some(650),
        },
        TextAnchor::Start,
    );
    // Builder methods clamp values to the font axes immediately.
    assert_eq!(scene.texts[2].icon_fill, Some(1.0));
    assert_eq!(scene.texts[2].icon_grad, 200.0);
    assert_eq!(scene.texts[2].icon_opsz, Some(30.0));
    assert_eq!(scene.texts[2].icon_weight, Some(650));
    scene.text_anchored(0.0, 120.0, "check", 24.0, 400, hex(0xffffff, 1.0), FontFamily::Icons, TextAnchor::Start)
        .icon_grad(75.0)
        .icon_opsz(40.0)
        .icon_weight(550);
    assert_eq!(scene.texts[3].icon_grad, 75.0);
    assert_eq!(scene.texts[3].icon_opsz, Some(40.0));
    assert_eq!(scene.texts[3].icon_weight, Some(550));

    let mut combined = Scene::new(hex(0x000000, 0.0));
    combined.append_transformed(&scene, (5.0, 5.0), 1.0);
    assert_eq!(combined.texts[0].icon_variant, crate::icons::IconVariant::Sharp);
    assert_eq!(combined.texts[1].icon_fill, Some(0.25));
    assert_eq!(combined.texts[2].icon_grad, 200.0);
    assert_eq!(combined.texts[2].icon_opsz, Some(30.0));
    assert_eq!(combined.texts[2].icon_weight, Some(650));
    assert_eq!(combined.texts[3].icon_grad, 75.0);
}

    #[test]
    fn allo_variable_shapes_with_its_own_glyphs() {
        let mut fonts = Fonts::new();
        let allo_faces: Vec<_> = fonts
            .system
            .db()
            .faces()
            .filter(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case("Allo Variable"))
            })
            .collect();
        if allo_faces.is_empty() {
            eprintln!("skip: Allo Variable not installed on this machine");
            return;
        }
        eprintln!(
            "Allo faces: {:?}",
            allo_faces
                .iter()
                .map(|f| (f.id, f.weight.0, f.style, f.stretch))
                .collect::<Vec<_>>()
        );
        for weight in [400u16, 500, 600, 700] {
            let runs = shape_text(
                &mut fonts,
                "Loading Bwliss 12345 \u{2022}\u{2192}\u{2026}\u{2014}\u{00B7}\u{2713}\u{2605}",
                16.0,
                weight,
                FontFamily::Sans,
                Family::Name("Allo Variable"),
                1.0,
                None,
                false,
                None,
            );
            assert!(!runs.is_empty(), "weight {weight} shaped nothing");
            for run in &runs {
                for glyph in &run.glyphs {
                    let face = fonts
                        .system
                        .db()
                        .face(glyph.font_id)
                        .expect("shaped glyph has a face");
                    let families: Vec<&str> =
                        face.families.iter().map(|(n, _)| n.as_str()).collect();
                    assert!(
                        families
                            .iter()
                            .any(|n| n.eq_ignore_ascii_case("Allo Variable")),
                        "weight {weight}: glyph from {families:?}, expected Allo Variable"
                    );
                }
            }
        }
    }

    #[test]
    fn variable_text_raster_matches_unhinted_outline_at_live_sizes() {
        // Regression (item 17): at the live-prefs combos (type_scale
        // ~0.803: 13.5px/400, 13.5px/600, 15px/600) TrueType hinting
        // shrank some Allo Variable glyphs by 2px while neighbours
        // stayed put. Production keys must now rasterize within 1px
        // of the unhinted outline at every size/weight.
        let mut fonts = Fonts::new();
        if !fonts
            .system
            .db()
            .faces()
            .any(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case("Allo Variable")))
        {
            eprintln!("skip: Allo Variable not installed on this machine");
            return;
        }
        let text = "STEapy03";
        let mut s_heights: Vec<(f32, u16, u32)> = Vec::new();
        for &(size, weight) in &[(13.0f32, 400u16), (13.5, 400), (13.5, 600), (15.0, 600)] {
            let runs = shape_text(
                &mut fonts,
                text,
                size,
                weight,
                FontFamily::Sans,
                Family::Name("Allo Variable"),
                1.0,
                None,
                false,
                None,
            );
            let mut fresh = cosmic_text::SwashCache::new();
            for run in &runs {
                for glyph in &run.glyphs {
                    let ch = text[glyph.start..glyph.end].chars().next().unwrap_or('?');
                    let key = glyph.physical((0.0, 0.0), 1.0).cache_key;
                    let ink = fresh
                        .get_image(&mut fonts.system, key)
                        .as_ref()
                        .map(|i| (i.placement.width, i.placement.height))
                        .unwrap_or((0, 0));
                    // Unhinted outline reference for the same glyph.
                    let mut ref_key = key;
                    ref_key.flags |= cosmic_text::CacheKeyFlags::DISABLE_HINTING;
                    let reference = fresh
                        .get_image_uncached(&mut fonts.system, ref_key)
                        .as_ref()
                        .map(|i| (i.placement.width, i.placement.height))
                        .unwrap_or((0, 0));
                    assert!(
                        key.flags.contains(cosmic_text::CacheKeyFlags::DISABLE_HINTING),
                        "production glyph key lost DISABLE_HINTING at {size}/{weight}"
                    );
                    assert!(
                        ink.0.abs_diff(reference.0) <= 1 && ink.1.abs_diff(reference.1) <= 1,
                        "{ch:?} at {size}px/{weight}: production ink {}x{} vs \
                         unhinted outline {}x{} (hinting shrink regression)",
                        ink.0, ink.1, reference.0, reference.1
                    );
                    if ch == 'S' {
                        s_heights.push((size, weight, ink.1));
                    }
                }
            }
        }
        // Golden anchor at the worst pre-fix cell: 'S' at 15px/600
        // hinted to 11px; the outline (0.75em cap+overshoot) is 13px.
        let s15 = s_heights
            .iter()
            .find(|(size, weight, _)| *size == 15.0 && *weight == 600)
            .map(|(_, _, h)| *h)
            .expect("S at 15px/600 shaped");
        assert!(s15 >= 12, "S at 15px/600 ink height {s15}px, outline is 13px");
    }

#[test]
fn offscreen_text_renders_visible_pixels() {
    let mut renderer = match Renderer::new() {
        Ok(renderer) => renderer,
        Err(err) => {
            eprintln!("skip: renderer unavailable: {err}");
            return;
        }
    };
    renderer.set_font_family("Allo Variable");
    let mut scene = Scene::new([0.0, 0.0, 0.0, 1.0]);
    scene.round_rect(10.0, 50.0, 60.0, 20.0, 4.0, [1.0, 0.0, 0.0, 1.0]);
    scene.text(10.0, 10.0, "Hello 123", 24.0, 600, [1.0, 1.0, 1.0, 1.0], FontFamily::Sans);
    let image = renderer
        .render_to_image(&scene, 240, 90)
        .expect("offscreen render");
    let bright_text = (0..image.height)
        .flat_map(|y| (0..image.width).map(move |x| (x, y)))
        .filter(|&(_, y)| y < 45)
        .filter(|&(x, y)| {
            let i = ((y * image.width + x) * 4) as usize;
            image.rgba[i] > 200 && image.rgba[i + 1] > 200 && image.rgba[i + 2] > 200
        })
        .count();
    let red_rect = (0..image.height)
        .flat_map(|y| (0..image.width).map(move |x| (x, y)))
        .filter(|&(_, y)| y >= 50)
        .filter(|&(x, y)| {
            let i = ((y * image.width + x) * 4) as usize;
            image.rgba[i] > 200 && image.rgba[i + 1] < 60
        })
        .count();
    eprintln!("bright text px={bright_text} red rect px={red_rect}");
    assert!(red_rect > 500, "rect pipeline broken: {red_rect}");
    assert!(bright_text > 50, "text pipeline broken: {bright_text}");
}

#[test]
fn offscreen_text_glow_renders_halo_pixels() {
    let mut renderer = match Renderer::new() {
        Ok(renderer) => renderer,
        Err(err) => {
            eprintln!("skip: renderer unavailable: {err}");
            return;
        }
    };
    let mut build = |glow: bool| {
        let mut scene = Scene::new([0.02, 0.02, 0.02, 1.0]);
        scene.text(60.0, 24.0, "Glow", 40.0, 600, [1.0, 1.0, 1.0, 1.0], FontFamily::Sans);
        if glow {
            scene.text_glow([1.0, 0.1, 0.1, 1.0], 12.0, 1.0);
        }
        renderer
            .render_to_image(&scene, 260, 100)
            .expect("offscreen render")
    };
    let plain = build(false);
    let glowing = build(true);
    let reddish = |image: &crate::render::RenderedImage| {
        (0..image.height)
            .flat_map(|y| (0..image.width).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let i = ((y * image.width + x) * 4) as usize;
                let (r, g, b) = (image.rgba[i], image.rgba[i + 1], image.rgba[i + 2]);
                r > 40 && r > g.saturating_mul(2) && r > b.saturating_mul(2)
            })
            .count()
    };
    assert_eq!(reddish(&plain), 0, "no glow without a glow request");
    assert!(
        reddish(&glowing) > 100,
        "glow shader did not paint a halo: {}",
        reddish(&glowing)
    );
}

#[test]
fn icon_render_stats_hit_rate_is_bounded() {
    let mut stats = crate::render::IconRenderStats::default();
    assert_eq!(stats.hit_rate(), 0.0);
    stats.requests = 10;
    stats.hits = 7;
    stats.misses = 3;
    assert!((stats.hit_rate() - 0.7).abs() < 1e-6);
}

#[test]
fn icon_vcenter_and_mirrored_y_use_em_box() {
    assert_eq!(icon_vcenter(50.0, 20.0), 40.0);
    let mut icons = Scene::new(hex(0x000000, 0.0));
    icons.text_icon(
        10.0,
        icon_vcenter(30.0, 24.0),
        "check",
        24.0,
        500,
        hex(0xffffff, 1.0),
        crate::icons::IconVariant::Rounded,
        0.0,
        TextAnchor::Start,
    );
    assert_eq!(icons.texts[0].y, 18.0);
    let mirrored = icons.clone().mirrored_y(100.0);
    assert_eq!(mirrored.texts[0].y, 58.0);
    assert!((mirrored.texts[0].y + mirrored.texts[0].size * 0.5 - 70.0).abs() < 1e-4);

    // Regular text keeps the 1.32 line-box mirroring convention.
    let mut text = Scene::new(hex(0x000000, 0.0));
    text.text(
        10.0,
        text_vcenter(30.0, 20.0),
        "label",
        20.0,
        400,
        hex(0xffffff, 1.0),
        FontFamily::Sans,
    );
    let mirrored_text = text.mirrored_y(100.0);
    let expected_top = 100.0 - text_vcenter(30.0, 20.0) - line_height(20.0);
    assert!((mirrored_text.texts[0].y - expected_top).abs() < 1e-4);
}

#[test]
fn rotated_image_shader_and_scene_transforms_preserve_angle() {
    let module = wgpu::naga::front::wgsl::parse_str(super::shaders::IMAGE_WGSL).unwrap();
    wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(), wgpu::naga::valid::Capabilities::all()).validate(&module).unwrap();
    let asset = Arc::new(IconAsset::from_premultiplied_rgba(2, 2, vec![0; 16]).unwrap());
    let mut original = Scene::new([0.0; 4]);
    original.image(1.0, 2.0, 10.0, 10.0, asset, 1.0);
    original.rotate_last_image(0.75);
    let mut copy = Scene::new([0.0; 4]);
    copy.append_transformed(&original, (4.0, 5.0), 1.0);
    assert_eq!(copy.images[0].rotation, 0.75);
}

#[test]
fn rond_axis_changes_glyph_raster_and_drops_on_static_fonts() {
    let mut scene = Scene::new([0.0; 4]);
    scene.text(
        10.0,
        10.0,
        "1",
        40.0,
        680,
        [1.0, 1.0, 1.0, 1.0],
        FontFamily::Sans,
    );
    scene.text_rond(100.0);
    assert_eq!(scene.texts[0].rond, 100.0);
    scene.text_rond(400.0);
    assert_eq!(scene.texts[0].rond, 100.0);
    scene.text_rond(f32::NAN);
    assert_eq!(scene.texts[0].rond, 0.0);

    let mut renderer = Renderer::new_embedded().expect("embedded renderer");
    renderer.set_font_family("Google Sans Flex");
    let render = |renderer: &mut Renderer, rond: f32| {
        let mut s = Scene::new([0.0, 0.0, 0.0, 1.0]);
        s.text(
            12.0,
            8.0,
            "1",
            42.0,
            680,
            [1.0, 1.0, 1.0, 1.0],
            FontFamily::Sans,
        );
        if rond > 0.0 {
            s.text_rond(rond);
        }
        renderer.render_to_image(&s, 72, 72).expect("offscreen render")
    };
    let plain = render(&mut renderer, 0.0);
    let rounded = render(&mut renderer, 100.0);
    let diff: u64 = plain
        .rgba
        .iter()
        .zip(&rounded.rgba)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    assert!(diff > 500, "ROND 100 should visibly alter the digit 1, diff={diff}");

    renderer.set_font_family("DejaVu Serif");
    let fallback = render(&mut renderer, 100.0);
    let bright = fallback
        .rgba
        .chunks_exact(4)
        .filter(|p| p[0] > 180 && p[1] > 180 && p[2] > 180)
        .count();
    assert!(bright > 20, "static fallback still renders: {bright}");
}

#[test]
fn allo_variable_hits_black_weight_with_rond() {
    let mut renderer = Renderer::new_embedded().expect("renderer");
    renderer.set_font_family("Allo Variable");
    let measure = |renderer: &mut Renderer, weight: u16, rond: f32| {
        let mut s = Scene::new([0.0, 0.0, 0.0, 1.0]);
        s.text(4.0, 4.0, "1 2 3 4 5 6", 13.0, weight, [1.0; 4], FontFamily::Display);
        if rond > 0.0 {
            s.text_rond(rond);
        }
        let img = renderer.render_to_image(&s, 140, 32).expect("render");
        img.rgba
            .chunks_exact(4)
            .map(|p| u64::from(p[0]))
            .sum::<u64>()
    };
    let ink_680 = measure(&mut renderer, 680, 100.0);
    let ink_700 = measure(&mut renderer, 700, 100.0);
    let ink_900_r0 = measure(&mut renderer, 900, 0.0);
    let ink_900 = measure(&mut renderer, 900, 100.0);
    eprintln!("ink: 680/R100={ink_680} 700/R100={ink_700} 900/R0={ink_900_r0} 900/R100={ink_900}");
    assert!(
        ink_900 > ink_700 + 2000,
        "expected wght 900 to render noticeably heavier than 700 (700={ink_700}, 900={ink_900})"
    );
}
