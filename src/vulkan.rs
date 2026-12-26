//! Vulkan renderer integration.

use smithay::backend::drm::DrmNode;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum VulkanError {

    #[error(transparent)]
    Init(#[from] VulkanInitError),

    #[error(transparent)]
    Native(#[from] NativeError),

    #[error("refusing software Vulkan device: {0}")]
    SoftwareDevice(String),
}

pub use smithay_renderer_vulkan::blur::{NativeBlur, PreparedBlur};
pub use smithay_renderer_vulkan::color::ColorDescription;
pub use smithay_renderer_vulkan::custom_shader::Program;
pub use smithay_renderer_vulkan::device::VulkanSurfaceHandle;
pub use smithay_renderer_vulkan::native::PendingNativeReadback;
pub use smithay_renderer_vulkan::pipeline::MeshGpuVertex;
pub use smithay_renderer_vulkan::pipeline::TextureClip;
pub use smithay_renderer_vulkan::pipeline::{BorderPushConstants, ShadowPushConstants};
pub use smithay_renderer_vulkan::render_helpers::blur::BlurOptions;
pub use smithay_renderer_vulkan::render_helpers::shaders::ProgramType;
pub use smithay_renderer_vulkan::wsi::{PresentResult, VulkanWsi};
pub use smithay_renderer_vulkan::{
    DmabufImporter, NativeError, NativeFrame, NativeFramebuffer, NativeRenderer, VulkanBackendInfo,
    VulkanContext, VulkanFrame, VulkanImportError, VulkanInitError, VulkanPipelineManager,
    VulkanRenderer, VulkanTexture,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preference {

    #[default]
    Auto,

    Vulkan,

    Gles,
}

pub fn init_vulkan(node: Option<&DrmNode>) -> Result<NativeRenderer, VulkanError> {
    let mut renderer = VulkanRenderer::new();
    renderer.init_from_drm_node(node)?;
    let context = renderer
        .ctx
        .as_ref()
        .ok_or(VulkanError::Init(VulkanInitError::NoHardwareDevice))?;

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

#[must_use]
pub fn vulkan_available(node: Option<&DrmNode>) -> bool {
    init_vulkan(node).is_ok()
}
