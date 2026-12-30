/*
 * GCL6 OpenGL 4.5 Quadro CAD Wireframe & Two-Sided Lighting Benchmark
 *
 * Standalone Win32 WGL benchmark measuring the 4 canonical Quadro vs GeForce
 * CAD viewport workloads on a 1280x720 RGBA8 + DEPTH24_STENCIL8 target:
 *   1. baseline_flat_tris
 *   2. smooth_lines_GL_LINE_SMOOTH
 *   3. twosided_lit_GL_LIGHT_MODEL_TWO_SIDE
 *   4. cad_twosided_smooth_wire
 *
 * Verifies non-black rendered pixels via glReadPixels for every workload.
 * Build:
 *   cl.exe /nologo /O2 test_gl_quadro_cad.c opengl32.lib gdi32.lib user32.lib
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <GL/gl.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Hint Windows/NVIDIA hybrid-GPU OpenGL loader to bind the discrete NVIDIA GPU */
__declspec(dllexport) DWORD NvOptimusEnablement = 0x00000001;
__declspec(dllexport) int AmdPowerXpressRequestHighPerformance = 1;

#ifndef GL_ARRAY_BUFFER
#define GL_ARRAY_BUFFER 0x8892
#endif
#ifndef GL_STATIC_DRAW
#define GL_STATIC_DRAW 0x88E4
#endif
#ifndef GL_FRAMEBUFFER
#define GL_FRAMEBUFFER 0x8D40
#endif
#ifndef GL_RENDERBUFFER
#define GL_RENDERBUFFER 0x8D41
#endif
#ifndef GL_COLOR_ATTACHMENT0
#define GL_COLOR_ATTACHMENT0 0x8CE0
#endif
#ifndef GL_DEPTH_STENCIL_ATTACHMENT
#define GL_DEPTH_STENCIL_ATTACHMENT 0x821A
#endif
#ifndef GL_DEPTH24_STENCIL8
#define GL_DEPTH24_STENCIL8 0x88F0
#endif
#ifndef GL_FRAMEBUFFER_COMPLETE
#define GL_FRAMEBUFFER_COMPLETE 0x8CD5
#endif
#ifndef GL_RGBA8
#define GL_RGBA8 0x8058
#endif
#ifndef GL_LIGHT_MODEL_TWO_SIDE
#define GL_LIGHT_MODEL_TWO_SIDE 0x0B52
#endif
#ifndef GL_LINE_SMOOTH
#define GL_LINE_SMOOTH 0x0B20
#endif
#ifndef GL_LINE_SMOOTH_HINT
#define GL_LINE_SMOOTH_HINT 0x0C52
#endif
#ifndef GL_POLYGON_OFFSET_FILL
#define GL_POLYGON_OFFSET_FILL 0x8037
#endif

typedef ptrdiff_t GLsizeiptr;
typedef void (APIENTRY *PFN_glGenBuffers)(GLsizei, GLuint *);
typedef void (APIENTRY *PFN_glBindBuffer)(GLenum, GLuint);
typedef void (APIENTRY *PFN_glBufferData)(GLenum, GLsizeiptr, const void *, GLenum);
typedef void (APIENTRY *PFN_glDeleteBuffers)(GLsizei, const GLuint *);
typedef void (APIENTRY *PFN_glGenFramebuffers)(GLsizei, GLuint *);
typedef void (APIENTRY *PFN_glBindFramebuffer)(GLenum, GLuint);
typedef void (APIENTRY *PFN_glFramebufferRenderbuffer)(GLenum, GLenum, GLenum, GLuint);
typedef GLenum (APIENTRY *PFN_glCheckFramebufferStatus)(GLenum);
typedef void (APIENTRY *PFN_glDeleteFramebuffers)(GLsizei, const GLuint *);
typedef void (APIENTRY *PFN_glGenRenderbuffers)(GLsizei, GLuint *);
typedef void (APIENTRY *PFN_glBindRenderbuffer)(GLenum, GLuint);
typedef void (APIENTRY *PFN_glRenderbufferStorage)(GLenum, GLenum, GLsizei, GLsizei);
typedef void (APIENTRY *PFN_glDeleteRenderbuffers)(GLsizei, const GLuint *);
typedef BOOL (WINAPI *PFN_wglSwapIntervalEXT)(int);

static PFN_glGenBuffers p_glGenBuffers;
static PFN_glBindBuffer p_glBindBuffer;
static PFN_glBufferData p_glBufferData;
static PFN_glDeleteBuffers p_glDeleteBuffers;
static PFN_glGenFramebuffers p_glGenFramebuffers;
static PFN_glBindFramebuffer p_glBindFramebuffer;
static PFN_glFramebufferRenderbuffer p_glFramebufferRenderbuffer;
static PFN_glCheckFramebufferStatus p_glCheckFramebufferStatus;
static PFN_glDeleteFramebuffers p_glDeleteFramebuffers;
static PFN_glGenRenderbuffers p_glGenRenderbuffers;
static PFN_glBindRenderbuffer p_glBindRenderbuffer;
static PFN_glRenderbufferStorage p_glRenderbufferStorage;
static PFN_glDeleteRenderbuffers p_glDeleteRenderbuffers;
static PFN_wglSwapIntervalEXT p_wglSwapIntervalEXT;

typedef struct CadVert {
    float px, py, pz;
    float nx, ny, nz;
    float r, g, b;
} CadVert;

static double now_sec(void) {
    static LARGE_INTEGER freq = {0};
    LARGE_INTEGER cnt;
    if (freq.QuadPart == 0) QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&cnt);
    return (double)cnt.QuadPart / (double)freq.QuadPart;
}

static void load_gl_procs(void) {
    p_glGenBuffers = (PFN_glGenBuffers)wglGetProcAddress("glGenBuffers");
    p_glBindBuffer = (PFN_glBindBuffer)wglGetProcAddress("glBindBuffer");
    p_glBufferData = (PFN_glBufferData)wglGetProcAddress("glBufferData");
    p_glDeleteBuffers = (PFN_glDeleteBuffers)wglGetProcAddress("glDeleteBuffers");
    p_glGenFramebuffers = (PFN_glGenFramebuffers)wglGetProcAddress("glGenFramebuffers");
    p_glBindFramebuffer = (PFN_glBindFramebuffer)wglGetProcAddress("glBindFramebuffer");
    p_glFramebufferRenderbuffer = (PFN_glFramebufferRenderbuffer)wglGetProcAddress("glFramebufferRenderbuffer");
    p_glCheckFramebufferStatus = (PFN_glCheckFramebufferStatus)wglGetProcAddress("glCheckFramebufferStatus");
    p_glDeleteFramebuffers = (PFN_glDeleteFramebuffers)wglGetProcAddress("glDeleteFramebuffers");
    p_glGenRenderbuffers = (PFN_glGenRenderbuffers)wglGetProcAddress("glGenRenderbuffers");
    p_glBindRenderbuffer = (PFN_glBindRenderbuffer)wglGetProcAddress("glBindRenderbuffer");
    p_glRenderbufferStorage = (PFN_glRenderbufferStorage)wglGetProcAddress("glRenderbufferStorage");
    p_glDeleteRenderbuffers = (PFN_glDeleteRenderbuffers)wglGetProcAddress("glDeleteRenderbuffers");
    p_wglSwapIntervalEXT = (PFN_wglSwapIntervalEXT)wglGetProcAddress("wglSwapIntervalEXT");
}

static void build_cad_torus_mesh(
    int rings,
    int segs,
    CadVert **out_tris,
    size_t *out_tri_verts,
    CadVert **out_lines,
    size_t *out_line_verts
) {
    const float R = 1.15f;
    const float r_base = 0.42f;
    const float pi2 = 6.28318530718f;

    size_t n_quads = (size_t)rings * (size_t)segs;
    size_t tri_verts = n_quads * 6u;
    size_t line_verts = n_quads * 4u; /* 2 edges per quad */

    CadVert *tris = (CadVert *)malloc(tri_verts * sizeof(CadVert));
    CadVert *lines = (CadVert *)malloc(line_verts * sizeof(CadVert));
    if (!tris || !lines) {
        fprintf(stderr, "FATAL: OOM allocating CAD mesh\n");
        exit(2);
    }

    size_t ti = 0;
    size_t li = 0;

    for (int i = 0; i < rings; ++i) {
        float u0 = pi2 * (float)i / (float)rings;
        float u1 = pi2 * (float)(i + 1) / (float)rings;
        for (int j = 0; j < segs; ++j) {
            float v0 = pi2 * (float)j / (float)segs;
            float v1 = pi2 * (float)(j + 1) / (float)segs;

            float us[4] = { u0, u1, u1, u0 };
            float vs[4] = { v0, v0, v1, v1 };
            CadVert q[4];
            for (int k = 0; k < 4; ++k) {
                float cu = cosf(us[k]), su = sinf(us[k]);
                float cv = cosf(vs[k]), sv = sinf(vs[k]);
                /* Subtle machined gear-flute modulation for authentic CAD silhouette */
                float flute = 1.0f + 0.08f * sinf(12.0f * us[k]) * cosf(6.0f * vs[k]);
                float r = r_base * flute;
                float rad = R + r * cv;
                q[k].px = rad * cu;
                q[k].py = r * sv;
                q[k].pz = rad * su;
                q[k].nx = cv * cu;
                q[k].ny = sv;
                q[k].nz = cv * su;
                q[k].r = 0.25f + 0.55f * (0.5f + 0.5f * cu);
                q[k].g = 0.45f + 0.40f * (0.5f + 0.5f * sv);
                q[k].b = 0.65f + 0.30f * (0.5f + 0.5f * su);
            }

            /* Two triangles per quad */
            tris[ti++] = q[0];
            tris[ti++] = q[1];
            tris[ti++] = q[2];
            tris[ti++] = q[0];
            tris[ti++] = q[2];
            tris[ti++] = q[3];

            /* Wireframe iso-lines (u-edge + v-edge) */
            CadVert e0 = q[0], e1 = q[1], e3 = q[3];
            e0.r = 0.15f; e0.g = 0.85f; e0.b = 1.00f;
            e1.r = 0.15f; e1.g = 0.85f; e1.b = 1.00f;
            e3.r = 0.95f; e3.g = 0.80f; e3.b = 0.25f;
            lines[li++] = e0;
            lines[li++] = e1;
            lines[li++] = e0;
            lines[li++] = e3;
        }
    }

    *out_tris = tris;
    *out_tri_verts = ti;
    *out_lines = lines;
    *out_line_verts = li;
}

static void setup_perspective(int w, int h) {
    float aspect = (h > 0) ? ((float)w / (float)h) : 1.7777f;
    float fovy_rad = 45.0f * 3.14159265f / 180.0f;
    float f = 1.0f / tanf(fovy_rad * 0.5f);
    float znear = 0.1f, zfar = 50.0f;
    float m[16] = {0};
    m[0] = f / aspect;
    m[5] = f;
    m[10] = (zfar + znear) / (znear - zfar);
    m[11] = -1.0f;
    m[14] = (2.0f * zfar * znear) / (znear - zfar);
    glMatrixMode(GL_PROJECTION);
    glLoadMatrixf(m);
    glMatrixMode(GL_MODELVIEW);
}

static void bind_cad_array(GLuint vbo, const CadVert *cpu_ptr) {
    const uint8_t *base = NULL;
    if (p_glBindBuffer && vbo != 0) {
        p_glBindBuffer(GL_ARRAY_BUFFER, vbo);
        base = NULL;
    } else {
        base = (const uint8_t *)cpu_ptr;
    }
    glEnableClientState(GL_VERTEX_ARRAY);
    glEnableClientState(GL_NORMAL_ARRAY);
    glEnableClientState(GL_COLOR_ARRAY);
    glVertexPointer(3, GL_FLOAT, (GLsizei)sizeof(CadVert), base + 0);
    glNormalPointer(GL_FLOAT, (GLsizei)sizeof(CadVert), base + 3 * sizeof(float));
    glColorPointer(3, GL_FLOAT, (GLsizei)sizeof(CadVert), base + 6 * sizeof(float));
}

static size_t verify_nonblack_pixels(int w, int h, uint8_t *rgba_buf) {
    glPixelStorei(GL_PACK_ALIGNMENT, 1);
    glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, rgba_buf);
    size_t total = (size_t)w * (size_t)h;
    size_t nonblack = 0;
    for (size_t i = 0; i < total; ++i) {
        uint8_t r = rgba_buf[i * 4 + 0];
        uint8_t g = rgba_buf[i * 4 + 1];
        uint8_t b = rgba_buf[i * 4 + 2];
        if (r > 2 || g > 2 || b > 2) {
            nonblack++;
        }
    }
    return nonblack;
}

typedef enum CadWorkloadKind {
    WL_BASELINE_FLAT_TRIS = 0,
    WL_SMOOTH_LINES = 1,
    WL_TWOSIDED_LIT = 2,
    WL_CAD_TWOSIDED_SMOOTH_WIRE = 3,
} CadWorkloadKind;

static int run_workload(
    const char *name,
    CadWorkloadKind kind,
    int w,
    int h,
    HDC hdc,
    int use_fbo,
    GLuint tri_vbo,
    const CadVert *tri_cpu,
    GLsizei tri_verts,
    GLuint line_vbo,
    const CadVert *line_cpu,
    GLsizei line_verts,
    uint8_t *readback_buf,
    double target_seconds
) {
    const float light_pos[4] = { 2.5f, 3.5f, 4.0f, 0.0f };
    const float light_diff[4] = { 0.95f, 0.95f, 0.95f, 1.0f };
    const float light_amb[4] = { 0.20f, 0.22f, 0.25f, 1.0f };
    const float light_spec[4] = { 0.60f, 0.60f, 0.65f, 1.0f };

    glViewport(0, 0, w, h);
    setup_perspective(w, h);
    glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
    glClearDepth(1.0);
    glEnable(GL_DEPTH_TEST);
    glDisable(GL_CULL_FACE);
    glDisable(GL_POLYGON_OFFSET_FILL);
    glPolygonMode(GL_FRONT_AND_BACK, GL_FILL);
    glDisable(GL_LIGHTING);
    glDisable(GL_LIGHT0);
    glDisable(GL_COLOR_MATERIAL);
    glDisable(GL_LINE_SMOOTH);
    glDisable(GL_BLEND);
    glLineWidth(1.0f);
    glLightModeli(GL_LIGHT_MODEL_TWO_SIDE, GL_FALSE);

    if (kind == WL_SMOOTH_LINES || kind == WL_CAD_TWOSIDED_SMOOTH_WIRE) {
        glEnable(GL_LINE_SMOOTH);
        glHint(GL_LINE_SMOOTH_HINT, GL_NICEST);
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        glLineWidth(kind == WL_SMOOTH_LINES ? 1.5f : 1.25f);
    }
    if (kind == WL_TWOSIDED_LIT || kind == WL_CAD_TWOSIDED_SMOOTH_WIRE) {
        glEnable(GL_LIGHTING);
        glEnable(GL_LIGHT0);
        glEnable(GL_COLOR_MATERIAL);
        glColorMaterial(GL_FRONT_AND_BACK, GL_AMBIENT_AND_DIFFUSE);
        glLightfv(GL_LIGHT0, GL_POSITION, light_pos);
        glLightfv(GL_LIGHT0, GL_DIFFUSE, light_diff);
        glLightfv(GL_LIGHT0, GL_AMBIENT, light_amb);
        glLightfv(GL_LIGHT0, GL_SPECULAR, light_spec);
        glLightModeli(GL_LIGHT_MODEL_TWO_SIDE, GL_TRUE);
    }

    const int warmup_frames = 10;
    int frames = 0;
    double t0 = 0.0;
    double elapsed = 0.0;

    for (int iter = 0; ; ++iter) {
        if (iter == warmup_frames) {
            glFinish();
            t0 = now_sec();
        }

        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        glLoadIdentity();
        glTranslatef(0.0f, 0.0f, -3.6f);
        glRotatef(28.0f + 0.35f * (float)(iter % 720), 1.0f, 0.0f, 0.0f);
        glRotatef(0.55f * (float)(iter % 720), 0.0f, 1.0f, 0.0f);

        if (kind == WL_BASELINE_FLAT_TRIS || kind == WL_TWOSIDED_LIT) {
            bind_cad_array(tri_vbo, tri_cpu);
            glDrawArrays(GL_TRIANGLES, 0, tri_verts);
        } else if (kind == WL_SMOOTH_LINES) {
            bind_cad_array(line_vbo, line_cpu);
            glDrawArrays(GL_LINES, 0, line_verts);
        } else {
            /* Classic Quadro CAD shaded + smooth wireframe overlay pass */
            glEnable(GL_POLYGON_OFFSET_FILL);
            glPolygonOffset(1.0f, 1.0f);
            glPolygonMode(GL_FRONT_AND_BACK, GL_FILL);
            bind_cad_array(tri_vbo, tri_cpu);
            glDrawArrays(GL_TRIANGLES, 0, tri_verts);
            glDisable(GL_POLYGON_OFFSET_FILL);

            glDisable(GL_LIGHTING);
            bind_cad_array(line_vbo, line_cpu);
            glDrawArrays(GL_LINES, 0, line_verts);
            glEnable(GL_LIGHTING);
        }

        if (!use_fbo) {
            SwapBuffers(hdc);
        }

        if (iter >= warmup_frames) {
            frames++;
            if ((frames & 15) == 0) {
                glFinish();
                elapsed = now_sec() - t0;
                if (elapsed >= target_seconds && frames >= 32) {
                    break;
                }
            }
        }
    }

    glFinish();
    elapsed = now_sec() - t0;
    double fps = (elapsed > 0.0) ? ((double)frames / elapsed) : 0.0;
    double ms = (frames > 0) ? (1000.0 * elapsed / (double)frames) : 0.0;

    size_t nonblack = verify_nonblack_pixels(w, h, readback_buf);
    size_t total_px = (size_t)w * (size_t)h;
    double pct = 100.0 * (double)nonblack / (double)total_px;
    GLenum err = glGetError();
    int pass = (nonblack > 1000 && err == GL_NO_ERROR);

    printf("WORKLOAD %-38s | FPS=%9.2f | ms=%7.3f | frames=%5d | nonblack=%7zu (%.2f%%) | glErr=0x%04X | %s\n",
           name, fps, ms, frames, nonblack, pct, (unsigned)err, pass ? "PASS" : "FAIL");
    fflush(stdout);
    return pass ? 0 : 1;
}

static LRESULT CALLBACK bench_wndproc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    return DefWindowProcA(hwnd, msg, wp, lp);
}

typedef uintptr_t DHGLRC;
typedef struct _GLCLTPROCTABLE { int cEntries; PROC glDispatchTable[336]; } GLCLTPROCTABLE, *PGLCLTPROCTABLE;
typedef void (WINAPI *PFN_SETPROCTABLE)(PGLCLTPROCTABLE);
static PGLCLTPROCTABLE g_icd_tbl = NULL;
static void WINAPI icd_set_proc_table(PGLCLTPROCTABLE t) { g_icd_tbl = t; }

static int run_direct_icd_cad_verify(const char *dll_path) {
    HMODULE dll = LoadLibraryA(dll_path);
    if (!dll) {
        fprintf(stderr, "FAIL: LoadLibraryA(%s) failed (%lu)\n", dll_path, (unsigned long)GetLastError());
        return 1;
    }
    typedef DHGLRC (WINAPI *PFN_DrvCreateContext)(HDC);
    typedef BOOL (WINAPI *PFN_DrvDeleteContext)(DHGLRC);
    typedef PGLCLTPROCTABLE (WINAPI *PFN_DrvSetContext)(HDC, DHGLRC, PFN_SETPROCTABLE);
    typedef BOOL (WINAPI *PFN_DrvReleaseContext)(DHGLRC);
    typedef BOOL (WINAPI *PFN_DrvSetPixelFormat)(HDC, LONG);
    typedef PROC (WINAPI *PFN_DrvGetProcAddress)(LPCSTR);

    PFN_DrvCreateContext pCreate = (PFN_DrvCreateContext)GetProcAddress(dll, "DrvCreateContext");
    PFN_DrvDeleteContext pDelete = (PFN_DrvDeleteContext)GetProcAddress(dll, "DrvDeleteContext");
    PFN_DrvSetContext pSetCtx = (PFN_DrvSetContext)GetProcAddress(dll, "DrvSetContext");
    PFN_DrvReleaseContext pRelCtx = (PFN_DrvReleaseContext)GetProcAddress(dll, "DrvReleaseContext");
    PFN_DrvSetPixelFormat pSetPf = (PFN_DrvSetPixelFormat)GetProcAddress(dll, "DrvSetPixelFormat");
    PFN_DrvGetProcAddress pGetProc = (PFN_DrvGetProcAddress)GetProcAddress(dll, "DrvGetProcAddress");
    if (!pCreate || !pDelete || !pSetCtx || !pRelCtx || !pSetPf || !pGetProc) {
        fprintf(stderr, "FAIL: missing Drv* exports in %s\n", dll_path);
        FreeLibrary(dll);
        return 1;
    }

    HDC fake_hdc = (HDC)(uintptr_t)0xCAFE1234ULL;
    pSetPf(fake_hdc, 1);
    DHGLRC ctx = pCreate(fake_hdc);
    g_icd_tbl = NULL;
    PGLCLTPROCTABLE tbl = pSetCtx(fake_hdc, ctx, icd_set_proc_table);
    if (!ctx || !tbl || tbl->cEntries < 336) {
        fprintf(stderr, "FAIL: DrvSetContext failed\n");
        FreeLibrary(dll);
        return 1;
    }

    typedef const GLubyte *(APIENTRY *PFN_glGetString)(GLenum);
    typedef GLenum (APIENTRY *PFN_glGetError)(void);
    typedef void (APIENTRY *PFN_glViewport)(GLint, GLint, GLsizei, GLsizei);
    typedef void (APIENTRY *PFN_glClearColor)(float, float, float, float);
    typedef void (APIENTRY *PFN_glClear)(GLbitfield);
    typedef void (APIENTRY *PFN_glEnable)(GLenum);
    typedef void (APIENTRY *PFN_glDisable)(GLenum);
    typedef GLboolean (APIENTRY *PFN_glIsEnabled)(GLenum);
    typedef void (APIENTRY *PFN_glLightModeli)(GLenum, GLint);
    typedef void (APIENTRY *PFN_glPolygonMode)(GLenum, GLenum);
    typedef void (APIENTRY *PFN_glLineWidth)(float);
    typedef void (APIENTRY *PFN_glHint)(GLenum, GLenum);
    typedef void (APIENTRY *PFN_glGetIntegerv)(GLenum, GLint *);
    typedef void (APIENTRY *PFN_glDrawArrays)(GLenum, GLint, GLsizei);
    typedef void (APIENTRY *PFN_glReadPixels)(GLint, GLint, GLsizei, GLsizei, GLenum, GLenum, void *);

    PFN_glHint         f_hint      = (PFN_glHint)tbl->glDispatchTable[158];
    PFN_glLightModeli  f_lm_i      = (PFN_glLightModeli)tbl->glDispatchTable[165];
    PFN_glLineWidth    f_lw        = (PFN_glLineWidth)tbl->glDispatchTable[168];
    PFN_glPolygonMode  f_pmode     = (PFN_glPolygonMode)tbl->glDispatchTable[174];
    PFN_glClear        f_clear     = (PFN_glClear)tbl->glDispatchTable[203];
    PFN_glClearColor   f_clear_col = (PFN_glClearColor)tbl->glDispatchTable[206];
    PFN_glDisable      f_disable   = (PFN_glDisable)tbl->glDispatchTable[214];
    PFN_glEnable       f_enable    = (PFN_glEnable)tbl->glDispatchTable[215];
    PFN_glReadPixels   f_readpx    = (PFN_glReadPixels)tbl->glDispatchTable[256];
    PFN_glGetError     f_geterr    = (PFN_glGetError)tbl->glDispatchTable[261];
    PFN_glGetIntegerv  f_getiv     = (PFN_glGetIntegerv)tbl->glDispatchTable[263];
    PFN_glGetString    f_getstr    = (PFN_glGetString)tbl->glDispatchTable[275];
    PFN_glIsEnabled    f_isenabled = (PFN_glIsEnabled)tbl->glDispatchTable[286];
    PFN_glViewport     f_vp        = (PFN_glViewport)tbl->glDispatchTable[305];
    PFN_glDrawArrays   f_draw      = (PFN_glDrawArrays)tbl->glDispatchTable[310];

    printf("DIRECT_ICD_VENDOR  : %s\n", (const char *)f_getstr(GL_VENDOR));
    printf("DIRECT_ICD_RENDERER: %s\n", (const char *)f_getstr(GL_RENDERER));
    printf("DIRECT_ICD_VERSION : %s\n", (const char *)f_getstr(GL_VERSION));

    int w = 256, h = 256;
    uint8_t *rgba = (uint8_t *)calloc((size_t)w * (size_t)h * 4u, 1);
    f_vp(0, 0, w, h);
    f_clear_col(0.0f, 0.0f, 0.0f, 1.0f);

    int fails = 0;
    const char *names[4] = {
        "baseline_flat_tris",
        "smooth_lines_GL_LINE_SMOOTH",
        "twosided_lit_GL_LIGHT_MODEL_TWO_SIDE",
        "cad_twosided_smooth_wire"
    };
    for (int k = 0; k < 4; ++k) {
        f_disable(GL_LINE_SMOOTH);
        f_disable(GL_LIGHTING);
        f_lm_i(GL_LIGHT_MODEL_TWO_SIDE, 0);
        f_pmode(GL_FRONT_AND_BACK, GL_FILL);
        f_lw(1.0f);
        if (k == 1 || k == 3) {
            f_enable(GL_LINE_SMOOTH);
            f_hint(GL_LINE_SMOOTH_HINT, GL_NICEST);
            f_lw(1.5f);
        }
        if (k == 2 || k == 3) {
            f_enable(GL_LIGHTING);
            f_lm_i(GL_LIGHT_MODEL_TWO_SIDE, 1);
        }
        if (k == 3) {
            f_pmode(GL_FRONT_AND_BACK, GL_LINE);
        }

        double t0 = now_sec();
        int frames = 60;
        for (int f = 0; f < frames; ++f) {
            f_clear(GL_COLOR_BUFFER_BIT);
            if (k == 1) f_draw(GL_LINES, 0, 4);
            else f_draw(GL_TRIANGLES, 0, 3);
        }
        double dt = now_sec() - t0;
        f_readpx(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, rgba);
        size_t nonblack = 0;
        for (size_t i = 0; i < (size_t)w * (size_t)h; ++i) {
            if (rgba[i * 4] > 0 || rgba[i * 4 + 1] > 0 || rgba[i * 4 + 2] > 0) nonblack++;
        }
        GLenum err = f_geterr();
        GLint ts = 0;
        f_getiv(GL_LIGHT_MODEL_TWO_SIDE, &ts);
        int state_ok = ((k == 1 || k == 3) ? (f_isenabled(GL_LINE_SMOOTH) == GL_TRUE) : (f_isenabled(GL_LINE_SMOOTH) == GL_FALSE)) &&
                       ((k == 2 || k == 3) ? (ts == 1) : (ts == 0));
        int ok = (nonblack > 100 && err == GL_NO_ERROR && state_ok);
        if (!ok) fails++;
        printf("DIRECT_ICD %-38s | FPS=%9.2f | nonblack=%6zu | glErr=0x%04X | %s\n",
               names[k], dt > 0.0 ? (double)frames / dt : 0.0, nonblack, (unsigned)err, ok ? "PASS" : "FAIL");
    }

    free(rgba);
    pRelCtx(ctx);
    pDelete(ctx);
    FreeLibrary(dll);
    printf("DIRECT_ICD_CAD_SUMMARY: fails=%d (%s)\n", fails, fails == 0 ? "ALL_PASS" : "FAILED");
    return fails == 0 ? 0 : 1;
}

int main(int argc, char **argv) {
    int width = 1280;
    int height = 720;
    int rings = 256;
    int segs = 256;
    double duration_s = 1.5;

    for (int i = 1; i < argc; ++i) {
        if (strcmp(argv[i], "--direct-icd") == 0) {
            const char *path = (i + 1 < argc && argv[i + 1][0] != '-') ? argv[++i] : "gcl_gl_icd.dll";
            return run_direct_icd_cad_verify(path);
        }
        else if (strcmp(argv[i], "--1080p") == 0) { width = 1920; height = 1080; }
        else if (strcmp(argv[i], "--seconds") == 0 && i + 1 < argc) { duration_s = atof(argv[++i]); }
        else if (strcmp(argv[i], "--rings") == 0 && i + 1 < argc) { rings = atoi(argv[++i]); }
        else if (strcmp(argv[i], "--segs") == 0 && i + 1 < argc) { segs = atoi(argv[++i]); }
    }
    if (duration_s < 0.25) duration_s = 0.25;
    if (rings < 16) rings = 16;
    if (segs < 16) segs = 16;

    HINSTANCE hinst = GetModuleHandleA(NULL);
    WNDCLASSA wc;
    memset(&wc, 0, sizeof(wc));
    wc.style = CS_OWNDC;
    wc.lpfnWndProc = bench_wndproc;
    wc.hInstance = hinst;
    wc.lpszClassName = "GclQuadroCadBenchWnd";
    RegisterClassA(&wc);

    HWND hwnd = CreateWindowExA(
        0, wc.lpszClassName, "GCL6 Quadro CAD OpenGL Benchmark",
        WS_OVERLAPPEDWINDOW, 0, 0, width, height, NULL, NULL, hinst, NULL
    );
    if (!hwnd) {
        fprintf(stderr, "FATAL: CreateWindowExA failed (%lu)\n", (unsigned long)GetLastError());
        return 1;
    }

    HDC hdc = GetDC(hwnd);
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
    if (pf == 0 || !SetPixelFormat(hdc, pf, &pfd)) {
        fprintf(stderr, "FATAL: Choose/SetPixelFormat failed (%lu)\n", (unsigned long)GetLastError());
        return 1;
    }

    HGLRC hrc = wglCreateContext(hdc);
    if (!hrc || !wglMakeCurrent(hdc, hrc)) {
        fprintf(stderr, "FATAL: wglCreateContext/wglMakeCurrent failed (%lu)\n", (unsigned long)GetLastError());
        return 1;
    }

    load_gl_procs();
    if (p_wglSwapIntervalEXT) {
        p_wglSwapIntervalEXT(0);
    }

    const char *vendor = (const char *)glGetString(GL_VENDOR);
    const char *renderer = (const char *)glGetString(GL_RENDERER);
    const char *version = (const char *)glGetString(GL_VERSION);
    printf("GL_VENDOR   : %s\n", vendor ? vendor : "(null)");
    printf("GL_RENDERER : %s\n", renderer ? renderer : "(null)");
    printf("GL_VERSION  : %s\n", version ? version : "(null)");

    /* Create offscreen FBO (RGBA8 + DEPTH24_STENCIL8) for rock-solid non-occluded glReadPixels */
    GLuint fbo = 0, rbo_color = 0, rbo_ds = 0;
    int use_fbo = 0;
    if (p_glGenFramebuffers && p_glBindFramebuffer && p_glFramebufferRenderbuffer &&
        p_glCheckFramebufferStatus && p_glGenRenderbuffers && p_glBindRenderbuffer &&
        p_glRenderbufferStorage) {
        p_glGenFramebuffers(1, &fbo);
        p_glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        p_glGenRenderbuffers(1, &rbo_color);
        p_glBindRenderbuffer(GL_RENDERBUFFER, rbo_color);
        p_glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, width, height);
        p_glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rbo_color);

        p_glGenRenderbuffers(1, &rbo_ds);
        p_glBindRenderbuffer(GL_RENDERBUFFER, rbo_ds);
        p_glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, width, height);
        p_glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rbo_ds);

        GLenum st = p_glCheckFramebufferStatus(GL_FRAMEBUFFER);
        if (st == GL_FRAMEBUFFER_COMPLETE) {
            use_fbo = 1;
        } else {
            p_glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
    }

    CadVert *tri_cpu = NULL, *line_cpu = NULL;
    size_t tri_verts = 0, line_verts = 0;
    build_cad_torus_mesh(rings, segs, &tri_cpu, &tri_verts, &line_cpu, &line_verts);

    GLuint tri_vbo = 0, line_vbo = 0;
    if (p_glGenBuffers && p_glBindBuffer && p_glBufferData) {
        p_glGenBuffers(1, &tri_vbo);
        p_glBindBuffer(GL_ARRAY_BUFFER, tri_vbo);
        p_glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)(tri_verts * sizeof(CadVert)), tri_cpu, GL_STATIC_DRAW);

        p_glGenBuffers(1, &line_vbo);
        p_glBindBuffer(GL_ARRAY_BUFFER, line_vbo);
        p_glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)(line_verts * sizeof(CadVert)), line_cpu, GL_STATIC_DRAW);
        p_glBindBuffer(GL_ARRAY_BUFFER, 0);
    }

    printf("TARGET      : %dx%d (%s) | tris=%zu (%zu verts) | lines=%zu (%zu verts) | VBO=%s\n",
           width, height, use_fbo ? "FBO RGBA8+D24S8" : "Window Default FB",
           tri_verts / 3u, tri_verts, line_verts / 2u, line_verts,
           (tri_vbo && line_vbo) ? "ON" : "CPU-VA");
    fflush(stdout);

    uint8_t *readback = (uint8_t *)malloc((size_t)width * (size_t)height * 4u);
    if (!readback) {
        fprintf(stderr, "FATAL: OOM readback buffer\n");
        return 2;
    }

    int fails = 0;
    fails += run_workload("baseline_flat_tris", WL_BASELINE_FLAT_TRIS,
                          width, height, hdc, use_fbo, tri_vbo, tri_cpu, (GLsizei)tri_verts,
                          line_vbo, line_cpu, (GLsizei)line_verts, readback, duration_s);
    fails += run_workload("smooth_lines_GL_LINE_SMOOTH", WL_SMOOTH_LINES,
                          width, height, hdc, use_fbo, tri_vbo, tri_cpu, (GLsizei)tri_verts,
                          line_vbo, line_cpu, (GLsizei)line_verts, readback, duration_s);
    fails += run_workload("twosided_lit_GL_LIGHT_MODEL_TWO_SIDE", WL_TWOSIDED_LIT,
                          width, height, hdc, use_fbo, tri_vbo, tri_cpu, (GLsizei)tri_verts,
                          line_vbo, line_cpu, (GLsizei)line_verts, readback, duration_s);
    fails += run_workload("cad_twosided_smooth_wire", WL_CAD_TWOSIDED_SMOOTH_WIRE,
                          width, height, hdc, use_fbo, tri_vbo, tri_cpu, (GLsizei)tri_verts,
                          line_vbo, line_cpu, (GLsizei)line_verts, readback, duration_s);

    printf("QUADRO_CAD_BENCH_SUMMARY: fails=%d (%s)\n", fails, fails == 0 ? "ALL_PASS" : "FAILED");
    fflush(stdout);

    free(readback);
    free(tri_cpu);
    free(line_cpu);
    if (p_glDeleteBuffers) {
        if (tri_vbo) p_glDeleteBuffers(1, &tri_vbo);
        if (line_vbo) p_glDeleteBuffers(1, &line_vbo);
    }
    if (use_fbo && p_glDeleteFramebuffers && p_glDeleteRenderbuffers) {
        p_glBindFramebuffer(GL_FRAMEBUFFER, 0);
        p_glDeleteFramebuffers(1, &fbo);
        p_glDeleteRenderbuffers(1, &rbo_color);
        p_glDeleteRenderbuffers(1, &rbo_ds);
    }
    wglMakeCurrent(NULL, NULL);
    wglDeleteContext(hrc);
    ReleaseDC(hwnd, hdc);
    DestroyWindow(hwnd);
    return fails == 0 ? 0 : 1;
}
