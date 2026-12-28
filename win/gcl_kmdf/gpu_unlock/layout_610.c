// SPDX-License-Identifier: GPL-2.0-only
/* Thin C wrapper around the freestanding Rust WPR2 layout calculator
 * (`kernel/vbios_610.rs`, linked via `gcl_policy.obj`).
 */
#include "diagnostic.h"
#ifdef __KERNEL__
#include <linux/errno.h>
#else
#include <errno.h>
#endif

#include "layout_610.h"
#include "../../../kernel/gcl_rs.h"

#ifdef C_ASSERT
C_ASSERT(sizeof(struct gpu_unlock_layout_out) == sizeof(struct gcl_rs_layout_out));
#endif

static int layout_rc_to_errno(u32 rc)
{
	switch (rc) {
	case GCL_RS_VBIOS_OK:
		return 0;
	case GCL_RS_VBIOS_ERR_ERANGE:
		return -ERANGE;
	case GCL_RS_VBIOS_ERR_EOVERFLOW:
		return -EOVERFLOW;
	case GCL_RS_VBIOS_ERR_EINVAL:
	default:
		return -EINVAL;
	}
}

int gpu_unlock_layout(const struct gpu_unlock_layout_in *in,
		      struct gpu_unlock_layout_out *out)
{
	struct gcl_rs_layout_in rs_in;
	u32 rc;

	if (!in || !out)
		return GU_DIAG(-EINVAL);

	rs_in.usable_fb = in->usable_fb;
	rs_in.vga_base = in->vga_base;
	rs_in.mmu_lock_valid = in->mmu_lock_valid ? 1u : 0u;
	rs_in._pad0 = 0;
	rs_in.mmu_lock_low = in->mmu_lock_low;
	rs_in.frts_size = in->frts_size;
	rs_in.boot_size = in->boot_size;
	rs_in.image_size = in->image_size;
	rs_in.nonwpr_size = in->nonwpr_size;
	rs_in.heap_request = in->heap_request;

	rc = gcl_rs_layout_compute(&rs_in, (struct gcl_rs_layout_out *)out);
	return rc == GCL_RS_VBIOS_OK ? 0 : GU_DIAG(layout_rc_to_errno(rc));
}
