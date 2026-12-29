/*
 * GCL Linux DRM/KMS Display & GEM Bridge Scaffolding (gcl_drm_kms.h)
 *
 * Guarded by #ifdef GCL_ENABLE_DRM_KMS so the default gcl_kmd.ko compute build
 * remains 100% untouched. When enabled on Linux 6.6..6.12 kernels, registers a
 * DRM/KMS device (DRIVER_GEM | DRIVER_MODESET | DRIVER_ATOMIC | DRIVER_RENDER)
 * with GEM buffer objects bridged to GCL6_DEV_EXT / GCL_HW_CTX VRAM/BAR1,
 * PRIME dma-buf fd export/import, and a drm_simple_display_pipe CRTC/plane/
 * connector ready for Wayland/X11 desktop bring-up.
 */

#ifndef GCL_DRM_KMS_H
#define GCL_DRM_KMS_H

#ifdef GCL_ENABLE_DRM_KMS

#include <linux/version.h>
#include <linux/dma-buf.h>
#include <linux/iosys-map.h>
#include <linux/mm.h>
#include <linux/pci.h>
#include <linux/scatterlist.h>
#include <linux/vmalloc.h>

#include <drm/drm_atomic.h>
#include <drm/drm_atomic_helper.h>
#include <drm/drm_connector.h>
#include <drm/drm_damage_helper.h>
#include <drm/drm_drv.h>
#include <drm/drm_fb_helper.h>
#include <drm/drm_fourcc.h>
#include <drm/drm_framebuffer.h>
#include <drm/drm_gem.h>
#include <drm/drm_gem_atomic_helper.h>
#include <drm/drm_gem_framebuffer_helper.h>
#include <drm/drm_ioctl.h>
#include <drm/drm_managed.h>
#include <drm/drm_modeset_helper_vtables.h>
#include <drm/drm_prime.h>
#include <drm/drm_probe_helper.h>
#include <drm/drm_simple_kms_helper.h>
#include <drm/drm_vblank.h>

#define GCL_DRM_DRIVER_NAME  "gcl_drm"
#define GCL_DRM_DRIVER_DESC  "GCL6 GPU Compute & Display DRM/KMS Driver"
#define GCL_DRM_DRIVER_MAJOR 1
#define GCL_DRM_DRIVER_MINOR 0
#define GCL_DRM_MAX_WIDTH    7680
#define GCL_DRM_MAX_HEIGHT   4320

/* Forward declaration of parent GCL6_DEV_EXT from gcl_kmd_linux.c */
struct _GCL6_DEV_EXT;

/* =========================================================================
 * GEM Buffer Object bridged to GCL6 VRAM / BAR1 / System Pages
 * ========================================================================= */

struct gcl_gem_object {
    struct drm_gem_object base;
    struct _GCL6_DEV_EXT *ext;
    u64                   vram_pa;     /* Physical VRAM offset when is_vram=true */
    u64                   gpu_va;      /* GPU virtual address in GCL_HW_CTX */
    u32                   gcl_buf_id;  /* Optional GCL6_BUF slot index */
    bool                  is_vram;
    void                 *vaddr;       /* Kernel virtual mapping (vmalloc or BAR1 WC) */
    struct page         **pages;       /* Backing system pages for non-VRAM GEM BOs */
    unsigned long         num_pages;
    struct sg_table      *sgt;         /* PRIME dma-buf scatter-gather table */
};

static inline struct gcl_gem_object *to_gcl_gem_obj(struct drm_gem_object *obj)
{
    return container_of(obj, struct gcl_gem_object, base);
}

/* =========================================================================
 * DRM Device & Simple Display Pipe State
 * ========================================================================= */

struct gcl_drm_device {
    struct drm_device              drm;
    struct _GCL6_DEV_EXT          *ext;
    struct drm_simple_display_pipe pipe;
    struct drm_connector           connector;
    struct gcl_gem_object         *scanout_bo;
    u32                            active_width;
    u32                            active_height;
    u32                            active_pitch;
    u32                            active_fourcc;
    u64                            flip_count;
};

static inline struct gcl_drm_device *to_gcl_drm_dev(struct drm_device *drm)
{
    return container_of(drm, struct gcl_drm_device, drm);
}

/* =========================================================================
 * GEM Object Operations & PRIME dma-buf Export/Import
 * ========================================================================= */

static void gcl_gem_free_object(struct drm_gem_object *obj)
{
    struct gcl_gem_object *gobj = to_gcl_gem_obj(obj);

    if (gobj->sgt) {
        if (obj->import_attach) {
            drm_prime_gem_destroy(obj, gobj->sgt);
        } else {
            sg_free_table(gobj->sgt);
            kfree(gobj->sgt);
        }
        gobj->sgt = NULL;
    }

    if (!gobj->is_vram && !obj->import_attach && gobj->vaddr) {
        vfree(gobj->vaddr);
        gobj->vaddr = NULL;
    }

    kfree(gobj->pages);
    gobj->pages = NULL;

    drm_gem_object_release(obj);
    kfree(gobj);
}

static struct sg_table *gcl_gem_get_sg_table(struct drm_gem_object *obj)
{
    struct gcl_gem_object *gobj = to_gcl_gem_obj(obj);
    struct sg_table *sgt;
    unsigned long i;
    int rc;

    if (gobj->sgt)
        return gobj->sgt;

    if (!gobj->vaddr || gobj->is_vram)
        return ERR_PTR(-EOPNOTSUPP);

    gobj->num_pages = DIV_ROUND_UP(obj->size, PAGE_SIZE);
    gobj->pages = kcalloc(gobj->num_pages, sizeof(struct page *), GFP_KERNEL);
    if (!gobj->pages)
        return ERR_PTR(-ENOMEM);

    for (i = 0; i < gobj->num_pages; i++) {
        gobj->pages[i] = vmalloc_to_page((u8 *)gobj->vaddr + (i << PAGE_SHIFT));
        if (!gobj->pages[i]) {
            kfree(gobj->pages);
            gobj->pages = NULL;
            return ERR_PTR(-EFAULT);
        }
    }

    sgt = kzalloc(sizeof(*sgt), GFP_KERNEL);
    if (!sgt)
        return ERR_PTR(-ENOMEM);

    rc = sg_alloc_table_from_pages(sgt, gobj->pages, gobj->num_pages,
                                   0, obj->size, GFP_KERNEL);
    if (rc) {
        kfree(sgt);
        return ERR_PTR(rc);
    }
    gobj->sgt = sgt;
    return sgt;
}

static int gcl_gem_vmap(struct drm_gem_object *obj, struct iosys_map *map)
{
    struct gcl_gem_object *gobj = to_gcl_gem_obj(obj);

    if (!gobj->vaddr)
        return -ENOMEM;

    if (gobj->is_vram)
        iosys_map_set_vaddr_iomem(map, (void __iomem *)gobj->vaddr);
    else
        iosys_map_set_vaddr(map, gobj->vaddr);
    return 0;
}

static void gcl_gem_vunmap(struct drm_gem_object *obj, struct iosys_map *map)
{
    (void)obj;
    iosys_map_clear(map);
}

static int gcl_gem_mmap_obj(struct drm_gem_object *obj, struct vm_area_struct *vma)
{
    struct gcl_gem_object *gobj = to_gcl_gem_obj(obj);
    int rc;

    if (!gobj->vaddr)
        return -EINVAL;

    vm_flags_mod(vma, VM_IO | VM_DONTEXPAND | VM_DONTDUMP, VM_PFNMAP);
    vma->vm_pgoff = 0;

    if (gobj->is_vram && gobj->vram_pa) {
        vma->vm_page_prot = pgprot_writecombine(vm_get_page_prot(vma->vm_flags));
        rc = remap_pfn_range(vma, vma->vm_start,
                             (gobj->vram_pa >> PAGE_SHIFT),
                             vma->vm_end - vma->vm_start,
                             vma->vm_page_prot);
        return rc;
    }

    return remap_vmalloc_range(vma, gobj->vaddr, 0);
}

static const struct drm_gem_object_funcs gcl_gem_object_funcs = {
    .free         = gcl_gem_free_object,
    .get_sg_table = gcl_gem_get_sg_table,
    .vmap         = gcl_gem_vmap,
    .vunmap       = gcl_gem_vunmap,
    .mmap         = gcl_gem_mmap_obj,
    .vm_ops       = &drm_gem_vm_ops,
};

static struct gcl_gem_object *gcl_gem_create_object(struct drm_device *drm, size_t size)
{
    struct gcl_drm_device *gdev = to_gcl_drm_dev(drm);
    struct gcl_gem_object *gobj;
    int rc;

    size = PAGE_ALIGN(size);
    gobj = kzalloc(sizeof(*gobj), GFP_KERNEL);
    if (!gobj)
        return ERR_PTR(-ENOMEM);

    gobj->ext = gdev->ext;
    gobj->base.funcs = &gcl_gem_object_funcs;
    gobj->vaddr = vmalloc_user(size);
    if (!gobj->vaddr) {
        kfree(gobj);
        return ERR_PTR(-ENOMEM);
    }

    rc = drm_gem_object_init(drm, &gobj->base, size);
    if (rc) {
        vfree(gobj->vaddr);
        kfree(gobj);
        return ERR_PTR(rc);
    }

    return gobj;
}

static int gcl_gem_dumb_create(struct drm_file *file_priv, struct drm_device *drm,
                               struct drm_mode_create_dumb *args)
{
    struct gcl_gem_object *gobj;
    u32 pitch, handle;
    u64 size;
    int rc;

    pitch = ALIGN(args->width * DIV_ROUND_UP(args->bpp, 8), 256);
    size  = (u64)pitch * (u64)args->height;
    if (!size || size > (256ULL << 20))
        return -EINVAL;

    gobj = gcl_gem_create_object(drm, (size_t)size);
    if (IS_ERR(gobj))
        return PTR_ERR(gobj);

    rc = drm_gem_handle_create(file_priv, &gobj->base, &handle);
    drm_gem_object_put(&gobj->base);
    if (rc)
        return rc;

    args->handle = handle;
    args->pitch  = pitch;
    args->size   = gobj->base.size;
    return 0;
}

static struct drm_gem_object *gcl_gem_prime_import_sg_table(struct drm_device *drm,
                                                            struct dma_buf_attachment *attach,
                                                            struct sg_table *sgt)
{
    struct gcl_drm_device *gdev = to_gcl_drm_dev(drm);
    struct gcl_gem_object *gobj;
    int rc;

    gobj = kzalloc(sizeof(*gobj), GFP_KERNEL);
    if (!gobj)
        return ERR_PTR(-ENOMEM);

    gobj->ext        = gdev->ext;
    gobj->sgt        = sgt;
    gobj->base.funcs = &gcl_gem_object_funcs;

    rc = drm_gem_object_init(drm, &gobj->base, attach->dmabuf->size);
    if (rc) {
        kfree(gobj);
        return ERR_PTR(rc);
    }

    return &gobj->base;
}

/* =========================================================================
 * Connector & Simple Display Pipe (Atomic CRTC + Primary Plane)
 * ========================================================================= */

static const u32 gcl_drm_formats[] = {
    DRM_FORMAT_XRGB8888,
    DRM_FORMAT_ARGB8888,
    DRM_FORMAT_XBGR8888,
    DRM_FORMAT_ABGR8888,
    DRM_FORMAT_XRGB2101010,
};

static const u64 gcl_drm_modifiers[] = {
    DRM_FORMAT_MOD_LINEAR,
    DRM_FORMAT_MOD_INVALID,
};

static int gcl_connector_get_modes(struct drm_connector *connector)
{
    int count = drm_add_modes_noedid(connector, GCL_DRM_MAX_WIDTH, GCL_DRM_MAX_HEIGHT);
    drm_set_preferred_mode(connector, 1920, 1080);
    return count;
}

static const struct drm_connector_helper_funcs gcl_connector_helper_funcs = {
    .get_modes = gcl_connector_get_modes,
};

static const struct drm_connector_funcs gcl_connector_funcs = {
    .fill_modes             = drm_helper_probe_single_connector_modes,
    .destroy                = drm_connector_cleanup,
    .reset                  = drm_atomic_helper_connector_reset,
    .atomic_duplicate_state = drm_atomic_helper_connector_duplicate_state,
    .atomic_destroy_state   = drm_atomic_helper_connector_destroy_state,
};

static enum drm_mode_status gcl_pipe_mode_valid(struct drm_simple_display_pipe *pipe,
                                                const struct drm_display_mode *mode)
{
    (void)pipe;
    if (mode->hdisplay > GCL_DRM_MAX_WIDTH || mode->vdisplay > GCL_DRM_MAX_HEIGHT)
        return MODE_BAD;
    return MODE_OK;
}

static void gcl_pipe_enable(struct drm_simple_display_pipe *pipe,
                            struct drm_crtc_state *crtc_state,
                            struct drm_plane_state *plane_state)
{
    struct gcl_drm_device *gdev = to_gcl_drm_dev(pipe->crtc.dev);

    gdev->active_width  = crtc_state->mode.hdisplay;
    gdev->active_height = crtc_state->mode.vdisplay;
    if (plane_state && plane_state->fb) {
        gdev->active_pitch  = plane_state->fb->pitches[0];
        gdev->active_fourcc = plane_state->fb->format->format;
        gdev->scanout_bo    = to_gcl_gem_obj(drm_gem_fb_get_obj(plane_state->fb, 0));
    }
}

static void gcl_pipe_disable(struct drm_simple_display_pipe *pipe)
{
    struct gcl_drm_device *gdev = to_gcl_drm_dev(pipe->crtc.dev);
    gdev->scanout_bo = NULL;
}

static void gcl_pipe_update(struct drm_simple_display_pipe *pipe,
                            struct drm_plane_state *old_state)
{
    struct gcl_drm_device *gdev = to_gcl_drm_dev(pipe->crtc.dev);
    struct drm_crtc *crtc = &pipe->crtc;
    struct drm_plane_state *state = pipe->plane.state;
    struct drm_pending_vblank_event *event;

    (void)old_state;
    if (state && state->fb) {
        gdev->active_pitch  = state->fb->pitches[0];
        gdev->active_fourcc = state->fb->format->format;
        gdev->scanout_bo    = to_gcl_gem_obj(drm_gem_fb_get_obj(state->fb, 0));
        gdev->flip_count++;
    }

    spin_lock_irq(&crtc->dev->event_lock);
    event = crtc->state ? crtc->state->event : NULL;
    if (event) {
        crtc->state->event = NULL;
        drm_crtc_send_vblank_event(crtc, event);
    }
    spin_unlock_irq(&crtc->dev->event_lock);
}

static const struct drm_simple_display_pipe_funcs gcl_pipe_funcs = {
    .mode_valid = gcl_pipe_mode_valid,
    .enable     = gcl_pipe_enable,
    .disable    = gcl_pipe_disable,
    .update     = gcl_pipe_update,
};

static const struct drm_mode_config_funcs gcl_mode_config_funcs = {
    .fb_create     = drm_gem_fb_create,
    .atomic_check  = drm_atomic_helper_check,
    .atomic_commit = drm_atomic_helper_commit,
};

/* =========================================================================
 * DRM Driver Registration & Lifecycle
 * ========================================================================= */

DEFINE_DRM_GEM_FOPS(gcl_drm_fops);

static const struct drm_driver gcl_drm_driver = {
    .driver_features           = DRIVER_GEM | DRIVER_MODESET | DRIVER_ATOMIC | DRIVER_RENDER,
    .fops                      = &gcl_drm_fops,
    .dumb_create               = gcl_gem_dumb_create,
    .gem_prime_import_sg_table = gcl_gem_prime_import_sg_table,
    .name                      = GCL_DRM_DRIVER_NAME,
    .desc                      = GCL_DRM_DRIVER_DESC,
#if LINUX_VERSION_CODE < KERNEL_VERSION(6, 14, 0)
    .date                      = "20261229",
#endif
    .major                     = GCL_DRM_DRIVER_MAJOR,
    .minor                     = GCL_DRM_DRIVER_MINOR,
};

static int gcl_drm_kms_register(struct pci_dev *pdev, struct _GCL6_DEV_EXT *ext,
                                struct gcl_drm_device **out_gdev)
{
    struct gcl_drm_device *gdev;
    struct drm_device *drm;
    int rc;

    if (!pdev || !ext || !out_gdev)
        return -EINVAL;

    gdev = devm_drm_dev_alloc(&pdev->dev, &gcl_drm_driver,
                              struct gcl_drm_device, drm);
    if (IS_ERR(gdev))
        return PTR_ERR(gdev);

    gdev->ext = ext;
    drm = &gdev->drm;

    rc = drmm_mode_config_init(drm);
    if (rc)
        return rc;

    drm->mode_config.min_width  = 64;
    drm->mode_config.min_height = 64;
    drm->mode_config.max_width  = GCL_DRM_MAX_WIDTH;
    drm->mode_config.max_height = GCL_DRM_MAX_HEIGHT;
    drm->mode_config.funcs      = &gcl_mode_config_funcs;

    drm_connector_helper_add(&gdev->connector, &gcl_connector_helper_funcs);
    rc = drm_connector_init(drm, &gdev->connector, &gcl_connector_funcs,
                            DRM_MODE_CONNECTOR_VIRTUAL);
    if (rc)
        return rc;

    rc = drm_simple_display_pipe_init(drm, &gdev->pipe, &gcl_pipe_funcs,
                                      gcl_drm_formats, ARRAY_SIZE(gcl_drm_formats),
                                      gcl_drm_modifiers, &gdev->connector);
    if (rc)
        return rc;

    drm_mode_config_reset(drm);

    rc = drm_dev_register(drm, 0);
    if (rc)
        return rc;

    *out_gdev = gdev;
    dev_info(&pdev->dev, "gcl_drm: registered DRM/KMS device (card%d / renderD%d)\n",
             drm->primary ? drm->primary->index : -1,
             drm->render ? drm->render->index : -1);
    return 0;
}

static void gcl_drm_kms_unregister(struct gcl_drm_device *gdev)
{
    if (!gdev)
        return;
    drm_dev_unplug(&gdev->drm);
    drm_atomic_helper_shutdown(&gdev->drm);
}

#else /* !GCL_ENABLE_DRM_KMS */

struct gcl_drm_device;
struct _GCL6_DEV_EXT;
struct pci_dev;

static inline int gcl_drm_kms_register(struct pci_dev *pdev, struct _GCL6_DEV_EXT *ext,
                                       struct gcl_drm_device **out_gdev)
{
    (void)pdev;
    (void)ext;
    if (out_gdev)
        *out_gdev = (struct gcl_drm_device *)0;
    return 0;
}

static inline void gcl_drm_kms_unregister(struct gcl_drm_device *gdev)
{
    (void)gdev;
}

#endif /* GCL_ENABLE_DRM_KMS */

#endif /* GCL_DRM_KMS_H */
