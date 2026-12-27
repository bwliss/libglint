// SPDX-License-Identifier: Apache-2.0
//! C-ABI descriptor for sharing a compositor's Vulkan device with an embedded wgpu renderer.

use core::ffi::c_char;
use std::path::{Path, PathBuf};

pub const SHARED_VK_ABI: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SharedVulkanDesc {
    pub abi: u32,
    pub vk_instance: u64,
    pub vk_physical_device: u64,
    pub vk_device: u64,
    pub vk_queue: u64,
    pub queue_family_index: u32,
    pub queue_index: u32,
    pub api_version: u32,
    pub instance_exts: *const *const c_char,
    pub instance_ext_count: usize,
    pub device_exts: *const *const c_char,
    pub device_ext_count: usize,
}

unsafe impl Send for SharedVulkanDesc {}
unsafe impl Sync for SharedVulkanDesc {}

fn vendor_icd_path(vendor_hex: &str) -> Option<PathBuf> {
    let file = match vendor_hex.trim().to_ascii_lowercase().as_str() {
        "0x10de" => "nvidia_icd.json",
        "0x8086" => "intel_icd.json",
        "0x1002" => "radeon_icd.json",
        _ => return None,
    };
    let path = PathBuf::from("/usr/share/vulkan/icd.d").join(file);
    path.is_file().then_some(path)
}

/// Pin `VK_DRIVER_FILES` to the active DRM render node's vendor ICD when unset.
/// Returns `true` if this call set `VK_DRIVER_FILES`.
pub fn prefer_active_vulkan_icd(drm_node_path: Option<&Path>) -> bool {
    if std::env::var_os("VK_DRIVER_FILES").is_some()
        || std::env::var_os("VK_ICD_FILENAMES").is_some()
    {
        return false;
    }
    let Some(node_path) = drm_node_path else {
        return false;
    };
    let Some(node_name) = node_path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let vendor_path = PathBuf::from("/sys/class/drm")
        .join(node_name)
        .join("device/vendor");
    let Ok(vendor) = std::fs::read_to_string(vendor_path) else {
        return false;
    };
    let Some(icd) = vendor_icd_path(&vendor) else {
        return false;
    };
    // SAFETY: called single-threaded during compositor startup before spawning threads.
    unsafe {
        std::env::set_var("VK_DRIVER_FILES", icd);
    }
    true
}
