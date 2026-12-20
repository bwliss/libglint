# Vendor patches: `smithay-renderer-vulkan`

Upstream: https://github.com/123llyrr/smithay-renderer-vulkan
Version: 0.1.2 (crate), MIT OR Apache-2.0.
Vendored because Smithay has no Vulkan renderer and the crate's released
dependency graph points at crates.io `smithay 0.7.0`, while Kit pins niri's
Smithay revision.

Changes against the published crate:

1. `Cargo.toml` — `smithay` and `calloop` use the Kit workspace dependencies
   (pinned Smithay git revision, calloop 0.14.5).
2. `src/native.rs` — implement the newer `Frame::output_size` required by the
   pinned Smithay `Frame` trait.
3. `src/wsi.rs` — `present()` owns swapchain presentation without depending
   on winit's `Window` trait; host windows only supply raw handles through
   `VulkanSurfaceHandle`. KitWM's primary nested backend now uses SDL3.

Everything else is upstream. Re-run `cargo test -p smithay-renderer-vulkan`
after any Smithay bump; 141 unit tests pass on the pinned revision (33
hardware-gated tests are ignored without a DRM render node).

4. `src/native.rs` — `begin_scene`, `scene_was_deferred` and
   `create_exact_frame_target` are public so the compositor can follow the
   same render sequence as Clarion's nested backend.

5. `src/native.rs` — `wait_for_uploads` waits at most ~120ms (120 × 1ms retire
   polls) instead of ~2s. Kit calls it at many sites per frame; under an
   interactive-resize upload flood the 2s cap turned into multi-second
   presentation stalls. Kit treats the timeout as non-fatal and draws with
   the textures it has; pending uploads land on a later frame.

6. `src/native.rs`/`src/completion.rs` — in-flight caps raised for Kit's
   pipelined submission: pending frames 8→48 (`render`), pending uploads
   8→32 (`reserve_upload`), completion queue capacity 16→64 (channel
   17→72 to match). Kit submits many small frames per presented frame
   (per-window backdrop captures and Kawase passes); the upstream caps
   turned every burst into Busy sleep-retry loops on the compositor main
   thread (multi-second stalls during interactive resizes). Kit no
   longer waits on intermediate fences — queue order alone orders
   capture→blur→draw→present.

7. `src/wsi.rs` — `present_from` refuses to queue a second present while
   another slot copy or a previous present is still in flight (returns
   `Pending`). Paces compositor frame callbacks to scanout: without it,
   callbacks fire at queue time and pair up inside one host vsync
   (visible strobe in callback-driven shells like quickshell).

8. `src/device.rs`/`src/pipeline.rs` — persistent `VkPipelineCache`.
   Upstream passed `vk::PipelineCache::null()` at both creation sites, so
   every process recompiled every pipeline through the driver JIT on
   first use (multi-second main-thread stalls on cold starts). The cache
   now lives on `VulkanContext`, loaded from
   `$XDG_CACHE_HOME/kitwm/vk-pipeline-cache-<device-uuid>.bin`, threaded
   through all pipeline builders, and saved on a background thread after
   new pipelines publish: writers serialize across processes with an
   exclusive flock, merge (file cache + in-memory cache) into a temp
   cache, and atomically rename into place. `VulkanPipelineManager::
   warm_formats_async` also pre-compiles the common scene/output formats
   on a worker thread at device preparation so first frames do not stall
   on synchronous compilation.

9. Licensing documentation only (no code change): this crate's manifest
   declares `MIT OR Apache-2.0`, which does not cover four bundled
   shader components that carry GPL-3.0-or-later notices in-tree:
   `src/render_helpers/shaders/denial_explosion.frag`,
   `denial_implode.frag`, and `open_default.frag` (Denial-derived,
   Copyright (C) 2026 Doctor Logix), and
   `src/render_helpers/shaders/liquid_glass_common.glsl` (SPDX
   GPL-3.0-or-later; upstream record cites zaroutt/Niri-glass with
   provenance review still marked incomplete), together with the
   prebuilt SPIR-V compiled from them. The `resources/licenses/`
   texts those files reference were not vendored; the canonical
   GPL-3.0-or-later text is supplied by the enclosing libglint
   repository as `LICENSE-GPL-3.0`, and the enclosing repository's
   `NOTICE` lists these components. This crate remains a separate
   package under libglint's optional `compositor` feature; libglint's
   own Apache-2.0 grant does not cover these files.
