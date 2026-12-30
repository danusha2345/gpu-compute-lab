//! Vulkan WSI (`VK_KHR_surface`, `VK_KHR_win32_surface`, `VK_KHR_swapchain`) and
//! External Memory Win32 (`VK_KHR_external_memory_win32`) state machine.

use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::device_db::QUEUE_FAMILY_COUNT;
use crate::state::{
    ARENA_SLOT_BYTES, MAX_FENCES, MAX_IMAGES, MAX_MEMORIES, MAX_SEMAPHORES, ND_KIND_FENCE,
    ND_KIND_IMAGE, ND_KIND_MEMORY, ND_KIND_SEMAPHORE, ND_KIND_SURFACE, ND_KIND_SWAPCHAIN, VkState,
    decode_nd_handle, encode_nd_handle,
};
use crate::types::{
    VK_ERROR_DEVICE_LOST, VK_ERROR_FORMAT_NOT_SUPPORTED, VK_ERROR_INITIALIZATION_FAILED,
    VK_ERROR_INVALID_EXTERNAL_HANDLE, VK_ERROR_OUT_OF_DATE_KHR, VK_ERROR_TOO_MANY_OBJECTS,
    VK_FALSE, VK_INCOMPLETE, VK_SUCCESS, VK_TRUE, VkExtent2D, VkExtent3D, VkResult,
};

pub const MAX_SURFACES: usize = 16;
pub const MAX_SWAPCHAINS: usize = 16;
pub const MAX_SWAPCHAIN_IMAGES: usize = 8;

pub const DEFAULT_SURFACE_WIDTH: u32 = 1920;
pub const DEFAULT_SURFACE_HEIGHT: u32 = 1080;

// VkFormat (WSI supported surface formats)
pub const VK_FORMAT_R8G8B8A8_UNORM: u32 = 37;
pub const VK_FORMAT_B8G8R8A8_UNORM: u32 = 44;
pub const VK_FORMAT_A2B10G10R10_UNORM_PACK32: u32 = 64;
pub const VK_FORMAT_R16G16B16A16_SFLOAT: u32 = 97;

// VkColorSpaceKHR
pub const VK_COLOR_SPACE_SRGB_NONLINEAR_KHR: u32 = 0;

// VkPresentModeKHR
pub const VK_PRESENT_MODE_IMMEDIATE_KHR: u32 = 0;
pub const VK_PRESENT_MODE_MAILBOX_KHR: u32 = 1;
pub const VK_PRESENT_MODE_FIFO_KHR: u32 = 2;

// VkSurfaceTransformFlagBitsKHR
pub const VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR: u32 = 0x0000_0001;

// VkCompositeAlphaFlagBitsKHR
pub const VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR: u32 = 0x0000_0001;

// VkImageUsageFlagBits
pub const VK_IMAGE_USAGE_TRANSFER_SRC_BIT: u32 = 0x0000_0001;
pub const VK_IMAGE_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
pub const VK_IMAGE_USAGE_SAMPLED_BIT: u32 = 0x0000_0004;
pub const VK_IMAGE_USAGE_STORAGE_BIT: u32 = 0x0000_0008;
pub const VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT: u32 = 0x0000_0010;

// VkExternalMemoryHandleTypeFlagBits
pub const VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT: u32 = 0x0000_0002;
pub const VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_KMT_BIT: u32 = 0x0000_0004;
pub const VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D11_TEXTURE_BIT: u32 = 0x0000_0008;
pub const VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D11_TEXTURE_KMT_BIT: u32 = 0x0000_0010;
pub const VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D12_HEAP_BIT: u32 = 0x0000_0020;
pub const VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D12_RESOURCE_BIT: u32 = 0x0000_0040;

pub const SUPPORTED_WIN32_HANDLE_TYPES: u32 = VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT
    | VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_KMT_BIT
    | VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D11_TEXTURE_BIT
    | VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D11_TEXTURE_KMT_BIT
    | VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D12_HEAP_BIT
    | VK_EXTERNAL_MEMORY_HANDLE_TYPE_D3D12_RESOURCE_BIT;

// VkStructureType for WSI & External Memory Win32
pub const VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR: u32 = 1_000_001_000;
pub const VK_STRUCTURE_TYPE_PRESENT_INFO_KHR: u32 = 1_000_001_001;
pub const VK_STRUCTURE_TYPE_WIN32_SURFACE_CREATE_INFO_KHR: u32 = 1_000_009_000;
pub const VK_STRUCTURE_TYPE_MEMORY_WIN32_HANDLE_PROPERTIES_KHR: u32 = 1_000_073_003;
pub const VK_STRUCTURE_TYPE_MEMORY_GET_WIN32_HANDLE_INFO_KHR: u32 = 1_000_073_004;

pub const DIB_RGB_COLORS: u32 = 0;
pub const BI_RGB: u32 = 0;
pub const SRCCOPY: u32 = 0x00CC_0020;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct WsiRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct BitmapInfoHeader {
    pub bi_size: u32,
    pub bi_width: i32,
    pub bi_height: i32,
    pub bi_planes: u16,
    pub bi_bit_count: u16,
    pub bi_compression: u32,
    pub bi_size_image: u32,
    pub bi_x_pels_per_meter: i32,
    pub bi_y_pels_per_meter: i32,
    pub bi_clr_used: u32,
    pub bi_clr_important: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GclWsiVtable {
    pub f_is_window: Option<unsafe extern "system" fn(*mut c_void) -> i32>,
    pub f_get_client_rect: Option<unsafe extern "system" fn(*mut c_void, *mut WsiRect) -> i32>,
    pub f_get_dc: Option<unsafe extern "system" fn(*mut c_void) -> *mut c_void>,
    pub f_release_dc: Option<unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32>,
    pub f_stretch_dibits: Option<
        unsafe extern "system" fn(
            *mut c_void,
            i32,
            i32,
            i32,
            i32,
            i32,
            i32,
            i32,
            i32,
            *const c_void,
            *const c_void,
            u32,
            u32,
        ) -> i32,
    >,
    pub f_set_dibits_to_device: Option<
        unsafe extern "system" fn(
            *mut c_void,
            i32,
            i32,
            u32,
            u32,
            i32,
            i32,
            u32,
            u32,
            *const c_void,
            *const c_void,
            u32,
        ) -> i32,
    >,
}

impl GclWsiVtable {
    pub const fn empty() -> Self {
        Self {
            f_is_window: None,
            f_get_client_rect: None,
            f_get_dc: None,
            f_release_dc: None,
            f_stretch_dibits: None,
            f_set_dibits_to_device: None,
        }
    }

    #[inline]
    pub fn has_present(&self) -> bool {
        self.f_get_dc.is_some()
            && self.f_release_dc.is_some()
            && (self.f_stretch_dibits.is_some() || self.f_set_dibits_to_device.is_some())
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclVkWsiPresentStats {
    pub vtable_active: u32,
    pub blit_count: u32,
    pub vram_blit_count: u32,
    pub host_blit_count: u32,
    pub last_width: u32,
    pub last_height: u32,
    pub last_source: u32,
}

#[derive(Copy, Clone, Debug)]
pub struct PresentTargetInfo {
    pub hwnd: usize,
    pub device_ptr: *const c_void,
    pub mem_handle: u64,
    pub mem_offset: u64,
    pub host_ptr: *mut u8,
    pub host_cap: usize,
    pub width: u32,
    pub height: u32,
    pub format: u32,
}

struct WsiHostState {
    active: bool,
    vt: GclWsiVtable,
    blit_count: u32,
    vram_blit_count: u32,
    host_blit_count: u32,
    last_width: u32,
    last_height: u32,
    last_source: u32,
}

impl WsiHostState {
    const fn new() -> Self {
        Self {
            active: false,
            vt: GclWsiVtable::empty(),
            blit_count: 0,
            vram_blit_count: 0,
            host_blit_count: 0,
            last_width: 0,
            last_height: 0,
            last_source: 0,
        }
    }
}

pub struct GlobalWsiState {
    lock: AtomicBool,
    inner: UnsafeCell<WsiHostState>,
}

unsafe impl Sync for GlobalWsiState {}

impl GlobalWsiState {
    pub const fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            inner: UnsafeCell::new(WsiHostState::new()),
        }
    }

    #[inline]
    fn with_lock<R, F: FnOnce(&mut WsiHostState) -> R>(&self, f: F) -> R {
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let res = f(unsafe { &mut *self.inner.get() });
        self.lock.store(false, Ordering::Release);
        res
    }

    pub fn set_vtable(&self, vt: &GclWsiVtable) -> bool {
        if !vt.has_present() {
            return false;
        }
        self.with_lock(|s| {
            s.vt = *vt;
            s.active = true;
        });
        true
    }

    pub fn stats(&self) -> GclVkWsiPresentStats {
        self.with_lock(|s| GclVkWsiPresentStats {
            vtable_active: u32::from(s.active),
            blit_count: s.blit_count,
            vram_blit_count: s.vram_blit_count,
            host_blit_count: s.host_blit_count,
            last_width: s.last_width,
            last_height: s.last_height,
            last_source: s.last_source,
        })
    }

    pub fn is_live_window(&self, hwnd: usize) -> bool {
        if hwnd == 0 {
            return false;
        }
        let vt_opt = self.with_lock(|s| if s.active { Some(s.vt) } else { None });
        let Some(vt) = vt_opt else {
            return false;
        };
        let Some(f_is_win) = vt.f_is_window else {
            return false;
        };
        unsafe { f_is_win(hwnd as *mut c_void) != 0 }
    }

    pub fn query_window_client_size(&self, hwnd: usize) -> Option<(u32, u32)> {
        if hwnd == 0 {
            return None;
        }
        let vt_opt = self.with_lock(|s| if s.active { Some(s.vt) } else { None });
        let vt = vt_opt?;
        if let Some(f_is_win) = vt.f_is_window {
            if unsafe { f_is_win(hwnd as *mut c_void) } == 0 {
                return None;
            }
        } else {
            return None;
        }
        let f_rect = vt.f_get_client_rect?;
        let mut rc = WsiRect::default();
        if unsafe { f_rect(hwnd as *mut c_void, &mut rc) } != 0
            && rc.right > rc.left
            && rc.bottom > rc.top
        {
            Some(((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32))
        } else {
            None
        }
    }

    pub fn blit_bgra8_to_hwnd(
        &self,
        hwnd: usize,
        bgra_ptr: *const u8,
        width: u32,
        height: u32,
        from_vram: bool,
    ) -> bool {
        if hwnd == 0 || bgra_ptr.is_null() || width == 0 || height == 0 {
            return false;
        }
        let vt_opt = self.with_lock(|s| if s.active { Some(s.vt) } else { None });
        let Some(vt) = vt_opt else {
            return false;
        };
        if let Some(f_is_win) = vt.f_is_window {
            if unsafe { f_is_win(hwnd as *mut c_void) } == 0 {
                return false;
            }
        } else {
            return false;
        }
        let (Some(f_get_dc), Some(f_rel_dc)) = (vt.f_get_dc, vt.f_release_dc) else {
            return false;
        };

        let mut dst_w = width;
        let mut dst_h = height;
        if let Some(f_rect) = vt.f_get_client_rect {
            let mut rc = WsiRect::default();
            if unsafe { f_rect(hwnd as *mut c_void, &mut rc) } != 0
                && rc.right > rc.left
                && rc.bottom > rc.top
            {
                dst_w = (rc.right - rc.left) as u32;
                dst_h = (rc.bottom - rc.top) as u32;
            }
        }

        let hdc = unsafe { f_get_dc(hwnd as *mut c_void) };
        if hdc.is_null() {
            return false;
        }

        let bmi = BitmapInfoHeader {
            bi_size: core::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: width as i32,
            bi_height: -(height as i32), // top-down DIB
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: BI_RGB,
            bi_size_image: width.saturating_mul(height).saturating_mul(4),
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        };
        let bmi_ptr = (&bmi as *const BitmapInfoHeader) as *const c_void;
        let bits_ptr = bgra_ptr as *const c_void;

        let drawn = if dst_w == width && dst_h == height {
            if let Some(f_set) = vt.f_set_dibits_to_device {
                unsafe {
                    f_set(
                        hdc,
                        0,
                        0,
                        width,
                        height,
                        0,
                        0,
                        0,
                        height,
                        bits_ptr,
                        bmi_ptr,
                        DIB_RGB_COLORS,
                    )
                }
            } else if let Some(f_stretch) = vt.f_stretch_dibits {
                unsafe {
                    f_stretch(
                        hdc,
                        0,
                        0,
                        dst_w as i32,
                        dst_h as i32,
                        0,
                        0,
                        width as i32,
                        height as i32,
                        bits_ptr,
                        bmi_ptr,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    )
                }
            } else {
                0
            }
        } else if let Some(f_stretch) = vt.f_stretch_dibits {
            unsafe {
                f_stretch(
                    hdc,
                    0,
                    0,
                    dst_w as i32,
                    dst_h as i32,
                    0,
                    0,
                    width as i32,
                    height as i32,
                    bits_ptr,
                    bmi_ptr,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                )
            }
        } else if let Some(f_set) = vt.f_set_dibits_to_device {
            unsafe {
                f_set(
                    hdc,
                    0,
                    0,
                    width,
                    height,
                    0,
                    0,
                    0,
                    height,
                    bits_ptr,
                    bmi_ptr,
                    DIB_RGB_COLORS,
                )
            }
        } else {
            0
        };

        unsafe {
            let _ = f_rel_dc(hwnd as *mut c_void, hdc);
        }

        if drawn != 0 {
            self.with_lock(|s| {
                s.blit_count = s.blit_count.wrapping_add(1);
                if from_vram {
                    s.vram_blit_count = s.vram_blit_count.wrapping_add(1);
                    s.last_source = 1;
                } else {
                    s.host_blit_count = s.host_blit_count.wrapping_add(1);
                    s.last_source = 2;
                }
                s.last_width = width;
                s.last_height = height;
            });
            true
        } else {
            false
        }
    }
}

pub static GLOBAL_WSI: GlobalWsiState = GlobalWsiState::new();

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_vk_set_wsi_vtable(vtable: *const GclWsiVtable) -> u32 {
    if vtable.is_null() {
        return 0;
    }
    u32::from(GLOBAL_WSI.set_vtable(unsafe { &*vtable }))
}

/// Converts a `width x height` 4-bpp image buffer into top-down `BGRA8` order
/// suitable for a Win32 `BI_RGB` 32-bit DIB with negative `biHeight`.
pub fn convert_pixels_to_bgra8_topdown(
    src: &[u8],
    dst: &mut [u8],
    width: u32,
    height: u32,
    format: u32,
) -> usize {
    let pixel_count = (width as usize).saturating_mul(height as usize);
    let max_px = (src.len() / 4).min(dst.len() / 4);
    let count = pixel_count.min(max_px);
    if format == VK_FORMAT_B8G8R8A8_UNORM {
        let bytes = count * 4;
        unsafe {
            ptr::copy_nonoverlapping(src.as_ptr(), dst.as_mut_ptr(), bytes);
        }
    } else {
        let mut i = 0usize;
        while i < count {
            let base = i * 4;
            dst[base] = src[base + 2]; // B
            dst[base + 1] = src[base + 1]; // G
            dst[base + 2] = src[base]; // R
            dst[base + 3] = src[base + 3]; // A
            i += 1;
        }
    }
    count
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VkSurfaceFormatKHR {
    pub format: u32,
    pub color_space: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VkSurfaceCapabilitiesKHR {
    pub min_image_count: u32,
    pub max_image_count: u32,
    pub current_extent: VkExtent2D,
    pub min_image_extent: VkExtent2D,
    pub max_image_extent: VkExtent2D,
    pub max_image_array_layers: u32,
    pub supported_transforms: u32,
    pub current_transform: u32,
    pub supported_composite_alpha: u32,
    pub supported_usage_flags: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct VkMemoryWin32HandlePropertiesKHR {
    pub s_type: u32,
    pub p_next: *mut c_void,
    pub memory_type_bits: u32,
}

impl Default for VkMemoryWin32HandlePropertiesKHR {
    fn default() -> Self {
        Self {
            s_type: VK_STRUCTURE_TYPE_MEMORY_WIN32_HANDLE_PROPERTIES_KHR,
            p_next: core::ptr::null_mut(),
            memory_type_bits: 0,
        }
    }
}

pub const SUPPORTED_SURFACE_FORMATS: [VkSurfaceFormatKHR; 4] = [
    VkSurfaceFormatKHR {
        format: VK_FORMAT_B8G8R8A8_UNORM,
        color_space: VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
    },
    VkSurfaceFormatKHR {
        format: VK_FORMAT_R8G8B8A8_UNORM,
        color_space: VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
    },
    VkSurfaceFormatKHR {
        format: VK_FORMAT_A2B10G10R10_UNORM_PACK32,
        color_space: VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
    },
    VkSurfaceFormatKHR {
        format: VK_FORMAT_R16G16B16A16_SFLOAT,
        color_space: VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
    },
];

pub const SUPPORTED_PRESENT_MODES: [u32; 3] = [
    VK_PRESENT_MODE_FIFO_KHR,
    VK_PRESENT_MODE_IMMEDIATE_KHR,
    VK_PRESENT_MODE_MAILBOX_KHR,
];

#[inline]
pub const fn is_supported_surface_format(format: u32) -> bool {
    matches!(
        format,
        VK_FORMAT_B8G8R8A8_UNORM
            | VK_FORMAT_R8G8B8A8_UNORM
            | VK_FORMAT_A2B10G10R10_UNORM_PACK32
            | VK_FORMAT_R16G16B16A16_SFLOAT
    )
}

#[inline]
pub const fn is_supported_present_mode(mode: u32) -> bool {
    matches!(
        mode,
        VK_PRESENT_MODE_FIFO_KHR | VK_PRESENT_MODE_IMMEDIATE_KHR | VK_PRESENT_MODE_MAILBOX_KHR
    )
}

#[inline]
pub const fn is_supported_win32_handle_type(handle_type: u32) -> bool {
    handle_type.is_power_of_two() && (handle_type & SUPPORTED_WIN32_HANDLE_TYPES) != 0
}

#[derive(Copy, Clone)]
pub struct SurfaceSlot {
    pub active: bool,
    pub generation: u32,
    pub instance_slot: usize,
    pub hinstance: usize,
    pub hwnd: usize,
    pub width: u32,
    pub height: u32,
}

impl SurfaceSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            instance_slot: 0,
            hinstance: 0,
            hwnd: 0,
            width: DEFAULT_SURFACE_WIDTH,
            height: DEFAULT_SURFACE_HEIGHT,
        }
    }
}

#[derive(Copy, Clone)]
pub struct SwapchainSlot {
    pub active: bool,
    pub generation: u32,
    pub device_slot: usize,
    pub surface_handle: u64,
    pub format: u32,
    pub color_space: u32,
    pub present_mode: u32,
    pub extent: VkExtent2D,
    pub image_count: u32,
    pub images: [u64; MAX_SWAPCHAIN_IMAGES],
    pub image_acquired: [bool; MAX_SWAPCHAIN_IMAGES],
    pub next_acquire_index: u32,
    pub acquire_count: u64,
    pub present_count: u64,
}

impl SwapchainSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            device_slot: 0,
            surface_handle: 0,
            format: VK_FORMAT_B8G8R8A8_UNORM,
            color_space: VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
            present_mode: VK_PRESENT_MODE_FIFO_KHR,
            extent: VkExtent2D {
                width: DEFAULT_SURFACE_WIDTH,
                height: DEFAULT_SURFACE_HEIGHT,
            },
            image_count: 0,
            images: [0u64; MAX_SWAPCHAIN_IMAGES],
            image_acquired: [false; MAX_SWAPCHAIN_IMAGES],
            next_acquire_index: 0,
            acquire_count: 0,
            present_count: 0,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SwapchainStats {
    pub image_count: u32,
    pub next_acquire_index: u32,
    pub acquire_count: u64,
    pub present_count: u64,
}

pub struct WsiState {
    pub surfaces: [SurfaceSlot; MAX_SURFACES],
    pub swapchains: [SwapchainSlot; MAX_SWAPCHAINS],
}

impl WsiState {
    pub const fn new() -> Self {
        Self {
            surfaces: [SurfaceSlot::empty(); MAX_SURFACES],
            swapchains: [SwapchainSlot::empty(); MAX_SWAPCHAINS],
        }
    }
}

impl VkState {
    fn validate_surface(&self, surface: u64, expected_instance: Option<usize>) -> Option<usize> {
        let (slot, generation) = decode_nd_handle(surface, ND_KIND_SURFACE)?;
        if slot >= MAX_SURFACES {
            return None;
        }
        let s = &self.wsi.surfaces[slot];
        if !s.active || s.generation != generation {
            return None;
        }
        if let Some(inst_slot) = expected_instance {
            if s.instance_slot != inst_slot {
                return None;
            }
        }
        Some(slot)
    }

    fn validate_swapchain(&self, swapchain: u64, dev_slot: usize) -> Option<usize> {
        let (slot, generation) = decode_nd_handle(swapchain, ND_KIND_SWAPCHAIN)?;
        if slot >= MAX_SWAPCHAINS {
            return None;
        }
        let sc = &self.wsi.swapchains[slot];
        if !sc.active || sc.generation != generation || sc.device_slot != dev_slot {
            return None;
        }
        Some(slot)
    }

    pub fn create_win32_surface(
        &mut self,
        instance: *const c_void,
        hinstance: usize,
        hwnd: usize,
        width: u32,
        height: u32,
        out_surface: *mut u64,
    ) -> VkResult {
        let Some(inst_slot) = self.validate_instance(instance) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        if out_surface.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        for slot in 0..MAX_SURFACES {
            if !self.wsi.surfaces[slot].active {
                let generation = self.wsi.surfaces[slot].generation.wrapping_add(1).max(1);
                self.wsi.surfaces[slot] = SurfaceSlot {
                    active: true,
                    generation,
                    instance_slot: inst_slot,
                    hinstance,
                    hwnd,
                    width: if width > 0 { width } else { DEFAULT_SURFACE_WIDTH },
                    height: if height > 0 { height } else { DEFAULT_SURFACE_HEIGHT },
                };
                unsafe {
                    *out_surface = encode_nd_handle(ND_KIND_SURFACE, slot, generation);
                }
                return VK_SUCCESS;
            }
        }
        VK_ERROR_TOO_MANY_OBJECTS
    }

    pub fn destroy_surface(&mut self, instance: *const c_void, surface: u64) {
        let Some(inst_slot) = self.validate_instance(instance) else {
            return;
        };
        if let Some(slot) = self.validate_surface(surface, Some(inst_slot)) {
            self.wsi.surfaces[slot].active = false;
        }
    }

    pub fn get_physical_device_surface_support(
        &self,
        phys: *const c_void,
        queue_family_index: u32,
        surface: u64,
        out_supported: *mut u32,
    ) -> VkResult {
        let Some((inst_slot, _)) = self.validate_physical_device(phys) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        if out_supported.is_null() || queue_family_index >= QUEUE_FAMILY_COUNT as u32 {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        if self.validate_surface(surface, Some(inst_slot)).is_none() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        // Graphics (0) and Async Compute (1) queue families support WSI presentation
        let supported = if queue_family_index <= 1 {
            VK_TRUE
        } else {
            VK_FALSE
        };
        unsafe {
            *out_supported = supported;
        }
        VK_SUCCESS
    }

    pub fn get_physical_device_surface_capabilities(
        &self,
        phys: *const c_void,
        surface: u64,
        out_caps: *mut VkSurfaceCapabilitiesKHR,
    ) -> VkResult {
        let Some((inst_slot, _)) = self.validate_physical_device(phys) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        if out_caps.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let Some(surf_slot) = self.validate_surface(surface, Some(inst_slot)) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        let surf = &self.wsi.surfaces[surf_slot];
        let (surf_w, surf_h) = GLOBAL_WSI
            .query_window_client_size(surf.hwnd)
            .unwrap_or((surf.width, surf.height));
        unsafe {
            *out_caps = VkSurfaceCapabilitiesKHR {
                min_image_count: 2,
                max_image_count: MAX_SWAPCHAIN_IMAGES as u32,
                current_extent: VkExtent2D {
                    width: surf_w,
                    height: surf_h,
                },
                min_image_extent: VkExtent2D {
                    width: 1,
                    height: 1,
                },
                max_image_extent: VkExtent2D {
                    width: 16384,
                    height: 16384,
                },
                max_image_array_layers: 1,
                supported_transforms: VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR,
                current_transform: VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR,
                supported_composite_alpha: VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR,
                supported_usage_flags: VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT
                    | VK_IMAGE_USAGE_TRANSFER_SRC_BIT
                    | VK_IMAGE_USAGE_TRANSFER_DST_BIT
                    | VK_IMAGE_USAGE_SAMPLED_BIT
                    | VK_IMAGE_USAGE_STORAGE_BIT,
            };
        }
        VK_SUCCESS
    }

    pub fn get_physical_device_surface_formats(
        &self,
        phys: *const c_void,
        surface: u64,
        count_ptr: *mut u32,
        out_formats: *mut VkSurfaceFormatKHR,
    ) -> VkResult {
        let Some((inst_slot, _)) = self.validate_physical_device(phys) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        if count_ptr.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        if self.validate_surface(surface, Some(inst_slot)).is_none() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let total = SUPPORTED_SURFACE_FORMATS.len() as u32;
        if out_formats.is_null() {
            unsafe {
                *count_ptr = total;
            }
            return VK_SUCCESS;
        }
        let cap = unsafe { *count_ptr } as usize;
        let to_write = cap.min(SUPPORTED_SURFACE_FORMATS.len());
        for i in 0..to_write {
            unsafe {
                *out_formats.add(i) = SUPPORTED_SURFACE_FORMATS[i];
            }
        }
        unsafe {
            *count_ptr = to_write as u32;
        }
        if cap < SUPPORTED_SURFACE_FORMATS.len() {
            VK_INCOMPLETE
        } else {
            VK_SUCCESS
        }
    }

    pub fn get_physical_device_surface_present_modes(
        &self,
        phys: *const c_void,
        surface: u64,
        count_ptr: *mut u32,
        out_modes: *mut u32,
    ) -> VkResult {
        let Some((inst_slot, _)) = self.validate_physical_device(phys) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        if count_ptr.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        if self.validate_surface(surface, Some(inst_slot)).is_none() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let total = SUPPORTED_PRESENT_MODES.len() as u32;
        if out_modes.is_null() {
            unsafe {
                *count_ptr = total;
            }
            return VK_SUCCESS;
        }
        let cap = unsafe { *count_ptr } as usize;
        let to_write = cap.min(SUPPORTED_PRESENT_MODES.len());
        for i in 0..to_write {
            unsafe {
                *out_modes.add(i) = SUPPORTED_PRESENT_MODES[i];
            }
        }
        unsafe {
            *count_ptr = to_write as u32;
        }
        if cap < SUPPORTED_PRESENT_MODES.len() {
            VK_INCOMPLETE
        } else {
            VK_SUCCESS
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_swapchain(
        &mut self,
        device: *const c_void,
        surface: u64,
        min_image_count: u32,
        image_format: u32,
        image_color_space: u32,
        width: u32,
        height: u32,
        image_usage: u32,
        present_mode: u32,
        out_swapchain: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_swapchain.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let Some(surf_slot) = self.validate_surface(surface, None) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        let fmt = if image_format == 0 {
            VK_FORMAT_B8G8R8A8_UNORM
        } else {
            image_format
        };
        if !is_supported_surface_format(fmt) {
            return VK_ERROR_FORMAT_NOT_SUPPORTED;
        }
        if !is_supported_present_mode(present_mode) {
            return VK_ERROR_INITIALIZATION_FAILED;
        }

        let surf_w = self.wsi.surfaces[surf_slot].width;
        let surf_h = self.wsi.surfaces[surf_slot].height;
        let extent = VkExtent2D {
            width: if width > 0 { width } else { surf_w },
            height: if height > 0 { height } else { surf_h },
        };
        let img_count = if min_image_count < 2 {
            2
        } else if min_image_count > MAX_SWAPCHAIN_IMAGES as u32 {
            MAX_SWAPCHAIN_IMAGES as u32
        } else {
            min_image_count
        };
        let usage = if image_usage == 0 {
            VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT
        } else {
            image_usage
        };

        let mut free_slot = None;
        for slot in 0..MAX_SWAPCHAINS {
            if !self.wsi.swapchains[slot].active {
                free_slot = Some(slot);
                break;
            }
        }
        let Some(sc_slot) = free_slot else {
            return VK_ERROR_TOO_MANY_OBJECTS;
        };

        let mut images = [0u64; MAX_SWAPCHAIN_IMAGES];
        for i in 0..(img_count as usize) {
            let rc = self.create_image(
                device,
                1, // VK_IMAGE_TYPE_2D
                fmt,
                VkExtent3D {
                    width: extent.width,
                    height: extent.height,
                    depth: 1,
                },
                1,
                1,
                usage,
                &mut images[i],
            );
            if rc != VK_SUCCESS {
                for j in 0..i {
                    self.destroy_image(device, images[j]);
                }
                return rc;
            }
        }

        let generation = self.wsi.swapchains[sc_slot]
            .generation
            .wrapping_add(1)
            .max(1);
        self.wsi.swapchains[sc_slot] = SwapchainSlot {
            active: true,
            generation,
            device_slot: dev_slot,
            surface_handle: surface,
            format: fmt,
            color_space: image_color_space,
            present_mode,
            extent,
            image_count: img_count,
            images,
            image_acquired: [false; MAX_SWAPCHAIN_IMAGES],
            next_acquire_index: 0,
            acquire_count: 0,
            present_count: 0,
        };
        unsafe {
            *out_swapchain = encode_nd_handle(ND_KIND_SWAPCHAIN, sc_slot, generation);
        }
        VK_SUCCESS
    }

    pub fn destroy_swapchain(&mut self, device: *const c_void, swapchain: u64) {
        let Some(dev_slot) = self.validate_device(device) else {
            return;
        };
        let Some(sc_slot) = self.validate_swapchain(swapchain, dev_slot) else {
            return;
        };
        let count = self.wsi.swapchains[sc_slot].image_count as usize;
        let imgs = self.wsi.swapchains[sc_slot].images;
        self.wsi.swapchains[sc_slot].active = false;
        for i in 0..count.min(MAX_SWAPCHAIN_IMAGES) {
            if imgs[i] != 0 {
                self.destroy_image(device, imgs[i]);
            }
        }
    }

    pub fn get_swapchain_images(
        &self,
        device: *const c_void,
        swapchain: u64,
        count_ptr: *mut u32,
        out_images: *mut u64,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if count_ptr.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let Some(sc_slot) = self.validate_swapchain(swapchain, dev_slot) else {
            return VK_ERROR_OUT_OF_DATE_KHR;
        };
        let sc = &self.wsi.swapchains[sc_slot];
        let total = sc.image_count;
        if out_images.is_null() {
            unsafe {
                *count_ptr = total;
            }
            return VK_SUCCESS;
        }
        let cap = unsafe { *count_ptr } as usize;
        let to_write = cap.min(total as usize);
        for i in 0..to_write {
            unsafe {
                *out_images.add(i) = sc.images[i];
            }
        }
        unsafe {
            *count_ptr = to_write as u32;
        }
        if cap < total as usize {
            VK_INCOMPLETE
        } else {
            VK_SUCCESS
        }
    }

    pub fn acquire_next_image(
        &mut self,
        device: *const c_void,
        swapchain: u64,
        semaphore: u64,
        fence: u64,
        out_image_index: *mut u32,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_image_index.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        let Some(sc_slot) = self.validate_swapchain(swapchain, dev_slot) else {
            return VK_ERROR_OUT_OF_DATE_KHR;
        };
        let count = self.wsi.swapchains[sc_slot].image_count;
        if count == 0 {
            return VK_ERROR_OUT_OF_DATE_KHR;
        }

        // Validate optional semaphore and fence before mutating state
        let sem_slot = if semaphore != 0 {
            let Some((sslot, sgen)) = decode_nd_handle(semaphore, ND_KIND_SEMAPHORE) else {
                return VK_ERROR_DEVICE_LOST;
            };
            if sslot >= MAX_SEMAPHORES {
                return VK_ERROR_DEVICE_LOST;
            }
            let s = &self.semaphores[sslot];
            if !s.active || s.generation != sgen || s.device_slot != dev_slot {
                return VK_ERROR_DEVICE_LOST;
            }
            Some(sslot)
        } else {
            None
        };

        let fence_slot = if fence != 0 {
            let Some((fslot, fgen)) = decode_nd_handle(fence, ND_KIND_FENCE) else {
                return VK_ERROR_DEVICE_LOST;
            };
            if fslot >= MAX_FENCES {
                return VK_ERROR_DEVICE_LOST;
            }
            let f = &self.fences[fslot];
            if !f.active || f.generation != fgen || f.device_slot != dev_slot {
                return VK_ERROR_DEVICE_LOST;
            }
            Some(fslot)
        } else {
            None
        };

        let sc = &mut self.wsi.swapchains[sc_slot];
        let idx = sc.next_acquire_index % count;
        sc.next_acquire_index = (idx + 1) % count;
        sc.image_acquired[idx as usize] = true;
        sc.acquire_count += 1;

        if let Some(sslot) = sem_slot {
            self.semaphores[sslot].signaled = true;
        }
        if let Some(fslot) = fence_slot {
            self.fences[fslot].signaled = true;
        }

        unsafe {
            *out_image_index = idx;
        }
        VK_SUCCESS
    }

    pub fn queue_present(
        &mut self,
        queue: *const c_void,
        wait_sem_count: u32,
        wait_sems: *const u64,
        swapchain_count: u32,
        swapchains: *const u64,
        image_indices: *const u32,
        results: *mut VkResult,
    ) -> VkResult {
        let Some((dev_slot, _)) = self.validate_queue(queue) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if swapchain_count == 0 || swapchains.is_null() || image_indices.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }

        if wait_sem_count > 0 && !wait_sems.is_null() {
            for i in 0..(wait_sem_count as usize) {
                let sh = unsafe { *wait_sems.add(i) };
                if let Some((sslot, sgen)) = decode_nd_handle(sh, ND_KIND_SEMAPHORE) {
                    if sslot < MAX_SEMAPHORES {
                        let s = &mut self.semaphores[sslot];
                        if s.active && s.generation == sgen && s.device_slot == dev_slot {
                            s.signaled = false;
                        }
                    }
                }
            }
        }

        let mut overall = VK_SUCCESS;
        for i in 0..(swapchain_count as usize) {
            let sc_handle = unsafe { *swapchains.add(i) };
            let img_idx = unsafe { *image_indices.add(i) };
            let rc = if let Some(sc_slot) = self.validate_swapchain(sc_handle, dev_slot) {
                let sc = &mut self.wsi.swapchains[sc_slot];
                if img_idx < sc.image_count {
                    sc.image_acquired[img_idx as usize] = false;
                    sc.present_count += 1;
                    VK_SUCCESS
                } else {
                    VK_ERROR_OUT_OF_DATE_KHR
                }
            } else {
                VK_ERROR_OUT_OF_DATE_KHR
            };
            if !results.is_null() {
                unsafe {
                    *results.add(i) = rc;
                }
            }
            if overall == VK_SUCCESS && rc != VK_SUCCESS {
                overall = rc;
            }
        }
        overall
    }

    pub fn swapchain_stats(
        &self,
        device: *const c_void,
        swapchain: u64,
    ) -> Option<SwapchainStats> {
        let dev_slot = self.validate_device(device)?;
        let sc_slot = self.validate_swapchain(swapchain, dev_slot)?;
        let sc = &self.wsi.swapchains[sc_slot];
        Some(SwapchainStats {
            image_count: sc.image_count,
            next_acquire_index: sc.next_acquire_index,
            acquire_count: sc.acquire_count,
            present_count: sc.present_count,
        })
    }

    pub fn get_present_target(
        &self,
        queue: *const c_void,
        swapchain: u64,
        image_index: u32,
    ) -> Option<PresentTargetInfo> {
        let (dev_slot, _) = self.validate_queue(queue)?;
        let sc_slot = self.validate_swapchain(swapchain, dev_slot)?;
        let sc = &self.wsi.swapchains[sc_slot];
        if image_index >= sc.image_count {
            return None;
        }
        let (surf_slot, surf_gen) = decode_nd_handle(sc.surface_handle, ND_KIND_SURFACE)?;
        if surf_slot >= MAX_SURFACES {
            return None;
        }
        let surf = &self.wsi.surfaces[surf_slot];
        if !surf.active || surf.generation != surf_gen || surf.hwnd == 0 {
            return None;
        }
        let img_handle = sc.images[image_index as usize];
        let (islot, igen) = decode_nd_handle(img_handle, ND_KIND_IMAGE)?;
        if islot >= MAX_IMAGES {
            return None;
        }
        let im = &self.images[islot];
        if !im.active || im.generation != igen || im.device_slot != dev_slot {
            return None;
        }
        let (mslot, mgen) = decode_nd_handle(im.mem_handle, ND_KIND_MEMORY)?;
        if mslot >= MAX_MEMORIES {
            return None;
        }
        let m = &self.memories[mslot];
        if !m.active || m.generation != mgen || m.device_slot != dev_slot {
            return None;
        }
        let (host_ptr, host_cap) = if !m.external_ptr.is_null() {
            (m.external_ptr, m.external_cap)
        } else {
            (self.arena[mslot].as_ptr() as *mut u8, ARENA_SLOT_BYTES)
        };
        let width = if im.extent.width > 0 {
            im.extent.width.min(sc.extent.width)
        } else {
            sc.extent.width
        };
        let height = if im.extent.height > 0 {
            im.extent.height.min(sc.extent.height)
        } else {
            sc.extent.height
        };
        let format = if im.format != 0 { im.format } else { sc.format };
        let device_ptr = (&self.devices[dev_slot].header as *const crate::types::VkDispatchHeader)
            as *const c_void;
        Some(PresentTargetInfo {
            hwnd: surf.hwnd,
            device_ptr,
            mem_handle: im.mem_handle,
            mem_offset: im.mem_offset,
            host_ptr,
            host_cap,
            width,
            height,
            format,
        })
    }

    pub fn get_memory_win32_handle(
        &self,
        device: *const c_void,
        memory: u64,
        handle_type: u32,
        out_handle: *mut *mut c_void,
    ) -> VkResult {
        let Some(dev_slot) = self.validate_device(device) else {
            return VK_ERROR_DEVICE_LOST;
        };
        if out_handle.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        if !is_supported_win32_handle_type(handle_type) {
            return VK_ERROR_INVALID_EXTERNAL_HANDLE;
        }
        let Some((mslot, mgen)) = decode_nd_handle(memory, ND_KIND_MEMORY) else {
            return VK_ERROR_INVALID_EXTERNAL_HANDLE;
        };
        if mslot >= MAX_MEMORIES {
            return VK_ERROR_INVALID_EXTERNAL_HANDLE;
        }
        let mem = &self.memories[mslot];
        if !mem.active || mem.generation != mgen || mem.device_slot != dev_slot {
            return VK_ERROR_INVALID_EXTERNAL_HANDLE;
        }
        // Encode a deterministic non-null Win32 interop handle token; the C ICD
        // wrapper upgrades OPAQUE_WIN32_BIT to an OS file-mapping HANDLE for CloseHandle safety.
        let token = 0x4743_0000usize | (((mslot + 1) & 0xFF) << 8) | ((handle_type as usize) & 0xFF);
        unsafe {
            *out_handle = token as *mut c_void;
        }
        VK_SUCCESS
    }

    pub fn get_memory_win32_handle_properties(
        &self,
        device: *const c_void,
        handle_type: u32,
        handle: *const c_void,
        out_props: *mut VkMemoryWin32HandlePropertiesKHR,
    ) -> VkResult {
        if self.validate_device(device).is_none() {
            return VK_ERROR_DEVICE_LOST;
        }
        if out_props.is_null() {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        if handle.is_null() || !is_supported_win32_handle_type(handle_type) {
            return VK_ERROR_INVALID_EXTERNAL_HANDLE;
        }
        unsafe {
            (*out_props).s_type = VK_STRUCTURE_TYPE_MEMORY_WIN32_HANDLE_PROPERTIES_KHR;
            // All 4 memory types (device-local, host-visible/coherent, cached, device+host)
            // are compatible with zero-copy Vulkan <-> CUDA/D3D11 Win32 handle import.
            (*out_props).memory_type_bits = 0x0F;
        }
        VK_SUCCESS
    }
}
