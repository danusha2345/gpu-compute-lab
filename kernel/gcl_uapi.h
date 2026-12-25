/* SPDX-License-Identifier: GPL-2.0-only WITH Linux-syscall-note */
#ifndef GCL_UAPI_H
#define GCL_UAPI_H

#include <linux/ioctl.h>
#include <linux/types.h>

#define GCL_IOCTL_MAGIC 'G'

/* Current state of the GSP-RM-safe sliding BAR1 VRAM window. */
struct gcl_bar1_info {
	__u64 bar1_phys;
	__u64 bar1_len;
	__u64 mapped_base_pa;
	__u64 mapped_bytes;
	__u64 vram_bytes;
	__u64 vram_free_limit;
	__u64 diag;
	__u32 active;
	__u32 reserved;
};

/* Request to slide the BAR1 window to cover [target_pa, target_pa + length). */
struct gcl_bar1_slide_req {
	__u64 target_pa;
	__u64 length;
	__u64 mapped_base_pa;
	__u64 bar1_offset;
};

#define GCL_IOCTL_BAR1_INFO  _IOR(GCL_IOCTL_MAGIC, 0x20, struct gcl_bar1_info)
#define GCL_IOCTL_BAR1_SLIDE _IOWR(GCL_IOCTL_MAGIC, 0x21, struct gcl_bar1_slide_req)

#endif /* GCL_UAPI_H */
