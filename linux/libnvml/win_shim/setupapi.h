#ifndef GCL_LINUX_SETUPAPI_SHIM_H
#define GCL_LINUX_SETUPAPI_SHIM_H
#include "gcl_win_compat.h"
typedef void *HDEVINFO;
typedef struct { DWORD cbSize; BYTE _pad[32]; } SP_DEVINFO_DATA;
#define DIGCF_ALLCLASSES 0x00000004
#define DIGCF_PRESENT    0x00000002
#define SPDRP_BUSNUMBER  0x00000015
#define SPDRP_ADDRESS    0x0000001C
#define REG_DWORD        4
static inline HDEVINFO SetupDiGetClassDevsW(const void *g, const wchar_t *e, void *h, DWORD fl) {
    (void)g; (void)e; (void)h; (void)fl;
    return INVALID_HANDLE_VALUE;
}
static inline BOOL SetupDiEnumDeviceInfo(HDEVINFO d, DWORD i, SP_DEVINFO_DATA *info) {
    (void)d; (void)i; (void)info; return FALSE;
}
static inline BOOL SetupDiGetDeviceRegistryPropertyW(HDEVINFO d, SP_DEVINFO_DATA *i, DWORD p, DWORD *t, BYTE *b, DWORD sz, DWORD *req) {
    (void)d; (void)i; (void)p; (void)t; (void)b; (void)sz; (void)req; return FALSE;
}
static inline BOOL SetupDiGetDeviceInstanceIdW(HDEVINFO d, SP_DEVINFO_DATA *i, wchar_t *b, DWORD sz, DWORD *req) {
    (void)d; (void)i; (void)b; (void)sz; (void)req; return FALSE;
}
static inline BOOL SetupDiDestroyDeviceInfoList(HDEVINFO d) { (void)d; return TRUE; }
#endif
