// SPDX-License-Identifier: GPL-2.0-only
#include "diagnostic.h"
/* Thin C wrapper around the freestanding Rust VBIOS / FWSEC parser
 * (`kernel/vbios_610.rs`, linked via `gcl_policy.obj`).
 * Preserves the exact public C API and errno semantics of `vbios_610.h`.
 */
#ifdef __KERNEL__
#include <linux/errno.h>
#include <linux/string.h>
#else
#include <errno.h>
#include <string.h>
#endif
#include "vbios_610.h"
#include "../../../kernel/gcl_rs.h"

/* FWSEC application selected for the VBIOS request. */
#ifndef GPU_UNLOCK_FWSEC_APP
#define GPU_UNLOCK_FWSEC_APP GCL_RS_VBIOS_DEFAULT_FWSEC_APP
#endif

#ifdef C_ASSERT
C_ASSERT(sizeof(struct gpu_unlock_fwsec) == sizeof(struct gcl_rs_vbios_fwsec));
#endif

static int vbios_rc_to_errno(u32 rc)
{
	switch (rc) {
	case GCL_RS_VBIOS_OK:
		return 0;
	case GCL_RS_VBIOS_ERR_EOPNOTSUPP:
		return -EOPNOTSUPP;
	case GCL_RS_VBIOS_ERR_ENOENT:
		return -ENOENT;
	case GCL_RS_VBIOS_ERR_ERANGE:
		return -ERANGE;
	case GCL_RS_VBIOS_ERR_EOVERFLOW:
		return -EOVERFLOW;
	case GCL_RS_VBIOS_ERR_EINVAL:
	default:
		return -EINVAL;
	}
}

int gpu_unlock_vbios_fwsec(const u8 *rom, size_t length, struct gpu_unlock_fwsec *out)
{
	u32 rc;

	if (!rom || !out || length > GCL_RS_VBIOS_MAX_ROM_LEN)
		return GU_DIAG(-EINVAL);
	memset(out, 0, sizeof(*out));

	rc = gcl_rs_vbios_parse_fwsec(rom, length, (uint8_t)GPU_UNLOCK_FWSEC_APP,
				      (struct gcl_rs_vbios_fwsec *)out);
	if (rc != GCL_RS_VBIOS_OK)
		return GU_DIAG(vbios_rc_to_errno(rc));

	GU_NOTE("FWSEC geometry: ver=%u image_off=%#x size=%#x imem=%#x va=%#x pa=%#x dmem=%#x pa=%#x pkc=%#x interface=%#x engine=%#x ucode=%u signatures=%u versions=%#x bytes=%u\n",
		out->version, out->image_off, out->image_size, out->imem_size,
		out->imem_va, out->imem_pa, out->dmem_size, out->dmem_pa,
		out->pkc_off, out->interface_off, out->engine_mask,
		out->ucode_id, out->sig_count, out->sig_versions, out->sig_bytes);
	return 0;
}

int gpu_unlock_fwsec_sig_offset(u32 versions, u32 fuse_version, u32 sig_size, u32 *offset)
{
	u32 rc;

	GU_NOTE("FWSEC signature selection: versions=%#x fuse_version=%u sig_bytes=%u\n",
		versions, fuse_version, sig_size);
	if (!offset)
		return GU_DIAG(-EINVAL);
	rc = gcl_rs_fwsec_sig_offset(versions, fuse_version, sig_size, offset);
	return rc == GCL_RS_VBIOS_OK ? 0 : GU_DIAG(vbios_rc_to_errno(rc));
}

int gpu_unlock_fwsec_patch_frts(u8 *image, const struct gpu_unlock_fwsec *fw, u64 frts_offset)
{
	u32 rc;

	if (!image || !fw)
		return GU_DIAG(-EINVAL);
	rc = gcl_rs_fwsec_patch_frts(image, (size_t)fw->image_size,
				     (const struct gcl_rs_vbios_fwsec *)fw,
				     frts_offset);
	return rc == GCL_RS_VBIOS_OK ? 0 : GU_DIAG(vbios_rc_to_errno(rc));
}
