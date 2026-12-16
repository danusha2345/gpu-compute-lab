// SPDX-License-Identifier: GPL-2.0-only
// Diskless lab VM only. One synchronous Rust producer in probe, no IRQ callbacks.
#include <linux/delay.h>
#include <linux/jiffies.h>
#include <linux/mm.h>
#include <linux/module.h>
#include <linux/pci.h>
#include <linux/virtio.h>
#include <linux/virtio_config.h>
#include <linux/virtio_ids.h>
#include <uapi/linux/virtio_gpu.h>

#define GCL_DEPTH 8
static bool immediate;
static bool inject_timeout;
module_param(immediate, bool, 0444);
module_param(inject_timeout, bool, 0444);
MODULE_PARM_DESC(immediate, "Lab control: kick after every descriptor");
MODULE_PARM_DESC(inject_timeout, "Lab test: abort with unconsumed transfer completions");
extern int gcl_run_queue(void *context, bool immediate, bool inject_timeout);
extern int gcl_nv_shadow(void);
extern u32 gcl_encode(void *request, u32 op, u32 id, u64 address, u64 fence);
extern bool gcl_response_ok(const void *response, u32 len, u64 fence);

struct gcl_slot {
    struct virtio_gpu_transfer_to_host_2d req; // Largest packet, opaque to C.
    struct virtio_gpu_ctrl_hdr reply;
    u64 fence; // Zero only when not owned by the device.
};

struct gcl_vq {
    struct virtqueue *control;
    struct gcl_slot slots[GCL_DEPTH];
    struct page *pool[GCL_DEPTH];
    u32 submitted, completed, inflight, highwater, kicks;
    int status;
    int shadow_bytes;
};

// Rust owns the lifetime of resource IDs, backing allocations and fence order.
// C keeps the actual pages and every outstanding request alive through reset.
int gcl_vq_submit(void *context, u32 slot, u32 op, u32 resource_id,
                  u32 page, u64 fence)
{
    struct gcl_vq *q = context;
    struct gcl_slot *s;
    struct scatterlist out, in;
    struct scatterlist *sgs[] = { &out, &in };
    u64 address = 0;
    unsigned int len;
    int rc;

    if (!q || slot >= GCL_DEPTH)
        return -EINVAL;
    s = &q->slots[slot];
    if (s->fence)
        return -EBUSY;
    if (page < GCL_DEPTH)
        address = page_to_phys(q->pool[page]);
    len = gcl_encode(&s->req, op, resource_id, address, fence);
    if (!len || len > sizeof(s->req))
        return -EINVAL;
    memset(&s->reply, 0, sizeof(s->reply));
    sg_init_one(&out, &s->req, len);
    sg_init_one(&in, &s->reply, sizeof(s->reply));
    rc = virtqueue_add_sgs(q->control, sgs, 1, 1, s, GFP_KERNEL);
    if (rc)
        return rc;
    s->fence = fence;
    q->submitted++;
    q->inflight++;
    q->highwater = max(q->highwater, q->inflight);
    return 0;
}

int gcl_vq_kick(void *context)
{
    struct gcl_vq *q = context;

    q->kicks++;
    // Even a failed kick leaves the descriptors owned until queue reset.
    return virtqueue_kick(q->control) ? 0 : -EIO;
}

int gcl_vq_wait(void *context, u32 *slot, u64 *fence)
{
    struct gcl_vq *q = context;
    struct gcl_slot *s;
    unsigned long deadline = jiffies + msecs_to_jiffies(2000);
    unsigned int len;

    if (!q || !slot || !fence || !q->inflight)
        return -EINVAL;
    for (;;) {
        s = virtqueue_get_buf(q->control, &len);
        if (s)
            break;
        if (virtqueue_is_broken(q->control))
            return -EIO;
        if (time_after_eq(jiffies, deadline))
            return -ETIMEDOUT;
        usleep_range(50, 150);
    }
    if (!gcl_response_ok(&s->reply, len, s->fence))
        return -EPROTO;
    *slot = s - q->slots;
    *fence = s->fence;
    s->fence = 0;
    q->inflight--;
    q->completed++;
    return 0;
}

static ssize_t gcl_queue_show(struct device *dev,
                              struct device_attribute *attr, char *buf)
{
    const struct gcl_vq *q = dev_to_virtio(dev)->priv;

    return sysfs_emit(buf, "status=%d submitted=%u completed=%u depth=%u highwater=%u inflight=%u kicks=%u shadow_bytes=%d\n",
                      q->status, q->submitted, q->completed, GCL_DEPTH,
                      q->highwater, q->inflight, q->kicks, q->shadow_bytes);
}
static DEVICE_ATTR_RO(gcl_queue);

static void gcl_vq_release(struct virtio_device *vdev)
{
    struct gcl_vq *q = vdev->priv;
    unsigned int i;

    if (q->control) {
        virtio_reset_device(vdev);
        while (virtqueue_detach_unused_buf(q->control))
            ;
        vdev->config->del_vqs(vdev);
    }
    for (i = 0; i < GCL_DEPTH; i++)
        if (q->pool[i])
            __free_page(q->pool[i]);
    vdev->priv = NULL;
    kfree(q);
}

static int gcl_vq_probe(struct virtio_device *vdev)
{
    static const char * const names[] = { "control", "cursor" };
    vq_callback_t *callbacks[] = { NULL, NULL };
    struct virtqueue *vqs[2];
    struct pci_dev *pdev;
    struct gcl_vq *q;
    unsigned int i;
    int rc;

    // Only modern, identity-addressed QEMU PCI transport. The memory entries
    // contain guest physical addresses; never use them with ACCESS_PLATFORM.
    if (!vdev->dev.parent || !dev_is_pci(vdev->dev.parent) ||
        !virtio_has_dma_quirk(vdev) || !virtio_has_feature(vdev, VIRTIO_F_VERSION_1))
        return -ENODEV;
    pdev = to_pci_dev(vdev->dev.parent);
    if (pdev->vendor != 0x1af4 || pdev->device != 0x1050 ||
        strcmp(pci_name(pdev), "0000:00:03.0"))
        return -ENODEV;
    BUILD_BUG_ON(PAGE_SIZE != 4096);
    BUILD_BUG_ON(sizeof(struct virtio_gpu_transfer_to_host_2d) != 56);
    BUILD_BUG_ON(sizeof(struct virtio_gpu_ctrl_hdr) != 24);
    q = kzalloc(sizeof(*q), GFP_KERNEL);
    if (!q)
        return -ENOMEM;
    vdev->priv = q;
    q->shadow_bytes = gcl_nv_shadow();
    if (q->shadow_bytes < 0) {
        rc = q->shadow_bytes;
        goto fail;
    }
    for (i = 0; i < GCL_DEPTH; i++) {
        q->pool[i] = alloc_page(GFP_KERNEL);
        if (!q->pool[i]) {
            rc = -ENOMEM;
            goto fail;
        }
        memset(page_address(q->pool[i]), 0x31 + i, PAGE_SIZE);
    }
    rc = virtio_find_vqs(vdev, ARRAY_SIZE(vqs), vqs, callbacks, names, NULL);
    if (rc)
        goto fail;
    q->control = vqs[0];
    virtio_device_ready(vdev);
    q->status = gcl_run_queue(q, immediate, inject_timeout);
    if (!q->status && q->inflight)
        q->status = -EIO;
    // Publish an immutable result, including failures. No further submissions.
    // The device remains bound until removal, including after a wait timeout.
    rc = device_create_file(&vdev->dev, &dev_attr_gcl_queue);
    if (!rc)
        return 0;
fail:
    gcl_vq_release(vdev);
    return rc;
}

static void gcl_vq_remove(struct virtio_device *vdev)
{
    device_remove_file(&vdev->dev, &dev_attr_gcl_queue);
    gcl_vq_release(vdev);
}

static const struct virtio_device_id gcl_vq_ids[] = {
    { VIRTIO_ID_GPU, VIRTIO_DEV_ANY_ID }, { }
};
static struct virtio_driver gcl_vq_driver = {
    .driver = { .name = "gcl_virtio", .owner = THIS_MODULE },
    .id_table = gcl_vq_ids,
    .probe = gcl_vq_probe,
    .remove = gcl_vq_remove,
};

// Called only from the explicit lab path in bridge.c. No module alias.
int gcl_virtio_register(void)
{
    return register_virtio_driver(&gcl_vq_driver);
}

void gcl_virtio_unregister(void)
{
    unregister_virtio_driver(&gcl_vq_driver);
}
