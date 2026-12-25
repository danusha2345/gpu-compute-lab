#define _GNU_SOURCE
#include <dlfcn.h>
#include <wchar.h>
#include <string.h>
#include <stdio.h>
#include <unistd.h>
#include <pthread.h>
#include "gcl_win_compat.h"

typedef const wchar_t *LPCWSTR;
typedef wchar_t *LPWSTR;

#ifndef CALLBACK
#define CALLBACK
#endif
#ifndef GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
#define GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS 0x00000004
#define GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT 0x00000002
#endif
#ifndef LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR
#define LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR 0x00000100
#define LOAD_LIBRARY_SEARCH_SYSTEM32     0x00000800
#endif
#ifndef PROCESS_QUERY_LIMITED_INFORMATION
#define PROCESS_QUERY_LIMITED_INFORMATION 0x1000
#endif

typedef struct { pthread_mutex_t mtx; int done; } INIT_ONCE, *PINIT_ONCE;
#define INIT_ONCE_STATIC_INIT { PTHREAD_MUTEX_INITIALIZER, 0 }
typedef BOOL (*PINIT_ONCE_FN)(PINIT_ONCE, PVOID, PVOID *);

static inline BOOL InitOnceExecuteOnce(PINIT_ONCE once, PINIT_ONCE_FN fn, PVOID param, PVOID *ctx) {
    if (__atomic_load_n(&once->done, __ATOMIC_ACQUIRE))
        return TRUE;
    pthread_mutex_lock(&once->mtx);
    BOOL ok = TRUE;
    if (!once->done) {
        ok = fn(once, param, ctx);
        if (ok)
            __atomic_store_n(&once->done, 1, __ATOMIC_RELEASE);
    }
    pthread_mutex_unlock(&once->mtx);
    return ok;
}

static char g_nvml_self_path[4096];

static inline BOOL GetModuleHandleExW(DWORD flags, LPCWSTR name, HMODULE *out) {
    (void)flags;
    if (!out) return FALSE;
    Dl_info info;
    if (dladdr((const void *)name, &info) && info.dli_fname) {
        snprintf(g_nvml_self_path, sizeof(g_nvml_self_path), "%s", info.dli_fname);
        *out = (HMODULE)g_nvml_self_path;
        return TRUE;
    }
    *out = NULL;
    return FALSE;
}

static inline DWORD GetModuleFileNameW(HMODULE mod, wchar_t *buf, DWORD cap) {
    const char *p = (mod == (HMODULE)g_nvml_self_path) ? g_nvml_self_path : "libnvidia-ml.so.1";
    DWORD n = 0;
    while (p[n] && n + 1 < cap) {
        buf[n] = (p[n] == '/') ? L'\\' : (wchar_t)(unsigned char)p[n];
        n++;
    }
    buf[n] = 0;
    return n;
}

static inline int wcscpy_s(wchar_t *dst, size_t cap, const wchar_t *src) {
    size_t len = wcslen(src);
    if (len + 1 > cap) return 1;
    memcpy(dst, src, (len + 1) * sizeof(wchar_t));
    return 0;
}

static void gcl_nvml_wpath_to_so(const wchar_t *wpath, char *out, size_t cap) {
    size_t i = 0;
    while (wpath[i] && i + 1 < cap) {
        out[i] = (wpath[i] == L'\\') ? '/' : (char)(wpath[i] & 0xFF);
        i++;
    }
    out[i] = '\0';
    char *tail = strstr(out, "nvcuda.dll");
    if (tail && (size_t)(tail - out) + strlen("libcuda.so.1") + 1 <= cap) {
        strcpy(tail, "libcuda.so.1");
    }
}

static inline HMODULE GetModuleHandleW(const wchar_t *wpath) {
    if (!wpath) return NULL;
    char path[4096];
    gcl_nvml_wpath_to_so(wpath, path, sizeof(path));
    return (HMODULE)dlopen(path, RTLD_NOLOAD | RTLD_NOW | RTLD_GLOBAL);
}

static inline HMODULE LoadLibraryExW(const wchar_t *wpath, HANDLE hFile, DWORD flags) {
    (void)hFile; (void)flags;
    if (!wpath) return NULL;
    char path[4096];
    gcl_nvml_wpath_to_so(wpath, path, sizeof(path));
    void *h = dlopen(path, RTLD_NOW | RTLD_GLOBAL);
    if (!h) h = dlopen("libcuda.so.1", RTLD_NOW | RTLD_GLOBAL);
    return (HMODULE)h;
}

static inline HANDLE OpenProcess(DWORD access, BOOL inherit, DWORD pid) {
    (void)access; (void)inherit;
    return (HANDLE)(uintptr_t)(pid ? (0x40000000U | pid) : 0);
}

static inline BOOL QueryFullProcessImageNameA(HANDLE hp, DWORD flags, char *buf, DWORD *sz) {
    (void)flags;
    if (!hp || !buf || !sz || *sz == 0) return FALSE;
    char link[64];
    snprintf(link, sizeof(link), "/proc/%u/exe", (unsigned)((uintptr_t)hp & 0x3FFFFFFFU));
    ssize_t n = readlink(link, buf, *sz - 1);
    if (n <= 0) return FALSE;
    buf[n] = '\0';
    *sz = (DWORD)n;
    return TRUE;
}

static inline BOOL gcl_nvml_close_handle(HANDLE h) {
    if (((uintptr_t)h & 0x40000000U) != 0) return TRUE;
    return CloseHandle(h);
}
#define CloseHandle gcl_nvml_close_handle
void rust_eh_personality(void) {}
static int nvml_log_on(void);

#define gcl_nvml_rs_parse_pci_instance_subsys gcl_nvml_rs_parse_pci_instance_subsys_disabled
static inline uint32_t gcl_nvml_rs_parse_pci_instance_subsys_disabled(const wchar_t *s, size_t n, uint32_t did) {
    (void)s; (void)n; (void)did; return 0;
}

#include "../../win/gcl_kmdf/gcl_nvml.c"
