//! Vulkan renderer integration.
//!
//! Smithay does not ship a Vulkan renderer. Copland vendors
//! `smithay-renderer-vulkan` under `third_party/` (adapted to the pinned
//! Smithay revision) and exposes its `NativeRenderer` as the preferred DRM
//! renderer. The GLES renderer remains the fallback for nested sessions and
//! adapters without a usable Vulkan device.
//!
//! The vendor patch is intentionally small and recorded in
//! `third_party/smithay-renderer-vulkan/PATCHES.md`.

use smithay::backend::drm::DrmNode;
use thiserror::Error;

/// Errors from initializing the Vulkan backend.
#[derive(Debug, Error)]
pub enum VulkanError {
    /// The Vulkan device could not be initialized.
    #[error(transparent)]
    Init(#[from] VulkanInitError),
    /// The Smithay renderer adapter could not be created.
    #[error(transparent)]
    Native(#[from] NativeError),
    /// Vulkan initialized on a software renderer instead of real hardware.
    #[error("refusing software Vulkan device: {0}")]
    SoftwareDevice(String),
}

pub use smithay_renderer_vulkan::blur::{NativeBlur, PreparedBlur};
pub use smithay_renderer_vulkan::pipeline::TextureClip;
pub use smithay_renderer_vulkan::pipeline::MeshGpuVertex;
pub use smithay_renderer_vulkan::pipeline::{BorderPushConstants, ShadowPushConstants};
pub use smithay_renderer_vulkan::color::ColorDescription;
pub use smithay_renderer_vulkan::custom_shader::Program;
pub use smithay_renderer_vulkan::device::VulkanSurfaceHandle;
pub use smithay_renderer_vulkan::render_helpers::blur::BlurOptions;
pub use smithay_renderer_vulkan::render_helpers::shaders::ProgramType;
pub use smithay_renderer_vulkan::wsi::{PresentResult, VulkanWsi};
pub use smithay_renderer_vulkan::{
    DmabufImporter, NativeError, NativeFrame, NativeFramebuffer, NativeRenderer,
    VulkanBackendInfo, VulkanContext, VulkanFrame, VulkanImportError, VulkanInitError,
    VulkanPipelineManager, VulkanRenderer, VulkanTexture,
};
pub use smithay_renderer_vulkan::native::PendingNativeReadback;

/// A renderer choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preference {
    /// Use Vulkan when a device can be initialized, otherwise GLES.
    #[default]
    Auto,
    /// Require Vulkan; fail if no device is available.
    Vulkan,
    /// Use the proven Smithay GLES renderer.
    Gles,
}

/// Initializes the Vulkan renderer on a DRM render node.
///
/// `node` is usually the compositor's primary GPU render node. Passing `None`
/// lets the backend choose its default device; that is useful for headless
/// tests but not for a live scanout session.
pub fn init_vulkan(node: Option<&DrmNode>) -> Result<NativeRenderer, VulkanError> {
    let mut renderer = VulkanRenderer::new();
    renderer.init_from_drm_node(node)?;
    let context = renderer
        .ctx
        .as_ref()
        .ok_or(VulkanError::Init(VulkanInitError::NoHardwareDevice))?;
    // Device selection already rejects software renderers. Keep this check as a
    // second line of defence so a future selector change cannot make Kit run on
    // lavapipe/llvmpipe while claiming Vulkan support.
    if !context.is_hardware {
        if std::env::var_os("KIT_ALLOW_SOFTWARE_VULKAN").is_some() {
            tracing::warn!(
                device = %renderer.info.device_name,
                "using a software Vulkan device because KIT_ALLOW_SOFTWARE_VULKAN is set"
            );
        } else {
            return Err(VulkanError::SoftwareDevice(
                renderer.info.device_name.clone(),
            ));
        }
    }
    tracing::info!(
        device = %renderer.info.device_name,
        device_type = ?context.device_type,
        hardware = context.is_hardware,
        api = ?renderer.info.api_version,
        dmabuf = renderer.info.supports_dmabuf_import,
        "initialized Vulkan renderer"
    );
    Ok(NativeRenderer::new(renderer)?)
}

/// Probes whether a Vulkan device can be created on `node`.
///
/// The probe creates and drops a full renderer, so callers should cache the
/// result rather than calling this per frame.
#[must_use]
pub fn vulkan_available(node: Option<&DrmNode>) -> bool {
    init_vulkan(node).is_ok()
}
