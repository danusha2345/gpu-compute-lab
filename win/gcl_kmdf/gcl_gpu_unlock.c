#include "gpu_unlock/win_shim/gcl_gu_win_shim.h"
#include "gcl_hw.h"
#include "gpu_unlock/device.h"
#include "gpu_unlock/recipes.h"
#include "gpu_unlock/registers.h"
#include "gpu_unlock/firmware_610.h"
#include "gpu_unlock/unlock_610.h"
#include "../../kernel/gpu_unlock_gates.h"

void gcl_gu_log_printf(const char *prefix, const char *fmt, ...)
{
    char buf[512];
    va_list ap;
    int n1, n2, total;
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK iosb;
    HANDLE h = NULL;
    LARGE_INTEGER off;

    if (KeGetCurrentIrql() != PASSIVE_LEVEL) return;
    n1 = _snprintf(buf, sizeof(buf) - 1, "%s", prefix ? prefix : "");
    if (n1 < 0) n1 = 0;
    va_start(ap, fmt);
    n2 = _vsnprintf(buf + n1, sizeof(buf) - 1 - (size_t)n1, fmt, ap);
    va_end(ap);
    if (n2 < 0) n2 = (int)(sizeof(buf) - 1 - (size_t)n1);
    total = n1 + n2;
    if (total > (int)sizeof(buf) - 1) total = (int)sizeof(buf) - 1;
    buf[total] = '\0';
    DbgPrintEx(DPFLTR_IHVDRIVER_ID, DPFLTR_INFO_LEVEL, "[gcl_gu] %s", buf);

    RtlInitUnicodeString(&us, L"\\??\\C:\\Windows\\Temp\\gcl_gu.log");
    InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE | OBJ_KERNEL_HANDLE, NULL, NULL);
    if (NT_SUCCESS(ZwCreateFile(&h, FILE_APPEND_DATA | SYNCHRONIZE, &oa, &iosb, NULL,
                                FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ | FILE_SHARE_WRITE,
                                FILE_OPEN_IF, FILE_SYNCHRONOUS_IO_NONALERT | FILE_NON_DIRECTORY_FILE,
                                NULL, 0))) {
        off.LowPart = FILE_WRITE_TO_END_OF_FILE;
        off.HighPart = -1;
        (void)ZwWriteFile(h, NULL, NULL, NULL, &iosb, buf, (ULONG)total, &off, NULL);
        ZwClose(h);
    }
}

/* PCI config space access via KMDF BUS_INTERFACE_STANDARD */
int gcl_gu_pci_read(struct pci_dev *pdev, int off, void *buf, int len)
{
    if (!pdev || !pdev->bus_if || !pdev->bus_if->GetBusData || off < 0 || len <= 0)
        return -EINVAL;
    ULONG got = pdev->bus_if->GetBusData(pdev->bus_if->Context, PCI_WHICHSPACE_CONFIG, buf, (ULONG)off, (ULONG)len);
    return (got == (ULONG)len) ? 0 : -EIO;
}

int gcl_gu_pci_write(struct pci_dev *pdev, int off, const void *buf, int len)
{
    if (!pdev || !pdev->bus_if || !pdev->bus_if->SetBusData || off < 0 || len <= 0)
        return -EINVAL;
    ULONG put = pdev->bus_if->SetBusData(pdev->bus_if->Context, PCI_WHICHSPACE_CONFIG, (PVOID)buf, (ULONG)off, (ULONG)len);
    return (put == (ULONG)len) ? 0 : -EIO;
}

static void gcl_gu_scan_caps(struct pci_dev *pdev)
{
    u16 status = 0;
    u8 ptr = 0;
    int guard = 48;
    pdev->pm_cap = 0;
    pdev->pcie_cap = 0;
    if (pci_read_config_word(pdev, PCI_STATUS, &status) != 0 || !(status & PCI_STATUS_CAP_LIST))
        return;
    if (pci_read_config_byte(pdev, PCI_CAPABILITY_LIST, &ptr) != 0)
        return;
    ptr &= 0xfcu;
    while (ptr >= 0x40u && guard-- > 0) {
        u8 id = 0, next = 0;
        if (pci_read_config_byte(pdev, ptr, &id) != 0 ||
            pci_read_config_byte(pdev, ptr + 1, &next) != 0)
            break;
        if (id == PCI_CAP_ID_PM && !pdev->pm_cap) pdev->pm_cap = ptr;
        if (id == PCI_CAP_ID_EXP && !pdev->pcie_cap) pdev->pcie_cap = ptr;
        ptr = next & 0xfcu;
    }
}

int gcl_gu_pci_save_state(struct pci_dev *pdev)
{
    int i;
    if (!pdev) return -EINVAL;
    for (i = 0; i < 16; i++) {
        if (pci_read_config_dword(pdev, i * 4, &pdev->saved_cfg[i]) != 0)
            return -EIO;
    }
    if (pdev->pcie_cap) {
        (void)pcie_capability_read_word(pdev, PCI_EXP_DEVCTL, &pdev->saved_devctl);
    }
    pdev->state_saved = true;
    return 0;
}

void gcl_gu_pci_restore_state(struct pci_dev *pdev)
{
    int i;
    if (!pdev || !pdev->state_saved) return;
    /* Restore BAR0..BAR5, CacheLine/Latency, InterruptLine first (with CMD=0),
     * then DEVCTL, then Command (without BME, matching Linux pci_restore_state). */
    for (i = 4; i <= 9; i++) {
        (void)pci_write_config_dword(pdev, i * 4, pdev->saved_cfg[i]);
    }
    (void)pci_write_config_dword(pdev, 0x0c, pdev->saved_cfg[3]);
    (void)pci_write_config_dword(pdev, 0x3c, pdev->saved_cfg[15]);
    if (pdev->pcie_cap) {
        u16 devctl = (u16)(pdev->saved_devctl & ~PCI_EXP_DEVCTL_BCR_FLR);
        (void)pcie_capability_write_word(pdev, PCI_EXP_DEVCTL, devctl);
    }
    {
        u16 cmd = (u16)((pdev->saved_cfg[1] & 0xffffu) & ~PCI_COMMAND_MASTER);
        cmd |= PCI_COMMAND_MEMORY;
        (void)pci_write_config_word(pdev, PCI_COMMAND, cmd);
    }
}

int gcl_gu_pcie_flr(struct pci_dev *pdev)
{
    u16 devctl = 0, devsta = 0;
    u32 id = 0xffffffffu;
    int t;
    if (!pdev || !pdev->pcie_cap) return -EOPNOTSUPP;
    /* Wait briefly for pending transactions to clear before FLR */
    for (t = 0; t < 50; t++) {
        if (pcie_capability_read_word(pdev, PCI_EXP_DEVSTA, &devsta) == 0 &&
            !(devsta & PCI_EXP_DEVSTA_TRPND))
            break;
        msleep(2);
    }
    if (pcie_capability_read_word(pdev, PCI_EXP_DEVCTL, &devctl) != 0)
        return -EIO;
    devctl |= PCI_EXP_DEVCTL_BCR_FLR;
    if (pcie_capability_write_word(pdev, PCI_EXP_DEVCTL, devctl) != 0)
        return -EIO;
    /* PCIe spec requires >= 100ms after FLR before config accesses */
    msleep(120);
    for (t = 0; t < 100; t++) {
        if (pci_read_config_dword(pdev, PCI_VENDOR_ID, &id) == 0 &&
            id != 0xffffffffu && (id & 0xffffu) == pdev->vendor) {
            return 0;
        }
        msleep(10);
    }
    return -ETIMEDOUT;
}

/* Coherent DMA allocation (4KB-aligned physical memory) */
void *gcl_gu_dma_alloc(struct device *dev, size_t size, dma_addr_t *dma_handle)
{
    PHYSICAL_ADDRESS lo, hi, boundary;
    PVOID va;
    (void)dev;
    if (!size || !dma_handle) return NULL;
    lo.QuadPart = 0;
    hi.QuadPart = 0x000000FFFFFFFFFFLL; /* 40-bit DMA mask safe for all Ampere/Turing engines */
    boundary.QuadPart = 0;
    va = MmAllocateContiguousMemorySpecifyCache(size, lo, hi, boundary, MmCached);
    if (!va) {
        hi.QuadPart = -1LL;
        va = MmAllocateContiguousMemorySpecifyCache(size, lo, hi, boundary, MmCached);
    }
    if (!va) return NULL;
    RtlZeroMemory(va, size);
    *dma_handle = (dma_addr_t)MmGetPhysicalAddress(va).QuadPart;
    return va;
}

void gcl_gu_dma_free(struct device *dev, size_t size, void *cpu_addr, dma_addr_t dma_handle)
{
    (void)dev; (void)size; (void)dma_handle;
    if (cpu_addr) MmFreeContiguousMemory(cpu_addr);
}

/* Firmware file reader via ZwCreateFile / ZwReadFile */
static int gcl_gu_read_nt_file(PCWSTR nt_path, const struct firmware **out_fw)
{
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK iosb;
    HANDLE h = NULL;
    NTSTATUS st;
    FILE_STANDARD_INFORMATION fsi;
    struct firmware *fw = NULL;
    u8 *buf = NULL;
    ULONG total, off;

    RtlInitUnicodeString(&us, nt_path);
    InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE | OBJ_KERNEL_HANDLE, NULL, NULL);
    st = ZwCreateFile(&h, GENERIC_READ | SYNCHRONIZE, &oa, &iosb, NULL,
                      FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_OPEN,
                      FILE_SYNCHRONOUS_IO_NONALERT | FILE_NON_DIRECTORY_FILE, NULL, 0);
    if (!NT_SUCCESS(st)) return -ENOENT;

    RtlZeroMemory(&fsi, sizeof(fsi));
    st = ZwQueryInformationFile(h, &iosb, &fsi, sizeof(fsi), FileStandardInformation);
    if (!NT_SUCCESS(st) || fsi.EndOfFile.QuadPart <= 0 || fsi.EndOfFile.QuadPart > (128LL << 20)) {
        ZwClose(h);
        return -EIO;
    }
    total = (ULONG)fsi.EndOfFile.QuadPart;
    buf = (u8 *)ExAllocatePool2(POOL_FLAG_NON_PAGED, total, GCL_GU_TAG);
    fw = (struct firmware *)ExAllocatePool2(POOL_FLAG_NON_PAGED, sizeof(*fw), GCL_GU_TAG);
    if (!buf || !fw) {
        if (buf) ExFreePoolWithTag(buf, GCL_GU_TAG);
        if (fw) ExFreePoolWithTag(fw, GCL_GU_TAG);
        ZwClose(h);
        return -ENOMEM;
    }
    off = 0;
    while (off < total) {
        ULONG chunk = total - off;
        if (chunk > (4U << 20)) chunk = (4U << 20);
        st = ZwReadFile(h, NULL, NULL, NULL, &iosb, buf + off, chunk, NULL, NULL);
        if (!NT_SUCCESS(st) || iosb.Information == 0) {
            ExFreePoolWithTag(buf, GCL_GU_TAG);
            ExFreePoolWithTag(fw, GCL_GU_TAG);
            ZwClose(h);
            return -EIO;
        }
        off += (ULONG)iosb.Information;
    }
    ZwClose(h);
    fw->data = buf;
    fw->size = (size_t)total;
    *out_fw = fw;
    return 0;
}

int gcl_gu_request_firmware(const struct firmware **fw, const char *name, struct device *dev)
{
    const char *base;
    WCHAR wpath[260];
    static const WCHAR *const dirs[] = {
        L"\\??\\E:\\Temp\\gpu-unlock-cache\\assets\\",
        L"\\??\\C:\\Windows\\System32\\drivers\\gpu-unlock\\",
    };
    size_t d, i;
    (void)dev;
    if (!fw || !name) return -EINVAL;
    *fw = NULL;
    base = name;
    for (i = 0; name[i]; i++) {
        if (name[i] == '/' || name[i] == '\\') base = name + i + 1;
    }
    for (d = 0; d < ARRAY_SIZE(dirs); d++) {
        size_t pos = 0;
        const WCHAR *p = dirs[d];
        while (*p && pos < 200) wpath[pos++] = *p++;
        for (i = 0; base[i] && pos < 258; i++) wpath[pos++] = (WCHAR)(unsigned char)base[i];
        wpath[pos] = 0;
        if (gcl_gu_read_nt_file(wpath, fw) == 0)
            return 0;
    }
    return -ENOENT;
}

void gcl_gu_release_firmware(const struct firmware *fw)
{
    if (!fw) return;
    if (fw->data) ExFreePoolWithTag((PVOID)fw->data, GCL_GU_TAG);
    ExFreePoolWithTag((PVOID)fw, GCL_GU_TAG);
}

/* Pre-unlock FLR when a previous driver (e.g. nvlddmkm.sys) left WPR2 active */
static int gcl_gu_pre_flr_if_wpr2_up(struct pci_dev *pdev)
{
    u32 wpr2_hi = readl((volatile u8 __iomem *)pdev->bar0 + GU_WPR2_ADDR_HI_OFFSET);
    u32 chip = readl((volatile u8 __iomem *)pdev->bar0 + GU_PMC_BOOT_0_OFFSET);
    int t;
    if (wpr2_hi == 0xffffffffu || (wpr2_hi >> 4) == 0u)
        return 0;
    dev_info(&pdev->dev, "WPR2 active (hi=0x%08x) before unlock; issuing pre-FLR\n", wpr2_hi);
    if (pci_save_state(pdev) != 0) return -EIO;
    pci_clear_master(pdev);
    if (pcie_flr(pdev) != 0) return -ETIMEDOUT;
    pci_restore_state(pdev);
    for (t = 0; t < 200; t++) {
        u32 c = readl((volatile u8 __iomem *)pdev->bar0 + GU_PMC_BOOT_0_OFFSET);
        if (c == chip) break;
        msleep(5);
    }
    for (t = 0; t < 400; t++) {
        u32 boot = readl((volatile u8 __iomem *)pdev->bar0 + GU_GFW_BOOT_OFFSET);
        if ((boot & 0xffu) == 0xffu) break;
        msleep(5);
    }
    wpr2_hi = readl((volatile u8 __iomem *)pdev->bar0 + GU_WPR2_ADDR_HI_OFFSET);
    dev_info(&pdev->dev, "post pre-FLR WPR2_HI=0x%08x\n", wpr2_hi);
    return 0;
}

/* Read-only Quadro, floorsweep/RECONFIG_PLM, and Blackwell telemetry logger */
static void gcl_gu_log_gates_telemetry(struct pci_dev *pdev, u32 bdf, u32 chip, const char *phase)
{
    struct gcl_rs_ugate_quadro_plan qplan;
    struct gcl_rs_ugate_tpc_regs tregs;
    struct gcl_rs_ugate_blackwell_telemetry bw;
    struct gcl_rs_ugate_bme_plan bme;
    u16 cmd = 0xffffu;

    RtlZeroMemory(&qplan, sizeof(qplan));
    RtlZeroMemory(&tregs, sizeof(tregs));
    RtlZeroMemory(&bw, sizeof(bw));
    RtlZeroMemory(&bme, sizeof(bme));

    /* Note: KMDF BUS_INTERFACE_STANDARD accesses only this GPU PDO's PCI config space
     * (upstream root-port BridgeMaster BME is handled by Linux KMD via pdev->bus->self
     * or pre-boot firmware on Windows). Still validate/log endpoint PCI_COMMAND BME. */
    if (pci_read_config_word(pdev, PCI_COMMAND, &cmd) == 0 &&
        gcl_rs_ugate_bme_plan(cmd, &bme) == GCL_RS_UGATE_OK) {
        dev_info(&pdev->dev, "bdf=0x%x [%s] pci_cmd=0x%04x endpoint_bme_need_enable=%u\n",
                 bdf, phase, cmd, bme.need_enable);
    }

    if (gcl_rs_ugate_quadro_regs(chip, &qplan) == GCL_RS_UGATE_OK &&
        qplan.supported &&
        (u64)qplan.quadro_reg + 4ULL <= pdev->bar0_len &&
        (u64)qplan.readout_reg + 4ULL <= pdev->bar0_len) {
        u32 qval = readl((volatile u8 __iomem *)pdev->bar0 + qplan.quadro_reg);
        u32 rval = readl((volatile u8 __iomem *)pdev->bar0 + qplan.readout_reg);
        u32 qok = gcl_rs_ugate_quadro_verify(qval, rval);
        dev_info(&pdev->dev, "bdf=0x%x [%s] quadro reg=0x%x val=0x%08x readout=0x%08x ok=%u\n",
                 bdf, phase, qplan.quadro_reg, qval, rval, qok);
    }

    if (gcl_rs_ugate_tpc_regs(chip, &tregs) == GCL_RS_UGATE_OK &&
        tregs.supported &&
        (u64)tregs.plm_reg + 4ULL <= pdev->bar0_len) {
        u32 plm = readl((volatile u8 __iomem *)pdev->bar0 + tregs.plm_reg);
        u32 open = gcl_rs_ugate_tpc_plm_is_open(plm);
        dev_info(&pdev->dev, "bdf=0x%x [%s] floorsweep plm_reg=0x%x val=0x%08x open=%u\n",
                 bdf, phase, tregs.plm_reg, plm, open);
    }

    if ((((chip >> 24) & 0xffu) == 0x1bu || ((chip >> 24) & 0xffu) == 0x21u) &&
        pdev->bar0_len >= (GCL_RS_UGATE_BW_FEAT_READOUT_1_REG + 4ULL)) {
        u32 bw_plm = readl((volatile u8 __iomem *)pdev->bar0 + GCL_RS_UGATE_BW_FEAT_OVR_PLM_REG);
        u32 bw_r1  = readl((volatile u8 __iomem *)pdev->bar0 + GCL_RS_UGATE_BW_FEAT_READOUT_1_REG);
        u32 bw_fm  = readl((volatile u8 __iomem *)pdev->bar0 + GCL_RS_UGATE_BW_FUSE_SS_FMLA32_REG);
        u32 bw_dis = readl((volatile u8 __iomem *)pdev->bar0 + GCL_RS_UGATE_BW_FUSE_FEAT_OVR_DIS_REG);
        if (gcl_rs_ugate_blackwell_decode(chip, bw_plm, bw_r1, bw_fm, bw_dis, &bw) == GCL_RS_UGATE_OK &&
            bw.is_blackwell) {
            dev_info(&pdev->dev,
                     "bdf=0x%x [%s] blackwell chip=0x%x arch=0x%x clamped=%u pl3_only=%u ovr_open=%u can_unlock_from_host=%u (read-only)\n",
                     bdf, phase, bw.chip, bw.arch, bw.is_clamped, bw.is_pl3_only,
                     bw.override_path_open, bw.can_unlock_from_host);
        }
    }
}

/* Public entry point called from Gcl6EvtPrepareHardware (before GclHwInit) */
VOID Gcl6TryGpuUnlock(GCL_HW_CTX *hw)
{
    struct pci_dev pdev;
    struct gu_device gu_dev;
    struct gpu_unlock_610_shared shared;
    const struct gu_card *card;
    u32 ss0, ss1, chip;
    u16 vid = 0, did = 0;
    int ret;

    gcl_gu_log_printf("[INFO] ", "Gcl6TryGpuUnlock ENTER hw=%p bar0=%p len=0x%llx hasBus=%d bdf=0x%x\n",
                      hw, hw ? (void*)hw->Bar0 : NULL, hw ? (unsigned long long)hw->Bar0Len : 0ULL,
                      hw ? (int)hw->HasBusIf : -1, hw ? (unsigned)hw->PciBdf : 0u);
    if (!hw || !hw->Bar0 || hw->Bar0Len < (GU_SEC2_FALCON2_BASE + GU_FALCON2_WINDOW_SIZE) || !hw->HasBusIf)
        return;

    RtlZeroMemory(&pdev, sizeof(pdev));
    pdev.bar0 = (void __iomem *)hw->Bar0;
    pdev.bar0_len = hw->Bar0Len;
    pdev.bus_if = &hw->BusIf;
    pdev.current_state = PCI_D0;
    pdev.dev.hw_ctx = hw;
    pdev.dev.dma_mask_storage = DMA_BIT_MASK(40);
    pdev.dev.dma_mask = &pdev.dev.dma_mask_storage;
    pdev.dev.coherent_dma_mask = DMA_BIT_MASK(40);

    if (pci_read_config_word(&pdev, PCI_VENDOR_ID, &vid) != 0 ||
        pci_read_config_word(&pdev, PCI_DEVICE_ID, &did) != 0 ||
        vid != 0x10deu)
        return;

    pdev.vendor = vid;
    pdev.device = did;
    gcl_gu_scan_caps(&pdev);

    chip = readl((volatile u8 __iomem *)pdev.bar0 + GU_PMC_BOOT_0_OFFSET);
    card = gu_card_find(did);
    if (!card || !card->family) {
        gcl_gu_log_gates_telemetry(&pdev, hw->PciBdf, chip, "unsupported-ro");
        return;
    }

    ss0  = readl((volatile u8 __iomem *)pdev.bar0 + card->family->feat_ss0);
    ss1  = readl((volatile u8 __iomem *)pdev.bar0 + card->family->feat_ss1);
    if (ss0 == GU_SS0_UNLOCK && ss1 == GU_SS1_UNLOCK) {
        dev_info(&pdev.dev, "bdf=0x%x did=0x%04x already unlocked (ss0=0x%08x ss1=0x%x)\n",
                 hw->PciBdf, did, ss0, ss1);
        gcl_gu_log_gates_telemetry(&pdev, hw->PciBdf, chip, "already-unlocked");
        return;
    }

    dev_info(&pdev.dev, "bdf=0x%x did=0x%04x chip=0x%08x starting native gpu-unlock (ss0=0x%08x ss1=0x%x)\n",
             hw->PciBdf, did, chip, ss0, ss1);

    (void)gcl_gu_pre_flr_if_wpr2_up(&pdev);

    gu_dev.pdev = &pdev;
    gu_dev.recipe = card;
    RtlZeroMemory(&shared, sizeof(shared));

    ret = gpu_unlock_610_load_shared(&gu_dev, &shared);
    if (ret == 0) {
        ret = gpu_unlock_610_unlock(&gu_dev, &shared, false);
    }
    gpu_unlock_610_release_shared(&shared);

    /* Ensure MEM + BME are enabled for GclHwInit */
    (void)pci_enable_device_mem(&pdev);
    pci_set_master(&pdev);

    ss0 = readl((volatile u8 __iomem *)pdev.bar0 + card->family->feat_ss0);
    ss1 = readl((volatile u8 __iomem *)pdev.bar0 + card->family->feat_ss1);
    dev_info(&pdev.dev, "bdf=0x%x unlock done ret=%d ss0=0x%08x ss1=0x%x\n",
             hw->PciBdf, ret, ss0, ss1);
    gcl_gu_log_gates_telemetry(&pdev, hw->PciBdf, chip, "post-unlock");
}
