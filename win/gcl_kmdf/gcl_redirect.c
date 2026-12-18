#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static HMODULE g_gcl_nvcuda = NULL;
static const wchar_t *GCL_NVCUDA_PATH = L"E:\\gpu-compute-lab\\win\\gcl_kmdf\\nvcuda.dll";
static __declspec(thread) int g_in_hook = 0;

static int is_nvcuda_w(const wchar_t *s) {
    if (!s) return 0;
    const wchar_t *base = wcsrchr(s, L'\\');
    if (!base) base = wcsrchr(s, L'/');
    base = base ? base + 1 : s;
    return _wcsicmp(base, L"nvcuda.dll") == 0 || _wcsicmp(base, L"nvcuda") == 0;
}

typedef HMODULE (WINAPI *fn_LLEW)(LPCWSTR, HANDLE, DWORD);
static uint8_t g_orig_llew[12];
static void *g_p_llew = NULL;

static void patch_12(void *target, void *detour, uint8_t *saved) {
    DWORD old = 0;
    VirtualProtect(target, 16, PAGE_EXECUTE_READWRITE, &old);
    if (saved) memcpy(saved, target, 12);
    uint8_t stub[12] = { 0x48, 0xB8, 0,0,0,0,0,0,0,0, 0xFF, 0xE0 };
    uint64_t a = (uint64_t)(uintptr_t)detour;
    memcpy(stub + 2, &a, 8);
    memcpy(target, stub, 12);
    FlushInstructionCache(GetCurrentProcess(), target, 12);
    VirtualProtect(target, 16, old, &old);
}

static void restore_12(void *target, const uint8_t *saved) {
    DWORD old = 0;
    VirtualProtect(target, 16, PAGE_EXECUTE_READWRITE, &old);
    memcpy(target, saved, 12);
    FlushInstructionCache(GetCurrentProcess(), target, 12);
    VirtualProtect(target, 16, old, &old);
}

static HMODULE WINAPI hook_LLEW(LPCWSTR name, HANDLE h, DWORD f) {
    if (!g_in_hook && is_nvcuda_w(name)) {
        if (!g_gcl_nvcuda) {
            g_in_hook = 1;
            restore_12(g_p_llew, g_orig_llew);
            g_gcl_nvcuda = ((fn_LLEW)g_p_llew)(GCL_NVCUDA_PATH, NULL, 0);
            patch_12(g_p_llew, hook_LLEW, NULL);
            g_in_hook = 0;
        }
        if (getenv("GCL6_NVCUDA_LOG")) {
            fprintf(stderr, "[redir] nvcuda.dll -> GCL6 (%p)\n", g_gcl_nvcuda);
            fflush(stderr);
        }
        return g_gcl_nvcuda;
    }
    g_in_hook = 1;
    restore_12(g_p_llew, g_orig_llew);
    HMODULE r = ((fn_LLEW)g_p_llew)(name, h, f);
    patch_12(g_p_llew, hook_LLEW, NULL);
    g_in_hook = 0;
    return r;
}

BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID reserved) {
    (void)hinst; (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        HMODULE kb = GetModuleHandleA("kernelbase.dll");
        if (!kb) kb = GetModuleHandleA("kernel32.dll");
        g_p_llew = (void *)GetProcAddress(kb, "LoadLibraryExW");
        if (g_p_llew) patch_12(g_p_llew, hook_LLEW, g_orig_llew);
    }
    return TRUE;
}
