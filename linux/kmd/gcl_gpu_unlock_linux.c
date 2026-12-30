// SPDX-License-Identifier: GPL-2.0-only
#include <linux/pci.h>
#include <linux/io.h>
#include <linux/delay.h>
#include <linux/moduleparam.h>

#include "gpu_unlock/device.h"
#include "gpu_unlock/recipes.h"
#include "gpu_unlock/registers.h"
#include "gpu_unlock/firmware_610.h"
#include "gpu_unlock/unlock_610.h"
#if defined(__has_include)
#if __has_include("gpu_unlock_gates.h")
#include "gpu_unlock_gates.h"
#elif __has_include("../../kernel/gpu_unlock_gates.h")
#include "../../kernel/gpu_unlock_gates.h"
#endif
#endif
#ifndef GCL_RS_GPU_UNLOCK_GATES_H
#define GCL_RS_GPU_UNLOCK_GATES_H
#define GCL_RS_UGATE_OK                       0u
#define GCL_RS_UGATE_BW_FEAT_OVR_PLM_REG      0x00823804u
#define GCL_RS_UGATE_BW_FEAT_READOUT_1_REG    0x00823818u
#define GCL_RS_UGATE_BW_FUSE_SS_FMLA32_REG    0x008207d8u
#define GCL_RS_UGATE_BW_FUSE_FEAT_OVR_DIS_REG 0x008203f0u
struct gcl_rs_ugate_bme_plan {
    uint16_t orig_cmd;
    uint16_t new_cmd;
    uint32_t need_enable;
    uint32_t valid;
};
struct gcl_rs_ugate_blackwell_telemetry {
    uint32_t is_blackwell;
    uint32_t chip;
    uint32_t arch;
    uint32_t is_clamped;
    uint32_t is_pl3_only;
    uint32_t override_path_open;
    uint32_t can_unlock_from_host;
    uint32_t regs_valid;
};
extern uint32_t gcl_rs_ugate_bme_plan(uint16_t cmd, struct gcl_rs_ugate_bme_plan *out);
extern uint32_t gcl_rs_ugate_bme_restore_plan(uint16_t orig_cmd, uint16_t cur_cmd,
                                              uint16_t *out_restore_cmd, uint32_t *out_need_write);
extern uint32_t gcl_rs_ugate_blackwell_decode(uint32_t boot0, uint32_t feat_ovr_plm,
                                              uint32_t feat_readout_1, uint32_t fuse_ss_fmla32,
                                              uint32_t fuse_feat_ovr_dis,
                                              struct gcl_rs_ugate_blackwell_telemetry *out);
#endif

#define GCL_MAX_UPSTREAM_BRIDGES 16

struct gcl_bridge_bme_saved {
    struct pci_dev *bridge;
    u16 orig_cmd;
};

static bool gcl_auto_unlock = true;
module_param_named(auto_unlock, gcl_auto_unlock, bool, 0644);
MODULE_PARM_DESC(auto_unlock, "Automatically run built-in GA102/Ampere gpu-unlock on probe (default: 1)");

static int gcl_linux_enable_upstream_bme(struct pci_dev *pdev,
                                         struct gcl_bridge_bme_saved *saved,
                                         int max_saved)
{
    struct pci_bus *bus = pdev ? pdev->bus : NULL;
    int count = 0, depth = 0;

    while (bus && bus->self && depth < GCL_MAX_UPSTREAM_BRIDGES) {
        struct pci_dev *br = bus->self;
        struct gcl_rs_ugate_bme_plan plan;
        u16 cmd = 0xffffu;

        if (pci_read_config_word(br, PCI_COMMAND, &cmd) == 0 &&
            gcl_rs_ugate_bme_plan(cmd, &plan) == GCL_RS_UGATE_OK &&
            plan.need_enable) {
            if (pci_write_config_word(br, PCI_COMMAND, plan.new_cmd) == 0) {
                dev_info(&pdev->dev,
                         "gcl_kmd: BridgeMaster enabled BME on upstream bridge %s (%#x -> %#x)\n",
                         pci_name(br), plan.orig_cmd, plan.new_cmd);
                if (count < max_saved) {
                    saved[count].bridge = br;
                    saved[count].orig_cmd = plan.orig_cmd;
                    count++;
                }
            } else {
                dev_warn(&pdev->dev,
                         "gcl_kmd: BridgeMaster failed to enable BME on upstream bridge %s\n",
                         pci_name(br));
            }
        }
        bus = br->bus;
        depth++;
    }
    return count;
}

static void gcl_linux_restore_upstream_bme(struct pci_dev *pdev,
                                           const struct gcl_bridge_bme_saved *saved,
                                           int count)
{
    int i;

    for (i = count - 1; i >= 0; i--) {
        struct pci_dev *br = saved[i].bridge;
        u16 cur = 0xffffu, restore_cmd = 0;
        u32 need_write = 0;

        if (!br)
            continue;
        if (pci_read_config_word(br, PCI_COMMAND, &cur) == 0 &&
            gcl_rs_ugate_bme_restore_plan(saved[i].orig_cmd, cur,
                                          &restore_cmd, &need_write) == GCL_RS_UGATE_OK &&
            need_write) {
            (void)pci_write_config_word(br, PCI_COMMAND, restore_cmd);
            dev_info(&pdev->dev,
                     "gcl_kmd: BridgeMaster restored upstream bridge %s cmd %#x -> %#x\n",
                     pci_name(br), cur, restore_cmd);
        }
    }
}

static void gcl_linux_log_blackwell_telemetry(struct pci_dev *pdev)
{
    void __iomem *bar0;
    struct gcl_rs_ugate_blackwell_telemetry tel;
    u32 boot0, plm, r1, fmla32, ovr_dis;

    if (!pdev || pci_resource_len(pdev, 0) < 0x00842000ULL)
        return;
    bar0 = pci_iomap(pdev, 0, 0);
    if (!bar0)
        return;
    boot0 = readl(bar0 + GU_PMC_BOOT_0_OFFSET);
    if (((boot0 >> 24) & 0xffu) != 0x1bu && ((boot0 >> 24) & 0xffu) != 0x21u) {
        pci_iounmap(pdev, bar0);
        return;
    }
    plm = readl(bar0 + GCL_RS_UGATE_BW_FEAT_OVR_PLM_REG);
    r1 = readl(bar0 + GCL_RS_UGATE_BW_FEAT_READOUT_1_REG);
    fmla32 = readl(bar0 + GCL_RS_UGATE_BW_FUSE_SS_FMLA32_REG);
    ovr_dis = readl(bar0 + GCL_RS_UGATE_BW_FUSE_FEAT_OVR_DIS_REG);
    pci_iounmap(pdev, bar0);

    if (gcl_rs_ugate_blackwell_decode(boot0, plm, r1, fmla32, ovr_dis, &tel) == GCL_RS_UGATE_OK &&
        tel.is_blackwell) {
        dev_info(&pdev->dev,
                 "gcl_kmd: blackwell telemetry chip=%#x arch=%#x clamped=%u pl3_only=%u ovr_open=%u can_unlock_from_host=%u (read-only)\n",
                 tel.chip, tel.arch, tel.is_clamped, tel.is_pl3_only,
                 tel.override_path_open, tel.can_unlock_from_host);
    }
}

void gcl_linux_try_gpu_unlock(struct pci_dev *pdev)
{
    const struct gu_card *card;
    struct gu_device gu_dev;
    struct gpu_unlock_610_shared *shared;
    struct gcl_bridge_bme_saved bme_saved[GCL_MAX_UPSTREAM_BRIDGES];
    void __iomem *bar0;
    u32 ss0 = 0, ss1 = 0, wpr2_hi = 0;
    int bme_count = 0;
    int ret;

    if (!gcl_auto_unlock || !pdev || pdev->vendor != 0x10deu)
        return;

    card = gu_card_find(pdev->device);
    if (!card || !card->family) {
        gcl_linux_log_blackwell_telemetry(pdev);
        return;
    }

    /* Quick read-only check of SS0/SS1; exit in 0ms if already unlocked */
    bar0 = pci_iomap(pdev, 0, 0);
    if (bar0) {
        ss0 = readl(bar0 + card->family->feat_ss0);
        ss1 = readl(bar0 + card->family->feat_ss1);
        wpr2_hi = readl(bar0 + GU_WPR2_ADDR_HI_OFFSET);
        if (ss0 == GU_SS0_UNLOCK && ss1 == GU_SS1_UNLOCK) {
            u32 boot0 = readl(bar0 + 0x0u);
            struct gcl_rs_ugate_quadro_plan qplan = { 0 };
            if (gcl_rs_ugate_quadro_regs(boot0, &qplan) == GCL_RS_UGATE_OK && qplan.supported) {
                u32 plm = readl(bar0 + qplan.feat_plm_reg);
                u32 mdis = readl(bar0 + qplan.master_dis_reg);
                u32 qbef = readl(bar0 + qplan.quadro_reg);
                u32 rbef = readl(bar0 + qplan.readout_reg);
                if (gcl_rs_ugate_quadro_plan(boot0, plm, mdis, &qplan) == GCL_RS_UGATE_OK && qplan.can_write &&
                    qbef != qplan.write_val) {
                    writel(qplan.write_val, bar0 + qplan.quadro_reg);
                    (void)readl(bar0 + qplan.quadro_reg);
                }
                {
                    u32 qaft = readl(bar0 + qplan.quadro_reg);
                    u32 raft = readl(bar0 + qplan.readout_reg);
                    u32 qok = gcl_rs_ugate_quadro_verify(qaft, raft);
                    dev_info(&pdev->dev,
                             "gpu_unlock: stage=quadro (warm) boot0=0x%08x reg=0x%x before=0x%08x after=0x%08x readout=0x%x->0x%x ok=%u\n",
                             boot0, qplan.quadro_reg, qbef, qaft, rbef, raft, qok);
                }
            }
            pci_iounmap(pdev, bar0);
            dev_info(&pdev->dev, "gcl_kmd: already unlocked (ss0=0x%08x ss1=0x%x)\n", ss0, ss1);
            return;
        }
        pci_iounmap(pdev, bar0);
        /* Ensure upstream PCI bridges have Bus-Master Enable before FLR / SEC2 DMA */
        bme_count = gcl_linux_enable_upstream_bme(pdev, bme_saved, GCL_MAX_UPSTREAM_BRIDGES);
        /* If a previous driver left WPR2 active, issue a clean pre-FLR first */
        if (wpr2_hi != 0xffffffffu && (wpr2_hi >> 4) != 0u) {
            dev_info(&pdev->dev, "gcl_kmd: WPR2 active (hi=0x%08x); issuing pre-FLR\n", wpr2_hi);
            if (pci_save_state(pdev) == 0) {
                pci_clear_master(pdev);
                if (pcie_flr(pdev) == 0)
                    pci_restore_state(pdev);
                msleep(100);
            }
        }
    } else {
        bme_count = gcl_linux_enable_upstream_bme(pdev, bme_saved, GCL_MAX_UPSTREAM_BRIDGES);
    }

    shared = kzalloc(sizeof(*shared), GFP_KERNEL);
    if (!shared) {
        gcl_linux_restore_upstream_bme(pdev, bme_saved, bme_count);
        return;
    }

    gu_dev.pdev = pdev;
    gu_dev.recipe = card;

    ret = gpu_unlock_610_load_shared(&gu_dev, shared);
    if (ret == 0)
        ret = gpu_unlock_610_unlock(&gu_dev, shared, false);
    gpu_unlock_610_release_shared(shared);
    kfree(shared);

    gcl_linux_restore_upstream_bme(pdev, bme_saved, bme_count);

    dev_info(&pdev->dev, "gcl_kmd: native gpu-unlock finished ret=%d\n", ret);
}
