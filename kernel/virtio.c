// SPDX-License-Identifier: GPL-2.0-only
// Diskless lab VM only. Synchronous Rust producer, no IRQ callbacks.
#include <linux/fs.h>
#include <linux/random.h>
#include <linux/atomic.h>
#include <linux/file.h>
#include <linux/kref.h>
#include <linux/miscdevice.h>
#include <linux/mutex.h>
#include <linux/slab.h>
#include <linux/spinlock.h>
#include <linux/uaccess.h>
#include <linux/delay.h>
#include <linux/jiffies.h>
#include <linux/mm.h>
#include <linux/module.h>
#include <linux/pci.h>
#include <linux/pid.h>
#include <linux/string.h>
#include <linux/virtio.h>
#include <linux/virtio_config.h>
#include <linux/virtio_ids.h>
#include <linux/workqueue.h>
#include <uapi/linux/virtio_gpu.h>

#define GCL_DEPTH 8
#define GCL_APP_HEADER 64
#define GCL_APP_MAX (GCL_APP_HEADER + 4096)
#define GCL_APP_INIT 1
#define GCL_APP_RUN 8
#define GCL_APP_RESET 9
#define GCL_APP_STALL_TEST 11
#define GCL_APP_WAIT 16
#define GCL_APP_TIMEOUT_MS 50
#define GCL_APP_POLL_MS 5
static bool app_stall_test;
module_param(app_stall_test, bool, 0444);
MODULE_PARM_DESC(app_stall_test, "Lab only: allow GCL6 per-session completion stall injection");
static unsigned int shared_quota, shared_capacity;
module_param(shared_quota, uint, 0444);
MODULE_PARM_DESC(shared_quota, "Per-TGID limit per device, separately for shared leases and GCL6 contexts (0 disables, 1..8)");
module_param(shared_capacity, uint, 0444);
MODULE_PARM_DESC(shared_capacity, "Capacity per device, separately for shared leases and GCL6 contexts (0 uses all 8 slots)");
extern int gcl_quota_pick(u64 occupied, u64 charged, u64 caller, u32 limit, u32 capacity);
extern int gcl_app_request(void **state, u64 device, u64 session,
                           const u8 *request, size_t len, u8 *reply, void *dep);
extern int gcl_app_progress(void *state, u64 *issued, u64 *completed, u64 *epoch);
extern int gcl_app_pump(void *state);
extern int gcl_app_expire(void *state);
extern void gcl_app_drop(void *state);
static bool immediate;
static bool dual; /* Compatibility fixture for the original two screens. */
static bool multi;
static char *fault_pci;
module_param(multi, bool, 0444);
MODULE_PARM_DESC(multi, "Lab only: enumerate all compatible virtio GPU functions by PCI address");
module_param(fault_pci, charp, 0444);
MODULE_PARM_DESC(fault_pci, "Lab only: PCI address selected for multi-device timeout injection");
static atomic64_t serial = ATOMIC64_INIT(0);
module_param(dual, bool, 0444);
MODULE_PARM_DESC(dual, "Lab only: allow a second virtio GPU in PCI slot 04 and paired requests");
extern int gcl_trace_io(void *, const void *, size_t, u64 *, u64 *, bool, u32);
extern int gcl_pair_io(void *, void *, const u64 *, u64 *, void *, u64 *, bool);
static bool inject_timeout;
static bool inject_user_timeout;
module_param(inject_user_timeout, bool, 0444);
MODULE_PARM_DESC(inject_user_timeout, "Lab test: lose completion of a repeated upload or shared cancellation detach");
module_param(immediate, bool, 0444);
module_param(inject_timeout, bool, 0444);
MODULE_PARM_DESC(immediate, "Lab control: kick after every descriptor");
MODULE_PARM_DESC(inject_timeout, "Lab test: abort with unconsumed transfer completions");
extern int gcl_run_queue(void *context, bool immediate, bool inject_timeout);
extern int gcl_nv_shadow(void);
extern int gcl_user_upload(void *, const void *, size_t, u64 *, u64, bool, void *, u64 *, bool);
extern int gcl_stream_close(void *, u64, const u64 *, u32);
extern u32 gcl_encode(void *request, u32 op, u32 id, u64 address, u64 fence);
extern bool gcl_response_ok(const void *response, u32 len, u64 fence);

struct gcl_slot {
    struct virtio_gpu_transfer_to_host_2d req; // Largest packet, opaque to C.
    struct virtio_gpu_ctrl_hdr reply;
    u64 fence; // Zero only when not owned by the device.
};

/* Only these counters survive an imported fd. No reference back to a file,
 * session, queue, work item, or other dependency. The short lock covers
 * publication, lookup and unbind, never Rust execution or a sleeping lock. */
struct gcl_timeline {
    struct kref refs;
    u64 epoch, floor, issued, completed;
    int error;
    bool closed;
};
static DEFINE_SPINLOCK(gcl_timeline_lock);

static void gcl_timeline_free(struct kref *ref)
{
    kfree(container_of(ref, struct gcl_timeline, refs));
}

void gcl_dep_put(void *dep)
{
    struct gcl_timeline *line = dep;

    if (line)
        kref_put(&line->refs, gcl_timeline_free);
}

int gcl_dep_poll(void *dep, u64 id)
{
    struct gcl_timeline *line = dep;
    int rc = -ECANCELED;

    if (!line)
        return rc;
    spin_lock(&gcl_timeline_lock);
    if (id > line->floor && id <= line->issued) {
        if (id <= line->completed)
            rc = 1;
        else if (!line->closed && !line->error)
            rc = 0;
    }
    spin_unlock(&gcl_timeline_lock);
    return rc;
}

struct gcl_vq {
    struct virtqueue *control;
    struct gcl_slot slots[GCL_DEPTH];
    struct page *pool[GCL_DEPTH];
    u32 submitted, completed, inflight, highwater, kicks;
    int status;
    int shadow_bytes;
    struct mutex lock;
    struct kref refs;
    struct miscdevice endpoint;
    u64 last_fence;
    u64 incarnation; /* Same slot and fences may be reused after rebind. */
    struct gcl_session *owner; /* Exclusive stream lease, guarded by lock. */
    unsigned long shared; /* Occupied backing pages. Mutually exclusive with owner. */
    struct pid *payer[GCL_DEPTH]; /* One pinned TGID per charged shared slot. */
    unsigned long apps; /* Independent, private CPU contexts, including pending INIT. */
    struct pid *app_payer[GCL_DEPTH];
    struct gcl_timeline *lines[GCL_DEPTH]; /* Non-owning, for device unbind. */
    u64 admitted, returned, over_quota, no_space;
    unsigned int peak;
    u64 resets, reset_discarded, reset_errors;
    u64 key; /* Stable total order for any two functions, independent of probe order. */
    char name[40];
    bool live, inject;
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

    if (!q || slot >= GCL_DEPTH || !fence || fence != q->last_fence + 1)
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
    q->last_fence = fence;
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

void *gcl_vq_page(void *context, u32 page)
{
    struct gcl_vq *q = context;

    if (!q || page >= GCL_DEPTH || q->inflight || !q->pool[page])
        return NULL;
    return page_address(q->pool[page]);
}

// The misc registration holds the probe reference until all opens have
// finished installing their own references. An unbind can outlive an fd.
struct gcl_session {
    struct gcl_vq *q;
    struct mutex lock;
    u64 previous;
    u64 stream[2]; /* first fence of the lease, display flag */
    u64 reply[8];
    u64 session, trace[16];
    bool ended; /* Successful V5 release permits reads of the final receipt only. */
    bool traced; /* Once negotiated, this fd cannot switch to a legacy ABI. */
    u32 lease; /* Zero for exclusive ABI, otherwise driver-selected page + 1. */
    u64 instance, permit; /* Instance changes even if a reset reuses fence 161. */
    u64 pair[128]; /* Opaque Rust state, initialized iff permit != 0. */
    u32 app_slot; /* One-based admission, also visible to pair lookups under q->lock. */
    void *app;
    struct gcl_timeline *line; /* Producer reference, replaced on reset. */
    u8 *app_reply;
    size_t app_bytes;
    struct delayed_work app_work;
    unsigned long app_deadline;
    enum { APP_IDLE, APP_RUNNING, APP_STALLED, APP_QUIESCING } app_phase;
    loff_t pos;
    bool pending;
};

static void gcl_free(struct kref *ref)
{
    kfree(container_of(ref, struct gcl_vq, refs));
}

static const struct file_operations gcl_fops;

/* s->lock held. On reset Rust retains the high-water ID even for canceled
 * jobs. The new generation can promise only IDs strictly above that floor.
 * Never let an in-flight batch publish new completions after device removal. */
static void gcl_app_publish(struct gcl_session *s, struct gcl_timeline *fresh,
                            bool closing)
{
    struct gcl_timeline *line, *release = NULL;
    u64 issued = 0, completed = 0, epoch = 0;
    int error = gcl_app_progress(s->app, &issued, &completed, &epoch);

    spin_lock(&gcl_timeline_lock);
    if (fresh) {
        release = s->line;
        if (release)
            release->closed = true;
        fresh->epoch = epoch;
        fresh->floor = issued;
        fresh->closed = !s->q->live;
        s->line = fresh;
        s->q->lines[s->app_slot - 1] = fresh;
    }
    line = s->line;
    if (line && !line->closed && !line->error) {
        if (!epoch || epoch != line->epoch || completed > issued ||
            issued < line->issued || completed < line->completed) {
            line->error = -EPROTO;
        } else {
            line->issued = issued;
            line->completed = completed;
            line->error = error;
        }
    }
    if (closing && line) {
        line->closed = true;
        s->q->lines[s->app_slot - 1] = NULL;
        s->line = NULL;
        release = line;
    }
    spin_unlock(&gcl_timeline_lock);
    gcl_dep_put(release);
}

/* An edge may only target an already published job. Its own ID becomes
 * visible after import, so even opposite-direction waits cannot form a cycle.
 * Never take the producer's session mutex while holding the caller's. */
static int gcl_app_import(struct gcl_session *s, const u8 *request, size_t len,
                          struct gcl_timeline **dep)
{
    struct gcl_session *producer;
    struct gcl_timeline *line;
    struct file *file;
    __le64 args[6];
    u64 fd, session, epoch, id;
    int rc = 0;

    if (len != GCL_APP_HEADER)
        return -EINVAL;
    memcpy(args, request + 16, sizeof(args));
    fd = le64_to_cpu(args[0]);
    session = le64_to_cpu(args[1]);
    epoch = le64_to_cpu(args[2]);
    id = le64_to_cpu(args[3]);
    if (!id || args[4] || args[5])
        return -EINVAL;
    if (fd > INT_MAX)
        return -EBADF;
    file = fget((int)fd);
    if (!file)
        return -EBADF;
    if (file->f_op != &gcl_fops ||
        (file->f_mode & (FMODE_READ | FMODE_WRITE)) != (FMODE_READ | FMODE_WRITE)) {
        rc = -EACCES;
        goto put;
    }
    producer = file->private_data;
    spin_lock(&gcl_timeline_lock);
    line = producer->line;
    if (producer == s)
        rc = -EINVAL;
    else if (!producer->q->live)
        rc = -ENODEV;
    else if (!line)
        rc = -EACCES;
    else if (producer->session != session || line->epoch != epoch || id <= line->floor)
        rc = -ESTALE;
    else if (id > line->issued)
        rc = -EINVAL;
    else if ((line->error || line->closed) && id > line->completed)
        rc = -ECANCELED;
    else {
        kref_get(&line->refs);
        *dep = line;
    }
    spin_unlock(&gcl_timeline_lock);
put:
    fput(file);
    return rc;
}

/* RUN alone enables asynchronous progress. One bounded batch per work item
 * lets reads and further requests acquire the session lock between batches.
 * Unbind can finish during a batch: Rust owns no transport or device memory. */
static void gcl_app_worker(struct work_struct *work)
{
    struct gcl_session *s = container_of(to_delayed_work(work), struct gcl_session, app_work);
    struct gcl_vq *q = s->q;
    unsigned long now, delay = 0;
    bool live;
    int rc;

    mutex_lock(&s->lock);
    if (s->app_phase == APP_QUIESCING || s->app_phase == APP_IDLE || !s->app)
        goto out;
    mutex_lock(&q->lock);
    live = q->live;
    mutex_unlock(&q->lock);
    if (!live)
        goto stop;

    rc = gcl_app_pump(s->app);
    gcl_app_publish(s, NULL, false);
    if (rc == 1) {
        s->app_phase = APP_RUNNING;
    } else if (rc == 3) {
        /* Waiting for a producer is not a missing local completion. */
        s->app_phase = APP_RUNNING;
        delay = msecs_to_jiffies(GCL_APP_POLL_MS);
    } else if (rc == 2) {
        now = jiffies;
        if (s->app_phase != APP_STALLED) {
            s->app_phase = APP_STALLED;
            s->app_deadline = now + msecs_to_jiffies(GCL_APP_TIMEOUT_MS);
        }
        if (time_after_eq(now, s->app_deadline)) {
            /* Rust records the failure in this session, never in q->status. */
            gcl_app_expire(s->app);
            gcl_app_publish(s, NULL, false);
            goto stop;
        }
        delay = min(msecs_to_jiffies(GCL_APP_POLL_MS), s->app_deadline - now);
    } else {
        goto stop;
    }
    schedule_delayed_work(&s->app_work, delay);
    goto out;
stop:
    s->app_phase = APP_IDLE;
out:
    mutex_unlock(&s->lock);
}

/* Called and returned with s->lock held. Block competing writes on dup'd
 * descriptors while draining both the timer and any worker waiting on us. */
static void gcl_app_quiesce(struct gcl_session *s)
{
    s->app_phase = APP_QUIESCING;
    mutex_unlock(&s->lock);
    cancel_delayed_work_sync(&s->app_work);
    mutex_lock(&s->lock);
    s->app_deadline = 0;
}

static int gcl_open(struct inode *inode, struct file *file)
{
    struct gcl_vq *q = container_of(file->private_data, struct gcl_vq, endpoint);
    struct gcl_session *s = kzalloc(sizeof(*s), GFP_KERNEL);

    if (!s)
        return -ENOMEM;
    kref_get(&q->refs);
    s->q = q;
    do {
        s->session = atomic64_inc_return(&serial);
    } while (!s->session);
    mutex_init(&s->lock);
    INIT_DELAYED_WORK(&s->app_work, gcl_app_worker);
    file->private_data = s;
    return nonseekable_open(inode, file);
}

/* Under q->lock. A quarantined page stays owned until device reset. */
static void gcl_log_lease(struct gcl_session *s, const char *reason, u64 token, u64 before)
{
    struct gcl_vq *q = s->q;

    pr_info("GCL_LEASE session=%llu device=%llu slot=%llu token=%llu reason=%s before=%llu last=%llu status=%d inflight=%u\n",
            s->session, q->incarnation, q->key, token,
            reason, before, q->last_fence, q->status, q->inflight);
}

/* q->lock protects slot selection and charging. References belong to slots,
 * not to numeric PIDs, callers of close(), or fd numbers. */
static int gcl_pick_slot(unsigned long occupied, struct pid *const *payers, struct pid *payer)
{
    u64 charged = 0, mine = 0;
    unsigned int i;

    for (i = 0; i < GCL_DEPTH; i++) {
        if (!payers[i])
            continue;
        charged |= BIT_ULL(i);
        if (payers[i] == payer)
            mine |= BIT_ULL(i);
    }
    return gcl_quota_pick(occupied, charged, mine, shared_quota, shared_capacity);
}

static int gcl_pick_shared(struct gcl_vq *q, struct pid *payer)
{
    int rc = gcl_pick_slot(q->shared, q->payer, payer);

    if (rc == -EDQUOT)
        q->over_quota++;
    else if (rc == -ENOSPC)
        q->no_space++;
    return rc;
}

/* s->lock serializes writes and partial reads, including dup() users. Charge
 * before allocating either the reply or the private Rust arena. The device
 * lock is never held while pumping an application queue. */
static int gcl_app_admit(struct gcl_session *s, u64 op)
{
    struct gcl_vq *q = s->q;
    struct pid *payer = NULL;
    int rc = 0;

    mutex_lock(&q->lock);
    if (!q->live)
        rc = -ENODEV;
    else if (s->pending || s->app_phase == APP_QUIESCING)
        rc = -EBUSY;
    else if (s->traced || s->previous || s->lease || s->permit || q->owner == s)
        rc = -EINVAL;
    else if (op == GCL_APP_STALL_TEST && !app_stall_test)
        rc = -EPERM;
    else if (!s->app_slot && op != GCL_APP_INIT)
        rc = -EINVAL;
    else if (!s->app_slot) {
        if (shared_quota) {
            payer = get_task_pid(current, PIDTYPE_TGID);
            if (!payer) {
                rc = -ESRCH;
                goto out;
            }
        }
        rc = gcl_pick_slot(q->apps, q->app_payer, payer);
        if (rc < 1 || rc > GCL_DEPTH) {
            if (payer)
                put_pid(payer);
            if (rc >= 0)
                rc = -EIO;
            goto out;
        }
        s->app_slot = rc;
        __set_bit(rc - 1, &q->apps);
        q->app_payer[rc - 1] = payer;
        rc = 0;
    }
out:
    mutex_unlock(&q->lock);
    return rc;
}

/* Final file release or failed INIT. A detached device retains these
 * charges until the owning fd actually frees its private resources. */
static void gcl_app_release(struct gcl_session *s)
{
    struct gcl_vq *q = s->q;
    unsigned int i = s->app_slot - 1;

    if (s->app)
        gcl_app_drop(s->app);
    s->app = NULL;
    kfree_sensitive(s->app_reply);
    s->app_reply = NULL;
    mutex_lock(&q->lock);
    if (q->app_payer[i])
        put_pid(q->app_payer[i]);
    q->app_payer[i] = NULL;
    __clear_bit(i, &q->apps);
    s->app_slot = 0;
    mutex_unlock(&q->lock);
}

static int gcl_app_write(struct gcl_session *s, const u8 *request, size_t len)
{
    bool init = !s->app_slot;
    struct gcl_timeline *fresh = NULL, *dep = NULL;
    __le64 wire_op;
    u64 op;
    int rc;

    if (len < GCL_APP_HEADER || len > GCL_APP_MAX)
        return -EINVAL;
    memcpy(&wire_op, request + 8, sizeof(wire_op));
    op = le64_to_cpu(wire_op);
    rc = gcl_app_admit(s, op);
    if (rc)
        return rc;
    if (op == GCL_APP_WAIT) {
        rc = gcl_app_import(s, request, len, &dep);
        if (rc)
            return rc;
    }
    if (op == GCL_APP_RESET &&
        (len != GCL_APP_HEADER || memchr_inv(request + 16, 0, GCL_APP_HEADER - 16)))
        return -EINVAL;
    /* Allocate before quiescing: memory pressure must not interrupt the
     * existing worker or invalidate an otherwise healthy generation. */
    if (init || op == GCL_APP_RESET) {
        fresh = kzalloc(sizeof(*fresh), GFP_KERNEL_ACCOUNT);
        if (!fresh) {
            if (init)
                gcl_app_release(s);
            return -ENOMEM;
        }
        kref_init(&fresh->refs);
    }
    if (op == GCL_APP_RESET) {
        gcl_app_quiesce(s);
        s->app_phase = APP_IDLE;
        /* Unbind may have won while the session mutex was dropped. */
        rc = gcl_app_admit(s, op);
        if (rc) {
            gcl_dep_put(fresh);
            return rc;
        }
    }
    if (init) {
        s->app_reply = kzalloc(GCL_APP_MAX, GFP_KERNEL_ACCOUNT);
        if (!s->app_reply) {
            gcl_dep_put(fresh);
            gcl_app_release(s);
            return -ENOMEM;
        }
    }
    /* Rust takes the imported reference only on success. No pointers to
     * a foreign fd or device escape the lookup. */
    rc = gcl_app_request(&s->app, s->q->incarnation, s->session,
                         request, len, s->app_reply, dep);
    if (rc <= 0)
        gcl_dep_put(dep);
    if (rc < GCL_APP_HEADER || rc > GCL_APP_MAX || !s->app) {
        gcl_dep_put(fresh);
        if (init)
            gcl_app_release(s);
        else {
            /* A failed STEP may still have retired a prefix. */
            if (s->app)
                gcl_app_publish(s, NULL, false);
            memzero_explicit(s->app_reply, GCL_APP_MAX);
        }
        return rc < 0 ? rc : -EPROTO;
    }
    gcl_app_publish(s, fresh, false);
    s->app_bytes = rc;
    s->pos = 0;
    s->pending = true;
    if (op == GCL_APP_RUN && s->app_phase == APP_IDLE) {
        s->app_phase = APP_RUNNING;
        schedule_delayed_work(&s->app_work, 0);
    }
    return 0;
}

/* Only after confirmed teardown (or an empty greeting). A failed queue
 * keeps both its backing and TGID references through virtio_reset_device. */
static void gcl_return_shared(struct gcl_session *s, bool wipe)
{
    struct gcl_vq *q = s->q;
    unsigned int i = s->lease - 1;

    if (wipe || shared_quota || shared_capacity)
        memzero_explicit(page_address(q->pool[i]), PAGE_SIZE);
    if (q->payer[i]) {
        put_pid(q->payer[i]);
        q->payer[i] = NULL;
    }
    __clear_bit(i, &q->shared);
    s->lease = 0;
    q->returned++;
}

static int gcl_close(struct inode *inode, struct file *file)
{
    struct gcl_session *s = file->private_data;
    struct gcl_vq *q = s->q;

    if (s->app_slot) {
        /* Last file reference. Forbid self-requeue before waiting, then
         * drain outside both mutexes while the session still pins q. */
        mutex_lock(&s->lock);
        gcl_app_quiesce(s);
        gcl_app_publish(s, NULL, true);
        mutex_unlock(&s->lock);
        gcl_app_release(s);
    }
    mutex_lock(&q->lock);
    if (q->owner == s || s->lease) {
        u64 before = q->last_fence;

        // Never touch a detached transport or recycle a quarantined page.
        // A partial read does not affect resource ownership.
        if (q->live && !q->status && s->stream[0]) {
            q->status = gcl_stream_close(q, q->last_fence, s->stream,
                                         s->lease ? s->lease - 1 : 0);
            if (!q->status && q->inflight)
                q->status = -EIO;
        }
        if (s->traced && s->stream[0])
            gcl_log_lease(s, !q->live ? "detached" : q->status ? "quarantine" : "close",
                          s->stream[0], before);
        if (s->lease) {
            if (q->live && !q->status)
                gcl_return_shared(s, false);
        } else {
            q->owner = NULL;
        }
    }
    mutex_unlock(&q->lock);
    kref_put(&q->refs, gcl_free);
    kfree(s);
    return 0;
}

/* fget pins the source until both queues have been released. No peer
 * pointers or file references survive the syscall. Lock both devices in
 * PCI slot order even for a reverse copy. All lease mutations, including
 * close/unbind, hold the device lock. */
static int gcl_pair_write(struct gcl_session *s, const u64 *r)
{
    struct gcl_vq *q = s->q, *first = q, *second = NULL;
    struct gcl_session *src = NULL;
    struct file *peer = NULL;
    bool del = !memcmp(r, "GCL3DEL", 8);
    bool map = !memcmp(r, "GCL3MAP", 8);
    u64 info[6];
    int rc;

    if ((!dual && !multi) || (!del && !map && memcmp(r, "GCL3CPY", 8)))
        return -EINVAL;
    if (!del) {
        if (r[2] > INT_MAX)
            return -EBADF;
        peer = fget((int)r[2]);
        if (!peer)
            return -EBADF;
        rc = -EACCES;
        if (peer->f_op != &gcl_fops ||
            (peer->f_mode & (FMODE_READ | FMODE_WRITE)) != (FMODE_READ | FMODE_WRITE))
            goto put;
        src = peer->private_data;
        rc = -EINVAL;
        if (src->q->key == q->key)
            goto put;
        first = src->q->key < q->key ? src->q : q;
        second = first == q ? src->q : q;
    }
    mutex_lock(&s->lock);
    mutex_lock(&first->lock);
    if (second)
        mutex_lock_nested(&second->lock, SINGLE_DEPTH_NESTING);
    if (!q->live || (src && !src->q->live))
        rc = -ENODEV;
    else if (q->status || (src && src->q->status))
        rc = q->status ? q->status : src->q->status;
    else if (s->app_slot)
        rc = s->pending ? -EBUSY : -EINVAL;
    else if (s->traced || (src && (src->traced || src->app_slot)))
        rc = -EINVAL;
    else if (q->owner != s || (src && src->q->owner != src))
        rc = -EACCES;
    else if (s->pending || (map && s->permit))
        rc = -EBUSY;
    else if (r[1] <= s->previous)
        rc = -EINVAL;
    else if (r[4] != s->stream[0] || (src && r[3] != src->stream[0]))
        rc = -ESTALE;
    else if (!map && !del && q->submitted > U32_MAX - 2)
        rc = -EOVERFLOW;
    else {
        info[0] = s->stream[1];
        info[1] = q->last_fence;
        info[2] = src ? src->instance : 0;
        info[3] = s->permit;
        info[4] = map ? atomic64_inc_return(&serial) : 0;
        info[5] = 0; /* Rust marks dirty before the first backing change. */
        rc = gcl_pair_io(q, src ? src->q : NULL, r, s->reply, s->pair, info,
                         q->inject);
        if (!rc && q->inflight)
            rc = -EIO;
        if (rc && info[5])
            q->status = rc;
        if (!rc) {
            s->permit = del ? 0 : s->reply[2];
            s->previous = r[1];
            s->pending = true;
            s->pos = 0;
        }
    }
    if (second)
        mutex_unlock(&second->lock);
    mutex_unlock(&first->lock);
    mutex_unlock(&s->lock);
put:
    if (peer)
        fput(peer);
    return rc;
}

static ssize_t gcl_write(struct file *file, const char __user *buf,
                         size_t len, loff_t *pos)
{
    struct gcl_session *s = file->private_data;
    struct gcl_vq *q = s->q;
    u64 before;
    bool v5, join, reset, ended = false;
    struct pid *payer = NULL;
    u32 lease;
    void *request;
    int rc;

    if (len < 32 || len > 32 + GCL_DEPTH * PAGE_SIZE)
        return -EINVAL;
    request = memdup_user(buf, len);
    if (IS_ERR(request))
        return PTR_ERR(request);
    if (!memcmp(request, "GCL6COPY", 8)) {
        mutex_lock(&s->lock);
        rc = gcl_app_write(s, request, len);
        mutex_unlock(&s->lock);
        kfree_sensitive(request);
        return rc ? (ssize_t)rc : (ssize_t)len;
    }
    v5 = !memcmp(request, "GCL5", 4);
    if (len == sizeof(s->reply) && !memcmp(request, "GCL3", 4)) {
        rc = gcl_pair_write(s, request);
        kfree(request);
        return rc ? (ssize_t)rc : (ssize_t)len;
    }
    mutex_lock(&s->lock);
    if (s->app_slot) {
        rc = s->pending ? -EBUSY : -EINVAL;
        mutex_unlock(&s->lock);
        kfree_sensitive(request);
        return rc;
    }
    mutex_lock(&q->lock);
    lease = s->lease;
    join = !s->traced && !memcmp(request, "GCL5SHR", 8);
    reset = !memcmp(request, "GCL5RST", 8);
    if (!q->live)
        rc = -ENODEV;
    else if (q->status)
        rc = q->status;
    else if (s->ended)
        rc = -EPIPE;
    else if ((s->pending && !(reset && lease)) || (q->owner && q->owner != s))
        rc = -EBUSY;
    else if ((s->traced && !v5) || (v5 && len < sizeof(s->trace)))
        rc = -EINVAL;
    else if (q->shared && !lease && !join)
        rc = -EBUSY;
    else if (q->submitted > U32_MAX - 5 * GCL_DEPTH)
        rc = -EOVERFLOW;
    else {
        if (join) {
            if (shared_quota) {
                payer = get_task_pid(current, PIDTYPE_TGID);
                if (!payer) {
                    rc = -ESRCH;
                    goto unlock;
                }
            }
            rc = gcl_pick_shared(q, payer);
            if (rc < 0)
                goto unlock;
            if (!rc || rc > GCL_DEPTH) {
                rc = -EIO;
                goto unlock;
            }
            lease = rc;
        }
        before = q->last_fence;
        if (v5) {
            u64 info[10] = {
                s->session, q->incarnation, q->key, s->previous,
                s->stream[0], s->trace[5], s->trace[6], s->trace[8], before, s->traced
            };

            rc = gcl_trace_io(q, request, len, info, s->trace,
                              q->inject, lease);
            ended = info[9] == 3 || info[9] == 4;
            if (!rc && reset && (!lease || info[9] != 4))
                rc = -EIO;
            if (rc && info[9] == 2)
                q->status = rc;
        } else {
            rc = gcl_user_upload(q, request, len, &s->previous, before, immediate,
                                 s->reply, s->stream, q->inject && !dual);
        }
        if (!rc && q->inflight)
            rc = -EIO;
        // Invalid input never touches the transport. Once submitted, a
        // failure must quarantine all backing until the device is reset.
        if (rc && (before != q->last_fence || q->inflight))
            q->status = rc;
        if (!rc) {
            if (v5) {
                const u64 *h = s->trace;

                s->traced = true;
                s->previous = h[1];
                s->ended = ended;
                s->stream[0] = ended ? 0 : h[13];
                if (ended)
                    gcl_log_lease(s, reset ? "cancel" : "release", h[13], before);
                else if (h[1])
                    pr_info("GCL_KERNEL_TRACE session=%llu device=%llu slot=%llu seq=%llu job=%llu gen=%llu range=%llu attempt=%llu worker=%llu digest=%016llx first=%llu last=%llu token=%llu\n",
                            h[2], h[3], h[4], h[1], h[5], h[6], h[7], h[8],
                            h[9], h[10], h[11], h[12], h[13]);
            }
            /* Reserve only after Rust validates the greeting. */
            if (lease) {
                if (ended) {
                    if (reset) {
                        /* The final fence retired under this lock. A pending
                         * receipt (including a partial read) is replaced only
                         * after successful teardown. No fd can reacquire it. */
                        q->resets++;
                        q->reset_discarded += s->pending;
                    }
                    gcl_return_shared(s, reset);
                } else if (join) {
                    __set_bit(lease - 1, &q->shared);
                    s->lease = lease;
                    q->payer[lease - 1] = payer;
                    payer = NULL;
                    q->admitted++;
                    q->peak = max(q->peak, (unsigned int)hweight_long(q->shared));
                }
            } else {
                if (s->stream[0] && !q->owner)
                    s->instance = atomic64_inc_return(&serial);
                if (!s->stream[0])
                    s->permit = 0;
                /* GET reserves the cursor until explicit release or last close. */
                q->owner = !s->ended && (s->traced || s->stream[0]) ? s : NULL;
            }
            s->pending = true;
            s->pos = 0;
        }
    }
unlock:
    if (payer)
        put_pid(payer);
    if (reset && rc)
        q->reset_errors++;
    mutex_unlock(&q->lock);
    mutex_unlock(&s->lock);
    kfree(request);
    if (rc)
        return rc;
    return len;
}

static ssize_t gcl_read(struct file *file, char __user *buf, size_t len, loff_t *pos)
{
    struct gcl_session *s = file->private_data;
    ssize_t rc;

    // A completed receipt belongs to this fd even after device removal.
    // No user copy is done while holding the transport mutex.
    mutex_lock(&s->lock);
    if (s->pending && s->app_slot) {
        rc = simple_read_from_buffer(buf, len, &s->pos, s->app_reply, s->app_bytes);
        if (s->pos == s->app_bytes) {
            memzero_explicit(s->app_reply, GCL_APP_MAX);
            s->app_bytes = 0;
            s->pending = false;
        }
    } else if (s->pending) {
        size_t bytes = s->traced ? sizeof(s->trace) : sizeof(s->reply);

        rc = simple_read_from_buffer(buf, len, &s->pos,
                                     s->traced ? s->trace : s->reply, bytes);
        if (s->pos == bytes)
            s->pending = false;
    } else {
        rc = -ENODATA;
    }
    mutex_unlock(&s->lock);
    return rc;
}

static const struct file_operations gcl_fops = {
    .owner = THIS_MODULE,
    .open = gcl_open,
    .release = gcl_close,
    .read = gcl_read,
    .write = gcl_write,
};

static ssize_t gcl_queue_show(struct device *dev,
                              struct device_attribute *attr, char *buf)
{
    struct gcl_vq *q = dev_to_virtio(dev)->priv;
    ssize_t rc;

    mutex_lock(&q->lock);
    rc = sysfs_emit(buf, "status=%d submitted=%u completed=%u depth=%u highwater=%u inflight=%u kicks=%u shadow_bytes=%d\n",
                      q->status, q->submitted, q->completed, GCL_DEPTH,
                      q->highwater, q->inflight, q->kicks, q->shadow_bytes);
    mutex_unlock(&q->lock);
    return rc;
}
static DEVICE_ATTR_RO(gcl_queue);

static void gcl_vq_release(struct virtio_device *vdev)
{
    struct gcl_vq *q = vdev->priv;
    unsigned int i, drained = 0;

    mutex_lock(&q->lock);
    /* Cancel pending imports even from an idle, still-open producer.
     * Its fd retains the owner reference until final release. */
    spin_lock(&gcl_timeline_lock);
    q->live = false;
    for (i = 0; i < GCL_DEPTH; i++)
        if (q->lines[i])
            q->lines[i]->closed = true;
    spin_unlock(&gcl_timeline_lock);
    if (q->resets || q->reset_errors)
        pr_info("GCL_CONTEXT_STATS resets=%llu discarded=%llu rejected=%llu retained=%u status=%d inflight=%u\n",
                q->resets, q->reset_discarded, q->reset_errors, (unsigned int)hweight_long(q->shared),
                q->status, q->inflight);
    if (q->control) {
        virtio_reset_device(vdev);
        while (virtqueue_detach_unused_buf(q->control))
            ;
        vdev->config->del_vqs(vdev);
        if (q->status && q->inflight)
            pr_info("GCL_RESET_DRAIN device=%llu slot=%llu outstanding=%u reset=1\n",
                    q->incarnation, q->key, q->inflight);
    }
    for (i = 0; i < GCL_DEPTH; i++) {
        if (q->payer[i]) {
            put_pid(q->payer[i]);
            q->payer[i] = NULL;
            drained++;
        }
        if (q->pool[i])
            __free_page(q->pool[i]);
    }
    if (shared_quota || shared_capacity)
        pr_info("GCL_QUOTA_STATS limit=%u capacity=%u admitted=%llu returned=%llu edquot=%llu enospc=%llu peak=%u held=%u drained_refs=%u\n",
                shared_quota, shared_capacity ?: GCL_DEPTH, q->admitted, q->returned,
                q->over_quota, q->no_space, q->peak,
                (unsigned int)hweight_long(q->shared), drained);
    vdev->priv = NULL;
    mutex_unlock(&q->lock);
    kref_put(&q->refs, gcl_free);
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
        (!multi && strcmp(pci_name(pdev), "0000:00:03.0") &&
         (!dual || strcmp(pci_name(pdev), "0000:00:04.0"))))
        return -ENODEV;
    BUILD_BUG_ON(PAGE_SIZE != 4096);
    BUILD_BUG_ON(sizeof(struct virtio_gpu_transfer_to_host_2d) != 56);
    BUILD_BUG_ON(sizeof(struct virtio_gpu_ctrl_hdr) != 24);
    q = kzalloc(sizeof(*q), GFP_KERNEL);
    if (!q)
        return -ENOMEM;
    if (multi) {
        /* Nonzero namespace separate from legacy slot-only wire values. */
        q->key = BIT_ULL(32) | ((u64)pci_domain_nr(pdev->bus) << 16) |
                 ((u64)pdev->bus->number << 8) | pdev->devfn;
        snprintf(q->name, sizeof(q->name), "gcl-vgpu-%s", pci_name(pdev));
        q->inject = inject_user_timeout && fault_pci && !strcmp(fault_pci, pci_name(pdev));
    } else {
        q->key = PCI_SLOT(pdev->devfn);
        strscpy(q->name, q->key == 4 ? "gcl-vgpu1" : "gcl-vgpu", sizeof(q->name));
        q->inject = inject_user_timeout && (!dual || q->key == 4);
    }
    q->incarnation = get_random_u64() ?: 1;
    kref_init(&q->refs);
    mutex_init(&q->lock);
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
    // A failed probe workload stays observable until removal, but no
    // client can submit to its quarantined queue.
    rc = device_create_file(&vdev->dev, &dev_attr_gcl_queue);
    if (rc)
        goto fail;
    if (q->status)
        return 0;
    q->endpoint = (struct miscdevice) {
        .minor = MISC_DYNAMIC_MINOR,
        .name = q->name,
        .fops = &gcl_fops,
        .mode = 0600,
        .parent = &vdev->dev,
    };
    q->live = true;
    rc = misc_register(&q->endpoint);
    if (!rc)
        return 0;
    device_remove_file(&vdev->dev, &dev_attr_gcl_queue);
fail:
    gcl_vq_release(vdev);
    return rc;
}

static void gcl_vq_remove(struct virtio_device *vdev)
{
    struct gcl_vq *q = vdev->priv;

    if (q->live)
        misc_deregister(&q->endpoint);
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
    if (gcl_quota_pick(0, 0, 0, shared_quota, shared_capacity) != 1)
        return -EINVAL;
    if ((dual && multi) || (multi && inject_user_timeout && !fault_pci) ||
        (fault_pci && (!multi || !inject_user_timeout)))
        return -EINVAL;
    return register_virtio_driver(&gcl_vq_driver);
}

void gcl_virtio_unregister(void)
{
    unregister_virtio_driver(&gcl_vq_driver);
}
