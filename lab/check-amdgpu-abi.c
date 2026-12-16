/*
 * Header-only companion to src/amdgpu/{api,mod}.rs. Linux x86_64, LP64.
 * gcc -std=gnu11 -Wall -Wextra -Werror -fsyntax-only \
 *     $(pkg-config --cflags libdrm_amdgpu) lab/check-amdgpu-abi.c
 * Or use -I"$src/amdgpu" -I"$src/include/drm" for a libdrm source tree.
 * No device, runtime library, linker or generated bindings are needed.
 */
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>
#include <amdgpu.h>
#include <amdgpu_drm.h>

#if !defined(__linux__) || !defined(__x86_64__) || !defined(__LP64__)
#error "Expected the Linux x86_64 LP64 ABI"
#endif

#define CHECK(expr) _Static_assert((expr), #expr)
#define TYPE_MATCH(actual, expected) __builtin_types_compatible_p(actual, expected)
#define FUNCTION(name, ...) \
    CHECK(TYPE_MATCH(__typeof__(&amdgpu_##name), int (*)(__VA_ARGS__)))
#define LAYOUT(tag, bytes) \
    CHECK(sizeof(struct tag) == (bytes)); CHECK(_Alignof(struct tag) == 8)
#define FIELD(tag, member, offset, type) \
    CHECK(offsetof(struct tag, member) == (offset)); \
    CHECK(TYPE_MATCH(__typeof__(((struct tag *)0)->member), type))

CHECK(sizeof(void *) == 8 && sizeof(bool) == 1 && sizeof(int) == 4);
CHECK(sizeof(__u32) == 4 && sizeof(__u64) == 8);
CHECK(TYPE_MATCH(enum amdgpu_gpu_va_range, uint32_t));
CHECK(TYPE_MATCH(amdgpu_device_handle, struct amdgpu_device *));
CHECK(TYPE_MATCH(amdgpu_context_handle, struct amdgpu_context *));
CHECK(TYPE_MATCH(amdgpu_bo_handle, struct amdgpu_bo *));
CHECK(TYPE_MATCH(amdgpu_bo_list_handle, struct amdgpu_bo_list *));
CHECK(TYPE_MATCH(amdgpu_va_handle, struct amdgpu_va *));

CHECK(AMDGPU_HW_IP_DMA == 2);
CHECK(AMDGPU_GEM_DOMAIN_GTT == 2);
CHECK(AMDGPU_GEM_DOMAIN_VRAM == 4);
CHECK(AMDGPU_GEM_CREATE_CPU_ACCESS_REQUIRED == 1);
CHECK(amdgpu_gpu_va_range_general == 0);
CHECK(AMDGPU_VM_PAGE_READABLE == 2);
CHECK(AMDGPU_VM_PAGE_WRITEABLE == 4);
CHECK(AMDGPU_VM_PAGE_EXECUTABLE == 8);
CHECK(AMDGPU_VA_OP_MAP == 1);
CHECK(AMDGPU_VA_OP_UNMAP == 2);

FUNCTION(device_initialize2, int, bool, uint32_t *, uint32_t *, amdgpu_device_handle *);
FUNCTION(device_deinitialize, amdgpu_device_handle);
FUNCTION(query_hw_ip_info, amdgpu_device_handle, unsigned, unsigned,
         struct drm_amdgpu_info_hw_ip *);
FUNCTION(cs_ctx_create, amdgpu_device_handle, amdgpu_context_handle *);
FUNCTION(cs_ctx_free, amdgpu_context_handle);
FUNCTION(bo_alloc, amdgpu_device_handle, struct amdgpu_bo_alloc_request *, amdgpu_bo_handle *);
FUNCTION(bo_free, amdgpu_bo_handle);
FUNCTION(bo_cpu_map, amdgpu_bo_handle, void **);
FUNCTION(bo_cpu_unmap, amdgpu_bo_handle);
FUNCTION(va_range_alloc, amdgpu_device_handle, enum amdgpu_gpu_va_range,
         uint64_t, uint64_t, uint64_t, uint64_t *, amdgpu_va_handle *, uint64_t);
FUNCTION(va_range_free, amdgpu_va_handle);
FUNCTION(bo_va_op_raw, amdgpu_device_handle, amdgpu_bo_handle, uint64_t,
         uint64_t, uint64_t, uint64_t, uint32_t);
FUNCTION(bo_list_create, amdgpu_device_handle, uint32_t, amdgpu_bo_handle *,
         uint8_t *, amdgpu_bo_list_handle *);
FUNCTION(bo_list_destroy, amdgpu_bo_list_handle);
FUNCTION(cs_submit, amdgpu_context_handle, uint64_t, struct amdgpu_cs_request *, uint32_t);
FUNCTION(cs_query_fence_status, struct amdgpu_cs_fence *, uint64_t, uint64_t, uint32_t *);

/* Ip */
LAYOUT(drm_amdgpu_info_hw_ip, 32);
FIELD(drm_amdgpu_info_hw_ip, hw_ip_version_major, 0, __u32);
FIELD(drm_amdgpu_info_hw_ip, hw_ip_version_minor, 4, __u32);
FIELD(drm_amdgpu_info_hw_ip, capabilities_flags, 8, __u64);
FIELD(drm_amdgpu_info_hw_ip, ib_start_alignment, 16, __u32);
FIELD(drm_amdgpu_info_hw_ip, ib_size_alignment, 20, __u32);
FIELD(drm_amdgpu_info_hw_ip, available_rings, 24, __u32);
FIELD(drm_amdgpu_info_hw_ip, ip_discovery_version, 28, __u32);

/* Allocation, Fence and Ib have explicit Rust padding at C alignment gaps. */
LAYOUT(amdgpu_bo_alloc_request, 32);
FIELD(amdgpu_bo_alloc_request, alloc_size, 0, uint64_t);
FIELD(amdgpu_bo_alloc_request, phys_alignment, 8, uint64_t);
FIELD(amdgpu_bo_alloc_request, preferred_heap, 16, uint32_t);
FIELD(amdgpu_bo_alloc_request, flags, 24, uint64_t);

LAYOUT(amdgpu_cs_fence, 32);
FIELD(amdgpu_cs_fence, context, 0, amdgpu_context_handle);
FIELD(amdgpu_cs_fence, ip_type, 8, uint32_t);
FIELD(amdgpu_cs_fence, ip_instance, 12, uint32_t);
FIELD(amdgpu_cs_fence, ring, 16, uint32_t);
FIELD(amdgpu_cs_fence, fence, 24, uint64_t);

LAYOUT(amdgpu_cs_ib_info, 24);
FIELD(amdgpu_cs_ib_info, flags, 0, uint64_t);
FIELD(amdgpu_cs_ib_info, ib_mc_address, 8, uint64_t);
FIELD(amdgpu_cs_ib_info, size, 16, uint32_t);

/* Request stores the final two fence_info fields directly. */
LAYOUT(amdgpu_cs_fence_info, 16);
FIELD(amdgpu_cs_fence_info, handle, 0, amdgpu_bo_handle);
FIELD(amdgpu_cs_fence_info, offset, 8, uint64_t);
LAYOUT(amdgpu_cs_request, 88);
FIELD(amdgpu_cs_request, flags, 0, uint64_t);
FIELD(amdgpu_cs_request, ip_type, 8, unsigned);
FIELD(amdgpu_cs_request, ip_instance, 12, unsigned);
FIELD(amdgpu_cs_request, ring, 16, uint32_t);
FIELD(amdgpu_cs_request, resources, 24, amdgpu_bo_list_handle);
FIELD(amdgpu_cs_request, number_of_dependencies, 32, uint32_t);
FIELD(amdgpu_cs_request, dependencies, 40, struct amdgpu_cs_fence *);
FIELD(amdgpu_cs_request, number_of_ibs, 48, uint32_t);
FIELD(amdgpu_cs_request, ibs, 56, struct amdgpu_cs_ib_info *);
FIELD(amdgpu_cs_request, seq_no, 64, uint64_t);
FIELD(amdgpu_cs_request, fence_info, 72, struct amdgpu_cs_fence_info);
FIELD(amdgpu_cs_request, fence_info.handle, 72, amdgpu_bo_handle);
FIELD(amdgpu_cs_request, fence_info.offset, 80, uint64_t);
