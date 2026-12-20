// SPDX-License-Identifier: Apache-2.0

    use super::*;
use super::gpu::rasterize_mark;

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
    fn image_atlas_allocator_fits_7x7_128px_icons_and_rejects_overflow() {
        let mut alloc = AtlasAlloc::new(IMAGE_ATLAS_SIZE);
        for index in 0..49 {
            let (x, y) = alloc.alloc(128, 128).expect("49 128px icons fit");
            let col = (index % 7) as u32;
            let row = (index / 7) as u32;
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
    fn scene_builders_clamp_radii_and_skip_invisible_shapes() {
        let mut scene = Scene::new(hex(0x000000, 0.0));
        scene.round_rect(0.0, 0.0, 20.0, 10.0, 99.0, hex(0xffffff, 1.0));
        scene.rect(0.0, 0.0, 0.0, 10.0, hex(0xffffff, 1.0));
        scene.round_rect(0.0, 0.0, 10.0, 10.0, 4.0, hex(0xffffff, 0.0));
        assert_eq!(scene.rects.len(), 1);
        assert_eq!(scene.rects[0].radii, [5.0; 4]);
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
fn icon_render_stats_hit_rate_is_bounded() {
    let mut stats = crate::render::IconRenderStats::default();
    assert_eq!(stats.hit_rate(), 0.0);
    stats.requests = 10;
    stats.hits = 7;
    stats.misses = 3;
    assert!((stats.hit_rate() - 0.7).abs() < 1e-6);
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

}

