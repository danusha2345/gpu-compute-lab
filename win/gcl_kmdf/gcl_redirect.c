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

static LONG CALLBACK gcl_veh(PEXCEPTION_POINTERS ep) {
    if (!ep || !ep->ExceptionRecord) return EXCEPTION_CONTINUE_SEARCH;
    DWORD code = ep->ExceptionRecord->ExceptionCode;
    if (code == EXCEPTION_ACCESS_VIOLATION || code == EXCEPTION_ILLEGAL_INSTRUCTION) {
        uintptr_t rip = (uintptr_t)ep->ExceptionRecord->ExceptionAddress;
        HMODULE mod = NULL;
        char modname[MAX_PATH] = "?";
        if (GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                               (LPCSTR)rip, &mod) && mod) {
            GetModuleFileNameA(mod, modname, sizeof(modname));
        }
        fprintf(stderr, "[veh] code=0x%08lx rip=0x%llx (%s + 0x%llx) av_rw=%llu av_addr=0x%llx\n",
                (unsigned long)code, (unsigned long long)rip, modname,
                (unsigned long long)(mod ? (rip - (uintptr_t)mod) : 0),
                (unsigned long long)(ep->ExceptionRecord->NumberParameters > 0 ? ep->ExceptionRecord->ExceptionInformation[0] : 0),
                (unsigned long long)(ep->ExceptionRecord->NumberParameters > 1 ? ep->ExceptionRecord->ExceptionInformation[1] : 0));
        if (ep->ContextRecord) {
            PCONTEXT c = ep->ContextRecord;
            fprintf(stderr, "[veh] rax=%llx rbx=%llx rcx=%llx rdx=%llx rsi=%llx rdi=%llx r8=%llx r9=%llx\n",
                    (unsigned long long)c->Rax, (unsigned long long)c->Rbx,
                    (unsigned long long)c->Rcx, (unsigned long long)c->Rdx,
                    (unsigned long long)c->Rsi, (unsigned long long)c->Rdi,
                    (unsigned long long)c->R8,  (unsigned long long)c->R9);
        }
        fflush(stderr);
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID reserved) {
    (void)hinst; (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        if (getenv("GCL6_NVCUDA_LOG")) {
            AddVectoredExceptionHandler(1, gcl_veh);
        }
        HMODULE kb = GetModuleHandleA("kernelbase.dll");
        if (!kb) kb = GetModuleHandleA("kernel32.dll");
        g_p_llew = (void *)GetProcAddress(kb, "LoadLibraryExW");
        if (g_p_llew) patch_12(g_p_llew, hook_LLEW, g_orig_llew);
    }
    return TRUE;
}
