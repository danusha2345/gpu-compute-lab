/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef GCL_DIRECT_H
#define GCL_DIRECT_H
#include <linux/pci.h>
#include <nvif/parent.h>
#include <nvif/client.h>
#include <nvif/device.h>
#include <nvif/mmu.h>
#include <nvif/mem.h>
#include <nvif/vmm.h>
#include "bar1_linux.h"

struct gcl_gpu {
	struct pci_dev *pci;
	struct nvkm_device *hw;
	struct nvif_parent parent;
	struct nvif_client cli;
	struct nvif_device dev;
	struct nvif_mmu mmu;
	struct nvif_vmm vmm;
	void __iomem *bar0;
	void __iomem *bar1_probe;
	struct gcl_bar1_linux_state bar1;
	bool master, ready, published;
};

struct gcl_mem {
	struct nvif_mem mem;
	struct nvif_vma va;
	dma_addr_t *pages, dma;
	void *cpu;
	u64 len;
};

/* One in-flight batch per channel. Producer advances only after the
 * previous tag and USERD GET are both observed. No shared command pages. */
struct gcl_queue {
	struct gcl_gpu *g;
	struct nvif_object channel, copy;
	struct nvif_mem userd;
	struct gcl_mem push;
	void __iomem *ctrl, *sem;
	u32 token, chid, put, tag;
	bool armed, busy;
};

struct window {
	struct gcl_mem buf;
	u64 bar;
	void __iomem *io;
	bool mapped;
};

int gcl_window_open(struct gcl_gpu *, struct window *, bool, u64);
void gcl_window_close(struct gcl_gpu *, struct window *);
int gcl_peer_bar1_map(struct gcl_gpu *peer, u64 vram_pa, u64 len,
		      phys_addr_t *bar1_addr);
int gcl_queue_open(struct gcl_gpu *, struct gcl_queue *);
void gcl_queue_close(struct gcl_queue *);
int gcl_arm(struct gcl_queue *, const u32 *, u32, void __iomem *, u32);
void gcl_kick(struct gcl_queue *);
int gcl_wait(struct gcl_queue *);
int gcl_drain(struct gcl_queue *);
int gcl_bench(struct gcl_gpu *, struct gcl_gpu *);
extern int gcl_rs_stream(u64, u64, u64, u32, u32, u32, u32, u32 *, u32);
int gcl_map(struct gcl_gpu *, struct gcl_mem *, bool, bool);
int gcl_import(struct gcl_gpu *, struct gcl_mem *, dma_addr_t, bool);
int gcl_alloc(struct gcl_gpu *, struct gcl_mem *, u64);
void gcl_free(struct gcl_gpu *, struct gcl_mem *);
int gcl_submit(struct gcl_gpu *, const u32 *, u32, void __iomem *, u32);
int gcl_test(struct gcl_gpu *, struct gcl_gpu *, bool);
u64 gcl_direct_leaf(const dma_addr_t *, u64);
extern u64 gcl_rs_leaf(u64 addr, u64 flags);
u64 gcl_direct_vram(u64);
extern u64 gcl_rs_fifo(u64, u32);
extern int gcl_rs_batch(u64 src, u64 dst, u64 sem, u32 len, u32 tag, u32 *out);
extern u32 gcl_rs_pattern(u32 tag, u32 index);
/* BAR1 FFI prototypes and structs are provided by bar1_linux.h. */
#endif
