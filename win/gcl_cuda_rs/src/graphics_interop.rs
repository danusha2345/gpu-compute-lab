//! `#![no_std]` CUDA Graphics Interop resource table and deterministic Windows
//! adapter LUID synthesis.
//!
//! Provides:
//! - `make_device_luid(domain, bus, dev, func, ordinal)` — deterministic 8-byte
//!   Windows `LUID` (`LowPart`, `HighPart`) matching WDDM/DXGI expectations
//!   (non-zero, positive `HighPart`, collision-free across PCI BDF + ordinal).
//! - OpenGL image target validation (`is_valid_gl_image_target`) covering all
//!   CUDA-registered OpenGL texture and renderbuffer targets (`GL_TEXTURE_2D`,
//!   `GL_TEXTURE_RECTANGLE`, `GL_TEXTURE_3D`, `GL_TEXTURE_2D_ARRAY`,
//!   `GL_TEXTURE_CUBE_MAP`, `GL_TEXTURE_CUBE_MAP_ARRAY`, multisample targets,
//!   and `GL_RENDERBUFFER`).
//! - `GraphicsResourceTable` (capacity 512, wrapped in `SpinLock` in `ffi.rs`)
//!   for registering, configuring map flags, atomically mapping/unmapping,
//!   unregistering, and querying mapped device pointers / subresource arrays.

pub const CUDA_SUCCESS: u32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: u32 = 1;
pub const CUDA_ERROR_OUT_OF_MEMORY: u32 = 2;
pub const CUDA_ERROR_ALREADY_MAPPED: u32 = 208;
pub const CUDA_ERROR_NOT_MAPPED: u32 = 211;
pub const CUDA_ERROR_NOT_MAPPED_AS_ARRAY: u32 = 212;
pub const CUDA_ERROR_NOT_MAPPED_AS_POINTER: u32 = 213;
pub const CUDA_ERROR_INVALID_HANDLE: u32 = 400;

pub const CU_GRAPHICS_MAP_RESOURCE_FLAGS_NONE: u32 = 0;
pub const CU_GRAPHICS_MAP_RESOURCE_FLAGS_READ_ONLY: u32 = 1;
pub const CU_GRAPHICS_MAP_RESOURCE_FLAGS_WRITE_DISCARD: u32 = 2;

pub const CU_GRAPHICS_REGISTER_FLAGS_NONE: u32 = 0x00;
pub const CU_GRAPHICS_REGISTER_FLAGS_READ_ONLY: u32 = 0x01;
pub const CU_GRAPHICS_REGISTER_FLAGS_WRITE_DISCARD: u32 = 0x02;
pub const CU_GRAPHICS_REGISTER_FLAGS_SURFACE_LDST: u32 = 0x04;
pub const CU_GRAPHICS_REGISTER_FLAGS_TEXTURE_GATHER: u32 = 0x08;
const REGISTER_FLAGS_MASK: u32 = 0x0F;

pub const GRAPHICS_KIND_D3D11: u32 = 1;
pub const GRAPHICS_KIND_GL_BUFFER: u32 = 2;
pub const GRAPHICS_KIND_GL_IMAGE: u32 = 3;

/// Valid OpenGL targets accepted by `cuGraphicsGLRegisterImage`.
pub const GL_TEXTURE_2D: u32 = 0x0DE1;
pub const GL_TEXTURE_3D: u32 = 0x806F;
pub const GL_TEXTURE_RECTANGLE: u32 = 0x84F5;
pub const GL_TEXTURE_CUBE_MAP: u32 = 0x8513;
pub const GL_TEXTURE_CUBE_MAP_POSITIVE_X: u32 = 0x8515;
pub const GL_TEXTURE_CUBE_MAP_NEGATIVE_X: u32 = 0x8516;
pub const GL_TEXTURE_CUBE_MAP_POSITIVE_Y: u32 = 0x8517;
pub const GL_TEXTURE_CUBE_MAP_NEGATIVE_Y: u32 = 0x8518;
pub const GL_TEXTURE_CUBE_MAP_POSITIVE_Z: u32 = 0x8519;
pub const GL_TEXTURE_CUBE_MAP_NEGATIVE_Z: u32 = 0x851A;
pub const GL_TEXTURE_2D_ARRAY: u32 = 0x8C1A;
pub const GL_RENDERBUFFER: u32 = 0x8D41;
pub const GL_TEXTURE_CUBE_MAP_ARRAY: u32 = 0x9009;
pub const GL_TEXTURE_2D_MULTISAMPLE: u32 = 0x9100;
pub const GL_TEXTURE_2D_MULTISAMPLE_ARRAY: u32 = 0x9102;

pub const MAX_GRAPHICS_RESOURCES: usize = 512;

/// Tag in the upper 16 bits of `LUID.HighPart` (`"GC"` = `0x4743`, positive `LONG`).
const GCL_LUID_HIGH_TAG: u32 = 0x4743_0000;

/// Returns `true` when `target` is a valid OpenGL texture or renderbuffer target
/// supported by `cuGraphicsGLRegisterImage`.
#[inline]
pub const fn is_valid_gl_image_target(target: u32) -> bool {
    matches!(
        target,
        GL_TEXTURE_2D
            | GL_TEXTURE_RECTANGLE
            | GL_TEXTURE_3D
            | GL_TEXTURE_2D_ARRAY
            | GL_TEXTURE_CUBE_MAP
            | GL_TEXTURE_CUBE_MAP_POSITIVE_X..=GL_TEXTURE_CUBE_MAP_NEGATIVE_Z
            | GL_TEXTURE_CUBE_MAP_ARRAY
            | GL_TEXTURE_2D_MULTISAMPLE
            | GL_TEXTURE_2D_MULTISAMPLE_ARRAY
            | GL_RENDERBUFFER
    )
}

/// Packs an OpenGL `(target, image)` pair into the 64-bit `host_handle` stored
/// by `GraphicsResourceTable` (`(target << 32) | image`).
#[inline]
pub const fn pack_gl_image_handle(target: u32, image: u32) -> u64 {
    ((target as u64) << 32) | (image as u64)
}

/// Synthesizes a deterministic 8-byte Windows `LUID` from PCI `(domain, bus, dev, func)`
/// and CUDA device `ordinal`.
///
/// Layout (little-endian `struct _LUID { DWORD LowPart; LONG HighPart; }`):
/// - `LowPart`  = `(bdf16 << 16) | ord_nz`, where `bdf16 = ((bus & 0xFF) << 8) | ((dev & 0x1F) << 3) | (func & 0x07)`
///   and `ord_nz` is `(ordinal + 1) & 0xFFFF` (clamped to `1` on wrap so `LowPart != 0`).
/// - `HighPart` = `0x4743_0000 | (domain & 0xFFFF)` (always positive as signed `LONG`).
pub const fn make_device_luid(
    domain: u32,
    bus: u32,
    dev: u32,
    func: u32,
    ordinal: u32,
) -> [u8; 8] {
    let bdf16 = ((bus & 0xFF) << 8) | ((dev & 0x1F) << 3) | (func & 0x07);
    let ord_raw = ordinal.wrapping_add(1) & 0xFFFF;
    let ord_nz = if ord_raw == 0 { 1 } else { ord_raw };
    let low_part = (bdf16 << 16) | ord_nz;
    let high_part = GCL_LUID_HIGH_TAG | (domain & 0xFFFF);
    let lo = low_part.to_le_bytes();
    let hi = high_part.to_le_bytes();
    [lo[0], lo[1], lo[2], lo[3], hi[0], hi[1], hi[2], hi[3]]
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GraphicsResourceEntry {
    pub handle: u64,
    pub dev: i32,
    pub kind: u32,
    pub host_handle: u64,
    pub backing_ptr: u64,
    pub backing_size: usize,
    pub backing_array: u64,
    pub reg_flags: u32,
    pub map_flags: u32,
    pub mapped: bool,
    pub in_use: bool,
}

impl GraphicsResourceEntry {
    const fn empty() -> Self {
        Self {
            handle: 0,
            dev: -1,
            kind: 0,
            host_handle: 0,
            backing_ptr: 0,
            backing_size: 0,
            backing_array: 0,
            reg_flags: 0,
            map_flags: 0,
            mapped: false,
            in_use: false,
        }
    }
}

/// Fixed-capacity registry of CUDA graphics interop resources.
pub struct GraphicsResourceTable {
    entries: [GraphicsResourceEntry; MAX_GRAPHICS_RESOURCES],
    next_gen: u32,
}

impl GraphicsResourceTable {
    pub const fn new() -> Self {
        Self {
            entries: [GraphicsResourceEntry::empty(); MAX_GRAPHICS_RESOURCES],
            next_gen: 1,
        }
    }

    pub fn clear(&mut self) {
        for e in &mut self.entries {
            *e = GraphicsResourceEntry::empty();
        }
        self.next_gen = 1;
    }

    #[inline]
    fn make_handle(&mut self, slot: usize) -> u64 {
        let g = self.next_gen;
        self.next_gen = self.next_gen.wrapping_add(1);
        if self.next_gen == 0 {
            self.next_gen = 1;
        }
        // High 32 bits = non-zero generation, low 32 bits = 1-based slot index.
        ((g as u64) << 32) | ((slot as u64) + 1)
    }

    #[inline]
    fn find_slot(&self, res_handle: u64) -> Option<usize> {
        if res_handle == 0 {
            return None;
        }
        let slot_1based = (res_handle & 0xFFFF_FFFF) as usize;
        if slot_1based == 0 || slot_1based > MAX_GRAPHICS_RESOURCES {
            return None;
        }
        let idx = slot_1based - 1;
        let entry = &self.entries[idx];
        if entry.in_use && entry.handle == res_handle {
            Some(idx)
        } else {
            None
        }
    }

    /// Registers a graphics interop resource and returns its opaque non-zero handle.
    #[allow(clippy::too_many_arguments)]
    pub fn register(
        &mut self,
        dev: i32,
        kind: u32,
        host_handle: u64,
        backing_ptr: u64,
        backing_size: usize,
        backing_array: u64,
        flags: u32,
    ) -> Result<u64, u32> {
        if dev < 0 || host_handle == 0 {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        if kind != GRAPHICS_KIND_D3D11
            && kind != GRAPHICS_KIND_GL_BUFFER
            && kind != GRAPHICS_KIND_GL_IMAGE
        {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        if kind == GRAPHICS_KIND_GL_IMAGE {
            let target = (host_handle >> 32) as u32;
            let image = (host_handle & 0xFFFF_FFFF) as u32;
            if image == 0 || (target != 0 && !is_valid_gl_image_target(target)) {
                return Err(CUDA_ERROR_INVALID_VALUE);
            }
        }
        if (flags & !REGISTER_FLAGS_MASK) != 0 {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        // READ_ONLY (1) and WRITE_DISCARD (2) are mutually exclusive.
        if (flags & 0x03) == 0x03 {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }

        let mut free_slot = None;
        for (i, e) in self.entries.iter().enumerate() {
            if !e.in_use {
                free_slot = Some(i);
                break;
            }
        }
        let Some(slot) = free_slot else {
            return Err(CUDA_ERROR_OUT_OF_MEMORY);
        };

        let handle = self.make_handle(slot);
        self.entries[slot] = GraphicsResourceEntry {
            handle,
            dev,
            kind,
            host_handle,
            backing_ptr,
            backing_size,
            backing_array,
            reg_flags: flags,
            map_flags: flags & 0x03,
            mapped: false,
            in_use: true,
        };
        Ok(handle)
    }

    /// Sets map flags (`NONE=0`, `READ_ONLY=1`, `WRITE_DISCARD=2`).
    /// Rejects invalid flags, unknown handles, and currently mapped resources.
    pub fn set_map_flags(&mut self, res_handle: u64, flags: u32) -> u32 {
        if flags != CU_GRAPHICS_MAP_RESOURCE_FLAGS_NONE
            && flags != CU_GRAPHICS_MAP_RESOURCE_FLAGS_READ_ONLY
            && flags != CU_GRAPHICS_MAP_RESOURCE_FLAGS_WRITE_DISCARD
        {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let Some(idx) = self.find_slot(res_handle) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        if self.entries[idx].mapped {
            return CUDA_ERROR_ALREADY_MAPPED;
        }
        self.entries[idx].map_flags = flags;
        CUDA_SUCCESS
    }

    /// Atomically validates and maps `handles[..count]`.
    /// Rejects null, invalid, duplicate, or already-mapped handles without partial state changes.
    pub fn map_resources(&mut self, handles: &[u64], count: usize) -> u32 {
        if count == 0 {
            return CUDA_SUCCESS;
        }
        if count > handles.len() {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let slice = &handles[..count];
        // Pass 1: validate all handles before mutating any state.
        let mut i = 0;
        while i < slice.len() {
            let h = slice[i];
            if h == 0 {
                return CUDA_ERROR_INVALID_HANDLE;
            }
            let mut j = 0;
            while j < i {
                if slice[j] == h {
                    return CUDA_ERROR_ALREADY_MAPPED;
                }
                j += 1;
            }
            let Some(idx) = self.find_slot(h) else {
                return CUDA_ERROR_INVALID_HANDLE;
            };
            if self.entries[idx].mapped {
                return CUDA_ERROR_ALREADY_MAPPED;
            }
            i += 1;
        }
        // Pass 2: commit all mappings.
        for &h in slice {
            if let Some(idx) = self.find_slot(h) {
                self.entries[idx].mapped = true;
            }
        }
        CUDA_SUCCESS
    }

    /// Atomically validates and unmaps `handles[..count]`.
    /// Rejects null, invalid, duplicate, or unmapped handles without partial state changes.
    pub fn unmap_resources(&mut self, handles: &[u64], count: usize) -> u32 {
        if count == 0 {
            return CUDA_SUCCESS;
        }
        if count > handles.len() {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let slice = &handles[..count];
        // Pass 1: validate all handles before mutating any state.
        let mut i = 0;
        while i < slice.len() {
            let h = slice[i];
            if h == 0 {
                return CUDA_ERROR_INVALID_HANDLE;
            }
            let mut j = 0;
            while j < i {
                if slice[j] == h {
                    return CUDA_ERROR_NOT_MAPPED;
                }
                j += 1;
            }
            let Some(idx) = self.find_slot(h) else {
                return CUDA_ERROR_INVALID_HANDLE;
            };
            if !self.entries[idx].mapped {
                return CUDA_ERROR_NOT_MAPPED;
            }
            i += 1;
        }
        // Pass 2: commit all unmappings.
        for &h in slice {
            if let Some(idx) = self.find_slot(h) {
                self.entries[idx].mapped = false;
            }
        }
        CUDA_SUCCESS
    }

    /// Unregisters a previously registered graphics resource.
    pub fn unregister(&mut self, res_handle: u64) -> u32 {
        let Some(idx) = self.find_slot(res_handle) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        self.entries[idx] = GraphicsResourceEntry::empty();
        CUDA_SUCCESS
    }

    /// Returns `(backing_ptr, backing_size)` for a mapped buffer resource.
    pub fn get_mapped_pointer(&self, res_handle: u64) -> Result<(u64, usize), u32> {
        let Some(idx) = self.find_slot(res_handle) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let entry = &self.entries[idx];
        if !entry.mapped {
            return Err(CUDA_ERROR_NOT_MAPPED);
        }
        if entry.backing_ptr == 0 {
            return Err(CUDA_ERROR_NOT_MAPPED_AS_POINTER);
        }
        Ok((entry.backing_ptr, entry.backing_size))
    }

    /// Returns `backing_array` for a mapped texture/image resource at `(array_idx, mip_idx)`.
    pub fn get_subresource_mapped_array(
        &self,
        res_handle: u64,
        array_idx: u32,
        mip_idx: u32,
    ) -> Result<u64, u32> {
        let Some(idx) = self.find_slot(res_handle) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let entry = &self.entries[idx];
        if !entry.mapped {
            return Err(CUDA_ERROR_NOT_MAPPED);
        }
        if entry.backing_array == 0 {
            return Err(CUDA_ERROR_NOT_MAPPED_AS_ARRAY);
        }
        let max_array_idx = if entry.kind == GRAPHICS_KIND_GL_IMAGE
            && ((entry.host_handle >> 32) as u32) == GL_TEXTURE_CUBE_MAP
        {
            6
        } else {
            1
        };
        if array_idx >= max_array_idx || mip_idx != 0 {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        Ok(entry.backing_array)
    }

    pub fn active_count(&self) -> usize {
        self.entries.iter().filter(|e| e.in_use).count()
    }
}

impl Default for GraphicsResourceTable {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn make_device_luid_deterministic_nonzero_and_distinct() {
        let l0 = make_device_luid(0, 0, 0, 0, 0);
        let l0_again = make_device_luid(0, 0, 0, 0, 0);
        assert_eq!(l0, l0_again);
        assert_ne!(l0, [0u8; 8]);

        let low = u32::from_le_bytes([l0[0], l0[1], l0[2], l0[3]]);
        let high = i32::from_le_bytes([l0[4], l0[5], l0[6], l0[7]]);
        assert_ne!(low, 0);
        assert!(high > 0);

        let l1 = make_device_luid(0, 0x01, 0x00, 0, 0);
        let l2 = make_device_luid(0, 0x01, 0x00, 0, 1);
        let l3 = make_device_luid(1, 0x01, 0x00, 0, 0);
        let l4 = make_device_luid(0, 0x01, 0x02, 3, 0);
        assert_ne!(l0, l1);
        assert_ne!(l1, l2);
        assert_ne!(l1, l3);
        assert_ne!(l1, l4);

        // Ordinal wraparound (0xFFFF -> 0) still produces non-zero LowPart.
        let l_wrap = make_device_luid(0, 0, 0, 0, 0xFFFF);
        let low_wrap = u32::from_le_bytes([l_wrap[0], l_wrap[1], l_wrap[2], l_wrap[3]]);
        assert_ne!(low_wrap, 0);
    }

    #[test]
    fn register_map_query_unmap_unregister_lifecycle() {
        let mut tbl = GraphicsResourceTable::new();
        let h_buf = tbl
            .register(
                0,
                GRAPHICS_KIND_GL_BUFFER,
                42,
                0x80_1000_0000,
                65536,
                0,
                CU_GRAPHICS_REGISTER_FLAGS_NONE,
            )
            .unwrap();
        let h_img = tbl
            .register(
                0,
                GRAPHICS_KIND_D3D11,
                0xDEAD_BEEF,
                0,
                0,
                0x90_2000_0000,
                CU_GRAPHICS_REGISTER_FLAGS_READ_ONLY,
            )
            .unwrap();
        assert_eq!(tbl.active_count(), 2);

        // Before mapping: pointer/array queries must fail with NOT_MAPPED.
        assert_eq!(tbl.get_mapped_pointer(h_buf), Err(CUDA_ERROR_NOT_MAPPED));
        assert_eq!(
            tbl.get_subresource_mapped_array(h_img, 0, 0),
            Err(CUDA_ERROR_NOT_MAPPED)
        );

        // set_map_flags works before mapping and rejects invalid flags.
        assert_eq!(
            tbl.set_map_flags(h_buf, CU_GRAPHICS_MAP_RESOURCE_FLAGS_WRITE_DISCARD),
            CUDA_SUCCESS
        );
        assert_eq!(tbl.set_map_flags(h_buf, 3), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(tbl.set_map_flags(0x1234, 0), CUDA_ERROR_INVALID_HANDLE);

        // Map both resources atomically.
        let pair = [h_buf, h_img];
        assert_eq!(tbl.map_resources(&pair, 2), CUDA_SUCCESS);

        // set_map_flags must reject while mapped.
        assert_eq!(
            tbl.set_map_flags(h_buf, CU_GRAPHICS_MAP_RESOURCE_FLAGS_READ_ONLY),
            CUDA_ERROR_ALREADY_MAPPED
        );

        // Mapped queries succeed for matching backing kind and reject mismatched kind.
        assert_eq!(
            tbl.get_mapped_pointer(h_buf),
            Ok((0x80_1000_0000, 65536))
        );
        assert_eq!(
            tbl.get_subresource_mapped_array(h_buf, 0, 0),
            Err(CUDA_ERROR_NOT_MAPPED_AS_ARRAY)
        );
        assert_eq!(
            tbl.get_subresource_mapped_array(h_img, 0, 0),
            Ok(0x90_2000_0000)
        );
        assert_eq!(
            tbl.get_subresource_mapped_array(h_img, 1, 0),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            tbl.get_subresource_mapped_array(h_img, 0, 1),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            tbl.get_mapped_pointer(h_img),
            Err(CUDA_ERROR_NOT_MAPPED_AS_POINTER)
        );

        // Unmap both and verify stale handle rejection after unregister.
        assert_eq!(tbl.unmap_resources(&pair, 2), CUDA_SUCCESS);
        assert_eq!(tbl.unmap_resources(&pair, 2), CUDA_ERROR_NOT_MAPPED);
        assert_eq!(tbl.unregister(h_buf), CUDA_SUCCESS);
        assert_eq!(tbl.unregister(h_buf), CUDA_ERROR_INVALID_HANDLE);
        assert_eq!(tbl.get_mapped_pointer(h_buf), Err(CUDA_ERROR_INVALID_HANDLE));
        assert_eq!(tbl.active_count(), 1);
    }

    #[test]
    fn map_and_unmap_are_atomic_all_or_nothing() {
        let mut tbl = GraphicsResourceTable::new();
        let h1 = tbl
            .register(0, GRAPHICS_KIND_D3D11, 1, 0x1000, 256, 0, 0)
            .unwrap();
        let h2 = tbl
            .register(0, GRAPHICS_KIND_D3D11, 2, 0x2000, 256, 0, 0)
            .unwrap();

        // Duplicate handle in batch must reject without mapping h1.
        assert_eq!(tbl.map_resources(&[h1, h1], 2), CUDA_ERROR_ALREADY_MAPPED);
        assert_eq!(tbl.get_mapped_pointer(h1), Err(CUDA_ERROR_NOT_MAPPED));

        // Null handle in batch must reject without mapping h1.
        assert_eq!(tbl.map_resources(&[h1, 0], 2), CUDA_ERROR_INVALID_HANDLE);
        assert_eq!(tbl.get_mapped_pointer(h1), Err(CUDA_ERROR_NOT_MAPPED));

        // Map h2 first, then try [h1, h2]: must reject and leave h1 unmapped.
        assert_eq!(tbl.map_resources(&[h2], 1), CUDA_SUCCESS);
        assert_eq!(tbl.map_resources(&[h1, h2], 2), CUDA_ERROR_ALREADY_MAPPED);
        assert_eq!(tbl.get_mapped_pointer(h1), Err(CUDA_ERROR_NOT_MAPPED));
        assert_eq!(tbl.get_mapped_pointer(h2), Ok((0x2000, 256)));

        // Unmap [h2, h1] when h1 is unmapped must reject and leave h2 mapped.
        assert_eq!(tbl.unmap_resources(&[h2, h1], 2), CUDA_ERROR_NOT_MAPPED);
        assert_eq!(tbl.get_mapped_pointer(h2), Ok((0x2000, 256)));

        // Duplicate in unmap must reject and leave h2 mapped.
        assert_eq!(tbl.unmap_resources(&[h2, h2], 2), CUDA_ERROR_NOT_MAPPED);
        assert_eq!(tbl.get_mapped_pointer(h2), Ok((0x2000, 256)));
    }

    #[test]
    fn capacity_512_and_generation_reuse_safety() {
        let mut tbl = GraphicsResourceTable::new();
        let mut handles = [0u64; MAX_GRAPHICS_RESOURCES];
        for (i, slot) in handles.iter_mut().enumerate() {
            *slot = tbl
                .register(0, GRAPHICS_KIND_GL_IMAGE, (i + 1) as u64, 0, 0, 0x5000, 0)
                .unwrap();
        }
        assert_eq!(tbl.active_count(), MAX_GRAPHICS_RESOURCES);
        assert_eq!(
            tbl.register(0, GRAPHICS_KIND_GL_IMAGE, 999, 0, 0, 0x5000, 0),
            Err(CUDA_ERROR_OUT_OF_MEMORY)
        );

        // Unregister slot 0 and re-register: new handle must differ from stale handle.
        let stale = handles[0];
        assert_eq!(tbl.unregister(stale), CUDA_SUCCESS);
        let fresh = tbl
            .register(0, GRAPHICS_KIND_GL_IMAGE, 1000, 0, 0, 0x6000, 0)
            .unwrap();
        assert_ne!(stale, fresh);
        assert_eq!(tbl.map_resources(&[stale], 1), CUDA_ERROR_INVALID_HANDLE);
        assert_eq!(tbl.map_resources(&[fresh], 1), CUDA_SUCCESS);
    }

    #[test]
    fn register_validation_errors() {
        let mut tbl = GraphicsResourceTable::new();
        assert_eq!(
            tbl.register(-1, GRAPHICS_KIND_D3D11, 1, 0, 0, 0, 0),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            tbl.register(0, 0, 1, 0, 0, 0, 0),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            tbl.register(0, GRAPHICS_KIND_D3D11, 0, 0, 0, 0, 0),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            tbl.register(0, GRAPHICS_KIND_D3D11, 1, 0, 0, 0, 0x10),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            tbl.register(0, GRAPHICS_KIND_D3D11, 1, 0, 0, 0, 0x03),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
    }

    #[test]
    fn gl_image_targets_and_all_register_flag_combinations_0_to_0xf() {
        let mut tbl = GraphicsResourceTable::new();

        let valid_targets = [
            GL_TEXTURE_2D,
            GL_TEXTURE_RECTANGLE,
            GL_RENDERBUFFER,
            GL_TEXTURE_3D,
            GL_TEXTURE_2D_ARRAY,
            GL_TEXTURE_CUBE_MAP,
            GL_TEXTURE_CUBE_MAP_POSITIVE_X,
            GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
            GL_TEXTURE_CUBE_MAP_ARRAY,
            GL_TEXTURE_2D_MULTISAMPLE,
            GL_TEXTURE_2D_MULTISAMPLE_ARRAY,
        ];

        for &target in &valid_targets {
            assert!(is_valid_gl_image_target(target));
            for flags in 0u32..=0x0Fu32 {
                let host_h = pack_gl_image_handle(target, 77);
                let backing_arr = 0xA000_0000u64 + ((target as u64) << 8) + (flags as u64);
                let res = tbl.register(
                    0,
                    GRAPHICS_KIND_GL_IMAGE,
                    host_h,
                    0,
                    0,
                    backing_arr,
                    flags,
                );
                if (flags & 0x03) == 0x03 {
                    // READ_ONLY | WRITE_DISCARD together are mutually exclusive in CUDA.
                    assert_eq!(res, Err(CUDA_ERROR_INVALID_VALUE));
                } else {
                    let h = res.expect("valid GL target + flag mask must register");
                    assert_eq!(tbl.map_resources(&[h], 1), CUDA_SUCCESS);
                    assert_eq!(tbl.get_subresource_mapped_array(h, 0, 0), Ok(backing_arr));
                    if target == GL_TEXTURE_CUBE_MAP {
                        assert_eq!(tbl.get_subresource_mapped_array(h, 5, 0), Ok(backing_arr));
                        assert_eq!(
                            tbl.get_subresource_mapped_array(h, 6, 0),
                            Err(CUDA_ERROR_INVALID_VALUE)
                        );
                    }
                    assert_eq!(tbl.unmap_resources(&[h], 1), CUDA_SUCCESS);
                    assert_eq!(tbl.unregister(h), CUDA_SUCCESS);
                }
            }
        }

        // Also test all 0..=0xF flag combinations on GL buffers.
        for flags in 0u32..=0x0Fu32 {
            let res = tbl.register(
                0,
                GRAPHICS_KIND_GL_BUFFER,
                55,
                0xB000_0000,
                32 << 20,
                0,
                flags,
            );
            if (flags & 0x03) == 0x03 {
                assert_eq!(res, Err(CUDA_ERROR_INVALID_VALUE));
            } else {
                let h = res.unwrap();
                assert_eq!(tbl.map_resources(&[h], 1), CUDA_SUCCESS);
                assert_eq!(tbl.get_mapped_pointer(h), Ok((0xB000_0000, 32 << 20)));
                assert_eq!(tbl.unmap_resources(&[h], 1), CUDA_SUCCESS);
                assert_eq!(tbl.unregister(h), CUDA_SUCCESS);
            }
        }

        // Invalid GL image targets (e.g. GL_ARRAY_BUFFER = 0x8892 or bogus enum) and image == 0 must reject.
        assert!(!is_valid_gl_image_target(0));
        assert!(!is_valid_gl_image_target(0x8892));
        assert_eq!(
            tbl.register(
                0,
                GRAPHICS_KIND_GL_IMAGE,
                pack_gl_image_handle(0x8892, 1),
                0,
                0,
                0xA000,
                CU_GRAPHICS_REGISTER_FLAGS_SURFACE_LDST,
            ),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(
            tbl.register(
                0,
                GRAPHICS_KIND_GL_IMAGE,
                pack_gl_image_handle(GL_TEXTURE_RECTANGLE, 0),
                0,
                0,
                0xA000,
                CU_GRAPHICS_REGISTER_FLAGS_SURFACE_LDST,
            ),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        assert_eq!(tbl.active_count(), 0);
    }
}
