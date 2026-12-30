#ifndef GCL_WIN_COMPAT_H
#define GCL_WIN_COMPAT_H

#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#ifndef _stricmp
#define _stricmp strcasecmp
#endif
#ifndef _strnicmp
#define _strnicmp strncasecmp
#endif
#if defined(__x86_64__) || defined(__i386__)
#include <xmmintrin.h>
#endif
#include <ctype.h>
#include <errno.h>
#include <time.h>
#include <fcntl.h>
#include <unistd.h>
#include <dlfcn.h>
#include <pthread.h>
#include <sched.h>
#include <dirent.h>
#include <fnmatch.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <sys/syscall.h>
#include <linux/futex.h>
#include <limits.h>

/* ---- MSVC attribute & calling convention shims ---- */
#ifndef __declspec
#define __declspec(x) __gcl_declspec_##x
#define __gcl_declspec_dllexport __attribute__((visibility("default")))
#define __gcl_declspec_dllimport
#define __gcl_declspec_thread __thread
#define __gcl_declspec_noinline __attribute__((noinline))
#define __gcl_declspec_align(n) __attribute__((aligned(n)))
#endif

#ifndef WINAPI
#define WINAPI
#endif
#ifndef APIENTRY
#define APIENTRY
#endif
#ifndef CALLBACK
#define CALLBACK
#endif
#ifndef __stdcall
#define __stdcall
#endif
#ifndef __cdecl
#define __cdecl
#endif

/* ---- Basic Win32 scalar & pointer types ---- */
typedef int                 BOOL;
typedef uint8_t             BOOLEAN;
typedef uint8_t             BYTE;
typedef uint16_t            WORD;
typedef uint32_t            DWORD;
typedef uint64_t            DWORD64;
typedef uint64_t            QWORD;
typedef int32_t             LONG;
typedef uint32_t            ULONG;
typedef int64_t             LONG64;
typedef int64_t             LONGLONG;
typedef uint64_t            ULONGLONG;
typedef uint64_t            ULONG64;
typedef int                 INT;
typedef unsigned int        UINT;
typedef int64_t             INT64;
typedef uint64_t            UINT64;
typedef size_t              SIZE_T;
typedef ssize_t             SSIZE_T;
typedef uintptr_t           ULONG_PTR;
typedef intptr_t            LONG_PTR;
typedef uintptr_t           UINT_PTR;
typedef intptr_t            INT_PTR;
typedef char                CHAR;
typedef unsigned char       UCHAR;
typedef short               SHORT;
typedef unsigned short      USHORT;
typedef void               *PVOID;
typedef void               *LPVOID;
typedef const void         *LPCVOID;
typedef char               *LPSTR;
typedef const char         *LPCSTR;
typedef DWORD              *LPDWORD;

#ifndef _LUID_DEFINED
#define _LUID_DEFINED
typedef struct _LUID {
    DWORD LowPart;
    LONG  HighPart;
} LUID, *PLUID;
#endif
typedef void               *HANDLE;
typedef void               *HMODULE;
typedef void               *HINSTANCE;
typedef void              (*FARPROC)(void);
typedef DWORD             (*LPTHREAD_START_ROUTINE)(LPVOID);

#ifndef TRUE
#define TRUE 1
#endif
#ifndef FALSE
#define FALSE 0
#endif
#ifndef MAX_PATH
#define MAX_PATH 4096
#endif

#define INVALID_HANDLE_VALUE     ((HANDLE)(intptr_t)-1)
#define INVALID_FILE_ATTRIBUTES  ((DWORD)0xFFFFFFFFU)
#define FILE_ATTRIBUTE_DIRECTORY 0x00000010U
#define FILE_ATTRIBUTE_NORMAL    0x00000080U
#define GENERIC_READ             0x80000000U
#define GENERIC_WRITE            0x40000000U
#define OPEN_EXISTING            3U
#define CREATE_NO_WINDOW         0x08000000U

#define INFINITE                 0xFFFFFFFFU
#define WAIT_OBJECT_0            0x00000000U
#define WAIT_TIMEOUT             0x00000102U
#define WAIT_FAILED              0xFFFFFFFFU

#define ERROR_SUCCESS            0U
#define ERROR_FILE_NOT_FOUND     2U
#define ERROR_PATH_NOT_FOUND     3U
#define ERROR_ACCESS_DENIED      5U
#define ERROR_INVALID_HANDLE     6U
#define ERROR_NOT_ENOUGH_MEMORY  8U
#define ERROR_GEN_FAILURE        31U
#define ERROR_INVALID_PARAMETER  87U
#define ERROR_TIMEOUT            1460U

#define DLL_PROCESS_DETACH       0U
#define DLL_PROCESS_ATTACH       1U
#define DLL_THREAD_ATTACH        2U
#define DLL_THREAD_DETACH        3U

#define MEM_COMMIT               0x00001000U
#define MEM_RESERVE              0x00002000U
#define MEM_RELEASE              0x00008000U
#define MEM_FREE                 0x00010000U
#define PAGE_NOACCESS            0x01U
#define PAGE_READONLY            0x02U
#define PAGE_READWRITE           0x04U
#define PAGE_EXECUTE_READ        0x20U
#define PAGE_EXECUTE_READWRITE   0x40U

#define EVENT_ALL_ACCESS         0x1F0003U
#define EVENT_MODIFY_STATE       0x0002U
#define SYNCHRONIZE              0x00100000U

#define EXCEPTION_EXECUTE_HANDLER 1
#ifndef __try
#define __try if (1)
#endif
#ifndef __except
#define __except(x) else if (0)
#endif
#ifndef CONTAINING_RECORD
#define CONTAINING_RECORD(address, type, field) \
    ((type *)((char *)(address) - offsetof(type, field)))
#endif
#ifndef _strtoui64
#define _strtoui64 strtoull
#endif
#ifndef _atoi64
#define _atoi64 atoll
#endif

/* ---- Thread-local LastError ---- */
static __thread DWORD gcl_tls_last_error = 0;

static inline DWORD GetLastError(void) {
    return gcl_tls_last_error;
}
static inline void SetLastError(DWORD err) {
    gcl_tls_last_error = err;
}
static inline DWORD gcl_errno_to_win32(int e) {
    switch (e) {
        case 0: return ERROR_SUCCESS;
        case ENOENT: return ERROR_FILE_NOT_FOUND;
        case ENOTDIR: return ERROR_PATH_NOT_FOUND;
        case EACCES: case EPERM: return ERROR_ACCESS_DENIED;
        case EBADF: return ERROR_INVALID_HANDLE;
        case ENOMEM: return ERROR_NOT_ENOUGH_MEMORY;
        case EINVAL: return ERROR_INVALID_PARAMETER;
        case ETIMEDOUT: return ERROR_TIMEOUT;
        default: return (DWORD)e;
    }
}

/* ---- Structs ---- */
typedef union _LARGE_INTEGER {
    struct {
        DWORD LowPart;
        LONG  HighPart;
    };
    LONGLONG QuadPart;
} LARGE_INTEGER;

typedef struct _FILETIME {
    DWORD dwLowDateTime;
    DWORD dwHighDateTime;
} FILETIME;

typedef struct _OVERLAPPED {
    ULONG_PTR Internal;
    ULONG_PTR InternalHigh;
    DWORD Offset;
    DWORD OffsetHigh;
    HANDLE hEvent;
} OVERLAPPED, *LPOVERLAPPED;

typedef struct _MEMORY_BASIC_INFORMATION {
    PVOID  BaseAddress;
    PVOID  AllocationBase;
    DWORD  AllocationProtect;
    SIZE_T RegionSize;
    DWORD  State;
    DWORD  Protect;
    DWORD  Type;
} MEMORY_BASIC_INFORMATION;

typedef struct _WIN32_FIND_DATAA {
    DWORD    dwFileAttributes;
    FILETIME ftCreationTime;
    FILETIME ftLastAccessTime;
    FILETIME ftLastWriteTime;
    DWORD    nFileSizeHigh;
    DWORD    nFileSizeLow;
    DWORD    dwReserved0;
    DWORD    dwReserved1;
    CHAR     cFileName[MAX_PATH];
    CHAR     cAlternateFileName[14];
} WIN32_FIND_DATAA, *LPWIN32_FIND_DATAA;

typedef struct _WIN32_FILE_ATTRIBUTE_DATA {
    DWORD    dwFileAttributes;
    FILETIME ftCreationTime;
    FILETIME ftLastAccessTime;
    FILETIME ftLastWriteTime;
    DWORD    nFileSizeHigh;
    DWORD    nFileSizeLow;
} WIN32_FILE_ATTRIBUTE_DATA;

typedef enum _GET_FILEEX_INFO_LEVELS {
    GetFileExInfoStandard = 0
} GET_FILEEX_INFO_LEVELS;

typedef struct _STARTUPINFOA {
    DWORD cb;
    LPSTR lpReserved;
    LPSTR lpDesktop;
    LPSTR lpTitle;
    DWORD dwX, dwY, dwXSize, dwYSize;
    DWORD dwXCountChars, dwYCountChars;
    DWORD dwFillAttribute;
    DWORD dwFlags;
    WORD  wShowWindow;
    WORD  cbReserved2;
    BYTE *lpReserved2;
    HANDLE hStdInput;
    HANDLE hStdOutput;
    HANDLE hStdError;
} STARTUPINFOA, *LPSTARTUPINFOA;

typedef struct _PROCESS_INFORMATION {
    HANDLE hProcess;
    HANDLE hThread;
    DWORD  dwProcessId;
    DWORD  dwThreadId;
} PROCESS_INFORMATION, *LPPROCESS_INFORMATION;

/* ---- CRITICAL_SECTION (40 bytes == sizeof(pthread_mutex_t), matches Win64 layout) ---- */
typedef struct _CRITICAL_SECTION {
    pthread_mutex_t m;
} CRITICAL_SECTION, *LPCRITICAL_SECTION;

static inline void InitializeCriticalSection(LPCRITICAL_SECTION cs) {
    pthread_mutexattr_t attr;
    pthread_mutexattr_init(&attr);
    pthread_mutexattr_settype(&attr, PTHREAD_MUTEX_RECURSIVE);
    pthread_mutex_init(&cs->m, &attr);
    pthread_mutexattr_destroy(&attr);
}
static inline void DeleteCriticalSection(LPCRITICAL_SECTION cs) {
    pthread_mutex_destroy(&cs->m);
}
static inline void EnterCriticalSection(LPCRITICAL_SECTION cs) {
    pthread_mutex_lock(&cs->m);
}
static inline void LeaveCriticalSection(LPCRITICAL_SECTION cs) {
    pthread_mutex_unlock(&cs->m);
}

/* ---- SRWLOCK ---- */
typedef struct _SRWLOCK {
    pthread_rwlock_t rw;
} SRWLOCK, *PSRWLOCK;
#define SRWLOCK_INIT { PTHREAD_RWLOCK_INITIALIZER }

static inline void InitializeSRWLock(PSRWLOCK lock) {
    pthread_rwlock_init(&lock->rw, NULL);
}
static inline void AcquireSRWLockExclusive(PSRWLOCK lock) {
    pthread_rwlock_wrlock(&lock->rw);
}
static inline void ReleaseSRWLockExclusive(PSRWLOCK lock) {
    pthread_rwlock_unlock(&lock->rw);
}
static inline void AcquireSRWLockShared(PSRWLOCK lock) {
    pthread_rwlock_rdlock(&lock->rw);
}
static inline void ReleaseSRWLockShared(PSRWLOCK lock) {
    pthread_rwlock_unlock(&lock->rw);
}

/* ---- Interlocked atomics & barriers ---- */
static inline LONG InterlockedIncrement(volatile LONG *p) {
    return __atomic_add_fetch(p, 1, __ATOMIC_SEQ_CST);
}
static inline LONG InterlockedDecrement(volatile LONG *p) {
    return __atomic_sub_fetch(p, 1, __ATOMIC_SEQ_CST);
}
static inline LONG64 InterlockedIncrement64(volatile LONG64 *p) {
    return __atomic_add_fetch(p, 1, __ATOMIC_SEQ_CST);
}
static inline LONG64 InterlockedAdd64(volatile LONG64 *p, LONG64 v) {
    return __atomic_add_fetch(p, v, __ATOMIC_SEQ_CST);
}
static inline LONG InterlockedExchange(volatile LONG *p, LONG v) {
    return __atomic_exchange_n(p, v, __ATOMIC_SEQ_CST);
}
static inline LONG64 InterlockedExchange64(volatile LONG64 *p, LONG64 v) {
    return __atomic_exchange_n(p, v, __ATOMIC_SEQ_CST);
}
static inline LONG InterlockedExchangeAdd(volatile LONG *p, LONG v) {
    return __atomic_fetch_add(p, v, __ATOMIC_SEQ_CST);
}
static inline LONG InterlockedCompareExchange(volatile LONG *p, LONG exch, LONG cmp) {
    LONG expected = cmp;
    __atomic_compare_exchange_n(p, &expected, exch, false, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);
    return expected;
}
static inline LONG64 InterlockedCompareExchange64(volatile LONG64 *p, LONG64 exch, LONG64 cmp) {
    LONG64 expected = cmp;
    __atomic_compare_exchange_n(p, &expected, exch, false, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);
    return expected;
}
static inline PVOID InterlockedCompareExchangePointer(PVOID volatile *dest, PVOID exch, PVOID comp) { PVOID expected = comp; __atomic_compare_exchange_n(dest, &expected, exch, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST); return expected; }
static inline LONG InterlockedOr(volatile LONG *p, LONG v) {
    return __atomic_fetch_or(p, v, __ATOMIC_SEQ_CST);
}
static inline LONG InterlockedAnd(volatile LONG *p, LONG v) {
    return __atomic_fetch_and(p, v, __ATOMIC_SEQ_CST);
}

static inline void MemoryBarrier(void) {
    __sync_synchronize();
}
static inline void YieldProcessor(void) {
#if defined(__x86_64__) || defined(__i386__)
    __builtin_ia32_pause();
#else
    sched_yield();
#endif
}
#if !defined(__x86_64__) && !defined(__i386__)
static inline void _mm_pause(void) {
    sched_yield();
}
#endif

/* ---- WaitOnAddress / WakeByAddress via Linux futex ---- */
static inline BOOL WaitOnAddress(volatile void *addr, void *cmp, SIZE_T sz, DWORD ms) {
    if (sz != 4) {
        if (memcmp((const void *)addr, cmp, sz) != 0) return TRUE;
        usleep(ms == 0 ? 0 : 50);
        return TRUE;
    }
    uint32_t expected = *(const uint32_t *)cmp;
    uint32_t cur = __atomic_load_n((volatile uint32_t *)addr, __ATOMIC_ACQUIRE);
    if (cur != expected) return TRUE;

    struct timespec ts, *pts = NULL;
    if (ms != INFINITE) {
        ts.tv_sec  = (time_t)(ms / 1000U);
        ts.tv_nsec = (long)((ms % 1000U) * 1000000U);
        pts = &ts;
    }
    long r = syscall(SYS_futex, (uint32_t *)addr, FUTEX_WAIT_PRIVATE, expected, pts, NULL, 0);
    if (r == 0 || errno == EAGAIN || errno == EINTR) return TRUE;
    if (errno == ETIMEDOUT) {
        SetLastError(ERROR_TIMEOUT);
        return FALSE;
    }
    SetLastError(gcl_errno_to_win32(errno));
    return FALSE;
}
static inline void WakeByAddressSingle(void *addr) {
    syscall(SYS_futex, (uint32_t *)addr, FUTEX_WAKE_PRIVATE, 1, NULL, NULL, 0);
}
static inline void WakeByAddressAll(void *addr) {
    syscall(SYS_futex, (uint32_t *)addr, FUTEX_WAKE_PRIVATE, INT_MAX, NULL, NULL, 0);
}

/* ---- Clocks & sleep ---- */
static inline BOOL QueryPerformanceFrequency(LARGE_INTEGER *freq) {
    if (freq) freq->QuadPart = 1000000000LL;
    return TRUE;
}
static inline BOOL QueryPerformanceCounter(LARGE_INTEGER *cnt) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC_RAW, &ts);
    if (cnt) cnt->QuadPart = (LONGLONG)ts.tv_sec * 1000000000LL + (LONGLONG)ts.tv_nsec;
    return TRUE;
}
static inline ULONGLONG GetTickCount64(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (ULONGLONG)ts.tv_sec * 1000ULL + (ULONGLONG)(ts.tv_nsec / 1000000ULL);
}
static inline void Sleep(DWORD ms) {
    if (ms == 0) {
        sched_yield();
        return;
    }
    struct timespec req;
    req.tv_sec  = (time_t)(ms / 1000U);
    req.tv_nsec = (long)((ms % 1000U) * 1000000U);
    nanosleep(&req, NULL);
}
static inline BOOL SwitchToThread(void) {
    sched_yield();
    return TRUE;
}
static inline DWORD GetCurrentProcessId(void) {
    return (DWORD)getpid();
}
static inline DWORD GetCurrentThreadId(void) {
    return (DWORD)(uintptr_t)pthread_self();
}

/* ---- Aligned memory ---- */
static inline void *_aligned_malloc(size_t size, size_t alignment) {
    if (alignment < sizeof(void *)) alignment = sizeof(void *);
    if (size == 0) size = alignment;
    void *p = NULL;
    if (posix_memalign(&p, alignment, size) != 0) return NULL;
    return p;
}
static inline void _aligned_free(void *ptr) {
    free(ptr);
}

/* ---- Tagged Win32 HANDLE abstraction (fd / thread / event / process / find) ---- */
typedef enum {
    GCL_HK_FD = 1,
    GCL_HK_THREAD = 2,
    GCL_HK_EVENT = 3,
    GCL_HK_PROCESS = 4,
    GCL_HK_FIND = 5
} gcl_handle_kind_t;

typedef struct gcl_win_handle {
    gcl_handle_kind_t kind;
    union {
        struct {
            int fd;
            void *um_maps[7];
            size_t um_lens[7];
            int um_mapped;
        } dev;
        struct {
            pthread_t tid;
            pthread_mutex_t mu;
            pthread_cond_t cv;
            int done;
            int joined;
            DWORD exit_code;
            LPTHREAD_START_ROUTINE fn;
            LPVOID arg;
        } thr;
        struct {
            pthread_mutex_t mu;
            pthread_cond_t cv;
            int signaled;
            int manual_reset;
        } ev;
        struct {
            pid_t pid;
            int exited;
            DWORD exit_code;
        } proc;
        struct {
            DIR *dir;
            char dir_path[MAX_PATH];
            char pattern[256];
        } find;
    } u;
} gcl_win_handle_t;

static inline HANDLE CreateFileA(LPCSTR lpFileName, DWORD dwDesiredAccess, DWORD dwShareMode,
                                 LPVOID lpSecurityAttributes, DWORD dwCreationDisposition,
                                 DWORD dwFlagsAndAttributes, HANDLE hTemplateFile) {
    (void)dwShareMode; (void)lpSecurityAttributes; (void)dwCreationDisposition;
    (void)dwFlagsAndAttributes; (void)hTemplateFile;
    if (!lpFileName) {
        SetLastError(ERROR_INVALID_PARAMETER);
        return INVALID_HANDLE_VALUE;
    }
    char path_buf[MAX_PATH];
    const char *open_path = lpFileName;

    /* Map \\.\GclKmdfN / \\.\GclKmdN / \\.\GclKmdf / \\.\GclKmd -> /dev/gclN */
    if (strncasecmp(lpFileName, "\\\\.\\GclKmdf", 11) == 0) {
        const char *suf = lpFileName + 11;
        if (suf[0] == '\0') snprintf(path_buf, sizeof(path_buf), "/dev/gcl0");
        else snprintf(path_buf, sizeof(path_buf), "/dev/gcl%s", suf);
        open_path = path_buf;
    } else if (strncasecmp(lpFileName, "\\\\.\\GclKmd", 10) == 0) {
        const char *suf = lpFileName + 10;
        if (suf[0] == '\0') snprintf(path_buf, sizeof(path_buf), "/dev/gcl0");
        else snprintf(path_buf, sizeof(path_buf), "/dev/gcl%s", suf);
        open_path = path_buf;
    }

    int flags = O_CLOEXEC;
    if ((dwDesiredAccess & GENERIC_READ) && (dwDesiredAccess & GENERIC_WRITE)) flags |= O_RDWR;
    else if (dwDesiredAccess & GENERIC_WRITE) flags |= O_WRONLY;
    else flags |= O_RDONLY;

    int fd = open(open_path, flags);
    if (fd < 0) {
        SetLastError(gcl_errno_to_win32(errno));
        return INVALID_HANDLE_VALUE;
    }
    gcl_win_handle_t *h = (gcl_win_handle_t *)calloc(1, sizeof(*h));
    if (!h) {
        close(fd);
        SetLastError(ERROR_NOT_ENOUGH_MEMORY);
        return INVALID_HANDLE_VALUE;
    }
    h->kind = GCL_HK_FD;
    h->u.dev.fd = fd;
    SetLastError(ERROR_SUCCESS);
    return (HANDLE)h;
}

static void *gcl_win_thread_trampoline(void *p) {
    gcl_win_handle_t *h = (gcl_win_handle_t *)p;
    DWORD rc = h->u.thr.fn(h->u.thr.arg);
    pthread_mutex_lock(&h->u.thr.mu);
    h->u.thr.exit_code = rc;
    h->u.thr.done = 1;
    pthread_cond_broadcast(&h->u.thr.cv);
    pthread_mutex_unlock(&h->u.thr.mu);
    return NULL;
}

static inline HANDLE CreateThread(LPVOID lpSec, SIZE_T stackSize, LPTHREAD_START_ROUTINE fn,
                                  LPVOID param, DWORD flags, LPDWORD tid_out) {
    (void)lpSec; (void)flags;
    gcl_win_handle_t *h = (gcl_win_handle_t *)calloc(1, sizeof(*h));
    if (!h) return NULL;
    h->kind = GCL_HK_THREAD;
    pthread_mutex_init(&h->u.thr.mu, NULL);
    pthread_cond_init(&h->u.thr.cv, NULL);
    h->u.thr.fn = fn;
    h->u.thr.arg = param;

    pthread_attr_t attr;
    pthread_attr_init(&attr);
    if (stackSize >= 65536) pthread_attr_setstacksize(&attr, stackSize);
    int rc = pthread_create(&h->u.thr.tid, &attr, gcl_win_thread_trampoline, h);
    pthread_attr_destroy(&attr);
    if (rc != 0) {
        pthread_cond_destroy(&h->u.thr.cv);
        pthread_mutex_destroy(&h->u.thr.mu);
        free(h);
        SetLastError(gcl_errno_to_win32(rc));
        return NULL;
    }
    if (tid_out) *tid_out = (DWORD)(uintptr_t)h->u.thr.tid;
    return (HANDLE)h;
}

static inline HANDLE CreateEventA(LPVOID lpSec, BOOL bManualReset, BOOL bInitialState, LPCSTR lpName) {
    (void)lpSec; (void)lpName;
    gcl_win_handle_t *h = (gcl_win_handle_t *)calloc(1, sizeof(*h));
    if (!h) return NULL;
    h->kind = GCL_HK_EVENT;
    pthread_mutex_init(&h->u.ev.mu, NULL);
    pthread_cond_init(&h->u.ev.cv, NULL);
    h->u.ev.manual_reset = bManualReset ? 1 : 0;
    h->u.ev.signaled = bInitialState ? 1 : 0;
    return (HANDLE)h;
}

static inline BOOL SetEvent(HANDLE hEvent) {
    if (!hEvent || hEvent == INVALID_HANDLE_VALUE) return FALSE;
    gcl_win_handle_t *h = (gcl_win_handle_t *)hEvent;
    if (h->kind != GCL_HK_EVENT) return FALSE;
    pthread_mutex_lock(&h->u.ev.mu);
    h->u.ev.signaled = 1;
    if (h->u.ev.manual_reset) pthread_cond_broadcast(&h->u.ev.cv);
    else pthread_cond_signal(&h->u.ev.cv);
    pthread_mutex_unlock(&h->u.ev.mu);
    return TRUE;
}

static inline HANDLE OpenEventA(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCSTR lpName) {
    (void)dwDesiredAccess; (void)bInheritHandle;
    if (!lpName || !lpName[0]) return NULL;
    return CreateEventA(NULL, TRUE, TRUE, lpName);
}

static inline DWORD SearchPathA(LPCSTR lpPath, LPCSTR lpFileName, LPCSTR lpExtension,
                                DWORD nBufferLength, LPSTR lpBuffer, LPSTR *lpFilePart) {
    (void)lpExtension;
    if (!lpFileName || !lpFileName[0]) return 0;
    char fname[256];
    snprintf(fname, sizeof(fname), "%s", lpFileName);
    size_t flen = strlen(fname);
    if (flen > 4 && strcasecmp(fname + flen - 4, ".exe") == 0) {
        fname[flen - 4] = '\0';
    }
    const char *search = lpPath ? lpPath : getenv("PATH");
    if (!search) search = "/usr/local/cuda/bin:/usr/local/bin:/usr/bin:/bin";
    const char *p = search;
    while (*p) {
        const char *colon = strchr(p, ':');
        size_t dlen = colon ? (size_t)(colon - p) : strlen(p);
        char cand[MAX_PATH];
        if (dlen > 0 && dlen < sizeof(cand) - 2) {
            memcpy(cand, p, dlen);
            cand[dlen] = '/';
            snprintf(cand + dlen + 1, sizeof(cand) - dlen - 1, "%s", fname);
            if (access(cand, X_OK) == 0) {
                size_t clen = strlen(cand);
                if (lpBuffer && nBufferLength > clen) {
                    memcpy(lpBuffer, cand, clen + 1);
                    if (lpFilePart) {
                        char *sl = strrchr(lpBuffer, '/');
                        *lpFilePart = sl ? sl + 1 : lpBuffer;
                    }
                }
                return (DWORD)clen;
            }
        }
        if (!colon) break;
        p = colon + 1;
    }
    return 0;
}

static inline DWORD WaitForSingleObject(HANDLE hHandle, DWORD dwMilliseconds) {
    if (!hHandle || hHandle == INVALID_HANDLE_VALUE) return WAIT_FAILED;
    gcl_win_handle_t *h = (gcl_win_handle_t *)hHandle;
    if (h->kind == GCL_HK_THREAD) {
        pthread_mutex_lock(&h->u.thr.mu);
        if (!h->u.thr.done) {
            if (dwMilliseconds == 0) {
                pthread_mutex_unlock(&h->u.thr.mu);
                return WAIT_TIMEOUT;
            } else if (dwMilliseconds == INFINITE) {
                while (!h->u.thr.done) pthread_cond_wait(&h->u.thr.cv, &h->u.thr.mu);
            } else {
                struct timespec ts;
                clock_gettime(CLOCK_REALTIME, &ts);
                ts.tv_sec  += (time_t)(dwMilliseconds / 1000U);
                ts.tv_nsec += (long)((dwMilliseconds % 1000U) * 1000000U);
                if (ts.tv_nsec >= 1000000000L) { ts.tv_sec++; ts.tv_nsec -= 1000000000L; }
                while (!h->u.thr.done) {
                    if (pthread_cond_timedwait(&h->u.thr.cv, &h->u.thr.mu, &ts) == ETIMEDOUT) break;
                }
            }
        }
        int done = h->u.thr.done;
        pthread_mutex_unlock(&h->u.thr.mu);
        return done ? WAIT_OBJECT_0 : WAIT_TIMEOUT;
    }
    if (h->kind == GCL_HK_EVENT) {
        pthread_mutex_lock(&h->u.ev.mu);
        if (!h->u.ev.signaled) {
            if (dwMilliseconds == 0) {
                pthread_mutex_unlock(&h->u.ev.mu);
                return WAIT_TIMEOUT;
            } else if (dwMilliseconds == INFINITE) {
                while (!h->u.ev.signaled) pthread_cond_wait(&h->u.ev.cv, &h->u.ev.mu);
            } else {
                struct timespec ts;
                clock_gettime(CLOCK_REALTIME, &ts);
                ts.tv_sec  += (time_t)(dwMilliseconds / 1000U);
                ts.tv_nsec += (long)((dwMilliseconds % 1000U) * 1000000U);
                if (ts.tv_nsec >= 1000000000L) { ts.tv_sec++; ts.tv_nsec -= 1000000000L; }
                while (!h->u.ev.signaled) {
                    if (pthread_cond_timedwait(&h->u.ev.cv, &h->u.ev.mu, &ts) == ETIMEDOUT) break;
                }
            }
        }
        int sig = h->u.ev.signaled;
        if (sig && !h->u.ev.manual_reset) h->u.ev.signaled = 0;
        pthread_mutex_unlock(&h->u.ev.mu);
        return sig ? WAIT_OBJECT_0 : WAIT_TIMEOUT;
    }
    if (h->kind == GCL_HK_PROCESS) {
        if (h->u.proc.exited) return WAIT_OBJECT_0;
        ULONGLONG t0 = GetTickCount64();
        for (;;) {
            int st = 0;
            pid_t r = waitpid(h->u.proc.pid, &st, dwMilliseconds == INFINITE ? 0 : WNOHANG);
            if (r == h->u.proc.pid) {
                h->u.proc.exited = 1;
                h->u.proc.exit_code = WIFEXITED(st) ? (DWORD)WEXITSTATUS(st) : 1U;
                return WAIT_OBJECT_0;
            }
            if (r < 0) {
                h->u.proc.exited = 1;
                h->u.proc.exit_code = 1U;
                return WAIT_OBJECT_0;
            }
            if (dwMilliseconds == 0 || (GetTickCount64() - t0) >= dwMilliseconds) return WAIT_TIMEOUT;
            usleep(1000);
        }
    }
    return WAIT_FAILED;
}

static inline BOOL CloseHandle(HANDLE hObj) {
    if (!hObj || hObj == INVALID_HANDLE_VALUE) return FALSE;
    gcl_win_handle_t *h = (gcl_win_handle_t *)hObj;
    switch (h->kind) {
        case GCL_HK_FD:
            if (h->u.dev.um_mapped) {
                for (int i = 0; i < 7; i++) {
                    if (h->u.dev.um_maps[i] && h->u.dev.um_lens[i]) {
                        munmap(h->u.dev.um_maps[i], h->u.dev.um_lens[i]);
                    }
                }
            }
            if (h->u.dev.fd >= 0) close(h->u.dev.fd);
            break;
        case GCL_HK_THREAD:
            if (!h->u.thr.joined) {
                if (h->u.thr.done) pthread_join(h->u.thr.tid, NULL);
                else pthread_detach(h->u.thr.tid);
            }
            pthread_cond_destroy(&h->u.thr.cv);
            pthread_mutex_destroy(&h->u.thr.mu);
            break;
        case GCL_HK_EVENT:
            pthread_cond_destroy(&h->u.ev.cv);
            pthread_mutex_destroy(&h->u.ev.mu);
            break;
        case GCL_HK_PROCESS:
            break;
        case GCL_HK_FIND:
            if (h->u.find.dir) closedir(h->u.find.dir);
            break;
    }
    free(h);
    return TRUE;
}

/* ---- Process spawn (used for ptxas JIT) ---- */
static inline BOOL CreateProcessA(LPCSTR app, LPSTR cmdline, LPVOID pa, LPVOID ta,
                                  BOOL inherit, DWORD flags, LPVOID env, LPCSTR cwd,
                                  LPSTARTUPINFOA si, LPPROCESS_INFORMATION pi) {
    (void)app; (void)pa; (void)ta; (void)inherit; (void)flags; (void)env; (void)cwd; (void)si;
    if (!cmdline || !pi) return FALSE;
    pid_t pid = fork();
    if (pid < 0) return FALSE;
    if (pid == 0) {
        execl("/bin/sh", "sh", "-c", cmdline, (char *)NULL);
        _exit(127);
    }
    gcl_win_handle_t *hp = (gcl_win_handle_t *)calloc(1, sizeof(*hp));
    if (!hp) return FALSE;
    hp->kind = GCL_HK_PROCESS;
    hp->u.proc.pid = pid;
    pi->hProcess = (HANDLE)hp;
    pi->hThread = NULL;
    pi->dwProcessId = (DWORD)pid;
    pi->dwThreadId = 0;
    return TRUE;
}

static inline BOOL GetExitCodeProcess(HANDLE hProcess, LPDWORD lpExitCode) {
    if (!hProcess || hProcess == INVALID_HANDLE_VALUE || !lpExitCode) return FALSE;
    gcl_win_handle_t *h = (gcl_win_handle_t *)hProcess;
    if (h->kind != GCL_HK_PROCESS) return FALSE;
    *lpExitCode = h->u.proc.exit_code;
    return TRUE;
}

/* ---- Filesystem / Environment / Dynamic Library shims ---- */
static inline DWORD GetEnvironmentVariableA(LPCSTR name, LPSTR buf, DWORD size) {
    const char *v = name ? getenv(name) : NULL;
    if (!v) return 0;
    size_t len = strlen(v);
    if (!buf || size == 0) return (DWORD)(len + 1);
    if (len >= size) return (DWORD)(len + 1);
    memcpy(buf, v, len + 1);
    return (DWORD)len;
}

static inline DWORD GetTempPathA(DWORD nBufferLength, LPSTR lpBuffer) {
    const char *tmp = getenv("TMPDIR");
    if (!tmp || !tmp[0]) tmp = "/tmp";
    size_t len = strlen(tmp);
    int need_slash = (len > 0 && tmp[len - 1] != '/');
    size_t total = len + (size_t)need_slash;
    if (lpBuffer && nBufferLength > total) {
        memcpy(lpBuffer, tmp, len);
        if (need_slash) lpBuffer[len] = '/';
        lpBuffer[total] = '\0';
    }
    return (DWORD)total;
}

static inline BOOL DeleteFileA(LPCSTR path) {
    return (path && unlink(path) == 0) ? TRUE : FALSE;
}

static inline DWORD GetFileAttributesA(LPCSTR path) {
    if (!path) return INVALID_FILE_ATTRIBUTES;
    struct stat st;
    if (stat(path, &st) != 0) return INVALID_FILE_ATTRIBUTES;
    return S_ISDIR(st.st_mode) ? FILE_ATTRIBUTE_DIRECTORY : FILE_ATTRIBUTE_NORMAL;
}

static inline BOOL GetFileAttributesExA(LPCSTR path, GET_FILEEX_INFO_LEVELS level, LPVOID info) {
    (void)level;
    if (!path || !info) return FALSE;
    struct stat st;
    if (stat(path, &st) != 0) return FALSE;
    WIN32_FILE_ATTRIBUTE_DATA *d = (WIN32_FILE_ATTRIBUTE_DATA *)info;
    memset(d, 0, sizeof(*d));
    d->dwFileAttributes = S_ISDIR(st.st_mode) ? FILE_ATTRIBUTE_DIRECTORY : FILE_ATTRIBUTE_NORMAL;
    uint64_t t = (uint64_t)st.st_mtime * 10000000ULL;
    d->ftLastWriteTime.dwLowDateTime = (DWORD)(t & 0xFFFFFFFFULL);
    d->ftLastWriteTime.dwHighDateTime = (DWORD)(t >> 32);
    d->nFileSizeLow = (DWORD)((uint64_t)st.st_size & 0xFFFFFFFFULL);
    d->nFileSizeHigh = (DWORD)((uint64_t)st.st_size >> 32);
    return TRUE;
}

static inline LONG CompareFileTime(const FILETIME *a, const FILETIME *b) {
    uint64_t va = ((uint64_t)a->dwHighDateTime << 32) | a->dwLowDateTime;
    uint64_t vb = ((uint64_t)b->dwHighDateTime << 32) | b->dwLowDateTime;
    if (va < vb) return -1;
    if (va > vb) return 1;
    return 0;
}

static inline BOOL gcl_find_fill(gcl_win_handle_t *h, LPWIN32_FIND_DATAA fd) {
    struct dirent *ent;
    while ((ent = readdir(h->u.find.dir)) != NULL) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        if (fnmatch(h->u.find.pattern, ent->d_name, 0) != 0) continue;
        memset(fd, 0, sizeof(*fd));
        snprintf(fd->cFileName, sizeof(fd->cFileName), "%s", ent->d_name);
        char full[MAX_PATH];
        snprintf(full, sizeof(full), "%s/%s", h->u.find.dir_path, ent->d_name);
        struct stat st;
        if (stat(full, &st) == 0) {
            fd->dwFileAttributes = S_ISDIR(st.st_mode) ? FILE_ATTRIBUTE_DIRECTORY : FILE_ATTRIBUTE_NORMAL;
            uint64_t t = (uint64_t)st.st_mtime * 10000000ULL;
            fd->ftLastWriteTime.dwLowDateTime = (DWORD)(t & 0xFFFFFFFFULL);
            fd->ftLastWriteTime.dwHighDateTime = (DWORD)(t >> 32);
        }
        return TRUE;
    }
    return FALSE;
}

static inline HANDLE FindFirstFileA(LPCSTR lpFileName, LPWIN32_FIND_DATAA fd) {
    if (!lpFileName || !fd) return INVALID_HANDLE_VALUE;
    if ((isalpha((unsigned char)lpFileName[0]) && lpFileName[1] == ':') || strchr(lpFileName, '\\') != NULL) {
        return INVALID_HANDLE_VALUE;
    }
    const char *slash = strrchr(lpFileName, '/');
    char dirp[MAX_PATH];
    const char *pat = lpFileName;
    if (slash) {
        size_t dlen = (size_t)(slash - lpFileName);
        if (dlen == 0) { dirp[0] = '/'; dirp[1] = '\0'; }
        else {
            if (dlen >= sizeof(dirp)) dlen = sizeof(dirp) - 1;
            memcpy(dirp, lpFileName, dlen);
            dirp[dlen] = '\0';
        }
        pat = slash + 1;
    } else {
        strcpy(dirp, ".");
    }
    DIR *d = opendir(dirp);
    if (!d) return INVALID_HANDLE_VALUE;
    gcl_win_handle_t *h = (gcl_win_handle_t *)calloc(1, sizeof(*h));
    if (!h) { closedir(d); return INVALID_HANDLE_VALUE; }
    h->kind = GCL_HK_FIND;
    h->u.find.dir = d;
    snprintf(h->u.find.dir_path, sizeof(h->u.find.dir_path), "%s", dirp);
    snprintf(h->u.find.pattern, sizeof(h->u.find.pattern), "%s", pat);
    if (!gcl_find_fill(h, fd)) {
        CloseHandle((HANDLE)h);
        return INVALID_HANDLE_VALUE;
    }
    return (HANDLE)h;
}

static inline BOOL FindNextFileA(HANDLE hFind, LPWIN32_FIND_DATAA fd) {
    if (!hFind || hFind == INVALID_HANDLE_VALUE || !fd) return FALSE;
    gcl_win_handle_t *h = (gcl_win_handle_t *)hFind;
    if (h->kind != GCL_HK_FIND || !h->u.find.dir) return FALSE;
    return gcl_find_fill(h, fd);
}

static inline BOOL FindClose(HANDLE hFind) {
    return CloseHandle(hFind);
}

static inline HMODULE LoadLibraryA(LPCSTR name) {
    if (!name) return NULL;
    return dlopen(name, RTLD_LAZY | RTLD_LOCAL);
}
static inline BOOL FreeLibrary(HMODULE mod) {
    return (mod && dlclose(mod) == 0) ? TRUE : FALSE;
}
static inline FARPROC GetProcAddress(HMODULE mod, LPCSTR name) {
    if (!mod || !name) return NULL;
    return (FARPROC)dlsym(mod, name);
}
static inline HMODULE GetModuleHandleA(LPCSTR name) {
    if (!name) return dlopen(NULL, RTLD_LAZY | RTLD_NOLOAD);
    return dlopen(name, RTLD_LAZY | RTLD_NOLOAD);
}
static inline DWORD GetModuleFileNameA(HMODULE mod, LPSTR buf, DWORD size) {
    if (!buf || size == 0) return 0;
    Dl_info info;
    if (mod && dladdr((const void *)mod, &info) && info.dli_fname) {
        size_t n = strlen(info.dli_fname);
        if (n >= size) n = size - 1;
        memcpy(buf, info.dli_fname, n);
        buf[n] = '\0';
        return (DWORD)n;
    }
    ssize_t n = readlink("/proc/self/exe", buf, size - 1);
    if (n > 0) { buf[n] = '\0'; return (DWORD)n; }
    buf[0] = '\0';
    return 0;
}

static inline SIZE_T VirtualQuery(LPCVOID addr, MEMORY_BASIC_INFORMATION *mbi, SIZE_T len) {
    if (!mbi || len < sizeof(*mbi)) return 0;
    memset(mbi, 0, sizeof(*mbi));
    mbi->BaseAddress = (PVOID)((uintptr_t)addr & ~(uintptr_t)4095ULL);
    mbi->AllocationBase = mbi->BaseAddress;
    mbi->RegionSize = 4096;
    mbi->State = MEM_COMMIT;
    mbi->Protect = PAGE_READWRITE;
    return sizeof(*mbi);
}

/* Forward-declared here; implemented in gcl_libcuda_linux.c once gcl6_uapi.h is included */
static BOOL DeviceIoControl(HANDLE hDevice, DWORD dwIoControlCode,
                            LPVOID lpInBuffer, DWORD nInBufferSize,
                            LPVOID lpOutBuffer, DWORD nOutBufferSize,
                            LPDWORD lpBytesReturned, LPOVERLAPPED lpOverlapped);

/* Avoid LP64 typedef conflict between <linux/types.h> (__u64 = unsigned long long)
 * and win/gcl_kmdf/gcl6_uapi.h (__u64 = uint64_t = unsigned long). */
#define __u64 gcl6_compat_u64


/* GCL_V330_LINUX_COMPAT */
#ifndef GCL_V330_VOID_DEFINED
#define GCL_V330_VOID_DEFINED
typedef void VOID;
typedef void *(*PROC)(void);
typedef const char *LPCSTR;
typedef char *LPSTR;
#endif
#ifndef ERROR_GEN_FAILURE
#define ERROR_GEN_FAILURE 31L
#endif
#ifndef ERROR_NOT_SUPPORTED
#define ERROR_NOT_SUPPORTED 50L
#endif
#ifndef ERROR_OUTOFMEMORY
#define ERROR_OUTOFMEMORY 14L
#endif
#ifndef GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
#define GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS 0x00000004U
#endif
#ifndef GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT
#define GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT 0x00000002U
#endif
#ifndef MOVEFILE_REPLACE_EXISTING
#define MOVEFILE_REPLACE_EXISTING 0x1U
#endif
#ifndef MOVEFILE_WRITE_THROUGH
#define MOVEFILE_WRITE_THROUGH 0x8U
#endif
#ifndef MEM_COMMIT
#define MEM_COMMIT 0x1000U
#define MEM_RESERVE 0x2000U
#define MEM_RELEASE 0x8000U
#define PAGE_READWRITE 0x04U
#endif
#ifndef _strtoi64
#define _strtoi64 strtoll
#endif
#ifndef _WriteBarrier
#define _WriteBarrier() __asm__ volatile("" ::: "memory")
#endif
#include <sys/stat.h>
static inline void *VirtualAlloc(void *addr, size_t size, unsigned int type, unsigned int prot) {
    (void)type; (void)prot;
    void *p = mmap(addr, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    return (p == MAP_FAILED) ? NULL : p;
}
static inline int VirtualFree(void *addr, size_t size, unsigned int type) {
    (void)type;
    if (!addr) return 0;
    return munmap(addr, size ? size : 4096) == 0 ? 1 : 0;
}
static inline int CreateDirectoryA(const char *path, void *sec) {
    (void)sec;
    return (mkdir(path, 0755) == 0 || errno == EEXIST) ? 1 : 0;
}
static inline int MoveFileExA(const char *src, const char *dst, unsigned int flags) {
    (void)flags;
    return (rename(src, dst) == 0) ? 1 : 0;
}
static inline int GetModuleHandleExA(unsigned int flags, const char *name, HMODULE *out) {
    if (out) {
        *out = (HMODULE)RTLD_DEFAULT;
        if ((flags & GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS) && name) {
            Dl_info di;
            if (dladdr((const void *)name, &di) && di.dli_fname) {
                void *h = dlopen(di.dli_fname, RTLD_LAZY | RTLD_NOLOAD);
                if (h) *out = (HMODULE)h;
            }
        }
    }
    return 1;
}


/* GCL_V330_CUDA_RS_PROTOS */
#include <stdint.h>
#include <stddef.h>
extern uint32_t gcl_cuda_rs_container_classify(const uint8_t *buf, size_t len);
extern int32_t  gcl_cuda_rs_memcpy2d_ce_disjoint(uint64_t sd, uint64_t dd, uint64_t sp, uint64_t dp, uint64_t w, uint64_t h);
extern int32_t  gcl_cuda_rs_graph_check_node_ref(uint32_t magic, int32_t has_graph, uint32_t idx, uint32_t count, int32_t ptr_match);
extern int32_t  gcl_cuda_rs_graph_exec_kind_allowed(uint8_t orig_kind, uint8_t kind, uint32_t allowed_mask);
extern int32_t  gcl_cuda_rs_graph_validate_add_slot(int32_t has_graph, int32_t has_meta, uint32_t count, uint32_t max_nodes);

#endif /* GCL_WIN_COMPAT_H */
