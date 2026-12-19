#include <windows.h>
#include <intrin.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static HMODULE g_gcl_nvcuda = NULL;
static HMODULE g_gcl_nvenc  = NULL;
static HMODULE g_gcl_nvcuvid = NULL;
static HMODULE g_gcl_nvml   = NULL;
static const wchar_t *GCL_NVCUDA_PATH  = L"E:\\gpu-compute-lab\\win\\gcl_kmdf\\nvcuda.dll";
static const wchar_t *GCL_NVENC_PATH   = L"E:\\gpu-compute-lab\\win\\gcl_kmdf\\nvEncodeAPI64.dll";
static const wchar_t *GCL_NVCUVID_PATH = L"E:\\gpu-compute-lab\\win\\gcl_kmdf\\nvcuvid.dll";
static const wchar_t *GCL_NVML_PATH    = L"E:\\gpu-compute-lab\\win\\gcl_kmdf\\nvml.dll";
static __declspec(thread) int g_in_hook = 0;

static int match_dll_w(const wchar_t *s, const wchar_t *a, const wchar_t *b) {
    if (!s) return 0;
    const wchar_t *base = wcsrchr(s, L'\\');
    if (!base) base = wcsrchr(s, L'/');
    base = base ? base + 1 : s;
    return _wcsicmp(base, a) == 0 || _wcsicmp(base, b) == 0;
}

typedef HMODULE (WINAPI *fn_LLEW)(LPCWSTR, HANDLE, DWORD);
typedef HMODULE (WINAPI *fn_LLEA)(LPCSTR, HANDLE, DWORD);
typedef FARPROC (WINAPI *fn_GPA)(HMODULE, LPCSTR);
static uint8_t g_orig_llew[12];
static uint8_t g_orig_llea[12];
static uint8_t g_orig_gpa[12];
static void *g_p_llew = NULL;
static void *g_p_llea = NULL;
static void *g_p_gpa = NULL;
static __declspec(thread) int g_in_gpa = 0;

static int match_dll_a(const char *s, const char *a, const char *b) {
    if (!s) return 0;
    const char *base = strrchr(s, '\\');
    if (!base) base = strrchr(s, '/');
    base = base ? base + 1 : s;
    return _stricmp(base, a) == 0 || _stricmp(base, b) == 0;
}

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

static HMODULE WINAPI hook_LLEW(LPCWSTR name, HANDLE h, DWORD f);
static HMODULE load_redir(HMODULE *slot, const wchar_t *path) {
    if (!*slot) {
        g_in_hook = 1;
        restore_12(g_p_llew, g_orig_llew);
        *slot = ((fn_LLEW)g_p_llew)(path, NULL, 0);
        patch_12(g_p_llew, hook_LLEW, NULL);
        g_in_hook = 0;
    }
    return *slot;
}

static HMODULE WINAPI hook_LLEW(LPCWSTR name, HANDLE h, DWORD f) {
    if (!g_in_hook) {
        if (match_dll_w(name, L"nvcuda.dll", L"nvcuda"))
            return load_redir(&g_gcl_nvcuda, GCL_NVCUDA_PATH);
        if (match_dll_w(name, L"nvEncodeAPI64.dll", L"nvEncodeAPI64"))
            return load_redir(&g_gcl_nvenc, GCL_NVENC_PATH);
        if (match_dll_w(name, L"nvcuvid.dll", L"nvcuvid"))
            return load_redir(&g_gcl_nvcuvid, GCL_NVCUVID_PATH);
        if (match_dll_w(name, L"nvml.dll", L"nvml"))
            return load_redir(&g_gcl_nvml, GCL_NVML_PATH);
    }
    g_in_hook = 1;
    restore_12(g_p_llew, g_orig_llew);
    HMODULE r = ((fn_LLEW)g_p_llew)(name, h, f);
    patch_12(g_p_llew, hook_LLEW, NULL);
    g_in_hook = 0;
    return r;
}

static HMODULE WINAPI hook_LLEA(LPCSTR name, HANDLE h, DWORD f) {
    if (!g_in_hook) {
        if (match_dll_a(name, "nvcuda.dll", "nvcuda"))
            return load_redir(&g_gcl_nvcuda, GCL_NVCUDA_PATH);
        if (match_dll_a(name, "nvEncodeAPI64.dll", "nvEncodeAPI64"))
            return load_redir(&g_gcl_nvenc, GCL_NVENC_PATH);
        if (match_dll_a(name, "nvcuvid.dll", "nvcuvid"))
            return load_redir(&g_gcl_nvcuvid, GCL_NVCUVID_PATH);
        if (match_dll_a(name, "nvml.dll", "nvml"))
            return load_redir(&g_gcl_nvml, GCL_NVML_PATH);
    }
    g_in_hook = 1;
    restore_12(g_p_llea, g_orig_llea);
    HMODULE r = ((fn_LLEA)g_p_llea)(name, h, f);
    patch_12(g_p_llea, hook_LLEA, NULL);
    g_in_hook = 0;
    return r;
}

typedef BOOL (WINAPI *fn_CPW)(LPCWSTR, LPWSTR, LPSECURITY_ATTRIBUTES, LPSECURITY_ATTRIBUTES, BOOL, DWORD, LPVOID, LPCWSTR, LPSTARTUPINFOW, LPPROCESS_INFORMATION);
static uint8_t g_orig_cpw[12];
static void *g_p_cpw = NULL;
static void inject_redir(HANDLE hProc) {
    const char *dll = "E:\\gpu-compute-lab\\win\\gcl_kmdf\\gcl_redirect.dll";
    size_t dlen = strlen(dll) + 1;
    void *rem = VirtualAllocEx(hProc, NULL, dlen, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (rem && WriteProcessMemory(hProc, rem, dll, dlen, NULL)) {
        LPTHREAD_START_ROUTINE ll = (LPTHREAD_START_ROUTINE)GetProcAddress(GetModuleHandleA("kernel32.dll"), "LoadLibraryA");
        HANDLE th = CreateRemoteThread(hProc, NULL, 0, ll, rem, 0, NULL);
        if (th) { WaitForSingleObject(th, 5000); CloseHandle(th); }
    }
}
static BOOL WINAPI hook_CPW(LPCWSTR app, LPWSTR cmd, LPSECURITY_ATTRIBUTES pa, LPSECURITY_ATTRIBUTES ta,
                            BOOL inh, DWORD flags, LPVOID env, LPCWSTR cwd, LPSTARTUPINFOW si, LPPROCESS_INFORMATION pi) {
    int orig_susp = (flags & CREATE_SUSPENDED) != 0;
    restore_12(g_p_cpw, g_orig_cpw);
    BOOL ok = ((fn_CPW)g_p_cpw)(app, cmd, pa, ta, inh, flags | CREATE_SUSPENDED, env, cwd, si, pi);
    patch_12(g_p_cpw, hook_CPW, NULL);
    if (ok && pi && pi->hProcess) {
        inject_redir(pi->hProcess);
        if (!orig_susp && pi->hThread) ResumeThread(pi->hThread);
    }
    return ok;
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
        fprintf(stderr, "[veh] code=0x%08lx rip=0x%llx (%s + 0x%llx)\n",
                (unsigned long)code, (unsigned long long)rip, modname,
                (unsigned long long)(mod ? (rip - (uintptr_t)mod) : 0));
        fflush(stderr);
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

static FARPROC WINAPI hook_GPA(HMODULE hm, LPCSTR name) {
    g_in_gpa = 1;
    restore_12(g_p_gpa, g_orig_gpa);
    FARPROC r = ((fn_GPA)g_p_gpa)(hm, name);
    patch_12(g_p_gpa, hook_GPA, NULL);
    g_in_gpa = 0;
    if (hm && hm == g_gcl_nvcuda && ((uintptr_t)name > 0x10000ULL)) {
        fprintf(stderr, "[redir] GPA nvcuda!%s -> %p\n", name, r);
        fflush(stderr);
    }
    return r;
}

BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID reserved) {
    (void)hinst; (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        int log = getenv("GCL6_NVCUDA_LOG") ? 1 : 0;
        if (log) AddVectoredExceptionHandler(1, gcl_veh);
        HMODULE kb = GetModuleHandleA("kernelbase.dll");
        if (!kb) kb = GetModuleHandleA("kernel32.dll");
        g_p_llew = (void *)GetProcAddress(kb, "LoadLibraryExW");
        g_p_llea = (void *)GetProcAddress(kb, "LoadLibraryExA");
        g_p_cpw  = (void *)GetProcAddress(kb, "CreateProcessW");
        if (log) g_p_gpa = (void *)GetProcAddress(kb, "GetProcAddress");
        if (g_p_llew) patch_12(g_p_llew, hook_LLEW, g_orig_llew);
        if (g_p_llea) patch_12(g_p_llea, hook_LLEA, g_orig_llea);
        if (g_p_cpw)  patch_12(g_p_cpw,  hook_CPW,  g_orig_cpw);
        if (log && g_p_gpa) patch_12(g_p_gpa, hook_GPA, g_orig_gpa);
    }
    return TRUE;
}
