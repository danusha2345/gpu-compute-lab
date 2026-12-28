#include <windows.h>
#include <tlhelp32.h>
#include <intrin.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

enum {
    GCL_REDIR_NONE    = 0,
    GCL_REDIR_NVCUDA  = 1,
    GCL_REDIR_NVENC   = 2,
    GCL_REDIR_NVCUVID = 3,
    GCL_REDIR_NVML    = 4,
    GCL_REDIR_CUDART  = 5,
    GCL_REDIR_NVAPI64 = 6,
    GCL_REDIR_GL_ICD  = 7,
    GCL_REDIR_VK_ICD  = 8,
};

enum {
    GCL_REDIR_FLAG_GL_ICD = 1u << 0,
    GCL_REDIR_FLAG_VK_ICD = 1u << 1,
};

extern uint32_t gcl_redirect_classify_dll_a(const char *path);
extern uint32_t gcl_redirect_classify_dll_w(const uint16_t *path);
extern uint32_t gcl_redirect_classify_dll_flags_a(const char *path, uint32_t flags);
extern uint32_t gcl_redirect_classify_dll_flags_w(const uint16_t *path, uint32_t flags);
extern int32_t  gcl_redirect_env_enabled_a(const char *val);
extern size_t   gcl_redirect_build_path_from_module_w(const uint16_t *module_path, uint32_t target, uint16_t *out_buf, size_t out_cap);
extern int32_t  gcl_redirect_iat_name_matches(const char *import_name, const char *target_name);
extern int32_t  gcl_redirect_win64_insn_len(const uint8_t *code, size_t max_len);

static HMODULE g_gcl_nvcuda = NULL;
static HMODULE g_gcl_nvenc  = NULL;
static HMODULE g_gcl_nvcuvid = NULL;
static HMODULE g_gcl_nvml   = NULL;
static HMODULE g_gcl_nvapi  = NULL;
static HMODULE g_gcl_gl_icd = NULL;
static HMODULE g_gcl_vk_icd = NULL;
static wchar_t g_self_path[MAX_PATH] = L"";
static wchar_t g_path_nvcuda[MAX_PATH] = L"";
static wchar_t g_path_nvenc[MAX_PATH] = L"";
static wchar_t g_path_nvcuvid[MAX_PATH] = L"";
static wchar_t g_path_nvml[MAX_PATH] = L"";
static wchar_t g_nvapi_path[MAX_PATH] = L"";
static wchar_t g_path_gl_icd[MAX_PATH] = L"";
static wchar_t g_path_vk_icd[MAX_PATH] = L"";
static CRITICAL_SECTION g_hook_cs;
static int g_cs_ready = 0;
static __declspec(thread) int g_in_hook = 0;

static int env_opt_in_flag(const char *name) {
    char buf[16];
    DWORD n = GetEnvironmentVariableA(name, buf, (DWORD)sizeof(buf));
    if (n == 0 || n >= sizeof(buf)) return 0;
    return gcl_redirect_env_enabled_a(buf);
}

static uint32_t get_opt_in_flags(void) {
    uint32_t flags = 0;
    if (env_opt_in_flag("GCL6_GL_ICD")) flags |= GCL_REDIR_FLAG_GL_ICD;
    if (env_opt_in_flag("GCL6_VK_ICD")) flags |= GCL_REDIR_FLAG_VK_ICD;
    return flags;
}

static void init_self_paths(HINSTANCE hinst) {
    DWORD n = GetModuleFileNameW(hinst, g_self_path, MAX_PATH);
    if (!n || n >= MAX_PATH) return;
    gcl_redirect_build_path_from_module_w((const uint16_t *)g_self_path, GCL_REDIR_NVCUDA,  (uint16_t *)g_path_nvcuda,  MAX_PATH);
    gcl_redirect_build_path_from_module_w((const uint16_t *)g_self_path, GCL_REDIR_NVENC,   (uint16_t *)g_path_nvenc,   MAX_PATH);
    gcl_redirect_build_path_from_module_w((const uint16_t *)g_self_path, GCL_REDIR_NVCUVID, (uint16_t *)g_path_nvcuvid, MAX_PATH);
    gcl_redirect_build_path_from_module_w((const uint16_t *)g_self_path, GCL_REDIR_NVML,    (uint16_t *)g_path_nvml,    MAX_PATH);
    gcl_redirect_build_path_from_module_w((const uint16_t *)g_self_path, GCL_REDIR_NVAPI64, (uint16_t *)g_nvapi_path,   MAX_PATH);
    gcl_redirect_build_path_from_module_w((const uint16_t *)g_self_path, GCL_REDIR_GL_ICD,  (uint16_t *)g_path_gl_icd,  MAX_PATH);
    gcl_redirect_build_path_from_module_w((const uint16_t *)g_self_path, GCL_REDIR_VK_ICD,  (uint16_t *)g_path_vk_icd,  MAX_PATH);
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

static uint8_t *g_tramp_page = NULL;
static size_t   g_tramp_off  = 0;

static void *make_trampoline(void *target, void *detour) {
    const uint8_t *p = (const uint8_t *)target;
    int copy_len = 0;
    while (copy_len < 12) {
        int il = gcl_redirect_win64_insn_len(p + copy_len, (size_t)(32 - copy_len));
        if (il <= 0 || copy_len + il > 32) return NULL;
        copy_len += il;
    }
    if (!g_tramp_page) {
        g_tramp_page = (uint8_t *)VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
        if (!g_tramp_page) return NULL;
    }
    if (g_tramp_off + 64 > 4096) return NULL;
    uint8_t *tramp = g_tramp_page + g_tramp_off;
    g_tramp_off += 64;
    memcpy(tramp, p, (size_t)copy_len);
    /* jmp qword ptr [rip+0] -> target + copy_len (preserves all registers!) */
    uint8_t *j = tramp + copy_len;
    j[0] = 0xFF; j[1] = 0x25; j[2] = 0; j[3] = 0; j[4] = 0; j[5] = 0;
    uint64_t resume = (uint64_t)(uintptr_t)(p + copy_len);
    memcpy(j + 6, &resume, 8);
    FlushInstructionCache(GetCurrentProcess(), tramp, 64);

    /* Patch target entry once with 12-byte mov rax, detour; jmp rax (RAX is caller-saved at entry) */
    DWORD old = 0;
    VirtualProtect(target, (size_t)copy_len, PAGE_EXECUTE_READWRITE, &old);
    uint8_t stub[12] = { 0x48, 0xB8, 0,0,0,0,0,0,0,0, 0xFF, 0xE0 };
    uint64_t a = (uint64_t)(uintptr_t)detour;
    memcpy(stub + 2, &a, 8);
    memcpy(target, stub, 12);
    for (int i = 12; i < copy_len; i++) ((uint8_t *)target)[i] = 0x90;
    FlushInstructionCache(GetCurrentProcess(), target, (size_t)copy_len);
    VirtualProtect(target, (size_t)copy_len, old, &old);
    return (void *)tramp;
}

static fn_LLEW g_tramp_llew = NULL;
static fn_LLEA g_tramp_llea = NULL;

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

static void rebind_iat(HMODULE mod, const char *dll_name, HMODULE repl) {
    if (!mod || !repl || mod == repl) return;
    uint8_t *base = (uint8_t *)mod;
    IMAGE_DOS_HEADER *dos = (IMAGE_DOS_HEADER *)base;
    if (dos->e_magic != IMAGE_DOS_SIGNATURE) return;
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE) return;
    IMAGE_DATA_DIRECTORY *dir = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    if (!dir->VirtualAddress || !dir->Size) return;
    IMAGE_IMPORT_DESCRIPTOR *imp = (IMAGE_IMPORT_DESCRIPTOR *)(base + dir->VirtualAddress);
    for (; imp->Name; imp++) {
        const char *name = (const char *)(base + imp->Name);
        if (!gcl_redirect_iat_name_matches(name, dll_name)) continue;
        IMAGE_THUNK_DATA64 *orig = (IMAGE_THUNK_DATA64 *)(base + (imp->OriginalFirstThunk ? imp->OriginalFirstThunk : imp->FirstThunk));
        IMAGE_THUNK_DATA64 *iat  = (IMAGE_THUNK_DATA64 *)(base + imp->FirstThunk);
        for (; orig->u1.AddressOfData; orig++, iat++) {
            if (IMAGE_SNAP_BY_ORDINAL64(orig->u1.Ordinal)) continue;
            IMAGE_IMPORT_BY_NAME *ibn = (IMAGE_IMPORT_BY_NAME *)(base + orig->u1.AddressOfData);
            FARPROC fn = GetProcAddress(repl, (LPCSTR)ibn->Name);
            if (fn && (void *)(uintptr_t)iat->u1.Function != (void *)fn) {
                DWORD old = 0;
                if (VirtualProtect(&iat->u1.Function, sizeof(iat->u1.Function), PAGE_READWRITE, &old)) {
                    iat->u1.Function = (ULONGLONG)(uintptr_t)fn;
                    VirtualProtect(&iat->u1.Function, sizeof(iat->u1.Function), old, &old);
                }
            }
        }
    }
}

static void rebind_all_modules(const char *dll_name, HMODULE repl) {
    if (!repl) return;
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, GetCurrentProcessId());
    if (snap == INVALID_HANDLE_VALUE) return;
    MODULEENTRY32W me;
    me.dwSize = sizeof(me);
    if (Module32FirstW(snap, &me)) {
        do {
            if (me.hModule && me.hModule != repl) rebind_iat(me.hModule, dll_name, repl);
        } while (Module32NextW(snap, &me));
    }
    CloseHandle(snap);
}

static HMODULE WINAPI hook_LLEW(LPCWSTR name, HANDLE h, DWORD f);
static HMODULE load_redir(HMODULE *slot, const wchar_t *path) {
    HMODULE cur = (HMODULE)InterlockedCompareExchangePointer((PVOID volatile *)slot, NULL, NULL);
    if (!cur && path && path[0]) {
        HMODULE loaded = NULL;
        g_in_hook = 1;
        if (g_tramp_llew) {
            loaded = g_tramp_llew(path, NULL, 0);
            if (loaded) { HMODULE pinned = NULL; GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, (LPCWSTR)loaded, &pinned); }
        } else {
            if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
            restore_12(g_p_llew, g_orig_llew);
            loaded = ((fn_LLEW)g_p_llew)(path, NULL, 0);
            if (loaded) { HMODULE pinned = NULL; GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, (LPCWSTR)loaded, &pinned); }
            patch_12(g_p_llew, hook_LLEW, NULL);
            if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
        }
        g_in_hook = 0;
        if (loaded) {
            if (slot == &g_gcl_nvcuda) rebind_all_modules("nvcuda.dll", loaded);
            else if (slot == &g_gcl_nvml) rebind_all_modules("nvml.dll", loaded);
            else if (slot == &g_gcl_nvapi) rebind_all_modules("nvapi64.dll", loaded);
            else if (slot == &g_gcl_gl_icd) rebind_all_modules("opengl32.dll", loaded);
            else if (slot == &g_gcl_vk_icd) rebind_all_modules("vulkan-1.dll", loaded);
            HMODULE prev = (HMODULE)InterlockedCompareExchangePointer((PVOID volatile *)slot, loaded, NULL);
            cur = prev ? prev : loaded;
        }
    }
    return cur ? cur : (HMODULE)InterlockedCompareExchangePointer((PVOID volatile *)slot, NULL, NULL);
}

static HMODULE WINAPI hook_LLEW(LPCWSTR name, HANDLE h, DWORD f) {
    if (!g_in_hook) {
        uint32_t target = gcl_redirect_classify_dll_flags_w((const uint16_t *)name, get_opt_in_flags());
        if (target == GCL_REDIR_NVCUDA)  return load_redir(&g_gcl_nvcuda,  g_path_nvcuda);
        if (target == GCL_REDIR_NVENC)   return load_redir(&g_gcl_nvenc,   g_path_nvenc);
        if (target == GCL_REDIR_NVCUVID) return load_redir(&g_gcl_nvcuvid, g_path_nvcuvid);
        if (target == GCL_REDIR_NVML)    return load_redir(&g_gcl_nvml,    g_path_nvml);
        if (target == GCL_REDIR_NVAPI64) return load_redir(&g_gcl_nvapi,   g_nvapi_path);
        if (target == GCL_REDIR_GL_ICD)  return load_redir(&g_gcl_gl_icd,  g_path_gl_icd);
        if (target == GCL_REDIR_VK_ICD)  return load_redir(&g_gcl_vk_icd,  g_path_vk_icd);
        /* Pre-load our nvcuda.dll before any dynamic DLL load so its static IAT binds to us instead of System32 */
        if (!g_gcl_nvcuda && g_path_nvcuda[0] && !(f & (LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE)))
            load_redir(&g_gcl_nvcuda, g_path_nvcuda);
    }
    g_in_hook = 1;
    HMODULE r;
    if (g_tramp_llew) { r = g_tramp_llew(name, h, f); } else {
        if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
        restore_12(g_p_llew, g_orig_llew);
        r = ((fn_LLEW)g_p_llew)(name, h, f);
        patch_12(g_p_llew, hook_LLEW, NULL);
        if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
    }
    g_in_hook = 0;
    if (r && !(f & (LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE))) {
        if (g_gcl_nvcuda) rebind_iat(r, "nvcuda.dll",   g_gcl_nvcuda);
        if (g_gcl_nvml)   rebind_iat(r, "nvml.dll",     g_gcl_nvml);
        if (g_gcl_nvapi)  rebind_iat(r, "nvapi64.dll",  g_gcl_nvapi);
        if (g_gcl_gl_icd) rebind_iat(r, "opengl32.dll", g_gcl_gl_icd);
        if (g_gcl_vk_icd) rebind_iat(r, "vulkan-1.dll", g_gcl_vk_icd);
    }
    if (!r && getenv("GCL6_REDIR_LOG")) {
        DWORD e = GetLastError();
        fprintf(stderr, "[redir] LLEW FAIL name='%ls' f=0x%lx gle=%lu\n", name ? name : L"(null)", (unsigned long)f, (unsigned long)e);
        fflush(stderr);
        SetLastError(e);
    }
    return r;
}

static HMODULE WINAPI hook_LLEA(LPCSTR name, HANDLE h, DWORD f) {
    if (!g_in_hook) {
        uint32_t target = gcl_redirect_classify_dll_flags_a(name, get_opt_in_flags());
        if (target == GCL_REDIR_NVCUDA)  return load_redir(&g_gcl_nvcuda,  g_path_nvcuda);
        if (target == GCL_REDIR_NVENC)   return load_redir(&g_gcl_nvenc,   g_path_nvenc);
        if (target == GCL_REDIR_NVCUVID) return load_redir(&g_gcl_nvcuvid, g_path_nvcuvid);
        if (target == GCL_REDIR_NVML)    return load_redir(&g_gcl_nvml,    g_path_nvml);
        if (target == GCL_REDIR_NVAPI64) return load_redir(&g_gcl_nvapi,   g_nvapi_path);
        if (target == GCL_REDIR_GL_ICD)  return load_redir(&g_gcl_gl_icd,  g_path_gl_icd);
        if (target == GCL_REDIR_VK_ICD)  return load_redir(&g_gcl_vk_icd,  g_path_vk_icd);
    }
    g_in_hook = 1;
    HMODULE r;
    if (g_tramp_llea) { r = g_tramp_llea(name, h, f); } else {
        if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
        restore_12(g_p_llea, g_orig_llea);
        r = ((fn_LLEA)g_p_llea)(name, h, f);
        patch_12(g_p_llea, hook_LLEA, NULL);
        if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
    }
    g_in_hook = 0;
    if (r && !(f & (LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE))) {
        if (g_gcl_nvcuda) rebind_iat(r, "nvcuda.dll",   g_gcl_nvcuda);
        if (g_gcl_nvml)   rebind_iat(r, "nvml.dll",     g_gcl_nvml);
        if (g_gcl_nvapi)  rebind_iat(r, "nvapi64.dll",  g_gcl_nvapi);
        if (g_gcl_gl_icd) rebind_iat(r, "opengl32.dll", g_gcl_gl_icd);
        if (g_gcl_vk_icd) rebind_iat(r, "vulkan-1.dll", g_gcl_vk_icd);
    }
    if (!r && getenv("GCL6_REDIR_LOG")) {
        DWORD e = GetLastError();
        fprintf(stderr, "[redir] LLEA FAIL name='%s' f=0x%lx gle=%lu\n", name ? name : "(null)", (unsigned long)f, (unsigned long)e);
        fflush(stderr);
        SetLastError(e);
    }
    return r;
}

typedef BOOL (WINAPI *fn_CPW)(LPCWSTR, LPWSTR, LPSECURITY_ATTRIBUTES, LPSECURITY_ATTRIBUTES, BOOL, DWORD, LPVOID, LPCWSTR, LPSTARTUPINFOW, LPPROCESS_INFORMATION);
typedef BOOL (WINAPI *fn_CPA)(LPCSTR, LPSTR, LPSECURITY_ATTRIBUTES, LPSECURITY_ATTRIBUTES, BOOL, DWORD, LPVOID, LPCSTR, LPSTARTUPINFOA, LPPROCESS_INFORMATION);
static uint8_t g_orig_cpw[12];
static uint8_t g_orig_cpa[12];
static void *g_p_cpw = NULL;
static void *g_p_cpa = NULL;
static void inject_dll_w(HANDLE hProc, HANDLE hThread, const wchar_t *path) {
    if (!path || !path[0]) return;
    int rlog = getenv("GCL6_REDIR_LOG") ? 1 : 0;
    BOOL isWow64 = FALSE;
    if (IsWow64Process(hProc, &isWow64) && isWow64) {
        if (rlog) { fprintf(stderr, "[redir] inject skip WOW64 child\n"); fflush(stderr); }
        return;
    }
    size_t dbytes = (wcslen(path) + 1) * sizeof(wchar_t);
    void *rem = VirtualAllocEx(hProc, NULL, dbytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!rem) {
        if (rlog) {
            DWORD e = GetLastError();
            fprintf(stderr, "[redir] inject VirtualAllocEx fail gle=%lu\n", (unsigned long)e);
            fflush(stderr);
        }
        return;
    }
    if (!WriteProcessMemory(hProc, rem, path, dbytes, NULL)) {
        if (rlog) {
            DWORD e = GetLastError();
            fprintf(stderr, "[redir] inject WriteProcessMemory fail gle=%lu\n", (unsigned long)e);
            fflush(stderr);
        }
        VirtualFreeEx(hProc, rem, 0, MEM_RELEASE);
        return;
    }
    LPTHREAD_START_ROUTINE ll = (LPTHREAD_START_ROUTINE)GetProcAddress(GetModuleHandleA("kernel32.dll"), "LoadLibraryW");
    if (!ll) {
        VirtualFreeEx(hProc, rem, 0, MEM_RELEASE);
        return;
    }
    /* Primary thread was created with CREATE_SUSPENDED: QueueUserAPC runs LoadLibraryW
     * cleanly during LdrInitializeThunk->NtTestAlert after loader init completes. */
    if (hThread && QueueUserAPC((PAPCFUNC)ll, hThread, (ULONG_PTR)rem)) {
        if (rlog) {
            fprintf(stderr, "[redir] inject QueueUserAPC ok '%ls'\n", path);
            fflush(stderr);
        }
        return;
    }
    DWORD apc_gle = GetLastError();
    if (rlog) {
        fprintf(stderr, "[redir] inject QueueUserAPC fail gle=%lu, falling back to CreateRemoteThread\n",
                (unsigned long)apc_gle);
        fflush(stderr);
    }
    HANDLE th = CreateRemoteThread(hProc, NULL, 0, ll, rem, 0, NULL);
    if (th) {
        SetLastError(0);
        DWORD wr = WaitForSingleObject(th, 5000);
        DWORD ec = 0;
        if (wr == WAIT_OBJECT_0) {
            GetExitCodeThread(th, &ec);
            VirtualFreeEx(hProc, rem, 0, MEM_RELEASE);
        } else if (rlog) {
            DWORD we = (wr == WAIT_FAILED) ? GetLastError() : 0;
            fprintf(stderr, "[redir] inject WaitForSingleObject=%lu gle=%lu (skipping VirtualFreeEx)\n",
                    (unsigned long)wr, (unsigned long)we);
            fflush(stderr);
        }
        if (rlog) {
            fprintf(stderr, "[redir] inject '%ls' wr=%lu mod_lo=0x%lx\n",
                    path, (unsigned long)wr, (unsigned long)ec);
            fflush(stderr);
        }
        CloseHandle(th);
    } else {
        if (rlog) {
            DWORD e = GetLastError();
            fprintf(stderr, "[redir] inject CreateRemoteThread fail gle=%lu\n", (unsigned long)e);
            fflush(stderr);
        }
        VirtualFreeEx(hProc, rem, 0, MEM_RELEASE);
    }
}
static void inject_redir(HANDLE hProc, HANDLE hThread) {
    /* Inject gcl_redirect.dll into child process so hooks + IAT rebinding cover static & dynamic imports */
    inject_dll_w(hProc, hThread, g_self_path);
}
static BOOL WINAPI hook_CPW(LPCWSTR app, LPWSTR cmd, LPSECURITY_ATTRIBUTES pa, LPSECURITY_ATTRIBUTES ta,
                            BOOL inh, DWORD flags, LPVOID env, LPCWSTR cwd, LPSTARTUPINFOW si, LPPROCESS_INFORMATION pi) {
    int orig_susp = (flags & CREATE_SUSPENDED) != 0;
    if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
    restore_12(g_p_cpw, g_orig_cpw);
    BOOL ok = ((fn_CPW)g_p_cpw)(app, cmd, pa, ta, inh, flags | CREATE_SUSPENDED, env, cwd, si, pi);
    DWORD gle = ok ? 0 : GetLastError();
    patch_12(g_p_cpw, hook_CPW, NULL);
    if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
    if (getenv("GCL6_REDIR_LOG")) {
        fprintf(stderr, "[redir] CPW ok=%d pid=%lu flags=0x%lx gle=%lu app='%ls' cmd='%ls'\n",
                (int)ok, (unsigned long)((ok && pi) ? pi->dwProcessId : 0),
                (unsigned long)flags, (unsigned long)gle,
                app ? app : L"(null)", cmd ? cmd : L"(null)");
        fflush(stderr);
    }
    if (ok && pi && pi->hProcess) {
        inject_redir(pi->hProcess, pi->hThread);
        if (!orig_susp && pi->hThread) ResumeThread(pi->hThread);
    } else if (!ok) {
        SetLastError(gle);
    }
    return ok;
}
static BOOL WINAPI hook_CPA(LPCSTR app, LPSTR cmd, LPSECURITY_ATTRIBUTES pa, LPSECURITY_ATTRIBUTES ta,
                            BOOL inh, DWORD flags, LPVOID env, LPCSTR cwd, LPSTARTUPINFOA si, LPPROCESS_INFORMATION pi) {
    int orig_susp = (flags & CREATE_SUSPENDED) != 0;
    if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
    restore_12(g_p_cpa, g_orig_cpa);
    BOOL ok = ((fn_CPA)g_p_cpa)(app, cmd, pa, ta, inh, flags | CREATE_SUSPENDED, env, cwd, si, pi);
    DWORD gle = ok ? 0 : GetLastError();
    patch_12(g_p_cpa, hook_CPA, NULL);
    if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
    if (getenv("GCL6_REDIR_LOG")) {
        fprintf(stderr, "[redir] CPA ok=%d pid=%lu flags=0x%lx gle=%lu app='%s' cmd='%s'\n",
                (int)ok, (unsigned long)((ok && pi) ? pi->dwProcessId : 0),
                (unsigned long)flags, (unsigned long)gle,
                app ? app : "(null)", cmd ? cmd : "(null)");
        fflush(stderr);
    }
    if (ok && pi && pi->hProcess) {
        inject_redir(pi->hProcess, pi->hThread);
        if (!orig_susp && pi->hThread) ResumeThread(pi->hThread);
    } else if (!ok) {
        SetLastError(gle);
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
        if (ep->ContextRecord && ep->ContextRecord->Rsp) {
            uintptr_t ret = *(uintptr_t *)(uintptr_t)ep->ContextRecord->Rsp;
            HMODULE rmod = NULL;
            char rname[MAX_PATH] = "?";
            if (GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                                   (LPCSTR)ret, &rmod) && rmod) {
                GetModuleFileNameA(rmod, rname, sizeof(rname));
            }
            fprintf(stderr, "[veh] caller=0x%llx (%s + 0x%llx) rax=0x%llx rcx=0x%llx rdx=0x%llx\n",
                    (unsigned long long)ret, rname, (unsigned long long)(rmod ? (ret - (uintptr_t)rmod) : 0),
                    (unsigned long long)ep->ContextRecord->Rax,
                    (unsigned long long)ep->ContextRecord->Rcx,
                    (unsigned long long)ep->ContextRecord->Rdx);
        }
        fflush(stderr);
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

static FARPROC WINAPI hook_GPA(HMODULE hm, LPCSTR name) {
    if (g_in_gpa) {
        return ((fn_GPA)g_p_gpa)(hm, name);
    }
    g_in_gpa = 1;
    if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
    restore_12(g_p_gpa, g_orig_gpa);
    FARPROC r = ((fn_GPA)g_p_gpa)(hm, name);
    patch_12(g_p_gpa, hook_GPA, NULL);
    if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
    g_in_gpa = 0;
    if (hm && ((uintptr_t)name > 0x10000ULL)) {
        if (hm == g_gcl_nvcuda) {
            fprintf(stderr, "[redir] GPA nvcuda!%s -> %p%s\n", name, r, r ? "" : " MISS");
            fflush(stderr);
        } else if (hm == g_gcl_nvml) {
            fprintf(stderr, "[redir] GPA nvml!%s -> %p%s\n", name, r, r ? "" : " MISS");
            fflush(stderr);
        } else if (hm == g_gcl_nvapi) {
            fprintf(stderr, "[redir] GPA nvapi64!%s -> %p%s\n", name, r, r ? "" : " MISS");
            fflush(stderr);
        } else if (hm == g_gcl_gl_icd) {
            fprintf(stderr, "[redir] GPA opengl32!%s -> %p%s\n", name, r, r ? "" : " MISS");
            fflush(stderr);
        } else if (hm == g_gcl_vk_icd) {
            fprintf(stderr, "[redir] GPA vulkan-1!%s -> %p%s\n", name, r, r ? "" : " MISS");
            fflush(stderr);
        }
    }
    return r;
}

BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        InitializeCriticalSection(&g_hook_cs);
        g_cs_ready = 1;
        init_self_paths(hinst);
        int log = getenv("GCL6_NVCUDA_LOG") ? 1 : 0;
        if (log) AddVectoredExceptionHandler(1, gcl_veh);
        HMODULE kb = GetModuleHandleA("kernelbase.dll");
        if (!kb) kb = GetModuleHandleA("kernel32.dll");
        g_p_llew = (void *)GetProcAddress(kb, "LoadLibraryExW");
        g_p_llea = (void *)GetProcAddress(kb, "LoadLibraryExA");
        g_p_cpw  = (void *)GetProcAddress(kb, "CreateProcessW");
        g_p_cpa  = (void *)GetProcAddress(kb, "CreateProcessA");
        if (log) g_p_gpa = (void *)GetProcAddress(kb, "GetProcAddress");
        if (g_p_llew) { g_tramp_llew = (fn_LLEW)make_trampoline(g_p_llew, hook_LLEW); if (!g_tramp_llew) patch_12(g_p_llew, hook_LLEW, g_orig_llew); }
        if (g_p_llea) { g_tramp_llea = (fn_LLEA)make_trampoline(g_p_llea, hook_LLEA); if (!g_tramp_llea) patch_12(g_p_llea, hook_LLEA, g_orig_llea); }
        if (g_p_cpw)  patch_12(g_p_cpw,  hook_CPW,  g_orig_cpw);
        if (g_p_cpa)  patch_12(g_p_cpa,  hook_CPA,  g_orig_cpa);
        if (log && g_p_gpa) patch_12(g_p_gpa, hook_GPA, g_orig_gpa);
    }
    return TRUE;
}
