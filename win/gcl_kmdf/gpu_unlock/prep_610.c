// SPDX-License-Identifier: GPL-2.0-only
/* Thin C wrapper around the freestanding Rust firmware/prep module
 * (`kernel/fw_prep_610.rs`, linked via `gcl_policy.obj`).
 * Preserves the exact public C API and errno semantics of `prep_610.h`.
 */
#include "diagnostic.h"
#ifdef __KERNEL__
#include <linux/errno.h>
#include <linux/string.h>
#else
#include <errno.h>
#include <stdbool.h>
#include <string.h>
#endif

#include "prep_610.h"
#include "../../../kernel/gcl_rs.h"

#ifdef C_ASSERT
C_ASSERT(sizeof(struct gpu_unlock_booter_hdr) == sizeof(struct gcl_rs_booter_hdr));
C_ASSERT(sizeof(struct gpu_unlock_span) == sizeof(struct gcl_rs_span));
C_ASSERT(sizeof(struct gpu_unlock_radix_plan) == sizeof(struct gcl_rs_radix_plan));
C_ASSERT(sizeof(struct gpu_unlock_boot_desc) == sizeof(struct gcl_rs_boot_desc));
C_ASSERT(sizeof(struct gpu_unlock_wpr_args) == sizeof(struct gcl_rs_wpr_args));
C_ASSERT(sizeof(struct gpu_unlock_layout_out) == sizeof(struct gcl_rs_layout_out));
#endif

static int fw_rc_to_errno(u32 rc)
{
	switch (rc) {
	case GCL_RS_FW_OK:
		return 0;
	case GCL_RS_FW_ERR_EOPNOTSUPP:
		return -EOPNOTSUPP;
	case GCL_RS_FW_ERR_ENOENT:
		return -ENOENT;
	case GCL_RS_FW_ERR_ERANGE:
		return -ERANGE;
	case GCL_RS_FW_ERR_EOVERFLOW:
		return -EOVERFLOW;
	case GCL_RS_FW_ERR_EINVAL:
	default:
		return -EINVAL;
	}
}

u32 gpu_unlock_fuse_version(u32 raw)
{
	return gcl_rs_fw_fuse_version(raw);
}

int gpu_unlock_booter_patch(u8 *image, u32 image_size,
			    const struct gpu_unlock_booter_hdr *hdr,
			    const u8 *signatures, u32 sig_bytes, u32 fuse_ver)
{
	u32 rc = gcl_rs_fw_booter_patch(image, image_size,
					(const struct gcl_rs_booter_hdr *)hdr,
					signatures, sig_bytes, fuse_ver);
	return rc == GCL_RS_FW_OK ? 0 : GU_DIAG(fw_rc_to_errno(rc));
}

int gpu_unlock_elf_section(const u8 *elf, size_t length, const char *name,
			   struct gpu_unlock_span *span)
{
	u32 rc;

	if (!name)
		return GU_DIAG(-EINVAL);
	rc = gcl_rs_fw_elf_section(elf, length, (const uint8_t *)name,
				   strlen(name), (struct gcl_rs_span *)span);
	return rc == GCL_RS_FW_OK ? 0 : GU_DIAG(fw_rc_to_errno(rc));
}

int gpu_unlock_radix_plan(u64 size, struct gpu_unlock_radix_plan *plan)
{
	u32 rc = gcl_rs_fw_radix_plan(size, (struct gcl_rs_radix_plan *)plan);
	return rc == GCL_RS_FW_OK ? 0 : GU_DIAG(fw_rc_to_errno(rc));
}

int gpu_unlock_boot_desc_parse(const u8 *data, size_t size, u32 image_size,
			       struct gpu_unlock_boot_desc *out)
{
	u32 rc = gcl_rs_fw_boot_desc_parse(data, size, image_size,
					   (struct gcl_rs_boot_desc *)out);
	return rc == GCL_RS_FW_OK ? 0 : GU_DIAG(fw_rc_to_errno(rc));
}

int gpu_unlock_radix_page(u8 out[GU_RADIX_PAGE], const u64 *children, size_t count)
{
	u32 rc = gcl_rs_fw_radix_page(out, GU_RADIX_PAGE, children, count);
	return rc == GCL_RS_FW_OK ? 0 : GU_DIAG(fw_rc_to_errno(rc));
}

int gpu_unlock_wpr_meta_pack(u8 out[GU_WPR_META_SIZE],
			     const struct gpu_unlock_layout_out *layout,
			     const struct gpu_unlock_wpr_args *a)
{
	u32 rc = gcl_rs_fw_wpr_meta_pack(out, GU_WPR_META_SIZE,
					 (const struct gcl_rs_layout_out *)layout,
					 (const struct gcl_rs_wpr_args *)a);
	return rc == GCL_RS_FW_OK ? 0 : GU_DIAG(fw_rc_to_errno(rc));
}

u32 gpu_unlock_dma_cmd(bool imem, bool secure)
{
	return gcl_rs_fw_dma_cmd(imem ? 1u : 0u, secure ? 1u : 0u);
}
