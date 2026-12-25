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

static bool gcl_auto_unlock = true;
module_param_named(auto_unlock, gcl_auto_unlock, bool, 0644);
MODULE_PARM_DESC(auto_unlock, "Automatically run built-in GA102/Ampere gpu-unlock on probe (default: 1)");

void gcl_linux_try_gpu_unlock(struct pci_dev *pdev)
{
    const struct gu_card *card;
    struct gu_device gu_dev;
    struct gpu_unlock_610_shared *shared;
    void __iomem *bar0;
    u32 ss0 = 0, ss1 = 0, wpr2_hi = 0;
    int ret;

    if (!gcl_auto_unlock || !pdev || pdev->vendor != 0x10deu)
        return;

    card = gu_card_find(pdev->device);
    if (!card || !card->family)
        return;

    /* Quick read-only check of SS0/SS1; exit in 0ms if already unlocked */
    bar0 = pci_iomap(pdev, 0, 0);
    if (bar0) {
        ss0 = readl(bar0 + card->family->feat_ss0);
        ss1 = readl(bar0 + card->family->feat_ss1);
        wpr2_hi = readl(bar0 + GU_WPR2_ADDR_HI_OFFSET);
        pci_iounmap(pdev, bar0);
        if (ss0 == GU_SS0_UNLOCK && ss1 == GU_SS1_UNLOCK) {
            dev_info(&pdev->dev, "gcl_kmd: already unlocked (ss0=0x%08x ss1=0x%x)\n", ss0, ss1);
            return;
        }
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
    }

    shared = kzalloc(sizeof(*shared), GFP_KERNEL);
    if (!shared)
        return;

    gu_dev.pdev = pdev;
    gu_dev.recipe = card;

    ret = gpu_unlock_610_load_shared(&gu_dev, shared);
    if (ret == 0)
        ret = gpu_unlock_610_unlock(&gu_dev, shared, false);
    gpu_unlock_610_release_shared(shared);
    kfree(shared);

    dev_info(&pdev->dev, "gcl_kmd: native gpu-unlock finished ret=%d\n", ret);
}
