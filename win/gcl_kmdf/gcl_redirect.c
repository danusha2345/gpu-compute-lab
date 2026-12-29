#include <windows.h>
#include <tlhelp32.h>
#include <intrin.h>
#include <stdarg.h>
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

static char   g_log_file[MAX_PATH] = "";
static HANDLE g_log_handle = INVALID_HANDLE_VALUE;
static int    g_log_stderr = 0;
static int    g_log_all_gpa = 0;

static void redir_log_init(void) {
    g_log_all_gpa = getenv("GCL6_NVCUDA_LOG") ? 1 : 0;
    g_log_stderr  = (g_log_all_gpa || getenv("GCL6_REDIR_LOG")) ? 1 : 0;
    DWORD ln = GetEnvironmentVariableA("GCL6_REDIR_LOG_FILE", g_log_file, (DWORD)sizeof(g_log_file));
    if (ln == 0 || ln >= sizeof(g_log_file)) {
        g_log_file[0] = '\0';
        return;
    }
    g_log_handle = CreateFileA(
        g_log_file,
        FILE_APPEND_DATA | SYNCHRONIZE,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        NULL,
        OPEN_ALWAYS,
        FILE_ATTRIBUTE_NORMAL,
        NULL);
}

static void redir_log(const char *fmt, ...) {
    if (!g_log_stderr && g_log_handle == INVALID_HANDLE_VALUE) return;
    DWORD saved_gle = GetLastError();
    char buf[1024];
    int pfx = _snprintf(buf, sizeof(buf), "[redir pid=%lu] ", (unsigned long)GetCurrentProcessId());
    if (pfx < 0) pfx = 0;
    if ((size_t)pfx >= sizeof(buf)) pfx = (int)sizeof(buf) - 1;
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(buf + pfx, sizeof(buf) - (size_t)pfx, fmt, ap);
    va_end(ap);
    size_t total = (size_t)pfx + (n > 0 ? (size_t)n : 0);
    if (total >= sizeof(buf)) total = sizeof(buf) - 1;
    if (g_log_handle != INVALID_HANDLE_VALUE) {
        DWORD written = 0;
        WriteFile(g_log_handle, buf, (DWORD)total, &written, NULL);
    }
    if (g_log_stderr) {
        fwrite(buf, 1, total, stderr);
        fflush(stderr);
    }
    SetLastError(saved_gle);
}

static const char *redir_target_name(uint32_t target) {
    switch (target) {
        case GCL_REDIR_NVCUDA:  return "nvcuda.dll";
        case GCL_REDIR_NVENC:   return "nvEncodeAPI64.dll";
        case GCL_REDIR_NVCUVID: return "nvcuvid.dll";
        case GCL_REDIR_NVML:    return "nvml.dll";
        case GCL_REDIR_NVAPI64: return "nvapi64.dll";
        case GCL_REDIR_GL_ICD:  return "opengl32.dll";
        case GCL_REDIR_VK_ICD:  return "vulkan-1.dll";
        default:                return NULL;
    }
}

static int redir_slot_for_target(uint32_t target, HMODULE **out_slot, const wchar_t **out_path) {
    switch (target) {
        case GCL_REDIR_NVCUDA:  *out_slot = &g_gcl_nvcuda;  *out_path = g_path_nvcuda;  return 1;
        case GCL_REDIR_NVENC:   *out_slot = &g_gcl_nvenc;   *out_path = g_path_nvenc;   return 1;
        case GCL_REDIR_NVCUVID: *out_slot = &g_gcl_nvcuvid; *out_path = g_path_nvcuvid; return 1;
        case GCL_REDIR_NVML:    *out_slot = &g_gcl_nvml;    *out_path = g_path_nvml;    return 1;
        case GCL_REDIR_NVAPI64: *out_slot = &g_gcl_nvapi;   *out_path = g_nvapi_path;   return 1;
        case GCL_REDIR_GL_ICD:  *out_slot = &g_gcl_gl_icd;  *out_path = g_path_gl_icd;  return 1;
        case GCL_REDIR_VK_ICD:  *out_slot = &g_gcl_vk_icd;  *out_path = g_path_vk_icd;  return 1;
        default:                return 0;
    }
}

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
typedef HMODULE (WINAPI *fn_GMHW)(LPCWSTR);
typedef HMODULE (WINAPI *fn_GMHA)(LPCSTR);
typedef BOOL    (WINAPI *fn_GMHEXW)(DWORD, LPCWSTR, HMODULE *);
typedef BOOL    (WINAPI *fn_GMHEXA)(DWORD, LPCSTR, HMODULE *);
typedef FARPROC (WINAPI *fn_GPA)(HMODULE, LPCSTR);
typedef FARPROC (WINAPI *fn_GPAFC)(HMODULE, LPCSTR, PVOID);
static uint8_t g_orig_llew[12];
static uint8_t g_orig_llea[12];
static uint8_t g_orig_gmhw[12];
static uint8_t g_orig_gmha[12];
static uint8_t g_orig_gmhexw[12];
static uint8_t g_orig_gmhexa[12];
static uint8_t g_orig_gpa[12];
static uint8_t g_orig_gpafc[12];
static void *g_p_llew = NULL;
static void *g_p_llea = NULL;
static void *g_p_gmhw = NULL;
static void *g_p_gmha = NULL;
static void *g_p_gmhexw = NULL;
static void *g_p_gmhexa = NULL;
static void *g_p_gpa = NULL;
static void *g_p_gpafc = NULL;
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

static fn_LLEW   g_tramp_llew   = NULL;
static fn_LLEA   g_tramp_llea   = NULL;
static fn_GMHW   g_tramp_gmhw   = NULL;
static fn_GMHA   g_tramp_gmha   = NULL;
static fn_GMHEXW g_tramp_gmhexw = NULL;
static fn_GMHEXA g_tramp_gmhexa = NULL;
static fn_GPA    g_tramp_gpa    = NULL;
static fn_GPAFC  g_tramp_gpafc  = NULL;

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
            const char *rname = NULL;
            if (slot == &g_gcl_nvcuda)       rname = "nvcuda.dll";
            else if (slot == &g_gcl_nvenc)   rname = "nvEncodeAPI64.dll";
            else if (slot == &g_gcl_nvcuvid) rname = "nvcuvid.dll";
            else if (slot == &g_gcl_nvml)    rname = "nvml.dll";
            else if (slot == &g_gcl_nvapi)   rname = "nvapi64.dll";
            else if (slot == &g_gcl_gl_icd)  rname = "opengl32.dll";
            else if (slot == &g_gcl_vk_icd)  rname = "vulkan-1.dll";
            if (rname) rebind_all_modules(rname, loaded);
            HMODULE prev = (HMODULE)InterlockedCompareExchangePointer((PVOID volatile *)slot, loaded, NULL);
            cur = prev ? prev : loaded;
            redir_log("LOAD %s -> %p (%ls)\n", rname ? rname : "?", (void *)cur, path);
        } else {
            redir_log("LOAD FAIL (%ls) gle=%lu\n", path, (unsigned long)GetLastError());
        }
    }
    return cur ? cur : (HMODULE)InterlockedCompareExchangePointer((PVOID volatile *)slot, NULL, NULL);
}

static void rebind_known_iats(HMODULE r) {
    if (g_gcl_nvcuda)  rebind_iat(r, "nvcuda.dll",        g_gcl_nvcuda);
    if (g_gcl_nvenc)   rebind_iat(r, "nvEncodeAPI64.dll", g_gcl_nvenc);
    if (g_gcl_nvcuvid) rebind_iat(r, "nvcuvid.dll",       g_gcl_nvcuvid);
    if (g_gcl_nvml)    rebind_iat(r, "nvml.dll",          g_gcl_nvml);
    if (g_gcl_nvapi)   rebind_iat(r, "nvapi64.dll",       g_gcl_nvapi);
    if (g_gcl_gl_icd)  rebind_iat(r, "opengl32.dll",      g_gcl_gl_icd);
    if (g_gcl_vk_icd)  rebind_iat(r, "vulkan-1.dll",      g_gcl_vk_icd);
}

static HMODULE WINAPI hook_LLEW(LPCWSTR name, HANDLE h, DWORD f) {
    if (!g_in_hook) {
        uint32_t target = gcl_redirect_classify_dll_flags_w((const uint16_t *)name, get_opt_in_flags());
        HMODULE *slot = NULL;
        const wchar_t *path = NULL;
        if (redir_slot_for_target(target, &slot, &path)) {
            HMODULE hm = load_redir(slot, path);
            redir_log("LLEW '%ls' f=0x%lx -> %s (%p)\n",
                      name ? name : L"(null)", (unsigned long)f,
                      redir_target_name(target), (void *)hm);
            return hm;
        }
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
        rebind_known_iats(r);
    }
    if (!r && (g_log_stderr || g_log_handle != INVALID_HANDLE_VALUE)) {
        DWORD e = GetLastError();
        redir_log("LLEW FAIL name='%ls' f=0x%lx gle=%lu\n", name ? name : L"(null)", (unsigned long)f, (unsigned long)e);
        SetLastError(e);
    }
    return r;
}

static HMODULE WINAPI hook_LLEA(LPCSTR name, HANDLE h, DWORD f) {
    if (!g_in_hook) {
        uint32_t target = gcl_redirect_classify_dll_flags_a(name, get_opt_in_flags());
        HMODULE *slot = NULL;
        const wchar_t *path = NULL;
        if (redir_slot_for_target(target, &slot, &path)) {
            HMODULE hm = load_redir(slot, path);
            redir_log("LLEA '%s' f=0x%lx -> %s (%p)\n",
                      name ? name : "(null)", (unsigned long)f,
                      redir_target_name(target), (void *)hm);
            return hm;
        }
        if (!g_gcl_nvcuda && g_path_nvcuda[0] && !(f & (LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE)))
            load_redir(&g_gcl_nvcuda, g_path_nvcuda);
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
        rebind_known_iats(r);
    }
    if (!r && (g_log_stderr || g_log_handle != INVALID_HANDLE_VALUE)) {
        DWORD e = GetLastError();
        redir_log("LLEA FAIL name='%s' f=0x%lx gle=%lu\n", name ? name : "(null)", (unsigned long)f, (unsigned long)e);
        SetLastError(e);
    }
    return r;
}

static HMODULE WINAPI hook_GMHW(LPCWSTR name) {
    HMODULE *slot = NULL;
    const wchar_t *path = NULL;
    uint32_t target = GCL_REDIR_NONE;
    if (!g_in_hook && name) {
        target = gcl_redirect_classify_dll_flags_w((const uint16_t *)name, get_opt_in_flags());
        if (redir_slot_for_target(target, &slot, &path)) {
            HMODULE cur = (HMODULE)InterlockedCompareExchangePointer((PVOID volatile *)slot, NULL, NULL);
            if (cur) {
                redir_log("GMHW '%ls' -> %s (%p)\n", name, redir_target_name(target), (void *)cur);
                return cur;
            }
        }
    }
    g_in_hook = 1;
    HMODULE r;
    if (g_tramp_gmhw) { r = g_tramp_gmhw(name); } else {
        if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
        restore_12(g_p_gmhw, g_orig_gmhw);
        r = ((fn_GMHW)g_p_gmhw)(name);
        patch_12(g_p_gmhw, hook_GMHW, NULL);
        if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
    }
    g_in_hook = 0;
    if (r && slot && path) {
        HMODULE redir = load_redir(slot, path);
        if (redir) {
            redir_log("GMHW '%ls' (was %p) -> %s (%p)\n", name, (void *)r, redir_target_name(target), (void *)redir);
            return redir;
        }
    }
    return r;
}

static HMODULE WINAPI hook_GMHA(LPCSTR name) {
    HMODULE *slot = NULL;
    const wchar_t *path = NULL;
    uint32_t target = GCL_REDIR_NONE;
    if (!g_in_hook && name) {
        target = gcl_redirect_classify_dll_flags_a(name, get_opt_in_flags());
        if (redir_slot_for_target(target, &slot, &path)) {
            HMODULE cur = (HMODULE)InterlockedCompareExchangePointer((PVOID volatile *)slot, NULL, NULL);
            if (cur) {
                redir_log("GMHA '%s' -> %s (%p)\n", name, redir_target_name(target), (void *)cur);
                return cur;
            }
        }
    }
    g_in_hook = 1;
    HMODULE r;
    if (g_tramp_gmha) { r = g_tramp_gmha(name); } else {
        if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
        restore_12(g_p_gmha, g_orig_gmha);
        r = ((fn_GMHA)g_p_gmha)(name);
        patch_12(g_p_gmha, hook_GMHA, NULL);
        if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
    }
    g_in_hook = 0;
    if (r && slot && path) {
        HMODULE redir = load_redir(slot, path);
        if (redir) {
            redir_log("GMHA '%s' (was %p) -> %s (%p)\n", name, (void *)r, redir_target_name(target), (void *)redir);
            return redir;
        }
    }
    return r;
}

static BOOL WINAPI hook_GMHEXW(DWORD flags, LPCWSTR name, HMODULE *phModule) {
    HMODULE *slot = NULL;
    const wchar_t *path = NULL;
    uint32_t target = GCL_REDIR_NONE;
    if (!g_in_hook && !(flags & GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS) && name && phModule) {
        target = gcl_redirect_classify_dll_flags_w((const uint16_t *)name, get_opt_in_flags());
        if (redir_slot_for_target(target, &slot, &path)) {
            HMODULE cur = (HMODULE)InterlockedCompareExchangePointer((PVOID volatile *)slot, NULL, NULL);
            if (cur) {
                *phModule = cur;
                redir_log("GMHEXW '%ls' f=0x%lx -> %s (%p)\n", name, (unsigned long)flags, redir_target_name(target), (void *)cur);
                return TRUE;
            }
        }
    }
    g_in_hook = 1;
    BOOL ok;
    if (g_tramp_gmhexw) { ok = g_tramp_gmhexw(flags, name, phModule); } else {
        if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
        restore_12(g_p_gmhexw, g_orig_gmhexw);
        ok = ((fn_GMHEXW)g_p_gmhexw)(flags, name, phModule);
        patch_12(g_p_gmhexw, hook_GMHEXW, NULL);
        if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
    }
    g_in_hook = 0;
    if (ok && phModule && *phModule && slot && path) {
        HMODULE orig = *phModule;
        HMODULE redir = load_redir(slot, path);
        if (redir) {
            *phModule = redir;
            redir_log("GMHEXW '%ls' f=0x%lx (was %p) -> %s (%p)\n",
                      name, (unsigned long)flags, (void *)orig, redir_target_name(target), (void *)redir);
        }
    }
    return ok;
}

static BOOL WINAPI hook_GMHEXA(DWORD flags, LPCSTR name, HMODULE *phModule) {
    HMODULE *slot = NULL;
    const wchar_t *path = NULL;
    uint32_t target = GCL_REDIR_NONE;
    if (!g_in_hook && !(flags & GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS) && name && phModule) {
        target = gcl_redirect_classify_dll_flags_a(name, get_opt_in_flags());
        if (redir_slot_for_target(target, &slot, &path)) {
            HMODULE cur = (HMODULE)InterlockedCompareExchangePointer((PVOID volatile *)slot, NULL, NULL);
            if (cur) {
                *phModule = cur;
                redir_log("GMHEXA '%s' f=0x%lx -> %s (%p)\n", name, (unsigned long)flags, redir_target_name(target), (void *)cur);
                return TRUE;
            }
        }
    }
    g_in_hook = 1;
    BOOL ok;
    if (g_tramp_gmhexa) { ok = g_tramp_gmhexa(flags, name, phModule); } else {
        if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
        restore_12(g_p_gmhexa, g_orig_gmhexa);
        ok = ((fn_GMHEXA)g_p_gmhexa)(flags, name, phModule);
        patch_12(g_p_gmhexa, hook_GMHEXA, NULL);
        if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
    }
    g_in_hook = 0;
    if (ok && phModule && *phModule && slot && path) {
        HMODULE orig = *phModule;
        HMODULE redir = load_redir(slot, path);
        if (redir) {
            *phModule = redir;
            redir_log("GMHEXA '%s' f=0x%lx (was %p) -> %s (%p)\n",
                      name, (unsigned long)flags, (void *)orig, redir_target_name(target), (void *)redir);
        }
    }
    return ok;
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

static void log_gpa_result(HMODULE hm, LPCSTR name, FARPROC r) {
    if (hm && ((uintptr_t)name > 0x10000ULL)) {
        const char *tag = NULL;
        if (hm == g_gcl_nvcuda)       tag = "nvcuda";
        else if (hm == g_gcl_nvenc)   tag = "nvEncodeAPI64";
        else if (hm == g_gcl_nvcuvid) tag = "nvcuvid";
        else if (hm == g_gcl_nvml)    tag = "nvml";
        else if (hm == g_gcl_nvapi)   tag = "nvapi64";
        else if (hm == g_gcl_gl_icd)  tag = "opengl32";
        else if (hm == g_gcl_vk_icd)  tag = "vulkan-1";
        if (tag && (!r || g_log_all_gpa)) {
            redir_log("GPA %s!%s -> %p%s\n", tag, name, (void *)r, r ? "" : " MISS");
        }
    }
}

static FARPROC WINAPI hook_GPA(HMODULE hm, LPCSTR name) {
    if (g_in_gpa) {
        return g_tramp_gpa ? g_tramp_gpa(hm, name) : ((fn_GPA)g_p_gpa)(hm, name);
    }
    g_in_gpa = 1;
    FARPROC r;
    if (g_tramp_gpa) {
        r = g_tramp_gpa(hm, name);
    } else {
        if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
        restore_12(g_p_gpa, g_orig_gpa);
        r = ((fn_GPA)g_p_gpa)(hm, name);
        patch_12(g_p_gpa, hook_GPA, NULL);
        if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
    }
    g_in_gpa = 0;
    log_gpa_result(hm, name, r);
    return r;
}

static FARPROC WINAPI hook_GPAFC(HMODULE hm, LPCSTR name, PVOID caller) {
    if (g_in_gpa) {
        return g_tramp_gpafc ? g_tramp_gpafc(hm, name, caller) : ((fn_GPAFC)g_p_gpafc)(hm, name, caller);
    }
    g_in_gpa = 1;
    FARPROC r;
    if (g_tramp_gpafc) {
        r = g_tramp_gpafc(hm, name, caller);
    } else {
        if (g_cs_ready) EnterCriticalSection(&g_hook_cs);
        restore_12(g_p_gpafc, g_orig_gpafc);
        r = ((fn_GPAFC)g_p_gpafc)(hm, name, caller);
        patch_12(g_p_gpafc, hook_GPAFC, NULL);
        if (g_cs_ready) LeaveCriticalSection(&g_hook_cs);
    }
    g_in_gpa = 0;
    log_gpa_result(hm, name, r);
    return r;
}

/*
 * Minimal D3DKMT definitions for bridging BasicDisplay.sys -> WDDM OpenGL ICD
 * when opengl32!bGetLDDMDriverInfoFromHdc queries gdi32!D3DKMTOpenAdapterFromHdc.
 */
typedef LONG GCL_NTSTATUS;
typedef UINT GCL_D3DKMT_HANDLE;

typedef struct {
    HDC               hDc;
    GCL_D3DKMT_HANDLE hAdapter;
    LUID              AdapterLuid;
    UINT              VidPnSourceId;
} GCL_D3DKMT_OPENADAPTERFROMHDC;

typedef struct {
    GCL_D3DKMT_HANDLE hAdapter;
} GCL_D3DKMT_CLOSEADAPTER;

typedef struct {
    GCL_D3DKMT_HANDLE hAdapter;
    LUID              AdapterLuid;
    ULONG             NumOfSources;
    BOOL              bPresentMoveRegionsPreferred;
} GCL_D3DKMT_ADAPTERINFO;

typedef struct {
    ULONG                   NumAdapters;
    GCL_D3DKMT_ADAPTERINFO *pAdapters;
} GCL_D3DKMT_ENUMADAPTERS2;

typedef struct {
    GCL_D3DKMT_HANDLE hAdapter;
    UINT              Type;
    VOID             *pPrivateDriverData;
    UINT              PrivateDriverDataSize;
} GCL_D3DKMT_QUERYADAPTERINFO;

typedef struct {
    WCHAR UmdOpenGlIcdFileName[260];
    ULONG Version;
    ULONG Flags;
} GCL_D3DKMT_OPENGLINFO;

typedef char gcl_chk_oafh_sz[(sizeof(GCL_D3DKMT_OPENADAPTERFROMHDC) == 24) ? 1 : -1];
typedef char gcl_chk_ca_sz[(sizeof(GCL_D3DKMT_CLOSEADAPTER) == 4) ? 1 : -1];
typedef char gcl_chk_ai_sz[(sizeof(GCL_D3DKMT_ADAPTERINFO) == 20) ? 1 : -1];
typedef char gcl_chk_ea2_sz[(sizeof(GCL_D3DKMT_ENUMADAPTERS2) == 16) ? 1 : -1];
typedef char gcl_chk_qai_sz[(sizeof(GCL_D3DKMT_QUERYADAPTERINFO) == 24) ? 1 : -1];
typedef char gcl_chk_ogli_sz[(sizeof(GCL_D3DKMT_OPENGLINFO) == 0x210) ? 1 : -1];

#define GCL_KMTQAITYPE_UMOPENGLINFO 2U
#define GCL_MAX_ENUM_ADAPTERS       32U

typedef GCL_NTSTATUS (WINAPI *fn_D3DKMTOpenAdapterFromHdc)(GCL_D3DKMT_OPENADAPTERFROMHDC *);
typedef GCL_NTSTATUS (WINAPI *fn_D3DKMTEnumAdapters2)(GCL_D3DKMT_ENUMADAPTERS2 *);
typedef GCL_NTSTATUS (WINAPI *fn_D3DKMTQueryAdapterInfo)(GCL_D3DKMT_QUERYADAPTERINFO *);
typedef GCL_NTSTATUS (WINAPI *fn_D3DKMTCloseAdapter)(const GCL_D3DKMT_CLOSEADAPTER *);

static void                        *g_p_open_adapter_hdc     = NULL;
static fn_D3DKMTOpenAdapterFromHdc  g_tramp_open_adapter_hdc = NULL;
static fn_D3DKMTEnumAdapters2       g_p_enum_adapters2       = NULL;
static fn_D3DKMTQueryAdapterInfo    g_p_query_adapter_info   = NULL;
static fn_D3DKMTCloseAdapter        g_p_close_adapter        = NULL;
static __declspec(thread) int       g_in_oafh                = 0;

static int adapter_has_ogl_icd(GCL_D3DKMT_HANDLE h, WCHAR *out_icd, size_t out_cch) {
    if (!h || !g_p_query_adapter_info) return 0;
    GCL_D3DKMT_OPENGLINFO info;
    memset(&info, 0, sizeof(info));
    GCL_D3DKMT_QUERYADAPTERINFO qai;
    memset(&qai, 0, sizeof(qai));
    qai.hAdapter = h;
    qai.Type = GCL_KMTQAITYPE_UMOPENGLINFO;
    qai.pPrivateDriverData = &info;
    qai.PrivateDriverDataSize = (UINT)sizeof(info);
    GCL_NTSTATUS qst = g_p_query_adapter_info(&qai);
    if (qst >= 0 && info.UmdOpenGlIcdFileName[0] != 0) {
        if (out_icd && out_cch > 0) {
            size_t k = 0;
            for (; k + 1 < out_cch && k < 260 && info.UmdOpenGlIcdFileName[k] != 0; k++) {
                out_icd[k] = info.UmdOpenGlIcdFileName[k];
            }
            out_icd[k] = 0;
        }
        return 1;
    }
    return 0;
}

#pragma intrinsic(_ReturnAddress)

static GCL_NTSTATUS WINAPI hook_D3DKMTOpenAdapterFromHdc(GCL_D3DKMT_OPENADAPTERFROMHDC *pOa) {
    void *ret_addr = _ReturnAddress();
    DWORD pre_gle = GetLastError();
    HMODULE hOgl32 = g_tramp_gmhw ? g_tramp_gmhw(L"opengl32.dll") : GetModuleHandleW(L"opengl32.dll");
    HMODULE hCaller = NULL;
    BOOL caller_ok = hOgl32 ? (g_tramp_gmhexw
        ? g_tramp_gmhexw(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                         (LPCWSTR)ret_addr, &hCaller)
        : GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                             (LPCWSTR)ret_addr, &hCaller)) : FALSE;
    SetLastError(pre_gle);
    if (!hOgl32 || !caller_ok || hCaller != hOgl32) {
        return g_tramp_open_adapter_hdc(pOa);
    }

    GCL_NTSTATUS st = g_tramp_open_adapter_hdc(pOa);
    if (!pOa || g_in_oafh || !g_p_enum_adapters2 || !g_p_query_adapter_info || !g_p_close_adapter) {
        return st;
    }
    DWORD saved_gle = GetLastError();
    g_in_oafh = 1;

    WCHAR cur_icd[260];
    cur_icd[0] = 0;
    if (st >= 0 && pOa->hAdapter != 0 && adapter_has_ogl_icd(pOa->hAdapter, cur_icd, 260)) {
        redir_log("D3DKMTOpenAdapterFromHdc passthrough LUID=%08lx:%08lx h=%u icd='%ls'\n",
                  (unsigned long)(uint32_t)pOa->AdapterLuid.HighPart,
                  (unsigned long)pOa->AdapterLuid.LowPart,
                  (unsigned)pOa->hAdapter, cur_icd);
        g_in_oafh = 0;
        SetLastError(saved_gle);
        return st;
    }

    GCL_D3DKMT_ENUMADAPTERS2 ea;
    memset(&ea, 0, sizeof(ea));
    ea.NumAdapters = 0;
    ea.pAdapters = NULL;
    GCL_NTSTATUS est = g_p_enum_adapters2(&ea);
    if (est >= 0 && ea.NumAdapters > 0) {
        GCL_D3DKMT_ADAPTERINFO infos[GCL_MAX_ENUM_ADAPTERS];
        memset(infos, 0, sizeof(infos));
        if (ea.NumAdapters > GCL_MAX_ENUM_ADAPTERS) {
            ea.NumAdapters = GCL_MAX_ENUM_ADAPTERS;
        }
        ea.pAdapters = infos;
        est = g_p_enum_adapters2(&ea);
        if (est >= 0 && ea.NumAdapters > 0) {
            ULONG count = ea.NumAdapters;
            if (count > GCL_MAX_ENUM_ADAPTERS) count = GCL_MAX_ENUM_ADAPTERS;
            int best = -1;
            WCHAR best_icd[260];
            best_icd[0] = 0;
            for (ULONG i = 0; i < count; i++) {
                if (infos[i].hAdapter != 0 &&
                    adapter_has_ogl_icd(infos[i].hAdapter, best_icd, 260)) {
                    best = (int)i;
                    break;
                }
            }
            if (best >= 0) {
                for (ULONG j = 0; j < count; j++) {
                    if ((int)j != best && infos[j].hAdapter != 0) {
                        GCL_D3DKMT_CLOSEADAPTER ca;
                        ca.hAdapter = infos[j].hAdapter;
                        g_p_close_adapter(&ca);
                    }
                }
                GCL_D3DKMT_HANDLE old_h = (st >= 0) ? pOa->hAdapter : 0;
                if (old_h != 0) {
                    GCL_D3DKMT_CLOSEADAPTER ca_old;
                    ca_old.hAdapter = old_h;
                    g_p_close_adapter(&ca_old);
                }
                pOa->hAdapter      = infos[best].hAdapter;
                pOa->AdapterLuid   = infos[best].AdapterLuid;
                pOa->VidPnSourceId = 0;
                redir_log("D3DKMTOpenAdapterFromHdc redirected BasicDisplay (st=0x%08lx old_h=%u) -> LUID=%08lx:%08lx h=%u icd='%ls'\n",
                          (unsigned long)(uint32_t)st, (unsigned)old_h,
                          (unsigned long)(uint32_t)pOa->AdapterLuid.HighPart,
                          (unsigned long)pOa->AdapterLuid.LowPart,
                          (unsigned)pOa->hAdapter, best_icd);
                g_in_oafh = 0;
                SetLastError(saved_gle);
                return (GCL_NTSTATUS)0;
            } else {
                for (ULONG j = 0; j < count; j++) {
                    if (infos[j].hAdapter != 0) {
                        GCL_D3DKMT_CLOSEADAPTER ca;
                        ca.hAdapter = infos[j].hAdapter;
                        g_p_close_adapter(&ca);
                    }
                }
            }
        }
    }

    g_in_oafh = 0;
    SetLastError(saved_gle);
    return st;
}

BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        InitializeCriticalSection(&g_hook_cs);
        g_cs_ready = 1;
        init_self_paths(hinst);
        redir_log_init();
        int want_gpa = (g_log_all_gpa || g_log_handle != INVALID_HANDLE_VALUE) ? 1 : 0;
        if (g_log_all_gpa) AddVectoredExceptionHandler(1, gcl_veh);
        HMODULE kb = GetModuleHandleA("kernelbase.dll");
        if (!kb) kb = GetModuleHandleA("kernel32.dll");
        g_p_llew   = (void *)GetProcAddress(kb, "LoadLibraryExW");
        g_p_llea   = (void *)GetProcAddress(kb, "LoadLibraryExA");
        g_p_gmhw   = (void *)GetProcAddress(kb, "GetModuleHandleW");
        g_p_gmha   = (void *)GetProcAddress(kb, "GetModuleHandleA");
        g_p_gmhexw = (void *)GetProcAddress(kb, "GetModuleHandleExW");
        g_p_gmhexa = (void *)GetProcAddress(kb, "GetModuleHandleExA");
        g_p_cpw    = (void *)GetProcAddress(kb, "CreateProcessW");
        g_p_cpa    = (void *)GetProcAddress(kb, "CreateProcessA");
        if (want_gpa) {
            g_p_gpa   = (void *)GetProcAddress(kb, "GetProcAddress");
            g_p_gpafc = (void *)GetProcAddress(kb, "GetProcAddressForCaller");
        }
        HMODULE gdi = LoadLibraryW(L"gdi32.dll");
        if (gdi) {
            HMODULE pinned_gdi = NULL;
            GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                               (LPCWSTR)gdi, &pinned_gdi);
            g_p_open_adapter_hdc   = (void *)GetProcAddress(gdi, "D3DKMTOpenAdapterFromHdc");
            g_p_enum_adapters2     = (fn_D3DKMTEnumAdapters2)GetProcAddress(gdi, "D3DKMTEnumAdapters2");
            g_p_query_adapter_info = (fn_D3DKMTQueryAdapterInfo)GetProcAddress(gdi, "D3DKMTQueryAdapterInfo");
            g_p_close_adapter      = (fn_D3DKMTCloseAdapter)GetProcAddress(gdi, "D3DKMTCloseAdapter");
        }
        if (g_p_llew)   { g_tramp_llew   = (fn_LLEW)make_trampoline(g_p_llew, hook_LLEW);     if (!g_tramp_llew)   patch_12(g_p_llew, hook_LLEW, g_orig_llew); }
        if (g_p_llea)   { g_tramp_llea   = (fn_LLEA)make_trampoline(g_p_llea, hook_LLEA);     if (!g_tramp_llea)   patch_12(g_p_llea, hook_LLEA, g_orig_llea); }
        if (g_p_gmhw)   { g_tramp_gmhw   = (fn_GMHW)make_trampoline(g_p_gmhw, hook_GMHW);     if (!g_tramp_gmhw)   patch_12(g_p_gmhw, hook_GMHW, g_orig_gmhw); }
        if (g_p_gmha)   { g_tramp_gmha   = (fn_GMHA)make_trampoline(g_p_gmha, hook_GMHA);     if (!g_tramp_gmha)   patch_12(g_p_gmha, hook_GMHA, g_orig_gmha); }
        if (g_p_gmhexw) { g_tramp_gmhexw = (fn_GMHEXW)make_trampoline(g_p_gmhexw, hook_GMHEXW); if (!g_tramp_gmhexw) patch_12(g_p_gmhexw, hook_GMHEXW, g_orig_gmhexw); }
        if (g_p_gmhexa) { g_tramp_gmhexa = (fn_GMHEXA)make_trampoline(g_p_gmhexa, hook_GMHEXA); if (!g_tramp_gmhexa) patch_12(g_p_gmhexa, hook_GMHEXA, g_orig_gmhexa); }
        if (g_p_cpw)    patch_12(g_p_cpw,  hook_CPW,  g_orig_cpw);
        if (g_p_cpa)    patch_12(g_p_cpa,  hook_CPA,  g_orig_cpa);
        if (want_gpa && g_p_gpa) {
            g_tramp_gpa = (fn_GPA)make_trampoline(g_p_gpa, hook_GPA);
            if (!g_tramp_gpa) patch_12(g_p_gpa, hook_GPA, g_orig_gpa);
        }
        if (want_gpa && g_p_gpafc) {
            g_tramp_gpafc = (fn_GPAFC)make_trampoline(g_p_gpafc, hook_GPAFC);
            if (!g_tramp_gpafc) patch_12(g_p_gpafc, hook_GPAFC, g_orig_gpafc);
        }
        if (g_p_open_adapter_hdc && g_p_enum_adapters2 && g_p_query_adapter_info && g_p_close_adapter) {
            const uint8_t *ob = (const uint8_t *)g_p_open_adapter_hdc;
            uint8_t b0 = ob[0], b1 = ob[1], b2 = ob[2], b3 = ob[3];
            if (b0 != 0xE8 && b0 != 0xE9 && b0 != 0xEB && !(b0 == 0xFF && b1 == 0x25)) {
                g_tramp_open_adapter_hdc = (fn_D3DKMTOpenAdapterFromHdc)make_trampoline(
                    g_p_open_adapter_hdc, (void *)hook_D3DKMTOpenAdapterFromHdc);
            }
            redir_log("D3DKMTOpenAdapterFromHdc %p -> tramp %p (b=%02x %02x %02x %02x)\n",
                      g_p_open_adapter_hdc, (void *)g_tramp_open_adapter_hdc,
                      b0, b1, b2, b3);
        }
        {
            char exe[MAX_PATH] = "";
            GetModuleFileNameA(NULL, exe, sizeof(exe));
            redir_log("ATTACH exe='%s' self='%ls'\n", exe, g_self_path);
        }
        /* Pre-load our nvcuda.dll and rebind nvcuda.dll IAT across all already-loaded modules
         * (including gpudetect.dll / cudart if statically linked into the host process). */
        if (g_path_nvcuda[0]) {
            HMODULE pre = load_redir(&g_gcl_nvcuda, g_path_nvcuda);
            redir_log("DllMain pre-load nvcuda.dll -> %p\n", (void *)pre);
        }
    } else if (reason == DLL_PROCESS_DETACH) {
        if (g_log_handle != INVALID_HANDLE_VALUE) {
            CloseHandle(g_log_handle);
            g_log_handle = INVALID_HANDLE_VALUE;
        }
    }
    return TRUE;
}
