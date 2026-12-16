// SPDX-License-Identifier: GPL-2.0-only
// Build only against Nouveau v6.14 headers. Independent userspace oracle
// for the two x86-64 lab payloads. No driver, PCI, sysfs or GPU access.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;
#include <nvrm/nvtypes.h>
#include <nvrm/535.113.01/nvidia/inc/kernel/gpu/gsp/gsp_static_config.h>

_Static_assert(sizeof(GspSystemInfo) == 664, "unexpected system layout");
_Static_assert(sizeof(GspStaticConfigInfo) == 2168, "unexpected static layout");
_Static_assert(_Alignof(GspStaticConfigInfo) == 8, "unexpected alignment");

int main(void)
{
    GspSystemInfo sys;
    GspStaticConfigInfo config;
    NV2080_CTRL_CMD_FB_GET_FB_REGION_FB_REGION_INFO *r = config.fbRegionInfoParams.fbRegion;
    const u64 top = 0x5f5800000ULL;

    memset(&sys, 0, sizeof(sys));
    sys.gpuPhysAddr = 0xf0000000;
    sys.gpuPhysFbAddr = 0x1000000000ULL;
    sys.gpuPhysInstAddr = 0x2000000000ULL;
    sys.nvDomainBusDeviceFunc = 0x28;
    sys.maxUserVa = 0x7ffffffff000ULL;
    sys.pciConfigMirrorBase = 0x88000;
    sys.pciConfigMirrorSize = 0x1000;

    memset(&config, 0, sizeof(config));
    config.gpcInfo.gpcMask = 5;
    config.tpcInfo[0].tpcMask = 3;
    config.tpcInfo[2].gpcId = 2;
    config.tpcInfo[2].tpcMask = 7;
    config.fb_length = 24ULL << 30;
    config.fbRegionInfoParams.numFBRegions = 3;
    r[0].limit = (1ULL << 20) - 1;
    r[0].bProtected = 1;
    r[1].base = r[0].limit + 1;
    r[1].limit = top - 1;
    r[2].base = top;
    r[2].limit = config.fb_length - 1;
    r[2].bProtected = 1;
    config.bar1PdeBase = 0x100001000ULL;
    config.bar2PdeBase = 0x200002000ULL;
    config.hInternalClient = 1;
    config.hInternalDevice = 2;
    config.hInternalSubdevice = 3;
    return fwrite(&sys, sizeof(sys), 1, stdout) != 1 ||
           fwrite(&config, sizeof(config), 1, stdout) != 1 || fflush(stdout) != 0;
}
