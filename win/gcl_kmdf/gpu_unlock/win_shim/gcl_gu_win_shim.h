#ifndef GCL_GU_WIN_SHIM_H
#define GCL_GU_WIN_SHIM_H

#include <ntddk.h>
#include <wdf.h>
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>
#include <string.h>
#include <stdarg.h>
#include <stdio.h>

/* Suppress benign MSVC warnings on Linux-style kernel code */
#pragma warning(disable: 4100 4127 4189 4200 4201 4204 4214 4242 4244 4245 4267 4389 4456 4457 4459 4706)

typedef uint8_t  u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;
typedef int8_t   s8;
typedef int16_t  s16;
typedef int32_t  s32;
typedef int64_t  s64;
typedef uint64_t dma_addr_t;
typedef uint64_t resource_size_t;
typedef uint32_t gfp_t;

#ifndef __iomem
#define __iomem
#endif
#ifndef __always_inline
#define __always_inline __forceinline
#endif
#ifndef __maybe_unused
#define __maybe_unused
#endif
#ifndef likely
#define likely(x)   (x)
#define unlikely(x) (x)
#endif
#ifndef barrier
#define barrier() _ReadWriteBarrier()
#endif
#ifndef rmb
#define rmb() KeMemoryBarrier()
#define wmb() KeMemoryBarrier()
#define mb()  KeMemoryBarrier()
#endif
#ifndef dma_wmb
#define dma_wmb() KeMemoryBarrier()
#define dma_rmb() KeMemoryBarrier()
#endif

#define LINUX_VERSION_CODE 0x060c00
#define KERNEL_VERSION(a,b,c) (((a) << 16) + ((b) << 8) + (c))

#ifndef PAGE_SIZE
#define PAGE_SIZE 4096U
#endif
#ifndef PAGE_SHIFT
#define PAGE_SHIFT 12U
#endif
#ifndef PAGE_MASK
#define PAGE_MASK (~((u64)PAGE_SIZE - 1ULL))
#endif

#ifndef ARRAY_SIZE
#define ARRAY_SIZE(a) (sizeof(a) / sizeof((a)[0]))
#endif
#ifndef BIT
#define BIT(n) (1ULL << (n))
#endif
#ifndef GENMASK
#define GENMASK(h, l) (((~0ULL) - (1ULL << (l)) + 1ULL) & (~0ULL >> (63 - (h))))
#endif
#ifndef ALIGN
#define ALIGN(x, a) (((x) + ((a) - 1)) & ~((a) - 1))
#endif
#ifndef IS_ALIGNED
#define IS_ALIGNED(x, a) (((x) & ((a) - 1)) == 0)
#endif
#ifndef DIV_ROUND_UP
#define DIV_ROUND_UP(n, d) (((n) + (d) - 1) / (d))
#endif
#ifndef min_t
#define min_t(type, x, y) ((type)(x) < (type)(y) ? (type)(x) : (type)(y))
#endif
#ifndef max_t
#define max_t(type, x, y) ((type)(x) > (type)(y) ? (type)(x) : (type)(y))
#endif
#ifndef min
#define min(x, y) ((x) < (y) ? (x) : (y))
#endif
#ifndef max
#define max(x, y) ((x) > (y) ? (x) : (y))
#endif
#ifndef lower_32_bits
#define lower_32_bits(n) ((u32)((u64)(n) & 0xffffffffULL))
#endif
#ifndef upper_32_bits
#define upper_32_bits(n) ((u32)(((u64)(n) >> 16) >> 16))
#endif

#define GFP_KERNEL 0U
#define GFP_ATOMIC 0U
#define DMA_BIT_MASK(n) (((n) == 64) ? ~0ULL : ((1ULL << (n)) - 1ULL))

/* Linux errno values */
#ifndef EPERM
#define EPERM        1
#define ENOENT       2
#define EIO          5
#define ENXIO        6
#define EAGAIN      11
#define ENOMEM      12
#define EACCES      13
#define EFAULT      14
#define EBUSY       16
#define EEXIST      17
#define ENODEV      19
#define EINVAL      22
#define ERANGE      34
#define ENOSYS      38
#define ENOSPC      28
#define EPROTO      71
#define EOVERFLOW   75
#define EOPNOTSUPP  95
#define ETIMEDOUT  110
#define EALREADY   114
#endif

/* Little-endian helpers (x86-64 is LE) */
static __forceinline u16 le16_to_cpu(u16 x) { return x; }
static __forceinline u32 le32_to_cpu(u32 x) { return x; }
static __forceinline u64 le64_to_cpu(u64 x) { return x; }
static __forceinline u16 cpu_to_le16(u16 x) { return x; }
static __forceinline u32 cpu_to_le32(u32 x) { return x; }
static __forceinline u64 cpu_to_le64(u64 x) { return x; }
static __forceinline u16 get_unaligned_le16(const void *p) { u16 v; memcpy(&v, p, 2); return v; }
static __forceinline u32 get_unaligned_le32(const void *p) { u32 v; memcpy(&v, p, 4); return v; }
static __forceinline u64 get_unaligned_le64(const void *p) { u64 v; memcpy(&v, p, 8); return v; }

/* MMIO */
static __forceinline u32 readl(const volatile void __iomem *addr) {
    return READ_REGISTER_ULONG((volatile ULONG *)addr);
}
static __forceinline void writel(u32 val, volatile void __iomem *addr) {
    WRITE_REGISTER_ULONG((volatile ULONG *)addr, (ULONG)val);
}
static __forceinline u32 ioread32(const volatile void __iomem *addr) { return readl(addr); }
static __forceinline void iowrite32(u32 val, volatile void __iomem *addr) { writel(val, addr); }

/* Time & sleep */
typedef s64 ktime_t;
static __forceinline u64 ktime_get_ns(void) {
    return (u64)KeQueryInterruptTime() * 100ULL;
}
static __forceinline ktime_t ktime_get(void) {
    return (ktime_t)ktime_get_ns();
}
static __forceinline ktime_t ktime_add_us(ktime_t kt, u64 usec) {
    return kt + (ktime_t)(usec * 1000ULL);
}
static __forceinline int ktime_compare(ktime_t cmp1, ktime_t cmp2) {
    if (cmp1 < cmp2) return -1;
    if (cmp1 > cmp2) return 1;
    return 0;
}
static __forceinline void msleep(unsigned int ms) {
    LARGE_INTEGER li;
    li.QuadPart = -10000LL * (LONGLONG)ms;
    KeDelayExecutionThread(KernelMode, FALSE, &li);
}
static __forceinline void usleep_range(unsigned long min_us, unsigned long max_us) {
    (void)max_us;
    if (min_us >= 1000UL) {
        msleep((unsigned int)((min_us + 999UL) / 1000UL));
    } else if (min_us > 0UL) {
        KeStallExecutionProcessor((ULONG)min_us);
    }
}
static __forceinline void udelay(unsigned long us) {
    KeStallExecutionProcessor((ULONG)us);
}

/* Kernel heap */
#define GCL_GU_TAG 'uGlG'
static __forceinline void *kmalloc(size_t sz, gfp_t gfp) {
    (void)gfp;
    return sz ? ExAllocatePool2(POOL_FLAG_NON_PAGED, sz, GCL_GU_TAG) : NULL;
}
static __forceinline void *kzalloc(size_t sz, gfp_t gfp) {
    return kmalloc(sz, gfp); /* ExAllocatePool2 zeroes memory */
}
static __forceinline void *kcalloc(size_t n, size_t sz, gfp_t gfp) {
    return kmalloc(n * sz, gfp);
}
static __forceinline void *kvzalloc(size_t sz, gfp_t gfp) { return kzalloc(sz, gfp); }
static __forceinline void *kvmalloc(size_t sz, gfp_t gfp) { return kmalloc(sz, gfp); }
static __forceinline void *kvcalloc(size_t n, size_t sz, gfp_t gfp) { return kcalloc(n, sz, gfp); }
static __forceinline void memcpy_fromio(void *dst, const volatile void __iomem *src, size_t count) {
    u8 *d = (u8 *)dst;
    const volatile u8 *s = (const volatile u8 *)src;
    while (count >= 4) {
        u32 v = READ_REGISTER_ULONG((volatile ULONG *)s);
        memcpy(d, &v, 4);
        d += 4; s += 4; count -= 4;
    }
    while (count--) {
        *d++ = READ_REGISTER_UCHAR((volatile UCHAR *)s++);
    }
}
static __forceinline void *vmalloc(size_t sz) { return kmalloc(sz, 0); }
static __forceinline void *vzalloc(size_t sz) { return kzalloc(sz, 0); }
static __forceinline void kfree(const void *p) { if (p) ExFreePoolWithTag((PVOID)p, GCL_GU_TAG); }
static __forceinline void kvfree(const void *p) { kfree(p); }
static __forceinline void vfree(const void *p) { kfree(p); }

/* PCI constants */
#define PCI_VENDOR_ID           0x00
#define PCI_DEVICE_ID           0x02
#define PCI_COMMAND             0x04
#define PCI_COMMAND_IO          0x0001
#define PCI_COMMAND_MEMORY      0x0002
#define PCI_COMMAND_MASTER      0x0004
#define PCI_STATUS              0x06
#define PCI_STATUS_CAP_LIST     0x0010
#define PCI_CACHE_LINE_SIZE     0x0c
#define PCI_BASE_ADDRESS_0      0x10
#define PCI_CAPABILITY_LIST     0x34
#define PCI_INTERRUPT_LINE      0x3c

#define PCI_CAP_ID_PM           0x01
#define PCI_CAP_ID_EXP          0x10
#define PCI_PM_CTRL             4
#define PCI_PM_CTRL_STATE_MASK  0x0003
#define PCI_EXP_DEVCAP          0x04
#define PCI_EXP_DEVCAP_FLR      0x10000000u
#define PCI_EXP_DEVCTL          0x08
#define PCI_EXP_DEVCTL_BCR_FLR  0x8000u
#define PCI_EXP_DEVSTA          0x0a
#define PCI_EXP_DEVSTA_TRPND    0x0020u

#define PCI_D0                  0
#define PCI_UNKNOWN             5
#define PCI_DEV_FLAGS_NO_FLR_RESET 0x100u
#define IORESOURCE_MEM          0x00000200u

/* Minimal Linux device / pci_dev / firmware wrappers backed by GCL_HW */
struct device {
    void *hw_ctx;
    char name[32];
    u64 *dma_mask;
    u64 coherent_dma_mask;
    u64 dma_mask_storage;
    int devres_lock;
    int devres_head;
};

struct pci_dev {
    struct device dev;
    u16 vendor;
    u16 device;
    u16 subsystem_vendor;
    u16 subsystem_device;
    int current_state;
    u8  pm_cap;
    u8  pcie_cap;
    u32 dev_flags;
    void __iomem *bar0;
    u64 bar0_len;
    BUS_INTERFACE_STANDARD *bus_if;
    /* Saved PCI config state for FLR restore */
    u32 saved_cfg[16];
    u16 saved_devctl;
    bool state_saved;
};

struct firmware {
    size_t size;
    const u8 *data;
};

/* Logging */
void gcl_gu_log_printf(const char *prefix, const char *fmt, ...);
#define dev_info(d, fmt, ...) gcl_gu_log_printf("[INFO] ", fmt, ##__VA_ARGS__)
#define dev_warn(d, fmt, ...) gcl_gu_log_printf("[WARN] ", fmt, ##__VA_ARGS__)
#define dev_err(d, fmt, ...)  gcl_gu_log_printf("[ERR ] ", fmt, ##__VA_ARGS__)
#define dev_dbg(d, fmt, ...)  do { (void)(d); } while (0)
#define pr_info(fmt, ...)     gcl_gu_log_printf("[INFO] ", fmt, ##__VA_ARGS__)
#define pr_err(fmt, ...)      gcl_gu_log_printf("[ERR ] ", fmt, ##__VA_ARGS__)
#define pr_warn(fmt, ...)     gcl_gu_log_printf("[WARN] ", fmt, ##__VA_ARGS__)
#define pr_debug(fmt, ...)    do { } while (0)
#define MODULE_FIRMWARE(x)

/* Module / devres stubs */
#define THIS_MODULE ((void *)0)
#define spin_lock_irqsave(lock, flags)     do { (void)(lock); (flags) = 0; } while (0)
#define spin_unlock_irqrestore(lock, flags) do { (void)(lock); (void)(flags); } while (0)
static __forceinline int list_empty(const int *head) { (void)head; return 1; }
static __forceinline void *devres_open_group(struct device *d, void *id, gfp_t g) { (void)d;(void)id;(void)g; return (void *)1; }
static __forceinline int devres_release_group(struct device *d, void *id) { (void)d;(void)id; return 0; }
static __forceinline int dma_set_mask(struct device *d, u64 mask) { if (d && d->dma_mask) *d->dma_mask = mask; return 0; }
static __forceinline int dma_set_coherent_mask(struct device *d, u64 mask) { if (d) d->coherent_dma_mask = mask; return 0; }
static __forceinline void __module_get(void *m) { (void)m; }
static __forceinline struct pci_dev *pci_dev_get(struct pci_dev *p) { return p; }
static __forceinline void pci_dev_put(struct pci_dev *p) { (void)p; }
static __forceinline int devres_destroy(struct device *d, void *r, void *m, void *md) { (void)d;(void)r;(void)m;(void)md; return -ENOENT; }
static __forceinline int aperture_remove_conflicting_pci_devices(struct pci_dev *p, const char *n) { (void)p; (void)n; return 0; }

/* Bridge functions implemented in gcl_gpu_unlock.c */
int  gcl_gu_pci_read(struct pci_dev *pdev, int off, void *buf, int len);
int  gcl_gu_pci_write(struct pci_dev *pdev, int off, const void *buf, int len);
int  gcl_gu_pci_save_state(struct pci_dev *pdev);
void gcl_gu_pci_restore_state(struct pci_dev *pdev);
int  gcl_gu_pcie_flr(struct pci_dev *pdev);
void *gcl_gu_dma_alloc(struct device *dev, size_t size, dma_addr_t *dma_handle);
void gcl_gu_dma_free(struct device *dev, size_t size, void *cpu_addr, dma_addr_t dma_handle);
int  gcl_gu_request_firmware(const struct firmware **fw, const char *name, struct device *dev);
void gcl_gu_release_firmware(const struct firmware *fw);

static __forceinline int pci_read_config_byte(struct pci_dev *p, int o, u8 *v)   { return gcl_gu_pci_read(p, o, v, 1); }
static __forceinline int pci_read_config_word(struct pci_dev *p, int o, u16 *v)  { return gcl_gu_pci_read(p, o, v, 2); }
static __forceinline int pci_read_config_dword(struct pci_dev *p, int o, u32 *v) { return gcl_gu_pci_read(p, o, v, 4); }
static __forceinline int pci_write_config_byte(struct pci_dev *p, int o, u8 v)   { return gcl_gu_pci_write(p, o, &v, 1); }
static __forceinline int pci_write_config_word(struct pci_dev *p, int o, u16 v)  { return gcl_gu_pci_write(p, o, &v, 2); }
static __forceinline int pci_write_config_dword(struct pci_dev *p, int o, u32 v) { return gcl_gu_pci_write(p, o, &v, 4); }

static __forceinline bool pci_is_pcie(struct pci_dev *p) { return p && p->pcie_cap != 0; }
static __forceinline int pcie_capability_read_word(struct pci_dev *p, int pos, u16 *val) {
    if (!p || !p->pcie_cap) return -EINVAL;
    return pci_read_config_word(p, (int)p->pcie_cap + pos, val);
}
static __forceinline int pcie_capability_read_dword(struct pci_dev *p, int pos, u32 *val) {
    if (!p || !p->pcie_cap) return -EINVAL;
    return pci_read_config_dword(p, (int)p->pcie_cap + pos, val);
}
static __forceinline int pcie_capability_write_word(struct pci_dev *p, int pos, u16 val) {
    if (!p || !p->pcie_cap) return -EINVAL;
    return pci_write_config_word(p, (int)p->pcie_cap + pos, val);
}
static __forceinline void pci_set_master(struct pci_dev *p) {
    u16 cmd = 0;
    if (pci_read_config_word(p, PCI_COMMAND, &cmd) == 0 && cmd != 0xffffu) {
        cmd |= PCI_COMMAND_MASTER;
        pci_write_config_word(p, PCI_COMMAND, cmd);
    }
}
static __forceinline void pci_clear_master(struct pci_dev *p) {
    u16 cmd = 0;
    if (pci_read_config_word(p, PCI_COMMAND, &cmd) == 0 && cmd != 0xffffu) {
        cmd &= (u16)~PCI_COMMAND_MASTER;
        pci_write_config_word(p, PCI_COMMAND, cmd);
    }
}
static __forceinline int pci_save_state(struct pci_dev *p) { return gcl_gu_pci_save_state(p); }
static __forceinline void pci_restore_state(struct pci_dev *p) { gcl_gu_pci_restore_state(p); }
static __forceinline int pcie_flr(struct pci_dev *p) { return gcl_gu_pcie_flr(p); }

static __forceinline int pci_request_region(struct pci_dev *p, int bar, const char *n) { (void)p;(void)bar;(void)n; return 0; }
static __forceinline void pci_release_region(struct pci_dev *p, int bar) { (void)p;(void)bar; }
static __forceinline int pci_enable_device_mem(struct pci_dev *p) {
    u16 cmd = 0;
    if (pci_read_config_word(p, PCI_COMMAND, &cmd) == 0 && cmd != 0xffffu) {
        cmd |= PCI_COMMAND_MEMORY;
        pci_write_config_word(p, PCI_COMMAND, cmd);
    }
    return 0;
}
static __forceinline void pci_disable_device(struct pci_dev *p) { (void)p; }
static __forceinline int pci_select_bars(struct pci_dev *p, unsigned long flags) { (void)p;(void)flags; return 1; }
static __forceinline resource_size_t pci_resource_len(struct pci_dev *p, int bar) { return (bar == 0 && p) ? p->bar0_len : 0; }
static __forceinline void __iomem *pci_iomap(struct pci_dev *p, int bar, unsigned long max) { (void)max; return (bar == 0 && p) ? p->bar0 : NULL; }
static __forceinline void pci_iounmap(struct pci_dev *p, void __iomem *addr) { (void)p;(void)addr; }
static __forceinline int dma_set_mask_and_coherent(struct device *d, u64 mask) { (void)d;(void)mask; return 0; }
static __forceinline void *dma_alloc_coherent(struct device *d, size_t sz, dma_addr_t *h, gfp_t g) { (void)g; return gcl_gu_dma_alloc(d, sz, h); }
static __forceinline void dma_free_coherent(struct device *d, size_t sz, void *c, dma_addr_t h) { gcl_gu_dma_free(d, sz, c, h); }
static __forceinline int request_firmware(const struct firmware **fw, const char *n, struct device *d) { return gcl_gu_request_firmware(fw, n, d); }
static __forceinline void release_firmware(const struct firmware *fw) { gcl_gu_release_firmware(fw); }

#endif /* GCL_GU_WIN_SHIM_H */
