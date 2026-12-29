//! Universal `#![no_std]` Vulkan Ray-Tracing & BVH Acceleration Structure Engine
//! (`VK_KHR_acceleration_structure`, `VK_KHR_ray_query`, `VK_KHR_ray_tracing_pipeline`).
//!
//! Covers:
//! - Multi-vendor `RtHardwareCaps` across NVIDIA Turing..Blackwell RT Cores (Gen 1..4),
//!   AMD RDNA2..4 Ray Accelerators (Gen 1..3), and Intel Xe / Xe2 RTUs.
//! - `#![no_std]` binned Surface Area Heuristic (SAH) BVH2 builder (`BvhNode`, `build_bvh_aabb`).
//! - Exact slab ray-AABB & Möller–Trumbore ray-triangle BVH traversal (`trace_ray_bvh`).
//! - `SpinLock`-protected `VkAccelerationStructureKHR` handle registry with zero-panic FFI helpers.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::types::{
    VENDOR_ID_AMD, VENDOR_ID_INTEL, VENDOR_ID_NVIDIA, VK_ERROR_INITIALIZATION_FAILED,
    VK_ERROR_OUT_OF_HOST_MEMORY, VK_ERROR_TOO_MANY_OBJECTS,
    VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_BUILD_SIZES_INFO_KHR,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ACCELERATION_STRUCTURE_PROPERTIES_KHR,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RAY_TRACING_PIPELINE_PROPERTIES_KHR, VK_SUCCESS,
    VkAccelerationStructureBuildSizesInfoKHR, VkAccelerationStructureKHR, VkDeviceAddress,
    VkPhysicalDeviceAccelerationStructurePropertiesKHR,
    VkPhysicalDeviceRayTracingPipelinePropertiesKHR, VkResult,
};

pub const MAX_BVH_TRIANGLES: usize = 512;
pub const MAX_BVH_NODES: usize = MAX_BVH_TRIANGLES * 2;
pub const MAX_AS_HANDLES: usize = 16;
const SAH_BINS: usize = 8;
const TRAVERSAL_STACK_DEPTH: usize = 64;

/// Non-dispatchable handle kind tag for `VkAccelerationStructureKHR` (follows `ND_KIND_FRAMEBUFFER = 17`).
pub const ND_KIND_ACCEL_STRUCT: u64 = 18;

/// Hardware ray-tracing architecture family (universal across NVIDIA, AMD, Intel).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum RtArchKind {
    GenericSoftware = 0,
    NvidiaTuringRtGen1 = 1,
    NvidiaAmpereRtGen2 = 2,
    NvidiaAdaRtGen3 = 3,
    NvidiaBlackwellRtGen4 = 4,
    AmdRdna2RaGen1 = 5,
    AmdRdna3RaGen2 = 6,
    AmdRdna4RaGen3 = 7,
    IntelXeHpgRtuGen1 = 8,
    IntelXe2RtuGen2 = 9,
}

/// Universal hardware ray-tracing capability descriptor.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct RtHardwareCaps {
    pub vendor_id: u32,
    pub device_id: u32,
    pub arch: RtArchKind,
    pub rt_core_gen: u32,
    pub shader_group_handle_size: u32,
    pub shader_group_handle_alignment: u32,
    pub shader_group_base_alignment: u32,
    pub max_shader_group_stride: u32,
    pub max_ray_recursion_depth: u32,
    pub max_ray_dispatch_invocation_count: u32,
    pub max_ray_hit_attribute_size: u32,
    pub min_acceleration_structure_scratch_offset_alignment: u32,
    pub max_geometry_count: u64,
    pub max_instance_count: u64,
    pub max_primitive_count: u64,
    pub supports_ray_query: u32,
    pub supports_ray_tracing_pipeline: u32,
    pub supports_opacity_micromap: u32,
    pub supports_displacement_micromap: u32,
    pub supports_linear_swept_spheres: u32,
    pub supports_shader_execution_reordering: u32,
}

impl RtHardwareCaps {
    /// Derives universal ray-tracing hardware capabilities from PCI `(vendor_id, device_id)`.
    pub const fn for_adapter(vendor_id: u32, device_id: u32) -> Self {
        match vendor_id {
            VENDOR_ID_NVIDIA => Self::for_nvidia(device_id),
            VENDOR_ID_AMD => Self::for_amd(device_id),
            VENDOR_ID_INTEL => Self::for_intel(device_id),
            _ => Self::generic(vendor_id, device_id),
        }
    }

    const fn base_caps(
        vendor_id: u32,
        device_id: u32,
        arch: RtArchKind,
        rt_core_gen: u32,
        scratch_align: u32,
    ) -> Self {
        Self {
            vendor_id,
            device_id,
            arch,
            rt_core_gen,
            shader_group_handle_size: 32,
            shader_group_handle_alignment: 32,
            shader_group_base_alignment: 64,
            max_shader_group_stride: 4096,
            max_ray_recursion_depth: 31,
            max_ray_dispatch_invocation_count: 1_073_741_824, // 2^30
            max_ray_hit_attribute_size: 32,
            min_acceleration_structure_scratch_offset_alignment: scratch_align,
            max_geometry_count: 16_777_215,
            max_instance_count: 16_777_215,
            max_primitive_count: 536_870_911,
            supports_ray_query: 1,
            supports_ray_tracing_pipeline: 1,
            supports_opacity_micromap: 0,
            supports_displacement_micromap: 0,
            supports_linear_swept_spheres: 0,
            supports_shader_execution_reordering: 0,
        }
    }

    const fn for_nvidia(device_id: u32) -> Self {
        if device_id >= 0x1E00 && device_id <= 0x21FF {
            // Turing (TU102/TU104/TU106/TU116/TU117) - RT Core Gen 1
            Self::base_caps(
                VENDOR_ID_NVIDIA,
                device_id,
                RtArchKind::NvidiaTuringRtGen1,
                1,
                128,
            )
        } else if device_id >= 0x2200 && device_id <= 0x25FF {
            // Ampere (GA100/GA102/GA104/GA106/GA107) - RT Core Gen 2
            Self::base_caps(
                VENDOR_ID_NVIDIA,
                device_id,
                RtArchKind::NvidiaAmpereRtGen2,
                2,
                128,
            )
        } else if device_id >= 0x2600 && device_id <= 0x28FF {
            // Ada Lovelace (AD102/AD103/AD104/AD106/AD107) - RT Core Gen 3
            let mut c = Self::base_caps(
                VENDOR_ID_NVIDIA,
                device_id,
                RtArchKind::NvidiaAdaRtGen3,
                3,
                128,
            );
            c.supports_opacity_micromap = 1;
            c.supports_displacement_micromap = 1;
            c.supports_shader_execution_reordering = 1;
            c
        } else {
            // Blackwell (GB100/GB202/GB203/GB205/GB300, 0x2900+) - RT Core Gen 4
            let mut c = Self::base_caps(
                VENDOR_ID_NVIDIA,
                device_id,
                RtArchKind::NvidiaBlackwellRtGen4,
                4,
                128,
            );
            c.supports_opacity_micromap = 1;
            c.supports_displacement_micromap = 1;
            c.supports_linear_swept_spheres = 1;
            c.supports_shader_execution_reordering = 1;
            c
        }
    }

    const fn for_amd(device_id: u32) -> Self {
        if device_id >= 0x73A0 && device_id <= 0x73FF {
            // RDNA2 (Navi 21/22/23/24) - Ray Accelerator Gen 1
            Self::base_caps(
                VENDOR_ID_AMD,
                device_id,
                RtArchKind::AmdRdna2RaGen1,
                1,
                128,
            )
        } else if device_id >= 0x7440 && device_id <= 0x749F {
            // RDNA3 (Navi 31/32/33) - Ray Accelerator Gen 2
            Self::base_caps(
                VENDOR_ID_AMD,
                device_id,
                RtArchKind::AmdRdna3RaGen2,
                2,
                128,
            )
        } else if device_id >= 0x7550 && device_id <= 0x75FF {
            // RDNA4 (Navi 44/48) - Ray Accelerator Gen 3
            let mut c = Self::base_caps(
                VENDOR_ID_AMD,
                device_id,
                RtArchKind::AmdRdna4RaGen3,
                3,
                128,
            );
            c.supports_opacity_micromap = 1;
            c
        } else {
            // CDNA / generic AMD compute-assisted BVH traversal
            Self::base_caps(
                VENDOR_ID_AMD,
                device_id,
                RtArchKind::GenericSoftware,
                0,
                256,
            )
        }
    }

    const fn for_intel(device_id: u32) -> Self {
        if (device_id >= 0xE200 && device_id <= 0xE2FF)
            || (device_id >= 0x64A0 && device_id <= 0x64BF)
        {
            // Intel Xe2 (Battlemage B580 / Lunar Lake) - RTU Gen 2
            let mut c = Self::base_caps(
                VENDOR_ID_INTEL,
                device_id,
                RtArchKind::IntelXe2RtuGen2,
                2,
                128,
            );
            c.supports_shader_execution_reordering = 1;
            c
        } else {
            // Intel Xe-HPG / Xe-HPC (Alchemist / Ponte Vecchio / D270) - RTU Gen 1
            Self::base_caps(
                VENDOR_ID_INTEL,
                device_id,
                RtArchKind::IntelXeHpgRtuGen1,
                1,
                128,
            )
        }
    }

    const fn generic(vendor_id: u32, device_id: u32) -> Self {
        Self::base_caps(
            vendor_id,
            device_id,
            RtArchKind::GenericSoftware,
            0,
            256,
        )
    }

    pub fn fill_as_properties(
        &self,
        out: &mut VkPhysicalDeviceAccelerationStructurePropertiesKHR,
    ) {
        out.s_type = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ACCELERATION_STRUCTURE_PROPERTIES_KHR;
        out.max_geometry_count = self.max_geometry_count;
        out.max_instance_count = self.max_instance_count;
        out.max_primitive_count = self.max_primitive_count;
        out.max_per_stage_descriptor_acceleration_structures = 1024;
        out.max_per_stage_descriptor_update_after_bind_acceleration_structures = 1024;
        out.max_descriptor_set_acceleration_structures = 1024;
        out.max_descriptor_set_update_after_bind_acceleration_structures = 1024;
        out.min_acceleration_structure_scratch_offset_alignment =
            self.min_acceleration_structure_scratch_offset_alignment;
    }

    pub fn fill_rt_pipeline_properties(
        &self,
        out: &mut VkPhysicalDeviceRayTracingPipelinePropertiesKHR,
    ) {
        out.s_type = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RAY_TRACING_PIPELINE_PROPERTIES_KHR;
        out.shader_group_handle_size = self.shader_group_handle_size;
        out.max_ray_recursion_depth = self.max_ray_recursion_depth;
        out.max_shader_group_stride = self.max_shader_group_stride;
        out.shader_group_base_alignment = self.shader_group_base_alignment;
        out.shader_group_handle_capture_replay_size = self.shader_group_handle_size;
        out.max_ray_dispatch_invocation_count = self.max_ray_dispatch_invocation_count;
        out.shader_group_handle_alignment = self.shader_group_handle_alignment;
        out.max_ray_hit_attribute_size = self.max_ray_hit_attribute_size;
    }
}

// ============================================================================
// Pure #![no_std] 3D Math, AABB, Triangle, SAH BVH2 Builder & Ray Traversal
// ============================================================================

#[inline]
fn f32_min(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

#[inline]
fn f32_max(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

#[inline]
fn f32_abs(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

#[inline]
fn vec3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn vec3_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn vec3_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Axis-Aligned Bounding Box.
#[derive(Copy, Clone, Debug)]
#[repr(C)]
pub struct Aabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Aabb {
    pub const fn empty() -> Self {
        Self {
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
        }
    }

    #[inline]
    pub fn grow_point(&mut self, p: [f32; 3]) {
        self.min[0] = f32_min(self.min[0], p[0]);
        self.min[1] = f32_min(self.min[1], p[1]);
        self.min[2] = f32_min(self.min[2], p[2]);
        self.max[0] = f32_max(self.max[0], p[0]);
        self.max[1] = f32_max(self.max[1], p[1]);
        self.max[2] = f32_max(self.max[2], p[2]);
    }

    #[inline]
    pub fn grow_aabb(&mut self, other: &Aabb) {
        self.min[0] = f32_min(self.min[0], other.min[0]);
        self.min[1] = f32_min(self.min[1], other.min[1]);
        self.min[2] = f32_min(self.min[2], other.min[2]);
        self.max[0] = f32_max(self.max[0], other.max[0]);
        self.max[1] = f32_max(self.max[1], other.max[1]);
        self.max[2] = f32_max(self.max[2], other.max[2]);
    }

    #[inline]
    pub fn half_area(&self) -> f32 {
        let ex = self.max[0] - self.min[0];
        let ey = self.max[1] - self.min[1];
        let ez = self.max[2] - self.min[2];
        if ex < 0.0 || ey < 0.0 || ez < 0.0 {
            return 0.0;
        }
        ex * ey + ey * ez + ez * ex
    }
}

/// Triangle primitive stored in a BLAS.
#[derive(Copy, Clone, Debug)]
#[repr(C)]
pub struct Triangle {
    pub v0: [f32; 3],
    pub v1: [f32; 3],
    pub v2: [f32; 3],
    pub prim_id: u32,
}

impl Triangle {
    pub const fn zeroed() -> Self {
        Self {
            v0: [0.0; 3],
            v1: [0.0; 3],
            v2: [0.0; 3],
            prim_id: 0,
        }
    }

    #[inline]
    pub fn aabb(&self) -> Aabb {
        let mut b = Aabb::empty();
        b.grow_point(self.v0);
        b.grow_point(self.v1);
        b.grow_point(self.v2);
        b
    }

    #[inline]
    pub fn centroid(&self) -> [f32; 3] {
        [
            (self.v0[0] + self.v1[0] + self.v2[0]) * (1.0 / 3.0),
            (self.v0[1] + self.v1[1] + self.v2[1]) * (1.0 / 3.0),
            (self.v0[2] + self.v1[2] + self.v2[2]) * (1.0 / 3.0),
        ]
    }
}

/// 32-byte cache-aligned BVH2 node.
/// - If `tri_count > 0`: leaf node referencing `tri_indices[left_or_first .. left_or_first + tri_count]`.
/// - If `tri_count == 0`: internal node with left child `left_or_first` and right child `left_or_first + 1`.
#[derive(Copy, Clone, Debug)]
#[repr(C)]
pub struct BvhNode {
    pub aabb_min: [f32; 3],
    pub left_or_first: u32,
    pub aabb_max: [f32; 3],
    pub tri_count: u32,
}

impl BvhNode {
    pub const fn empty() -> Self {
        Self {
            aabb_min: [0.0; 3],
            left_or_first: 0,
            aabb_max: [0.0; 3],
            tri_count: 0,
        }
    }

    #[inline]
    pub fn is_leaf(&self) -> bool {
        self.tri_count > 0
    }
}

/// Input ray for BVH traversal.
#[derive(Copy, Clone, Debug)]
#[repr(C)]
pub struct Ray {
    pub origin: [f32; 3],
    pub dir: [f32; 3],
    pub t_min: f32,
    pub t_max: f32,
}

/// C-ABI ray intersection result returned by `trace_ray_bvh` and `gcl_vk_trace_ray_test_khr`.
#[derive(Copy, Clone, Debug, PartialEq)]
#[repr(C)]
pub struct GclRayHit {
    pub hit: u32,
    pub prim_id: u32,
    pub t: f32,
    pub u: f32,
    pub v: f32,
    pub nodes_visited: u32,
    pub tris_tested: u32,
}

impl GclRayHit {
    pub const fn miss() -> Self {
        Self {
            hit: 0,
            prim_id: u32::MAX,
            t: f32::INFINITY,
            u: 0.0,
            v: 0.0,
            nodes_visited: 0,
            tris_tested: 0,
        }
    }
}

/// Fixed-capacity `#![no_std]` BVH acceleration structure tree.
pub struct BvhTree {
    pub nodes: [BvhNode; MAX_BVH_NODES],
    pub node_count: usize,
    pub triangles: [Triangle; MAX_BVH_TRIANGLES],
    pub tri_indices: [u32; MAX_BVH_TRIANGLES],
    pub tri_count: usize,
}

impl BvhTree {
    pub const fn empty() -> Self {
        Self {
            nodes: [BvhNode::empty(); MAX_BVH_NODES],
            node_count: 0,
            triangles: [Triangle::zeroed(); MAX_BVH_TRIANGLES],
            tri_indices: [0u32; MAX_BVH_TRIANGLES],
            tri_count: 0,
        }
    }

    pub fn clear(&mut self) {
        self.node_count = 0;
        self.tri_count = 0;
    }
}

#[derive(Copy, Clone)]
struct SahBin {
    bounds: Aabb,
    count: u32,
}

impl SahBin {
    const fn empty() -> Self {
        Self {
            bounds: Aabb::empty(),
            count: 0,
        }
    }
}

/// Builds a binned-SAH BVH2 in-place inside `tree` from `tris`.
/// Returns the number of BVH nodes constructed (`0` if `tris` is empty).
pub fn build_bvh_aabb(tree: &mut BvhTree, tris: &[Triangle]) -> usize {
    tree.clear();
    let count = tris.len().min(MAX_BVH_TRIANGLES);
    if count == 0 {
        return 0;
    }

    let mut i = 0usize;
    while i < count {
        tree.triangles[i] = tris[i];
        tree.tri_indices[i] = i as u32;
        i += 1;
    }
    tree.tri_count = count;
    build_bvh_in_place(tree)
}

/// Builds a binned-SAH BVH2 in-place over `tree.triangles[0..tree.tri_count]`.
pub fn build_bvh_in_place(tree: &mut BvhTree) -> usize {
    let total_tris = tree.tri_count.min(MAX_BVH_TRIANGLES);
    if total_tris == 0 {
        tree.node_count = 0;
        return 0;
    }

    // Root node at index 0
    tree.nodes[0] = BvhNode {
        aabb_min: [0.0; 3],
        left_or_first: 0,
        aabb_max: [0.0; 3],
        tri_count: total_tris as u32,
    };
    tree.node_count = 1;

    // Explicit iterative build stack (node_idx, first_tri, count)
    let mut stack = [(0usize, 0usize, 0usize); TRAVERSAL_STACK_DEPTH];
    let mut sp = 0usize;
    stack[sp] = (0, 0, total_tris);
    sp += 1;

    while sp > 0 {
        sp -= 1;
        let (node_idx, first, count) = stack[sp];

        // Compute tight AABB and centroid bounds for this node
        let mut node_bounds = Aabb::empty();
        let mut centroid_bounds = Aabb::empty();
        let mut k = first;
        while k < first + count {
            let tri = &tree.triangles[tree.tri_indices[k] as usize];
            let tb = tri.aabb();
            node_bounds.grow_aabb(&tb);
            centroid_bounds.grow_point(tri.centroid());
            k += 1;
        }

        tree.nodes[node_idx].aabb_min = node_bounds.min;
        tree.nodes[node_idx].aabb_max = node_bounds.max;
        tree.nodes[node_idx].left_or_first = first as u32;
        tree.nodes[node_idx].tri_count = count as u32;

        // Leaf termination
        if count <= 2 || tree.node_count + 2 > MAX_BVH_NODES || sp + 2 > TRAVERSAL_STACK_DEPTH {
            continue;
        }

        // Binned Surface Area Heuristic (SAH) evaluation across X, Y, Z
        let parent_cost = (count as f32) * node_bounds.half_area();
        let mut best_axis: usize = 0;
        let mut best_split: f32 = 0.0;
        let mut best_cost: f32 = f32::INFINITY;

        let mut axis = 0usize;
        while axis < 3 {
            let c_min = centroid_bounds.min[axis];
            let c_max = centroid_bounds.max[axis];
            let extent = c_max - c_min;
            if extent > 1e-6 {
                let mut bins = [SahBin::empty(); SAH_BINS];
                let scale = (SAH_BINS as f32) / extent;

                let mut j = first;
                while j < first + count {
                    let tri = &tree.triangles[tree.tri_indices[j] as usize];
                    let c = tri.centroid()[axis];
                    let mut b_idx = ((c - c_min) * scale) as usize;
                    if b_idx >= SAH_BINS {
                        b_idx = SAH_BINS - 1;
                    }
                    bins[b_idx].count += 1;
                    bins[b_idx].bounds.grow_aabb(&tri.aabb());
                    j += 1;
                }

                // Prefix / suffix sweeps for the SAH_BINS - 1 split planes
                let mut left_area = [0.0f32; SAH_BINS - 1];
                let mut left_cnt = [0u32; SAH_BINS - 1];
                let mut right_area = [0.0f32; SAH_BINS - 1];
                let mut right_cnt = [0u32; SAH_BINS - 1];

                let mut acc_left = Aabb::empty();
                let mut sum_left = 0u32;
                let mut b = 0usize;
                while b < SAH_BINS - 1 {
                    sum_left += bins[b].count;
                    if bins[b].count > 0 {
                        acc_left.grow_aabb(&bins[b].bounds);
                    }
                    left_cnt[b] = sum_left;
                    left_area[b] = acc_left.half_area();
                    b += 1;
                }

                let mut acc_right = Aabb::empty();
                let mut sum_right = 0u32;
                let mut b = SAH_BINS - 1;
                while b > 0 {
                    sum_right += bins[b].count;
                    if bins[b].count > 0 {
                        acc_right.grow_aabb(&bins[b].bounds);
                    }
                    right_cnt[b - 1] = sum_right;
                    right_area[b - 1] = acc_right.half_area();
                    b -= 1;
                }

                let mut plane = 0usize;
                while plane < SAH_BINS - 1 {
                    if left_cnt[plane] > 0 && right_cnt[plane] > 0 {
                        let cost = (left_cnt[plane] as f32) * left_area[plane]
                            + (right_cnt[plane] as f32) * right_area[plane];
                        if cost < best_cost {
                            best_cost = cost;
                            best_axis = axis;
                            best_split = c_min + extent * ((plane + 1) as f32) / (SAH_BINS as f32);
                        }
                    }
                    plane += 1;
                }
            }
            axis += 1;
        }

        // If no beneficial SAH split was found and leaf is small, keep as leaf
        if !best_cost.is_finite() || (best_cost >= parent_cost && count <= 4) {
            continue;
        }

        // In-place Hoare-style partition of tri_indices[first..first+count]
        let mut left = first;
        let mut right = first + count;
        while left < right {
            let tri = &tree.triangles[tree.tri_indices[left] as usize];
            if tri.centroid()[best_axis] < best_split {
                left += 1;
            } else {
                right -= 1;
                tree.tri_indices.swap(left, right);
            }
        }

        let mut left_count = left - first;
        if left_count == 0 || left_count == count {
            // Degenerate split fallback: balanced median split
            left_count = count / 2;
        }
        let right_count = count - left_count;

        let left_child = tree.node_count;
        let right_child = left_child + 1;
        tree.node_count += 2;

        // Convert current node to internal node (tri_count = 0)
        tree.nodes[node_idx].left_or_first = left_child as u32;
        tree.nodes[node_idx].tri_count = 0;

        // Push right then left so left is processed first
        stack[sp] = (right_child, first + left_count, right_count);
        sp += 1;
        stack[sp] = (left_child, first, left_count);
        sp += 1;
    }

    tree.node_count
}

/// Exact slab ray-AABB intersection test (NaN-free for axis-aligned rays with zero direction components).
/// Returns `Some(t_enter)` if the ray intersects `[aabb_min, aabb_max]` within `[t_min, t_max]`.
#[inline]
pub fn intersect_aabb(
    ray: &Ray,
    aabb_min: [f32; 3],
    aabb_max: [f32; 3],
    t_max_cur: f32,
) -> Option<f32> {
    let mut tmin = ray.t_min;
    let mut tmax = t_max_cur;

    let mut axis = 0usize;
    while axis < 3 {
        let d = ray.dir[axis];
        let o = ray.origin[axis];
        let bmin = aabb_min[axis];
        let bmax = aabb_max[axis];

        if f32_abs(d) < 1e-30 {
            if o < bmin || o > bmax {
                return None;
            }
        } else {
            let inv_d = 1.0 / d;
            let mut t0 = (bmin - o) * inv_d;
            let mut t1 = (bmax - o) * inv_d;
            if t0 > t1 {
                let tmp = t0;
                t0 = t1;
                t1 = tmp;
            }
            tmin = f32_max(tmin, t0);
            tmax = f32_min(tmax, t1);
            if tmax < tmin {
                return None;
            }
        }
        axis += 1;
    }
    Some(tmin)
}

/// Exact Möller–Trumbore ray-triangle intersection.
/// Returns `Some((t, u, v))` if the ray hits the triangle within `[t_min, t_max_cur]`.
#[inline]
pub fn intersect_triangle(ray: &Ray, tri: &Triangle, t_max_cur: f32) -> Option<(f32, f32, f32)> {
    const EPSILON: f32 = 1e-7;
    let e1 = vec3_sub(tri.v1, tri.v0);
    let e2 = vec3_sub(tri.v2, tri.v0);
    let h = vec3_cross(ray.dir, e2);
    let a = vec3_dot(e1, h);
    if f32_abs(a) < EPSILON {
        return None;
    }
    let f = 1.0 / a;
    let s = vec3_sub(ray.origin, tri.v0);
    let u = f * vec3_dot(s, h);
    if u < 0.0 || u > 1.0 {
        return None;
    }
    let q = vec3_cross(s, e1);
    let v = f * vec3_dot(ray.dir, q);
    if v < 0.0 || (u + v) > 1.0 {
        return None;
    }
    let t = f * vec3_dot(e2, q);
    if t >= ray.t_min && t <= t_max_cur {
        Some((t, u, v))
    } else {
        None
    }
}

/// Ordered nearest-first BVH2 traversal using slab AABB culling + Möller–Trumbore triangle tests.
pub fn trace_ray_bvh(tree: &BvhTree, ray: &Ray) -> GclRayHit {
    let mut best = GclRayHit::miss();
    if tree.node_count == 0 || tree.tri_count == 0 || ray.t_max < ray.t_min {
        return best;
    }

    let root = &tree.nodes[0];
    if intersect_aabb(ray, root.aabb_min, root.aabb_max, ray.t_max).is_none() {
        return best;
    }

    let mut closest_t = ray.t_max;
    let mut stack = [0usize; TRAVERSAL_STACK_DEPTH];
    let mut sp = 0usize;
    stack[sp] = 0;
    sp += 1;

    while sp > 0 {
        sp -= 1;
        let node_idx = stack[sp];
        if node_idx >= tree.node_count {
            continue;
        }
        let node = &tree.nodes[node_idx];
        best.nodes_visited += 1;

        if node.is_leaf() {
            let first = node.left_or_first as usize;
            let count = node.tri_count as usize;
            let end = (first + count).min(tree.tri_count);
            let mut k = first;
            while k < end {
                let tri = &tree.triangles[tree.tri_indices[k] as usize];
                best.tris_tested += 1;
                if let Some((t, u, v)) = intersect_triangle(ray, tri, closest_t) {
                    closest_t = t;
                    best.hit = 1;
                    best.prim_id = tri.prim_id;
                    best.t = t;
                    best.u = u;
                    best.v = v;
                }
                k += 1;
            }
        } else {
            let left_idx = node.left_or_first as usize;
            let right_idx = left_idx + 1;
            if right_idx >= tree.node_count {
                continue;
            }
            let hit_l = intersect_aabb(
                ray,
                tree.nodes[left_idx].aabb_min,
                tree.nodes[left_idx].aabb_max,
                closest_t,
            );
            let hit_r = intersect_aabb(
                ray,
                tree.nodes[right_idx].aabb_min,
                tree.nodes[right_idx].aabb_max,
                closest_t,
            );

            match (hit_l, hit_r) {
                (Some(tl), Some(tr)) => {
                    if sp + 2 <= TRAVERSAL_STACK_DEPTH {
                        // Push farther child first so nearer child is popped first
                        if tl <= tr {
                            stack[sp] = right_idx;
                            stack[sp + 1] = left_idx;
                        } else {
                            stack[sp] = left_idx;
                            stack[sp + 1] = right_idx;
                        }
                        sp += 2;
                    }
                }
                (Some(_), None) => {
                    if sp < TRAVERSAL_STACK_DEPTH {
                        stack[sp] = left_idx;
                        sp += 1;
                    }
                }
                (None, Some(_)) => {
                    if sp < TRAVERSAL_STACK_DEPTH {
                        stack[sp] = right_idx;
                        sp += 1;
                    }
                }
                (None, None) => {}
            }
        }
    }

    best
}

// ============================================================================
// SpinLock-Protected Acceleration Structure Registry
// ============================================================================

pub struct RtSpinLock<T> {
    locked: AtomicBool,
    data: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for RtSpinLock<T> {}
unsafe impl<T: Send> Send for RtSpinLock<T> {}

impl<T> RtSpinLock<T> {
    pub const fn new(val: T) -> Self {
        Self {
            locked: AtomicBool::new(false),
            data: UnsafeCell::new(val),
        }
    }

    #[inline]
    pub fn with_lock<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let res = f(unsafe { &mut *self.data.get() });
        self.locked.store(false, Ordering::Release);
        res
    }
}

#[inline]
const fn align_up(val: u64, align: u64) -> u64 {
    if align <= 1 {
        val
    } else {
        (val + align - 1) & !(align - 1)
    }
}

#[inline]
pub const fn encode_as_handle(slot: usize, generation: u32) -> VkAccelerationStructureKHR {
    (ND_KIND_ACCEL_STRUCT << 48)
        | (((generation & 0xFFFF_FFFF) as u64) << 16)
        | ((slot as u64) + 1)
}

#[inline]
pub const fn decode_as_handle(handle: VkAccelerationStructureKHR) -> Option<(usize, u32)> {
    if handle == 0 {
        return None;
    }
    if (handle >> 48) != ND_KIND_ACCEL_STRUCT {
        return None;
    }
    let slot_p1 = (handle & 0xFFFF) as usize;
    if slot_p1 == 0 || slot_p1 > MAX_AS_HANDLES {
        return None;
    }
    let generation = ((handle >> 16) & 0xFFFF_FFFF) as u32;
    Some((slot_p1 - 1, generation))
}

#[inline]
const fn synth_as_device_address(slot: usize, generation: u32) -> VkDeviceAddress {
    0x0000_6C00_0000_0000u64 | (((generation as u64) & 0xFFFF) << 24) | (((slot as u64) + 1) << 16)
}

pub struct AsSlot {
    pub active: bool,
    pub generation: u32,
    pub as_type: u32,
    pub buffer: u64,
    pub offset: u64,
    pub size: u64,
    pub device_address: VkDeviceAddress,
    pub built: bool,
    pub bvh: BvhTree,
}

impl AsSlot {
    pub const fn empty() -> Self {
        Self {
            active: false,
            generation: 1,
            as_type: 0,
            buffer: 0,
            offset: 0,
            size: 0,
            device_address: 0,
            built: false,
            bvh: BvhTree::empty(),
        }
    }
}

pub struct AsRegistry {
    slots: [AsSlot; MAX_AS_HANDLES],
}

impl AsRegistry {
    pub const fn new() -> Self {
        Self {
            slots: [const { AsSlot::empty() }; MAX_AS_HANDLES],
        }
    }

    pub fn compute_build_sizes(
        &self,
        _build_type: u32,
        _as_type: u32,
        primitive_count: u32,
        out: &mut VkAccelerationStructureBuildSizesInfoKHR,
    ) {
        let prims = (primitive_count as u64).max(1);
        // Header (256 B) + BVH2 nodes (2*N * 32 B) + triangle payload (N * 48 B)
        let raw_as_size = 256u64
            .saturating_add(prims.saturating_mul(64))
            .saturating_add(prims.saturating_mul(48));
        // Build scratch: centroid/binning workspace + index scratch
        let raw_build_scratch = 4096u64.saturating_add(prims.saturating_mul(64));
        // Update scratch: refit AABB workspace
        let raw_update_scratch = 1024u64.saturating_add(prims.saturating_mul(32));

        out.s_type = VK_STRUCTURE_TYPE_ACCELERATION_STRUCTURE_BUILD_SIZES_INFO_KHR;
        out.acceleration_structure_size = align_up(raw_as_size, 256);
        out.build_scratch_size = align_up(raw_build_scratch, 256);
        out.update_scratch_size = align_up(raw_update_scratch, 256);
    }

    pub fn create_as(
        &mut self,
        as_type: u32,
        buffer: u64,
        offset: u64,
        size: u64,
    ) -> Result<VkAccelerationStructureKHR, VkResult> {
        let mut i = 0usize;
        while i < MAX_AS_HANDLES {
            if !self.slots[i].active {
                let generation = self.slots[i].generation;
                self.slots[i].active = true;
                self.slots[i].as_type = as_type;
                self.slots[i].buffer = buffer;
                self.slots[i].offset = offset;
                self.slots[i].size = size;
                self.slots[i].device_address = synth_as_device_address(i, generation);
                self.slots[i].built = false;
                self.slots[i].bvh.clear();
                return Ok(encode_as_handle(i, generation));
            }
            i += 1;
        }
        Err(VK_ERROR_TOO_MANY_OBJECTS)
    }

    pub fn destroy_as(&mut self, handle: VkAccelerationStructureKHR) {
        let Some((slot, generation)) = decode_as_handle(handle) else {
            return;
        };
        if self.slots[slot].active && self.slots[slot].generation == generation {
            self.slots[slot].active = false;
            self.slots[slot].built = false;
            self.slots[slot].bvh.clear();
            let next_gen = self.slots[slot].generation.wrapping_add(1);
            self.slots[slot].generation = if next_gen == 0 { 1 } else { next_gen };
        }
    }

    pub fn get_device_address(&self, handle: VkAccelerationStructureKHR) -> VkDeviceAddress {
        let Some((slot, generation)) = decode_as_handle(handle) else {
            return 0;
        };
        if self.slots[slot].active && self.slots[slot].generation == generation {
            self.slots[slot].device_address
        } else {
            0
        }
    }

    /// Builds a BVH in-place on `handle` from raw vertex (and optional u32 index) buffers.
    pub unsafe fn build_as_host(
        &mut self,
        handle: VkAccelerationStructureKHR,
        vertices_xyz: *const f32,
        vertex_count: u32,
        vertex_stride_bytes: u32,
        indices: *const u32,
        index_count: u32,
    ) -> VkResult {
        let Some((slot, generation)) = decode_as_handle(handle) else {
            return VK_ERROR_INITIALIZATION_FAILED;
        };
        if !self.slots[slot].active || self.slots[slot].generation != generation {
            return VK_ERROR_INITIALIZATION_FAILED;
        }
        if vertices_xyz.is_null() || vertex_count < 3 {
            return VK_ERROR_INITIALIZATION_FAILED;
        }

        let stride = if vertex_stride_bytes == 0 {
            12usize
        } else {
            vertex_stride_bytes as usize
        };
        if stride < 12 {
            return VK_ERROR_INITIALIZATION_FAILED;
        }

        let base_bytes = vertices_xyz as *const u8;
        let vcount = vertex_count as usize;
        let tree = &mut self.slots[slot].bvh;
        tree.clear();

        let read_vertex = |idx: usize| -> [f32; 3] {
            let p = unsafe { base_bytes.add(idx * stride) as *const f32 };
            unsafe { [core::ptr::read_unaligned(p), core::ptr::read_unaligned(p.add(1)), core::ptr::read_unaligned(p.add(2))] }
        };

        let mut tri_written = 0usize;
        if !indices.is_null() && index_count >= 3 {
            let tri_total = ((index_count as usize) / 3).min(MAX_BVH_TRIANGLES);
            let mut t = 0usize;
            while t < tri_total {
                let i0 = unsafe { *indices.add(t * 3) } as usize;
                let i1 = unsafe { *indices.add(t * 3 + 1) } as usize;
                let i2 = unsafe { *indices.add(t * 3 + 2) } as usize;
                if i0 < vcount && i1 < vcount && i2 < vcount {
                    tree.triangles[tri_written] = Triangle {
                        v0: read_vertex(i0),
                        v1: read_vertex(i1),
                        v2: read_vertex(i2),
                        prim_id: t as u32,
                    };
                    tree.tri_indices[tri_written] = tri_written as u32;
                    tri_written += 1;
                }
                t += 1;
            }
        } else {
            let tri_total = (vcount / 3).min(MAX_BVH_TRIANGLES);
            let mut t = 0usize;
            while t < tri_total {
                tree.triangles[tri_written] = Triangle {
                    v0: read_vertex(t * 3),
                    v1: read_vertex(t * 3 + 1),
                    v2: read_vertex(t * 3 + 2),
                    prim_id: t as u32,
                };
                tree.tri_indices[tri_written] = tri_written as u32;
                tri_written += 1;
                t += 1;
            }
        }

        if tri_written == 0 {
            return VK_ERROR_OUT_OF_HOST_MEMORY;
        }
        tree.tri_count = tri_written;
        build_bvh_in_place(tree);
        self.slots[slot].built = true;
        VK_SUCCESS
    }

    pub fn trace_ray(&self, handle: VkAccelerationStructureKHR, ray: &Ray) -> Result<GclRayHit, VkResult> {
        let Some((slot, generation)) = decode_as_handle(handle) else {
            return Err(VK_ERROR_INITIALIZATION_FAILED);
        };
        if !self.slots[slot].active || self.slots[slot].generation != generation || !self.slots[slot].built {
            return Err(VK_ERROR_INITIALIZATION_FAILED);
        }
        Ok(trace_ray_bvh(&self.slots[slot].bvh, ray))
    }

    pub fn active_count(&self) -> usize {
        let mut n = 0usize;
        let mut i = 0usize;
        while i < MAX_AS_HANDLES {
            if self.slots[i].active {
                n += 1;
            }
            i += 1;
        }
        n
    }
}

pub static GLOBAL_RT: RtSpinLock<AsRegistry> = RtSpinLock::new(AsRegistry::new());
