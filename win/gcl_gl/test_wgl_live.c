/*
 * Win32 opengl32.dll live WGL probe + direct ICD GLCLTPROCTABLE validator.
 *
 * Usage:
 *   test_wgl_live.exe              - Probes live Win32 opengl32.dll (works on Native NVIDIA or gcl_wddm.sys)
 *   test_wgl_live.exe --direct-icd - Loads gcl_gl_icd.dll directly and validates Drv* exports & GLCLTPROCTABLE
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <GL/gl.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#pragma comment(lib, "opengl32.lib")
#pragma comment(lib, "gdi32.lib")
#pragma comment(lib, "user32.lib")

#ifndef GL_MAJOR_VERSION
#define GL_MAJOR_VERSION 0x821B
#endif
#ifndef GL_MINOR_VERSION
#define GL_MINOR_VERSION 0x821C
#endif

typedef uintptr_t DHGLRC;

typedef struct _GLCLTPROCTABLE {
    int  cEntries;
    PROC glDispatchTable[336];
} GLCLTPROCTABLE, *PGLCLTPROCTABLE;

typedef void (WINAPI *PFN_SETPROCTABLE)(PGLCLTPROCTABLE);

typedef BOOL            (WINAPI *PFN_DrvValidateVersion)(ULONG);
typedef VOID            (WINAPI *PFN_DrvSetCallbackProcs)(INT, PROC *);
typedef LONG            (WINAPI *PFN_DrvDescribePixelFormat)(HDC, INT, ULONG, PIXELFORMATDESCRIPTOR *);
typedef BOOL            (WINAPI *PFN_DrvSetPixelFormat)(HDC, LONG);
typedef DHGLRC          (WINAPI *PFN_DrvCreateContext)(HDC);
typedef DHGLRC          (WINAPI *PFN_DrvCreateLayerContext)(HDC, int);
typedef BOOL            (WINAPI *PFN_DrvDeleteContext)(DHGLRC);
typedef PGLCLTPROCTABLE (WINAPI *PFN_DrvSetContext)(HDC, DHGLRC, PFN_SETPROCTABLE);
typedef BOOL            (WINAPI *PFN_DrvReleaseContext)(DHGLRC);
typedef BOOL            (WINAPI *PFN_DrvSwapBuffers)(HDC);
typedef PROC            (WINAPI *PFN_DrvGetProcAddress)(LPCSTR);
typedef BOOL            (WINAPI *PFN_DrvPresentBuffers)(HDC, PVOID);

typedef const GLubyte *(APIENTRY *PFN_glGetString)(GLenum);
typedef GLenum         (APIENTRY *PFN_glGetError)(void);

static PGLCLTPROCTABLE g_captured_table = NULL;
static int g_callback_invocations = 0;

static void WINAPI mock_set_proc_table(PGLCLTPROCTABLE pTable) {
    g_captured_table = pTable;
    g_callback_invocations++;
}

static int run_direct_icd_validation(void) {
    HMODULE dll = LoadLibraryA("gcl_gl_icd.dll");
    if (!dll) {
        fprintf(stderr, "FAIL: LoadLibraryA(gcl_gl_icd.dll) failed (err=%lu)\n", GetLastError());
        return 1;
    }

    PFN_DrvValidateVersion     pDrvValidateVersion     = (PFN_DrvValidateVersion)GetProcAddress(dll, "DrvValidateVersion");
    PFN_DrvSetCallbackProcs    pDrvSetCallbackProcs    = (PFN_DrvSetCallbackProcs)GetProcAddress(dll, "DrvSetCallbackProcs");
    PFN_DrvDescribePixelFormat pDrvDescribePixelFormat = (PFN_DrvDescribePixelFormat)GetProcAddress(dll, "DrvDescribePixelFormat");
    PFN_DrvSetPixelFormat      pDrvSetPixelFormat      = (PFN_DrvSetPixelFormat)GetProcAddress(dll, "DrvSetPixelFormat");
    PFN_DrvCreateContext       pDrvCreateContext       = (PFN_DrvCreateContext)GetProcAddress(dll, "DrvCreateContext");
    PFN_DrvCreateLayerContext  pDrvCreateLayerContext  = (PFN_DrvCreateLayerContext)GetProcAddress(dll, "DrvCreateLayerContext");
    PFN_DrvDeleteContext       pDrvDeleteContext       = (PFN_DrvDeleteContext)GetProcAddress(dll, "DrvDeleteContext");
    PFN_DrvSetContext          pDrvSetContext          = (PFN_DrvSetContext)GetProcAddress(dll, "DrvSetContext");
    PFN_DrvReleaseContext      pDrvReleaseContext      = (PFN_DrvReleaseContext)GetProcAddress(dll, "DrvReleaseContext");
    PFN_DrvSwapBuffers         pDrvSwapBuffers         = (PFN_DrvSwapBuffers)GetProcAddress(dll, "DrvSwapBuffers");
    PFN_DrvGetProcAddress      pDrvGetProcAddress      = (PFN_DrvGetProcAddress)GetProcAddress(dll, "DrvGetProcAddress");
    PFN_DrvPresentBuffers      pDrvPresentBuffers      = (PFN_DrvPresentBuffers)GetProcAddress(dll, "DrvPresentBuffers");

    if (!pDrvValidateVersion || !pDrvSetCallbackProcs || !pDrvDescribePixelFormat ||
        !pDrvSetPixelFormat || !pDrvCreateContext || !pDrvCreateLayerContext ||
        !pDrvDeleteContext || !pDrvSetContext || !pDrvReleaseContext ||
        !pDrvSwapBuffers || !pDrvGetProcAddress || !pDrvPresentBuffers) {
        fprintf(stderr, "FAIL: One or more required Drv* exports missing from gcl_gl_icd.dll\n");
        FreeLibrary(dll);
        return 1;
    }

    if (!pDrvValidateVersion(0x00010000u)) {
        fprintf(stderr, "FAIL: DrvValidateVersion(0x00010000) returned FALSE\n");
        FreeLibrary(dll);
        return 1;
    }
    if (!pDrvValidateVersion(0x00001000u)) {
        fprintf(stderr, "FAIL: DrvValidateVersion(0x00001000) returned FALSE\n");
        FreeLibrary(dll);
        return 1;
    }
    if (pDrvValidateVersion(0)) {
        fprintf(stderr, "FAIL: DrvValidateVersion(0) unexpectedly returned TRUE\n");
        FreeLibrary(dll);
        return 1;
    }

    pDrvSetCallbackProcs(0, NULL);

    HDC dummy_hdc = (HDC)(uintptr_t)0x0000CAFE0001ULL;
    PIXELFORMATDESCRIPTOR pfd;
    memset(&pfd, 0, sizeof(pfd));
    LONG max_fmt = pDrvDescribePixelFormat(dummy_hdc, 1, sizeof(pfd), &pfd);
    if (max_fmt < 1) {
        fprintf(stderr, "FAIL: DrvDescribePixelFormat returned %ld\n", max_fmt);
        FreeLibrary(dll);
        return 1;
    }
    if (!pDrvSetPixelFormat(dummy_hdc, 1)) {
        fprintf(stderr, "FAIL: DrvSetPixelFormat returned FALSE\n");
        FreeLibrary(dll);
        return 1;
    }

    DHGLRC ctx = pDrvCreateContext(dummy_hdc);
    if (!ctx) {
        fprintf(stderr, "FAIL: DrvCreateContext returned 0\n");
        FreeLibrary(dll);
        return 1;
    }

    g_captured_table = NULL;
    g_callback_invocations = 0;
    PGLCLTPROCTABLE ret_tbl = pDrvSetContext(dummy_hdc, ctx, mock_set_proc_table);
    if (!ret_tbl || g_callback_invocations != 1 || g_captured_table != ret_tbl) {
        fprintf(stderr, "FAIL: DrvSetContext did not invoke PFN_SETPROCTABLE properly\n");
        pDrvDeleteContext(ctx);
        FreeLibrary(dll);
        return 1;
    }

    if (g_captured_table->cEntries != 336) {
        fprintf(stderr, "FAIL: cEntries=%d (expected 336)\n", g_captured_table->cEntries);
        pDrvReleaseContext(ctx);
        pDrvDeleteContext(ctx);
        FreeLibrary(dll);
        return 1;
    }

    /* Verify all 19 Windows 11 opengl32.dll GLDISPATCHTABLE slots match exported gl* entrypoints */
    static const struct { int slot; const char *name; } required_slots[] = {
        { 183, "glTexImage2D" },
        { 203, "glClear" },
        { 206, "glClearColor" },
        { 208, "glClearDepth" },
        { 216, "glFinish" },
        { 217, "glFlush" },
        { 256, "glReadPixels" },
        { 261, "glGetError" },
        { 263, "glGetIntegerv" },
        { 275, "glGetString" },
        { 281, "glGetTexImage" },
        { 305, "glViewport" },
        { 307, "glBindTexture" },
        { 310, "glDrawArrays" },
        { 311, "glDrawElements" },
        { 327, "glDeleteTextures" },
        { 328, "glGenTextures" },
        { 330, "glIsTexture" },
        { 333, "glTexSubImage2D" }
    };
    for (size_t i = 0; i < sizeof(required_slots) / sizeof(required_slots[0]); ++i) {
        int s = required_slots[i].slot;
        PROC expected = GetProcAddress(dll, required_slots[i].name);
        if (!expected || g_captured_table->glDispatchTable[s] != expected) {
            fprintf(stderr, "FAIL: glDispatchTable[%d] (%s) mismatch (got=%p expected=%p)\n",
                    s, required_slots[i].name,
                    (void *)g_captured_table->glDispatchTable[s], (void *)expected);
            pDrvReleaseContext(ctx);
            pDrvDeleteContext(ctx);
            FreeLibrary(dll);
            return 1;
        }
    }

    PFN_glGetString pglGetString = (PFN_glGetString)g_captured_table->glDispatchTable[275];
    const char *ver = (const char *)pglGetString(GL_VERSION);
    const char *ren = (const char *)pglGetString(GL_RENDERER);
    const char *ven = (const char *)pglGetString(GL_VENDOR);
    printf("ICD_VENDOR: %s\n", ven ? ven : "(null)");
    printf("ICD_RENDERER: %s\n", ren ? ren : "(null)");
    printf("ICD_VERSION: %s\n", ver ? ver : "(null)");

    if (!ver || strncmp(ver, "4.5.0 GCL6", 10) != 0) {
        fprintf(stderr, "FAIL: glDispatchTable[275](GL_VERSION) returned '%s', expected prefix '4.5.0 GCL6'\n",
                ver ? ver : "(null)");
        pDrvReleaseContext(ctx);
        pDrvDeleteContext(ctx);
        FreeLibrary(dll);
        return 1;
    }

    PFN_glGetError pglGetError = (PFN_glGetError)g_captured_table->glDispatchTable[261];
    if (pglGetError() != GL_NO_ERROR) {
        fprintf(stderr, "FAIL: glDispatchTable[261](glGetError) != GL_NO_ERROR\n");
        pDrvReleaseContext(ctx);
        pDrvDeleteContext(ctx);
        FreeLibrary(dll);
        return 1;
    }

    if (!pDrvPresentBuffers(dummy_hdc, NULL)) {
        fprintf(stderr, "FAIL: DrvPresentBuffers returned FALSE\n");
        pDrvReleaseContext(ctx);
        pDrvDeleteContext(ctx);
        FreeLibrary(dll);
        return 1;
    }

    /* Verify DrvSwapBuffers performs a real HDC DIB blit on a live memory DC */
    {
        typedef void (APIENTRY *PFN_glViewport)(GLint, GLint, GLsizei, GLsizei);
        typedef void (APIENTRY *PFN_glClearColor)(float, float, float, float);
        typedef void (APIENTRY *PFN_glClear)(GLbitfield);
        PFN_glViewport   pglViewport   = (PFN_glViewport)g_captured_table->glDispatchTable[305];
        PFN_glClearColor pglClearColor = (PFN_glClearColor)g_captured_table->glDispatchTable[206];
        PFN_glClear      pglClear      = (PFN_glClear)g_captured_table->glDispatchTable[203];

        BITMAPINFO bmi;
        memset(&bmi, 0, sizeof(bmi));
        bmi.bmiHeader.biSize        = sizeof(BITMAPINFOHEADER);
        bmi.bmiHeader.biWidth       = 64;
        bmi.bmiHeader.biHeight      = 64;
        bmi.bmiHeader.biPlanes      = 1;
        bmi.bmiHeader.biBitCount    = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        void *dib_bits = NULL;
        HDC mem_dc = CreateCompatibleDC(NULL);
        HBITMAP dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &dib_bits, NULL, 0);
        if (!mem_dc || !dib || !dib_bits) {
            fprintf(stderr, "FAIL: CreateDIBSection for DrvSwapBuffers blit test failed\n");
            if (dib) DeleteObject(dib);
            if (mem_dc) DeleteDC(mem_dc);
            pDrvReleaseContext(ctx);
            pDrvDeleteContext(ctx);
            FreeLibrary(dll);
            return 1;
        }
        HGDIOBJ old_bmp = SelectObject(mem_dc, dib);
        memset(dib_bits, 0, 64u * 64u * 4u);

        pglViewport(0, 0, 64, 64);
        pglClearColor(0.2f, 0.6f, 0.9f, 1.0f);
        pglClear(GL_COLOR_BUFFER_BIT);
        if (!pDrvSwapBuffers(mem_dc)) {
            fprintf(stderr, "FAIL: DrvSwapBuffers(mem_dc) returned FALSE\n");
            SelectObject(mem_dc, old_bmp);
            DeleteObject(dib);
            DeleteDC(mem_dc);
            pDrvReleaseContext(ctx);
            pDrvDeleteContext(ctx);
            FreeLibrary(dll);
            return 1;
        }
        const uint8_t *px = (const uint8_t *)dib_bits + ((32u * 64u + 32u) * 4u);
        int b = (int)px[0], g = (int)px[1], r = (int)px[2];
        printf("WGL_SWAP_BLIT_PIXEL: R=%d G=%d B=%d\n", r, g, b);
        SelectObject(mem_dc, old_bmp);
        DeleteObject(dib);
        DeleteDC(mem_dc);
        if (abs(r - 51) > 4 || abs(g - 153) > 4 || abs(b - 230) > 4) {
            fprintf(stderr, "FAIL: DrvSwapBuffers did not blit expected clear color (got R=%d G=%d B=%d)\n", r, g, b);
            pDrvReleaseContext(ctx);
            pDrvDeleteContext(ctx);
            FreeLibrary(dll);
            return 1;
        }
        printf("WGL_SWAP_BLIT_PASS\n");
    }

    pDrvReleaseContext(ctx);
    pDrvDeleteContext(ctx);
    FreeLibrary(dll);
    printf("WGL_ICD_PROCTABLE_PASS\n");
    return 0;
}

static int run_live_wgl_probe(void) {
    const char *cls_name = "GclWglLiveProbeClass";
    WNDCLASSA wc;
    memset(&wc, 0, sizeof(wc));
    wc.style = CS_OWNDC;
    wc.lpfnWndProc = DefWindowProcA;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = cls_name;

    if (!RegisterClassA(&wc)) {
        fprintf(stderr, "FAIL: RegisterClassA failed (err=%lu)\n", GetLastError());
        return 1;
    }

    HWND hwnd = CreateWindowExA(
        0, cls_name, "GCL WGL Live Probe",
        WS_POPUP, 0, 0, 64, 64,
        NULL, NULL, wc.hInstance, NULL
    );
    if (!hwnd) {
        fprintf(stderr, "FAIL: CreateWindowExA failed (err=%lu)\n", GetLastError());
        UnregisterClassA(cls_name, wc.hInstance);
        return 1;
    }

    HDC hdc = GetDC(hwnd);
    if (!hdc) {
        fprintf(stderr, "FAIL: GetDC failed\n");
        DestroyWindow(hwnd);
        UnregisterClassA(cls_name, wc.hInstance);
        return 1;
    }

    PIXELFORMATDESCRIPTOR pfd;
    memset(&pfd, 0, sizeof(pfd));
    pfd.nSize = sizeof(pfd);
    pfd.nVersion = 1;
    pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
    pfd.iPixelType = PFD_TYPE_RGBA;
    pfd.cColorBits = 32;
    pfd.cDepthBits = 24;
    pfd.cStencilBits = 8;
    pfd.iLayerType = PFD_MAIN_PLANE;

    int pf = ChoosePixelFormat(hdc, &pfd);
    if (pf == 0) {
        fprintf(stderr, "FAIL: ChoosePixelFormat failed (err=%lu)\n", GetLastError());
        ReleaseDC(hwnd, hdc);
        DestroyWindow(hwnd);
        UnregisterClassA(cls_name, wc.hInstance);
        return 1;
    }
    if (!SetPixelFormat(hdc, pf, &pfd)) {
        fprintf(stderr, "FAIL: SetPixelFormat(%d) failed (err=%lu)\n", pf, GetLastError());
        ReleaseDC(hwnd, hdc);
        DestroyWindow(hwnd);
        UnregisterClassA(cls_name, wc.hInstance);
        return 1;
    }

    HGLRC hglrc = wglCreateContext(hdc);
    if (!hglrc) {
        fprintf(stderr, "FAIL: wglCreateContext failed (err=%lu)\n", GetLastError());
        ReleaseDC(hwnd, hdc);
        DestroyWindow(hwnd);
        UnregisterClassA(cls_name, wc.hInstance);
        return 1;
    }

    if (!wglMakeCurrent(hdc, hglrc)) {
        fprintf(stderr, "FAIL: wglMakeCurrent failed (err=%lu)\n", GetLastError());
        wglDeleteContext(hglrc);
        ReleaseDC(hwnd, hdc);
        DestroyWindow(hwnd);
        UnregisterClassA(cls_name, wc.hInstance);
        return 1;
    }

    const char *vendor   = (const char *)glGetString(GL_VENDOR);
    const char *renderer = (const char *)glGetString(GL_RENDERER);
    const char *version  = (const char *)glGetString(GL_VERSION);

    printf("WGL_VENDOR: %s\n", vendor ? vendor : "(null)");
    printf("WGL_RENDERER: %s\n", renderer ? renderer : "(null)");
    printf("WGL_VERSION: %s\n", version ? version : "(null)");

    GLint major = 0, minor = 0;
    glGetIntegerv(GL_MAJOR_VERSION, &major);
    glGetIntegerv(GL_MINOR_VERSION, &minor);
    if (major == 0 && version != NULL) {
        sscanf(version, "%d.%d", &major, &minor);
    }
    printf("WGL_GL_MAJOR_MINOR: %d.%d\n", major, minor);

    PROC pCreateCtxAttribs = wglGetProcAddress("wglCreateContextAttribsARB");
    printf("WGL_CREATE_CONTEXT_ATTRIBS_ARB: %s\n", pCreateCtxAttribs ? "OK" : "NULL");

    int ok = 1;
    if (!version || major < 4) {
        fprintf(stderr, "FAIL: Expected GL_MAJOR_VERSION >= 4, got %d.%d (%s)\n",
                major, minor, version ? version : "(null)");
        ok = 0;
    }
    if (!pCreateCtxAttribs) {
        fprintf(stderr, "FAIL: wglGetProcAddress(\"wglCreateContextAttribsARB\") returned NULL\n");
        ok = 0;
    }

    wglMakeCurrent(NULL, NULL);
    wglDeleteContext(hglrc);
    ReleaseDC(hwnd, hdc);
    DestroyWindow(hwnd);
    UnregisterClassA(cls_name, wc.hInstance);

    if (!ok) {
        return 1;
    }
    printf("TEST_WGL_LIVE_PASS\n");
    return 0;
}

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "--direct-icd") == 0) {
        return run_direct_icd_validation();
    }
    return run_live_wgl_probe();
}
