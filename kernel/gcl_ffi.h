/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef GCL_FFI_H
#define GCL_FFI_H

#include <linux/types.h>

struct device;
struct firmware;
struct pci_dev;

/* C entry points shared by the module's PCI, virtio and Rust code. */
u32 gcl_read32(void __iomem *page, u32 index);
void gcl_write32(void __iomem *page, u32 index, u32 value);
int gcl_ga10x_reference(struct device *dev, const struct firmware **image,
                         const struct firmware **loader);

void *gcl_vzalloc(size_t bytes);
void gcl_dep_put(void *dep);
int gcl_dep_poll(void *dep, u64 id);
void gcl_exchange_put(void *dep);
void *gcl_exchange_info(void *dep, u64 *job, u64 *len, u8 **data);
int gcl_vq_submit(void *context, u32 slot, u32 op, u32 resource_id,
                  u32 page, u64 fence);
int gcl_vq_kick(void *context);
int gcl_vq_wait(void *context, u32 *slot, u64 *fence);
void *gcl_vq_page(void *context, u32 page);
int gcl_virtio_register(void);
void gcl_virtio_unregister(void);

int gcl_edu_transfer(void *ctx, u64 src, u64 dst, u64 bytes, u32 cmd);
int gcl_lab_peer(struct pci_dev *edu_dev, void *ctx);
int gcl_edu_peer_test(struct pci_dev *p, void *ctx, void __iomem *page, u64 phys);
bool gcl_edu_peer_requested(void);
u32 gcl_gsp_load(void *ctx, size_t pos);
void gcl_gsp_publish(void *ctx, size_t pos, u32 value);
u64 gcl_gsp_time(void);
int gcl_gsp_copy(void *ctx, size_t off, u8 *data, bool write);
int gcl_gsp_platform(void *ctx, u64 *words);
void gcl_gsp_record(void *ctx, u32 mask, u32 tpcs, u32 regions, u64 bytes, const u64 *memory);
int gcl_gsp_begin(void *ctx, u32 low, u32 high);
int gcl_boot_step(void *ctx, u32 step, u64 epoch, u32 fault);
int gcl_boot_drain(void *ctx);
void gcl_boot_release(void *ctx, u32 step);
int gcl_boot_report(void *ctx, u64 epoch, u32 fault, int rc, u32 retained);
int gcl_edu_register(void);
void gcl_edu_unregister(void);

#endif
