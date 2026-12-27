//! Vulkan Device & Context Management for Clarion.

use std::ffi::{c_char, CStr, CString};
use std::fmt;
use std::sync::Arc;

use ash::{vk, Device, Entry, Instance};
use libc::{major, makedev, minor};
use smithay::backend::drm::DrmNode;

use super::VulkanBackendInfo;

const EXT_SURFACE: &CStr = c"VK_KHR_surface";
const EXT_WAYLAND_SURFACE: &CStr = c"VK_KHR_wayland_surface";
const EXT_XLIB_SURFACE: &CStr = c"VK_KHR_xlib_surface";
const EXT_XCB_SURFACE: &CStr = c"VK_KHR_xcb_surface";
const EXT_GET_SURFACE_CAPABILITIES2: &CStr = ash::khr::get_surface_capabilities2::NAME;
const EXT_SURFACE_MAINTENANCE1: &CStr = ash::ext::surface_maintenance1::NAME;
const EXT_SWAPCHAIN_MAINTENANCE1: &CStr = ash::ext::swapchain_maintenance1::NAME;

const EXT_EXTERNAL_MEMORY_DMA_BUF: &CStr = c"VK_EXT_external_memory_dma_buf";
const EXT_QUEUE_FAMILY_FOREIGN: &CStr = c"VK_EXT_queue_family_foreign";
const EXT_EXTERNAL_MEMORY_FD: &CStr = c"VK_KHR_external_memory_fd";
const EXT_IMAGE_DRM_FORMAT_MODIFIER: &CStr = c"VK_EXT_image_drm_format_modifier";
const EXT_PHYSICAL_DEVICE_DRM: &CStr = c"VK_EXT_physical_device_drm";

fn render_device_id(properties: &vk::PhysicalDeviceDrmPropertiesEXT<'_>) -> Option<libc::dev_t> {
    if properties.has_render != vk::TRUE {
        return None;
    }

    let render_major = u32::try_from(properties.render_major).ok()?;
    let render_minor = u32::try_from(properties.render_minor).ok()?;
    let device = makedev(render_major, render_minor);
    (major(device) == render_major && minor(device) == render_minor).then_some(device)
}

pub(crate) fn is_software_device(name: &str, device_type: vk::PhysicalDeviceType) -> bool {
    if device_type == vk::PhysicalDeviceType::CPU {
        return true;
    }
    let name = name.to_ascii_lowercase();
    [
        "llvmpipe",
        "lavapipe",
        "softpipe",
        "swiftshader",
        "software rasterizer",
        "software",
    ]
    .iter()
    .any(|marker| name.contains(marker))
}

fn device_type_rank(device_type: vk::PhysicalDeviceType) -> u8 {
    match device_type {
        vk::PhysicalDeviceType::DISCRETE_GPU => 0,
        vk::PhysicalDeviceType::INTEGRATED_GPU => 1,
        vk::PhysicalDeviceType::VIRTUAL_GPU => 2,
        vk::PhysicalDeviceType::OTHER => 3,

        _ => 4,
    }
}

fn software_physical_device(instance: &Instance, device: vk::PhysicalDevice) -> bool {
    let props = unsafe { instance.get_physical_device_properties(device) };
    let name = unsafe { CStr::from_ptr(props.device_name.as_ptr()) }.to_string_lossy();
    is_software_device(&name, props.device_type)
}

pub(crate) fn software_vulkan_allowed() -> bool {
    std::env::var_os("KIT_ALLOW_SOFTWARE_VULKAN").is_some()
}

fn hardware_devices(
    instance: &Instance,
    devices: &[vk::PhysicalDevice],
) -> Result<Vec<vk::PhysicalDevice>, VulkanInitError> {
    if software_vulkan_allowed() {
        return Ok(devices.to_vec());
    }
    let hardware: Vec<_> = devices
        .iter()
        .copied()
        .filter(|&device| !software_physical_device(instance, device))
        .collect();
    if hardware.is_empty() {
        return Err(if devices.is_empty() {
            VulkanInitError::NoMatchingPhysicalDevice
        } else {
            VulkanInitError::NoHardwareDevice
        });
    }
    Ok(hardware)
}

#[derive(Clone, Copy, Debug)]
pub enum VulkanSurfaceHandle {
    Wayland {
        display: *mut std::ffi::c_void,
        surface: *mut std::ffi::c_void,
    },
    Xlib {
        display: *mut std::ffi::c_void,
        window: u64,
    },
    Xcb {
        connection: *mut std::ffi::c_void,
        window: u32,
    },
}

impl VulkanSurfaceHandle {
    fn extension(self) -> &'static CStr {
        match self {
            Self::Wayland { .. } => EXT_WAYLAND_SURFACE,
            Self::Xlib { .. } => EXT_XLIB_SURFACE,
            Self::Xcb { .. } => EXT_XCB_SURFACE,
        }
    }

    pub unsafe fn create_surface(
        self,
        entry: &Entry,
        instance: &Instance,
    ) -> Result<vk::SurfaceKHR, vk::Result> {
        match self {
            Self::Wayland { display, surface } => {
                let api = ash::khr::wayland_surface::Instance::new(entry, instance);
                api.create_wayland_surface(
                    &vk::WaylandSurfaceCreateInfoKHR::default()
                        .display(display.cast())
                        .surface(surface.cast()),
                    None,
                )
            }
            Self::Xlib { display, window } => {
                let api = ash::khr::xlib_surface::Instance::new(entry, instance);
                api.create_xlib_surface(
                    &vk::XlibSurfaceCreateInfoKHR::default()
                        .dpy(display.cast())
                        .window(window as _),
                    None,
                )
            }
            Self::Xcb { connection, window } => {
                let api = ash::khr::xcb_surface::Instance::new(entry, instance);
                api.create_xcb_surface(
                    &vk::XcbSurfaceCreateInfoKHR::default()
                        .connection(connection.cast())
                        .window(window),
                    None,
                )
            }
        }
    }
}

#[derive(Debug)]
pub enum VulkanInitError {
    LoadError(ash::LoadingError),
    VkError(vk::Result),
    NoMatchingPhysicalDevice,

    NoHardwareDevice,
    MissingExtension(String),
}

impl fmt::Display for VulkanInitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LoadError(err) => write!(f, "failed to load Vulkan library: {err}"),
            Self::VkError(err) => write!(f, "Vulkan driver error: {err}"),
            Self::NoMatchingPhysicalDevice => write!(
                f,
                "no suitable Vulkan physical device found matching DRM node"
            ),
            Self::NoHardwareDevice => write!(
                f,
                "no hardware Vulkan physical device found; software renderers \
                 (lavapipe/llvmpipe/SwiftShader) are not used"
            ),
            Self::MissingExtension(ext) => write!(f, "required Vulkan extension missing: {ext}"),
        }
    }
}

impl std::error::Error for VulkanInitError {}

impl From<ash::LoadingError> for VulkanInitError {
    fn from(err: ash::LoadingError) -> Self {
        Self::LoadError(err)
    }
}

impl From<vk::Result> for VulkanInitError {
    fn from(err: vk::Result) -> Self {
        Self::VkError(err)
    }
}

fn pick_host_memory_type(
    props: &vk::PhysicalDeviceMemoryProperties,
    type_bits: u32,
    require_cached: bool,
) -> Option<u32> {
    let mut required =
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
    if require_cached {
        required |= vk::MemoryPropertyFlags::HOST_CACHED;
    }
    (0..props.memory_type_count).find(|&i| {
        type_bits & (1 << i) != 0
            && props.memory_types[i as usize]
                .property_flags
                .contains(required)
    })
}

pub struct StagingBuffer {
    pub buffer: vk::Buffer,
    pub memory: vk::DeviceMemory,
    pub size: usize,
}

const MAX_BUFFER_POOL_ENTRIES: usize = 4;
const MAX_STAGING_POOL_BYTES: usize = 32 * 1024 * 1024;
const MAX_VERTEX_POOL_BYTES: usize = 2 * 1024 * 1024;

fn best_fit_buffer(pool: &[StagingBuffer], size: usize) -> Option<usize> {
    pool.iter()
        .enumerate()
        .filter(|(_, buffer)| buffer.size >= size)
        .min_by_key(|(_, buffer)| buffer.size)
        .map(|(index, _)| index)
}

fn make_room_for_buffer(
    pool: &mut Vec<StagingBuffer>,
    size: usize,
    max_bytes: usize,
) -> Vec<StagingBuffer> {
    let mut evicted = Vec::new();
    let mut total = pool.iter().map(|buffer| buffer.size as u128).sum::<u128>();
    while pool.len() >= MAX_BUFFER_POOL_ENTRIES || total + size as u128 > max_bytes as u128 {

        let index = pool
            .iter()
            .enumerate()
            .max_by_key(|(_, buffer)| buffer.size)
            .map(|(index, _)| index)
            .expect("an over-budget pool cannot be empty");
        let removed = pool.swap_remove(index);
        total -= removed.size as u128;
        evicted.push(removed);
    }
    evicted
}

/// Recursive pthread mutex used to serialize host access to a shared `VkDevice`
/// between `smithay-renderer-vulkan` and an embedded `wgpu` renderer (NVIDIA's
/// proprietary driver corrupts internal heap pools under concurrent submit/WSI).
pub struct SharedDeviceLock {
    raw: Box<std::cell::UnsafeCell<libc::pthread_mutex_t>>,
}

unsafe impl Send for SharedDeviceLock {}
unsafe impl Sync for SharedDeviceLock {}

impl SharedDeviceLock {
    pub fn new() -> Self {
        let mut attr = std::mem::MaybeUninit::<libc::pthread_mutexattr_t>::uninit();
        let mut mutex = std::mem::MaybeUninit::<libc::pthread_mutex_t>::uninit();
        unsafe {
            libc::pthread_mutexattr_init(attr.as_mut_ptr());
            libc::pthread_mutexattr_settype(attr.as_mut_ptr(), libc::PTHREAD_MUTEX_RECURSIVE);
            libc::pthread_mutex_init(mutex.as_mut_ptr(), attr.as_ptr());
            libc::pthread_mutexattr_destroy(attr.as_mut_ptr());
            Self {
                raw: Box::new(std::cell::UnsafeCell::new(mutex.assume_init())),
            }
        }
    }

    pub fn lock(&self) -> SharedDeviceGuard<'_> {
        unsafe {
            libc::pthread_mutex_lock(self.raw.get());
        }
        SharedDeviceGuard { lock: self }
    }

    pub fn raw_callbacks(
        &self,
    ) -> (
        *mut core::ffi::c_void,
        extern "C" fn(*mut core::ffi::c_void),
        extern "C" fn(*mut core::ffi::c_void),
    ) {
        extern "C" fn lock_cb(ptr: *mut core::ffi::c_void) {
            if !ptr.is_null() {
                unsafe {
                    libc::pthread_mutex_lock(ptr as *mut libc::pthread_mutex_t);
                }
            }
        }
        extern "C" fn unlock_cb(ptr: *mut core::ffi::c_void) {
            if !ptr.is_null() {
                unsafe {
                    libc::pthread_mutex_unlock(ptr as *mut libc::pthread_mutex_t);
                }
            }
        }
        (self.raw.get() as *mut core::ffi::c_void, lock_cb, unlock_cb)
    }
}

impl Default for SharedDeviceLock {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SharedDeviceLock {
    fn drop(&mut self) {
        unsafe {
            libc::pthread_mutex_destroy(self.raw.get());
        }
    }
}

pub struct SharedDeviceGuard<'a> {
    lock: &'a SharedDeviceLock,
}

impl Drop for SharedDeviceGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            libc::pthread_mutex_unlock(self.lock.raw.get());
        }
    }
}

pub struct VulkanContext {
    pub entry: Entry,
    pub instance: Instance,
    pub physical_device: vk::PhysicalDevice,
    pub device: Device,
    pub graphics_queue: vk::Queue,
    pub secondary_queue: Option<vk::Queue>,
    pub graphics_queue_family: u32,
    pub api_version: u32,
    pub enabled_instance_extensions: Vec<&'static CStr>,
    pub enabled_device_extensions: Vec<&'static CStr>,
    pub has_shared_wsi: bool,
    pub command_pool: vk::CommandPool,
    pub supports_sync_file_import: bool,
    pub supports_sync_file_export: bool,

    pub supports_dmabuf_import: bool,

    pub supports_drm_modifiers: bool,

    pub supports_swapchain_maintenance: bool,
    pub supports_ycbcr_conversion: bool,
    pub device_lock: SharedDeviceLock,
    pub(super) command_lock: std::sync::Mutex<()>,
    pub(super) idle_commands: std::sync::Mutex<Vec<(vk::CommandBuffer, vk::Fence)>>,
    pub(super) staging_buffers: std::sync::Mutex<Vec<StagingBuffer>>,
    pub(super) vertex_buffers: std::sync::Mutex<Vec<StagingBuffer>>,
    pub info: VulkanBackendInfo,

    pub device_type: vk::PhysicalDeviceType,

    pub is_hardware: bool,
    pub physical_device_properties: vk::PhysicalDeviceProperties,

    pub pipeline_cache: vk::PipelineCache,
    pipeline_cache_path: Option<std::path::PathBuf>,
    pipeline_cache_dirty: std::sync::atomic::AtomicBool,
    pipeline_cache_saving: std::sync::atomic::AtomicBool,
    _lifecycle: super::lifecycle::ContextLease,
}

unsafe impl Send for VulkanContext {}
unsafe impl Sync for VulkanContext {}

static VULKAN_INIT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn pipeline_cache_path(
    instance: &Instance,
    physical_device: vk::PhysicalDevice,
) -> Option<std::path::PathBuf> {
    let mut id_props = vk::PhysicalDeviceIDProperties::default();
    let mut props2 = vk::PhysicalDeviceProperties2::default().push_next(&mut id_props);
    unsafe { instance.get_physical_device_properties2(physical_device, &mut props2) };
    let uuid: String = id_props
        .device_uuid
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))?;
    Some(
        base.join("kitwm")
            .join(format!("vk-pipeline-cache-{uuid}.bin")),
    )
}

fn load_pipeline_cache(
    device: &Device,
    instance: Option<&Instance>,
    physical_device: vk::PhysicalDevice,
) -> (vk::PipelineCache, Option<std::path::PathBuf>) {
    let path = instance.and_then(|inst| pipeline_cache_path(inst, physical_device));
    let data = path
        .as_ref()
        .and_then(|p| std::fs::read(p).ok())
        .filter(|d| !d.is_empty() && d.len() <= (64 << 20));
    let info = vk::PipelineCacheCreateInfo::default().initial_data(data.as_deref().unwrap_or(&[]));
    let cache =
        unsafe { device.create_pipeline_cache(&info, None) }.unwrap_or(vk::PipelineCache::null());
    (cache, path)
}

impl VulkanContext {

    pub fn note_pipeline_created(self: &Arc<Self>) {
        self.pipeline_cache_dirty
            .store(true, std::sync::atomic::Ordering::SeqCst);
        if self
            .pipeline_cache_saving
            .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            return;
        }
        let ctx = self.clone();
        std::thread::spawn(move || {
            loop {
                if !ctx
                    .pipeline_cache_dirty
                    .swap(false, std::sync::atomic::Ordering::SeqCst)
                {
                    break;
                }
                ctx.save_pipeline_cache_to_disk();
            }
            ctx.pipeline_cache_saving
                .store(false, std::sync::atomic::Ordering::SeqCst);
            if ctx
                .pipeline_cache_dirty
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                ctx.note_pipeline_created();
            }
        });
    }

    fn save_pipeline_cache_to_disk(&self) {
        let Some(path) = self.pipeline_cache_path.clone() else {
            return;
        };
        if self.pipeline_cache == vk::PipelineCache::null() {
            return;
        }
        let device = &self.device;
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let lock_path = path.with_extension("lock");
        let Ok(lock_file) = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .open(&lock_path)
        else {
            return;
        };
        if lock_file.lock().is_err() {
            return;
        }
        let merged = match unsafe {
            device.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None)
        } {
            Ok(cache) => cache,
            Err(_) => return,
        };
        unsafe {
            if let Ok(existing) = std::fs::read(&path) {
                let info = vk::PipelineCacheCreateInfo::default().initial_data(&existing);
                if let Ok(file_cache) = device.create_pipeline_cache(&info, None) {
                    let _ = device.merge_pipeline_caches(merged, &[file_cache]);
                    device.destroy_pipeline_cache(file_cache, None);
                }
            }
            let _ = device.merge_pipeline_caches(merged, &[self.pipeline_cache]);
        }
        let data = unsafe { device.get_pipeline_cache_data(merged) };
        unsafe { device.destroy_pipeline_cache(merged, None) };
        if let Ok(data) = data {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let tmp = path.with_extension(format!("tmp{}", std::process::id()));
            if std::fs::write(&tmp, &data).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    pub fn shared_raw_handles(&self) -> Option<(u64, u64, u64, u64)> {
        use ash::vk::Handle as _;
        let secondary = self.secondary_queue?;
        Some((
            self.instance.handle().as_raw(),
            self.physical_device.as_raw(),
            self.device.handle().as_raw(),
            secondary.as_raw(),
        ))
    }

    pub(crate) fn drm_render_device_id(&self) -> Result<Option<libc::dev_t>, vk::Result> {
        let extensions = unsafe {
            self.instance
                .enumerate_device_extension_properties(self.physical_device)?
        };
        if !extensions.iter().any(|extension| unsafe {
            CStr::from_ptr(extension.extension_name.as_ptr()) == EXT_PHYSICAL_DEVICE_DRM
        }) {
            return Ok(None);
        }
        let mut drm = vk::PhysicalDeviceDrmPropertiesEXT::default();
        let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut drm);
        unsafe {
            self.instance
                .get_physical_device_properties2(self.physical_device, &mut properties)
        };
        Ok(render_device_id(&drm))
    }

    pub fn init(drm_node: Option<&DrmNode>) -> Result<Arc<Self>, VulkanInitError> {
        Self::init_inner(drm_node, None)
    }

    pub fn init_for_surface(surface: VulkanSurfaceHandle) -> Result<Arc<Self>, VulkanInitError> {
        Self::init_inner(None, Some(surface))
    }

    fn init_inner(
        drm_node: Option<&DrmNode>,
        surface_handle: Option<VulkanSurfaceHandle>,
    ) -> Result<Arc<Self>, VulkanInitError> {

        let lifecycle = super::lifecycle::ContextLease::acquire()
            .map_err(|_| VulkanInitError::VkError(vk::Result::ERROR_INITIALIZATION_FAILED))?;

        let _init_guard = VULKAN_INIT_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let entry = unsafe { Entry::load() }?;

        let app_name = CString::new("Clarion Compositor").unwrap();
        let engine_name = CString::new("Clarion Vulkan Engine").unwrap();

        let app_info = vk::ApplicationInfo::default()
            .application_name(&app_name)
            .application_version(vk::make_api_version(0, 0, 1, 0))
            .engine_name(&engine_name)
            .engine_version(vk::make_api_version(0, 0, 1, 0))
            .api_version(vk::API_VERSION_1_3);

        let available_instance_exts =
            unsafe { entry.enumerate_instance_extension_properties(None) }?;
        let has_instance_ext = |wanted: &CStr| {
            available_instance_exts
                .iter()
                .any(|avail| unsafe { CStr::from_ptr(avail.extension_name.as_ptr()) == wanted })
        };

        let (required_instance_extensions, optional_instance_extensions, allow_shared_wsi): (
            Vec<&'static CStr>,
            Vec<&'static CStr>,
            bool,
        ) = if let Some(surface) = surface_handle {
            (
                vec![EXT_SURFACE, surface.extension()],
                vec![EXT_GET_SURFACE_CAPABILITIES2, EXT_SURFACE_MAINTENANCE1],
                false,
            )
        } else if has_instance_ext(EXT_SURFACE) && has_instance_ext(EXT_WAYLAND_SURFACE) {
            (
                Vec::new(),
                vec![
                    EXT_SURFACE,
                    EXT_WAYLAND_SURFACE,
                    ash::khr::get_physical_device_properties2::NAME,
                    EXT_GET_SURFACE_CAPABILITIES2,
                    EXT_SURFACE_MAINTENANCE1,
                ],
                true,
            )
        } else {
            (Vec::new(), Vec::new(), false)
        };

        for ext in &required_instance_extensions {
            if !has_instance_ext(ext) {
                return Err(VulkanInitError::MissingExtension(
                    ext.to_string_lossy().into_owned(),
                ));
            }
        }
        let filtered_instance_names: Vec<&'static CStr> = required_instance_extensions
            .into_iter()
            .chain(optional_instance_extensions)
            .filter(|&ext| has_instance_ext(ext))
            .collect();
        let filtered_instance_exts: Vec<*const c_char> = filtered_instance_names
            .iter()
            .map(|ext| ext.as_ptr())
            .collect();

        let instance_surface_maintenance1 =
            filtered_instance_names.contains(&EXT_SURFACE_MAINTENANCE1);

        let create_info = vk::InstanceCreateInfo::default()
            .application_info(&app_info)
            .enabled_extension_names(&filtered_instance_exts);

        let instance_result = unsafe { entry.create_instance(&create_info, None) };
        super::lifecycle::install_exit_hook_after_driver_initialization();
        let instance = instance_result?;

        let mut instance_guard = InstanceDropGuard(Some(instance));
        let instance = instance_guard.0.as_ref().expect("instance just wrapped");

        let physical_devices = unsafe { instance.enumerate_physical_devices() }?;
        let (physical_device, graphics_queue_family) = if let Some(handle) = surface_handle {

            let surface = unsafe { handle.create_surface(&entry, instance)? };
            let api = ash::khr::surface::Instance::new(&entry, instance);
            let selected = Self::select_present_device(instance, &physical_devices, &api, surface);
            unsafe { api.destroy_surface(surface, None) };
            selected?
        } else {
            let physical_device =
                Self::select_physical_device(instance, &physical_devices, drm_node)?;
            let queue_props =
                unsafe { instance.get_physical_device_queue_family_properties(physical_device) };
            let family = queue_props
                .iter()
                .position(|q| q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
                .map(|idx| idx as u32)
                .ok_or(VulkanInitError::NoMatchingPhysicalDevice)?;
            (physical_device, family)
        };

        let props = unsafe { instance.get_physical_device_properties(physical_device) };
        let device_name = unsafe { CStr::from_ptr(props.device_name.as_ptr()) }
            .to_str()
            .unwrap_or("Unknown Vulkan Device");
        let device_type = props.device_type;
        let is_hardware = !is_software_device(device_name, device_type);

        if !is_hardware && !software_vulkan_allowed() {
            return Err(VulkanInitError::NoHardwareDevice);
        }

        debug!(
            "selected Vulkan physical device: {device_name} ({device_type:?}, hardware={is_hardware})"
        );

        if props.api_version < vk::API_VERSION_1_3 {
            return Err(VulkanInitError::MissingExtension("Vulkan 1.3".into()));
        }

        if props.limits.max_push_constants_size
            < std::mem::size_of::<super::pipeline::QuadPushConstants>() as u32
        {
            return Err(VulkanInitError::MissingExtension(
                "236-byte push constants".into(),
            ));
        }

        let dmabuf_extensions = [
            EXT_EXTERNAL_MEMORY_FD,
            EXT_EXTERNAL_MEMORY_DMA_BUF,
            EXT_IMAGE_DRM_FORMAT_MODIFIER,
            EXT_QUEUE_FAMILY_FOREIGN,
        ];
        let available_device_exts =
            unsafe { instance.enumerate_device_extension_properties(physical_device)? };
        let has_device_extension = |wanted: &CStr| {
            available_device_exts
                .iter()
                .any(|avail| unsafe { CStr::from_ptr(avail.extension_name.as_ptr()) == wanted })
        };
        let mut enabled_device_ext_names: Vec<&'static CStr> = Vec::new();
        for ext in dmabuf_extensions {
            if has_device_extension(ext) {
                enabled_device_ext_names.push(ext);
            }
        }
        let supports_drm_modifiers = has_device_extension(EXT_IMAGE_DRM_FORMAT_MODIFIER);
        let supports_dmabuf_import = dmabuf_extensions.iter().copied().all(has_device_extension);
        let mut has_shared_wsi = false;
        if surface_handle.is_some() {

            if !has_device_extension(ash::khr::swapchain::NAME) {
                return Err(VulkanInitError::MissingExtension(
                    ash::khr::swapchain::NAME.to_string_lossy().into_owned(),
                ));
            }
            enabled_device_ext_names.push(ash::khr::swapchain::NAME);
            let has_swapchain_maintenance =
                instance_surface_maintenance1 && has_device_extension(EXT_SWAPCHAIN_MAINTENANCE1);
            if has_swapchain_maintenance {
                enabled_device_ext_names.push(EXT_SWAPCHAIN_MAINTENANCE1);
            }

            if !has_swapchain_maintenance {
                debug!("Vulkan swapchain maintenance extension unavailable; using core WSI path");
            }
        } else if allow_shared_wsi && has_device_extension(ash::khr::swapchain::NAME) {
            enabled_device_ext_names.push(ash::khr::swapchain::NAME);
            if has_device_extension(ash::khr::swapchain_mutable_format::NAME) {
                enabled_device_ext_names.push(ash::khr::swapchain_mutable_format::NAME);
            }
            if has_device_extension(ash::ext::memory_budget::NAME) {
                enabled_device_ext_names.push(ash::ext::memory_budget::NAME);
            }
            has_shared_wsi = true;
        }

        let mut supports_sync_file_import = false;
        let mut supports_sync_file_export = false;
        if available_device_exts.iter().any(|ext| unsafe {
            CStr::from_ptr(ext.extension_name.as_ptr()) == ash::khr::external_semaphore_fd::NAME
        }) {
            let mut properties = vk::ExternalSemaphoreProperties::default();
            let query = vk::PhysicalDeviceExternalSemaphoreInfo::default()
                .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);
            unsafe {
                instance.get_physical_device_external_semaphore_properties(
                    physical_device,
                    &query,
                    &mut properties,
                );
            }
            supports_sync_file_import = properties
                .external_semaphore_features
                .contains(vk::ExternalSemaphoreFeatureFlags::IMPORTABLE);
            supports_sync_file_export = properties
                .external_semaphore_features
                .contains(vk::ExternalSemaphoreFeatureFlags::EXPORTABLE);
            if supports_sync_file_import || supports_sync_file_export {
                enabled_device_ext_names.push(ash::khr::external_semaphore_fd::NAME);
            }
        }
        let enabled_device_extensions: Vec<*const c_char> = enabled_device_ext_names
            .iter()
            .map(|ext| ext.as_ptr())
            .collect();
        let mut dynamic = vk::PhysicalDeviceDynamicRenderingFeatures::default();
        let mut timeline = vk::PhysicalDeviceTimelineSemaphoreFeatures::default();
        let mut ycbcr = vk::PhysicalDeviceSamplerYcbcrConversionFeatures::default();
        let mut swapchain_maintenance =
            vk::PhysicalDeviceSwapchainMaintenance1FeaturesEXT::default();
        let mut supported = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut dynamic)
            .push_next(&mut timeline)
            .push_next(&mut ycbcr);
        let swapchain_maintenance_extension = if surface_handle.is_some() {
            instance_surface_maintenance1 && has_device_extension(EXT_SWAPCHAIN_MAINTENANCE1)
        } else {
            false
        };
        if swapchain_maintenance_extension {
            supported = supported.push_next(&mut swapchain_maintenance);
        }
        unsafe {
            instance.get_physical_device_features2(physical_device, &mut supported);
        }
        if dynamic.dynamic_rendering == vk::FALSE {
            return Err(VulkanInitError::MissingExtension(
                "dynamicRendering feature".into(),
            ));
        }
        let supports_dynamic_rendering = true;
        let supports_timeline_semaphores = timeline.timeline_semaphore != vk::FALSE;
        let supports_ycbcr_conversion = ycbcr.sampler_ycbcr_conversion != vk::FALSE;
        let supports_swapchain_maintenance = swapchain_maintenance_extension
            && swapchain_maintenance.swapchain_maintenance1 != vk::FALSE;

        let family_queue_count = unsafe {
            instance.get_physical_device_queue_family_properties(physical_device)
        }
        .get(graphics_queue_family as usize)
        .map_or(1, |q| q.queue_count);
        let allocate_secondary = (has_shared_wsi
            || matches!(surface_handle, Some(VulkanSurfaceHandle::Wayland { .. })))
            && family_queue_count >= 2;
        let queue_priorities: &[f32] = if allocate_secondary {
            &[1.0f32, 0.5f32]
        } else {
            &[1.0f32]
        };
        let queue_create_info = vk::DeviceQueueCreateInfo::default()
            .queue_family_index(graphics_queue_family)
            .queue_priorities(queue_priorities);

        let queue_create_infos = [queue_create_info];

        let mut dynamic_rendering_feature = vk::PhysicalDeviceDynamicRenderingFeatures::default()
            .dynamic_rendering(supports_dynamic_rendering);
        let mut timeline_semaphore_feature = vk::PhysicalDeviceTimelineSemaphoreFeatures::default()
            .timeline_semaphore(supports_timeline_semaphores);
        let mut ycbcr_feature = vk::PhysicalDeviceSamplerYcbcrConversionFeatures::default()
            .sampler_ycbcr_conversion(supports_ycbcr_conversion);
        let mut swapchain_maintenance_feature =
            vk::PhysicalDeviceSwapchainMaintenance1FeaturesEXT::default()
                .swapchain_maintenance1(supports_swapchain_maintenance);

        let mut features2 = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut dynamic_rendering_feature)
            .push_next(&mut timeline_semaphore_feature)
            .push_next(&mut ycbcr_feature);
        if supports_swapchain_maintenance {
            features2 = features2.push_next(&mut swapchain_maintenance_feature);
        }

        let device_create_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_create_infos)
            .enabled_extension_names(&enabled_device_extensions)
            .push_next(&mut features2);

        let device = unsafe { instance.create_device(physical_device, &device_create_info, None) }?;
        let graphics_queue = unsafe { device.get_device_queue(graphics_queue_family, 0) };
        let secondary_queue =
            allocate_secondary.then(|| unsafe { device.get_device_queue(graphics_queue_family, 1) });

        let pool_info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(graphics_queue_family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let command_pool = match unsafe { device.create_command_pool(&pool_info, None) } {
            Ok(pool) => pool,
            Err(err) => {
                unsafe {
                    device.destroy_device(None);
                }
                return Err(err.into());
            }
        };

        let info = VulkanBackendInfo {
            api_version: (
                vk::api_version_major(props.api_version),
                vk::api_version_minor(props.api_version),
                vk::api_version_patch(props.api_version),
            ),
            device_name: device_name.to_owned(),
            supports_dynamic_rendering,
            supports_drm_modifiers,
            supports_dmabuf_import,
            supports_timeline_semaphores,
        };

        let (pipeline_cache, pipeline_cache_path) =
            load_pipeline_cache(&device, instance_guard.0.as_ref(), physical_device);

        Ok(Arc::new(Self {
            entry,
            instance: instance_guard
                .0
                .take()
                .expect("instance present on success path"),
            physical_device,
            device,
            graphics_queue,
            secondary_queue,
            graphics_queue_family,
            api_version: vk::API_VERSION_1_3,
            enabled_instance_extensions: filtered_instance_names,
            enabled_device_extensions: enabled_device_ext_names,
            has_shared_wsi,
            command_pool,
            supports_sync_file_import,
            supports_sync_file_export,
            supports_dmabuf_import,
            supports_drm_modifiers,
            supports_swapchain_maintenance,
            supports_ycbcr_conversion,
            device_lock: SharedDeviceLock::new(),
            command_lock: std::sync::Mutex::new(()),
            idle_commands: std::sync::Mutex::new(Vec::new()),
            staging_buffers: std::sync::Mutex::new(Vec::new()),
            vertex_buffers: std::sync::Mutex::new(Vec::new()),
            info,
            device_type,
            is_hardware,
            physical_device_properties: props,
            pipeline_cache,
            pipeline_cache_path,
            pipeline_cache_dirty: std::sync::atomic::AtomicBool::new(false),
            pipeline_cache_saving: std::sync::atomic::AtomicBool::new(false),
            _lifecycle: lifecycle,
        }))
    }

    fn select_present_device(
        instance: &Instance,
        devices: &[vk::PhysicalDevice],
        surface_api: &ash::khr::surface::Instance,
        surface: vk::SurfaceKHR,
    ) -> Result<(vk::PhysicalDevice, u32), VulkanInitError> {

        let mut ranked = hardware_devices(instance, devices)?;
        ranked.sort_by_key(|&device| {
            let device_type =
                unsafe { instance.get_physical_device_properties(device).device_type };
            device_type_rank(device_type)
        });
        for device in ranked {
            let properties = unsafe { instance.get_physical_device_properties(device) };
            if properties.api_version < vk::API_VERSION_1_3
                || properties.limits.max_push_constants_size
                    < std::mem::size_of::<super::pipeline::QuadPushConstants>() as u32
            {
                continue;
            }
            let extensions = unsafe { instance.enumerate_device_extension_properties(device)? };
            let has_extension = |wanted: &CStr| {
                extensions
                    .iter()
                    .any(|ext| unsafe { CStr::from_ptr(ext.extension_name.as_ptr()) == wanted })
            };

            if !has_extension(ash::khr::swapchain::NAME) {
                continue;
            }
            let mut dynamic = vk::PhysicalDeviceDynamicRenderingFeatures::default();
            let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut dynamic);
            unsafe { instance.get_physical_device_features2(device, &mut features) };
            if dynamic.dynamic_rendering == vk::FALSE {
                continue;
            }
            let queues = unsafe { instance.get_physical_device_queue_family_properties(device) };
            for (index, queue) in queues.iter().enumerate() {
                if queue.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                    && unsafe {
                        surface_api.get_physical_device_surface_support(
                            device,
                            index as u32,
                            surface,
                        )?
                    }
                {
                    return Ok((device, index as u32));
                }
            }
        }
        Err(VulkanInitError::NoMatchingPhysicalDevice)
    }

    fn select_physical_device(
        instance: &Instance,
        devices: &[vk::PhysicalDevice],
        drm_node: Option<&DrmNode>,
    ) -> Result<vk::PhysicalDevice, VulkanInitError> {

        let devices = hardware_devices(instance, devices)?;

        if let Some(node) = drm_node {
            if let Some(dev_path) = node.dev_path() {
                if let Ok(stat) = std::fs::metadata(&dev_path) {
                    use std::os::unix::fs::MetadataExt;
                    let rdev = stat.rdev();
                    let dev_major = major(rdev);
                    let dev_minor = minor(rdev);

                    for &pdev in &devices {
                        let mut drm_props = vk::PhysicalDeviceDrmPropertiesEXT::default();
                        let mut props2 =
                            vk::PhysicalDeviceProperties2::default().push_next(&mut drm_props);
                        unsafe { instance.get_physical_device_properties2(pdev, &mut props2) };

                        let matches_primary = drm_props.has_primary != vk::FALSE
                            && drm_props.primary_major == dev_major as i64
                            && drm_props.primary_minor == dev_minor as i64;
                        let matches_render = drm_props.has_render != vk::FALSE
                            && drm_props.render_major == dev_major as i64
                            && drm_props.render_minor == dev_minor as i64;

                        if matches_primary || matches_render {
                            debug!(
                                "matched DRM node {:?} to Vulkan device via DRM properties",
                                dev_path
                            );
                            return Ok(pdev);
                        }
                    }
                }
            }
        }

        if drm_node.is_some() {
            return Err(VulkanInitError::NoMatchingPhysicalDevice);
        }

        let mut sorted_devices = devices;
        sorted_devices.sort_by_key(|&d| {
            let props = unsafe { instance.get_physical_device_properties(d) };
            device_type_rank(props.device_type)
        });

        Ok(sorted_devices[0])
    }

    pub fn acquire_staging_buffer(&self, size: usize) -> Result<StagingBuffer, vk::Result> {
        {
            let mut pool = self.staging_buffers.lock().unwrap();
            if let Some(pos) = best_fit_buffer(&pool, size) {
                return Ok(pool.swap_remove(pos));
            }
        }
        let alloc_size = size.next_power_of_two().max(1024 * 1024);
        let device = &self.device;
        unsafe {
            let buffer = device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(alloc_size as u64)
                    .usage(vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::TRANSFER_DST)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let req = device.get_buffer_memory_requirements(buffer);
            let props = self
                .instance
                .get_physical_device_memory_properties(self.physical_device);
            let index = match pick_host_memory_type(&props, req.memory_type_bits, true)
                .or_else(|| pick_host_memory_type(&props, req.memory_type_bits, false))
            {
                Some(index) => index,
                None => {
                    device.destroy_buffer(buffer, None);
                    return Err(vk::Result::ERROR_OUT_OF_HOST_MEMORY);
                }
            };
            let memory = match device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(index),
                None,
            ) {
                Ok(memory) => memory,
                Err(err) => {
                    device.destroy_buffer(buffer, None);
                    return Err(err);
                }
            };
            if let Err(err) = device.bind_buffer_memory(buffer, memory, 0) {
                device.destroy_buffer(buffer, None);
                device.free_memory(memory, None);
                return Err(err);
            }
            Ok(StagingBuffer {
                buffer,
                memory,
                size: alloc_size,
            })
        }
    }

    pub fn release_staging_buffer(&self, staging: StagingBuffer) {
        self.release_pooled_buffer(&self.staging_buffers, staging, MAX_STAGING_POOL_BYTES);
    }

    pub fn acquire_vertex_buffer(&self, size: usize) -> Result<StagingBuffer, vk::Result> {
        {
            let mut pool = self.vertex_buffers.lock().unwrap();
            if let Some(pos) = best_fit_buffer(&pool, size) {
                return Ok(pool.swap_remove(pos));
            }
        }
        let alloc_size = size.next_power_of_two().max(64 * 1024);
        let device = &self.device;
        unsafe {
            let buffer = device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(alloc_size as u64)
                    .usage(
                        vk::BufferUsageFlags::VERTEX_BUFFER | vk::BufferUsageFlags::UNIFORM_BUFFER,
                    )
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let req = device.get_buffer_memory_requirements(buffer);
            let props = self
                .instance
                .get_physical_device_memory_properties(self.physical_device);
            let index = match pick_host_memory_type(&props, req.memory_type_bits, true)
                .or_else(|| pick_host_memory_type(&props, req.memory_type_bits, false))
            {
                Some(index) => index,
                None => {
                    device.destroy_buffer(buffer, None);
                    return Err(vk::Result::ERROR_OUT_OF_HOST_MEMORY);
                }
            };
            let memory = match device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(index),
                None,
            ) {
                Ok(memory) => memory,
                Err(err) => {
                    device.destroy_buffer(buffer, None);
                    return Err(err);
                }
            };
            if let Err(err) = device.bind_buffer_memory(buffer, memory, 0) {
                device.destroy_buffer(buffer, None);
                device.free_memory(memory, None);
                return Err(err);
            }
            Ok(StagingBuffer {
                buffer,
                memory,
                size: alloc_size,
            })
        }
    }

    pub fn write_host_buffer(&self, buf: &StagingBuffer, data: &[u8]) -> Result<(), vk::Result> {
        if data.len() > buf.size {
            return Err(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY);
        }
        unsafe {
            let ptr = self.device.map_memory(
                buf.memory,
                0,
                data.len() as u64,
                vk::MemoryMapFlags::empty(),
            )?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast::<u8>(), data.len());
            self.device.unmap_memory(buf.memory);
        }
        Ok(())
    }

    pub fn release_vertex_buffer(&self, staging: StagingBuffer) {
        self.release_pooled_buffer(&self.vertex_buffers, staging, MAX_VERTEX_POOL_BYTES);
    }

    fn release_pooled_buffer(
        &self,
        pool: &std::sync::Mutex<Vec<StagingBuffer>>,
        staging: StagingBuffer,
        max_bytes: usize,
    ) {
        let mut evicted = Vec::new();
        if staging.size <= max_bytes {
            let mut pool = pool.lock().unwrap();
            evicted = make_room_for_buffer(&mut pool, staging.size, max_bytes);
            pool.push(staging);
        } else {
            evicted.push(staging);
        }

        for buffer in evicted {
            unsafe {
                self.device.destroy_buffer(buffer.buffer, None);
                self.device.free_memory(buffer.memory, None);
            }
        }
    }

    pub fn acquire_command_fence(&self) -> Result<(vk::CommandBuffer, vk::Fence), vk::Result> {
        let pooled = self.idle_commands.lock().unwrap().pop();
        if let Some((cmd, fence)) = pooled {
            unsafe {
                let reset = self
                    .device
                    .reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty())
                    .and_then(|_| self.device.reset_fences(&[fence]));
                if let Err(err) = reset {
                    self.device.destroy_fence(fence, None);
                    self.device.free_command_buffers(self.command_pool, &[cmd]);
                    return Err(err);
                }
            }
            Ok((cmd, fence))
        } else {
            unsafe {
                let cmd = self.device.allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(self.command_pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(1),
                )?[0];
                let fence = match self
                    .device
                    .create_fence(&vk::FenceCreateInfo::default(), None)
                {
                    Ok(fence) => fence,
                    Err(err) => {
                        self.device.free_command_buffers(self.command_pool, &[cmd]);
                        return Err(err);
                    }
                };
                Ok((cmd, fence))
            }
        }
    }

    pub fn release_command_fence(&self, cmd: vk::CommandBuffer, fence: vk::Fence) {
        let mut pool = self.idle_commands.lock().unwrap();
        if pool.len() < 16 {
            pool.push((cmd, fence));
        } else {
            unsafe {
                self.device.destroy_fence(fence, None);
                self.device.free_command_buffers(self.command_pool, &[cmd]);
            }
        }
    }
}

impl Drop for VulkanContext {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            if self
                .pipeline_cache_dirty
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                self.save_pipeline_cache_to_disk();
            }
            if self.pipeline_cache != vk::PipelineCache::null() {
                self.device
                    .destroy_pipeline_cache(self.pipeline_cache, None);
            }
            for staging in self.staging_buffers.get_mut().unwrap().drain(..) {
                self.device.destroy_buffer(staging.buffer, None);
                self.device.free_memory(staging.memory, None);
            }
            for staging in self.vertex_buffers.get_mut().unwrap().drain(..) {
                self.device.destroy_buffer(staging.buffer, None);
                self.device.free_memory(staging.memory, None);
            }
            for (_, fence) in self.idle_commands.get_mut().unwrap().drain(..) {
                self.device.destroy_fence(fence, None);
            }
            self.device.destroy_command_pool(self.command_pool, None);
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

struct InstanceDropGuard(Option<Instance>);

impl Drop for InstanceDropGuard {
    fn drop(&mut self) {
        if let Some(instance) = self.0.take() {
            unsafe { instance.destroy_instance(None) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dmabuf_feedback_uses_reported_render_device_without_primary_substitution() {
        let properties = vk::PhysicalDeviceDrmPropertiesEXT::default()
            .has_primary(true)
            .has_render(true)
            .primary_major(226)
            .primary_minor(0)
            .render_major(226)
            .render_minor(137);
        let device = render_device_id(&properties).unwrap();
        assert_eq!(major(device), 226);
        assert_eq!(minor(device), 137);
    }

    #[test]
    fn dmabuf_feedback_requires_a_reported_render_node() {
        let properties = vk::PhysicalDeviceDrmPropertiesEXT::default()
            .has_primary(true)
            .primary_major(226)
            .primary_minor(0)
            .render_major(226)
            .render_minor(128);
        assert_eq!(render_device_id(&properties), None);
    }

    #[test]
    fn dmabuf_feedback_rejects_negative_or_truncated_render_device_numbers() {
        for (render_major, render_minor) in [
            (-1, 128),
            (226, -1),
            (i64::from(u32::MAX) + 1, 128),
            (226, i64::from(u32::MAX) + 1),
            (i64::MAX, i64::MAX),
        ] {
            let properties = vk::PhysicalDeviceDrmPropertiesEXT::default()
                .has_render(true)
                .render_major(render_major)
                .render_minor(render_minor);
            assert_eq!(render_device_id(&properties), None);
        }
    }

    #[test]
    fn dmabuf_feedback_device_encoding_preserves_high_component_bits() {

        let properties = vk::PhysicalDeviceDrmPropertiesEXT::default()
            .has_render(true)
            .render_major(0x1234)
            .render_minor(0x123456);
        let device = render_device_id(&properties).unwrap();
        assert_eq!(major(device), 0x1234);
        assert_eq!(minor(device), 0x123456);
    }

    fn buffer(size: usize) -> StagingBuffer {
        StagingBuffer {
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            size,
        }
    }

    #[test]
    fn pooled_buffers_choose_best_fit_and_bound_retained_memory() {
        let mut pool = vec![buffer(128), buffer(16), buffer(64)];
        assert_eq!(best_fit_buffer(&pool, 12), Some(1));
        assert_eq!(best_fit_buffer(&pool, 32), Some(2));
        assert_eq!(best_fit_buffer(&pool, 256), None);

        let evicted = make_room_for_buffer(&mut pool, 32, 128);
        assert_eq!(
            evicted.iter().map(|b| b.size).collect::<Vec<_>>(),
            vec![128]
        );
        pool.push(buffer(32));
        assert_eq!(pool.iter().map(|b| b.size).sum::<usize>(), 112);

        let mut pool = (0..MAX_BUFFER_POOL_ENTRIES).map(|_| buffer(1)).collect();
        assert_eq!(make_room_for_buffer(&mut pool, 1, 128).len(), 1);
        assert_eq!(pool.len(), MAX_BUFFER_POOL_ENTRIES - 1);
    }

    #[test]
    fn cpu_devices_are_always_software() {
        for name in [
            "Intel(R) Core(TM) i9",
            "AMD Ryzen 9",
            "Acme Graphics Engine",
            "llvmpipe",
            "",
        ] {
            assert!(
                is_software_device(name, vk::PhysicalDeviceType::CPU),
                "{name:?} reported as CPU must be software"
            );
        }
    }

    #[test]
    fn software_renderer_names_are_rejected_case_insensitively() {
        for name in [
            "llvmpipe (LLVM 17.0.6, 256 bits)",
            "LLVMPIPE",
            "Lavapipe (Mesa 24.2)",
            "LAVAPIPE",
            "softpipe",
            "Swiftshader Device (Subzero)",
            "SWIFTSHADER",
            "Software Rasterizer",
            "Mesa software rendering",
        ] {
            assert!(
                is_software_device(name, vk::PhysicalDeviceType::OTHER),
                "{name:?} must be treated as software"
            );
            assert!(
                is_software_device(name, vk::PhysicalDeviceType::DISCRETE_GPU),
                "{name:?} must be rejected regardless of the reported type"
            );
        }
    }

    #[test]
    fn real_gpu_names_remain_hardware() {
        for (name, device_type) in [
            (
                "Intel(R) Iris(R) Xe Graphics",
                vk::PhysicalDeviceType::INTEGRATED_GPU,
            ),
            (
                "AMD Radeon 780M Graphics",
                vk::PhysicalDeviceType::INTEGRATED_GPU,
            ),
            (
                "AMD Radeon RX 7900 XTX",
                vk::PhysicalDeviceType::DISCRETE_GPU,
            ),
            (
                "NVIDIA GeForce RTX 4080",
                vk::PhysicalDeviceType::DISCRETE_GPU,
            ),
            ("NVIDIA Tegra X1", vk::PhysicalDeviceType::INTEGRATED_GPU),
            ("Apple M1", vk::PhysicalDeviceType::INTEGRATED_GPU),
            ("Mesa virtio_gpu", vk::PhysicalDeviceType::VIRTUAL_GPU),
            ("Virgl (virgl)", vk::PhysicalDeviceType::VIRTUAL_GPU),
            ("Venus", vk::PhysicalDeviceType::VIRTUAL_GPU),
            ("gfxstream", vk::PhysicalDeviceType::VIRTUAL_GPU),
        ] {
            assert!(
                !is_software_device(name, device_type),
                "{name:?} is hardware and must remain eligible"
            );
        }
    }

    #[test]
    fn unknown_other_device_with_innocuous_name_stays_hardware() {
        assert!(!is_software_device(
            "Acme Graphics Engine",
            vk::PhysicalDeviceType::OTHER
        ));
    }

    #[test]
    fn hardware_device_preference_matches_policy() {
        use vk::PhysicalDeviceType as T;
        let mut types = vec![T::OTHER, T::VIRTUAL_GPU, T::INTEGRATED_GPU, T::DISCRETE_GPU];
        types.sort_by_key(|&device_type| device_type_rank(device_type));
        assert_eq!(
            types,
            vec![T::DISCRETE_GPU, T::INTEGRATED_GPU, T::VIRTUAL_GPU, T::OTHER]
        );
        assert!(device_type_rank(T::CPU) > device_type_rank(T::OTHER));
    }
}
