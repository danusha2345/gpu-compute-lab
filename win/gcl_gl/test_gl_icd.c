/*
 * End-to-end test harness for gcl_gl_icd.dll (Windows OpenGL 4.5 Core + Compatibility ICD).
 */

#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>

typedef uint32_t GLenum;
typedef uint8_t  GLboolean;
typedef uint32_t GLbitfield;
typedef int32_t  GLint;
typedef uint32_t GLuint;
typedef uint64_t GLuint64;
typedef int32_t  GLsizei;
typedef intptr_t GLsizeiptr;
typedef intptr_t GLintptr;
typedef char     GLchar;
typedef uintptr_t DHGLRC;

typedef struct GclGlCudaBackingStats {
    uint32_t cuda_active;
    uint32_t vram_alloc_count;
    uint32_t host_alloc_count;
    uint32_t htod_count;
    uint32_t dtoh_count;
    uint32_t active_vram_buffers;
    uint32_t active_host_buffers;
    uint64_t total_vram_bytes;
} GclGlCudaBackingStats;

typedef BOOL (WINAPI *PFN_gclGlGetCudaBackingStats)(GclGlCudaBackingStats *);

typedef struct _GLCLTPROCTABLE {
    int  cEntries;
    PROC glDispatchTable[336];
} GLCLTPROCTABLE, *PGLCLTPROCTABLE;

typedef void (WINAPI *PFN_SETPROCTABLE)(PGLCLTPROCTABLE);

typedef BOOL            (WINAPI *PFN_DrvValidateVersion)(ULONG);
typedef DHGLRC          (WINAPI *PFN_DrvCreateContext)(HDC);
typedef DHGLRC          (WINAPI *PFN_DrvCreateLayerContext)(HDC, int);
typedef BOOL            (WINAPI *PFN_DrvDeleteContext)(DHGLRC);
typedef PGLCLTPROCTABLE (WINAPI *PFN_DrvSetContext)(HDC, DHGLRC, PFN_SETPROCTABLE);
typedef BOOL            (WINAPI *PFN_DrvReleaseContext)(DHGLRC);
typedef LONG            (WINAPI *PFN_DrvDescribePixelFormat)(HDC, INT, ULONG, PIXELFORMATDESCRIPTOR *);
typedef BOOL            (WINAPI *PFN_DrvSetPixelFormat)(HDC, LONG);
typedef BOOL            (WINAPI *PFN_DrvSwapBuffers)(HDC);
typedef PROC            (WINAPI *PFN_DrvGetProcAddress)(LPCSTR);
typedef BOOL            (WINAPI *PFN_DrvCopyContext)(DHGLRC, DHGLRC, UINT);
typedef BOOL            (WINAPI *PFN_DrvShareLists)(DHGLRC, DHGLRC);

typedef HGLRC       (WINAPI *PFN_wglCreateContextAttribsARB)(HDC, HGLRC, const int *);
typedef BOOL        (WINAPI *PFN_wglChoosePixelFormatARB)(HDC, const int *, const FLOAT *, UINT, int *, UINT *);
typedef BOOL        (WINAPI *PFN_wglGetPixelFormatAttribivARB)(HDC, int, int, UINT, const int *, int *);

typedef const uint8_t *(APIENTRY *PFN_glGetString)(GLenum);
typedef const uint8_t *(APIENTRY *PFN_glGetStringi)(GLenum, GLuint);
typedef void           (APIENTRY *PFN_glGetIntegerv)(GLenum, GLint *);
typedef GLenum         (APIENTRY *PFN_glGetError)(void);
typedef void           (APIENTRY *PFN_glGenVertexArrays)(GLsizei, GLuint *);
typedef void           (APIENTRY *PFN_glBindVertexArray)(GLuint);
typedef void           (APIENTRY *PFN_glGenBuffers)(GLsizei, GLuint *);
typedef void           (APIENTRY *PFN_glBindBuffer)(GLenum, GLuint);
typedef void           (APIENTRY *PFN_glBindBufferBase)(GLenum, GLuint, GLuint);
typedef void           (APIENTRY *PFN_glBufferData)(GLenum, GLsizeiptr, const void *, GLenum);
typedef void           (APIENTRY *PFN_glBufferSubData)(GLenum, GLintptr, GLsizeiptr, const void *);
typedef void           (APIENTRY *PFN_glGetBufferSubData)(GLenum, GLintptr, GLsizeiptr, void *);
typedef void           (APIENTRY *PFN_glDeleteBuffers)(GLsizei, const GLuint *);
typedef void           (APIENTRY *PFN_glGenTextures)(GLsizei, GLuint *);
typedef void           (APIENTRY *PFN_glBindTexture)(GLenum, GLuint);
typedef void           (APIENTRY *PFN_glTexImage2D)(GLenum, GLint, GLint, GLsizei, GLsizei, GLint, GLenum, GLenum, const void *);
typedef void           (APIENTRY *PFN_glTexSubImage2D)(GLenum, GLint, GLint, GLint, GLsizei, GLsizei, GLenum, GLenum, const void *);
typedef void           (APIENTRY *PFN_glGetTexImage)(GLenum, GLint, GLenum, GLenum, void *);
typedef void           (APIENTRY *PFN_glDeleteTextures)(GLsizei, const GLuint *);
typedef void           (APIENTRY *PFN_glTexStorage2D)(GLenum, GLsizei, GLenum, GLsizei, GLsizei);
typedef void           (APIENTRY *PFN_glCreateMemoryObjectsEXT)(GLsizei, GLuint *);
typedef void           (APIENTRY *PFN_glDeleteMemoryObjectsEXT)(GLsizei, const GLuint *);
typedef GLboolean      (APIENTRY *PFN_glIsMemoryObjectEXT)(GLuint);
typedef void           (APIENTRY *PFN_glImportMemoryWin32HandleEXT)(GLuint, GLuint64, GLenum, void *);
typedef void           (APIENTRY *PFN_glBufferStorageMemEXT)(GLenum, GLsizeiptr, GLuint, GLuint64);
typedef void           (APIENTRY *PFN_glTexStorageMem2DEXT)(GLenum, GLsizei, GLenum, GLsizei, GLsizei, GLuint, GLuint64);
typedef void           (APIENTRY *PFN_glGenFramebuffers)(GLsizei, GLuint *);
typedef void           (APIENTRY *PFN_glBindFramebuffer)(GLenum, GLuint);
typedef void           (APIENTRY *PFN_glFramebufferTexture2D)(GLenum, GLenum, GLenum, GLuint, GLint);
typedef GLenum         (APIENTRY *PFN_glCheckFramebufferStatus)(GLenum);
typedef GLuint         (APIENTRY *PFN_glCreateShader)(GLenum);
typedef void           (APIENTRY *PFN_glShaderSource)(GLuint, GLsizei, const GLchar *const *, const GLint *);
typedef void           (APIENTRY *PFN_glCompileShader)(GLuint);
typedef void           (APIENTRY *PFN_glGetShaderiv)(GLuint, GLenum, GLint *);
typedef GLuint         (APIENTRY *PFN_glCreateProgram)(void);
typedef void           (APIENTRY *PFN_glAttachShader)(GLuint, GLuint);
typedef void           (APIENTRY *PFN_glLinkProgram)(GLuint);
typedef void           (APIENTRY *PFN_glGetProgramiv)(GLuint, GLenum, GLint *);
typedef void           (APIENTRY *PFN_glUseProgram)(GLuint);
typedef void           (APIENTRY *PFN_glDeleteShader)(GLuint);
typedef void           (APIENTRY *PFN_glDeleteProgram)(GLuint);
typedef void           (APIENTRY *PFN_glDispatchCompute)(GLuint, GLuint, GLuint);
typedef void           (APIENTRY *PFN_glMemoryBarrier)(GLbitfield);
typedef void           (APIENTRY *PFN_glViewport)(GLint, GLint, GLsizei, GLsizei);
typedef void           (APIENTRY *PFN_glClearColor)(float, float, float, float);
typedef void           (APIENTRY *PFN_glClear)(GLbitfield);
typedef void           (APIENTRY *PFN_glDrawArrays)(GLenum, GLint, GLsizei);
typedef void           (APIENTRY *PFN_glReadPixels)(GLint, GLint, GLsizei, GLsizei, GLenum, GLenum, void *);
typedef void           (APIENTRY *PFN_glDeleteFramebuffers)(GLsizei, const GLuint *);

#define GL_VENDOR                    0x1F00
#define GL_RENDERER                  0x1F01
#define GL_VERSION                   0x1F02
#define GL_EXTENSIONS                0x1F03
#define GL_SHADING_LANGUAGE_VERSION  0x8B8C
#define GL_MAJOR_VERSION             0x821B
#define GL_MINOR_VERSION             0x821C
#define GL_NUM_EXTENSIONS            0x821D
#define GL_MAX_TEXTURE_SIZE          0x0D33
#define GL_MAX_COLOR_ATTACHMENTS     0x8CDF
#define GL_MAX_SAMPLES               0x8D57
#define GL_CONTEXT_PROFILE_MASK      0x9126
#define GL_CONTEXT_CORE_PROFILE_BIT  0x00000001
#define GL_CONTEXT_COMPAT_BIT        0x00000002
#define GL_ARRAY_BUFFER              0x8892
#define GL_SHADER_STORAGE_BUFFER     0x90D2
#define GL_STATIC_DRAW               0x88E4
#define GL_TEXTURE_2D                0x0DE1
#define GL_RGBA                      0x1908
#define GL_RGBA8                     0x8058
#define GL_UNSIGNED_BYTE             0x1401
#define GL_INVALID_VALUE             0x0501
#define GL_HANDLE_TYPE_OPAQUE_WIN32_EXT 0x9587
#define GL_FRAMEBUFFER               0x8D40
#define GL_COLOR_ATTACHMENT0         0x8CE0
#define GL_FRAMEBUFFER_COMPLETE      0x8CD5
#define GL_FRAGMENT_SHADER           0x8B30
#define GL_VERTEX_SHADER             0x8B31
#define GL_COMPUTE_SHADER            0x91B9
#define GL_COMPILE_STATUS            0x8B81
#define GL_LINK_STATUS               0x8B82
#define GL_SHADER_STORAGE_BARRIER_BIT 0x00002000
#define GL_COLOR_BUFFER_BIT          0x00004000
#define GL_TRIANGLES                 0x0004

#define WGL_DRAW_TO_WINDOW_ARB             0x2001
#define WGL_SUPPORT_OPENGL_ARB             0x2010
#define WGL_DOUBLE_BUFFER_ARB              0x2011
#define WGL_PIXEL_TYPE_ARB                 0x2013
#define WGL_COLOR_BITS_ARB                 0x2014
#define WGL_DEPTH_BITS_ARB                 0x2022
#define WGL_STENCIL_BITS_ARB               0x2023
#define WGL_TYPE_RGBA_ARB                  0x202B
#define WGL_SAMPLE_BUFFERS_ARB             0x2041
#define WGL_SAMPLES_ARB                    0x2042
#define WGL_FRAMEBUFFER_SRGB_CAPABLE_ARB   0x20A9
#define WGL_TYPE_RGBA_FLOAT_ARB            0x21A0

#define WGL_CONTEXT_MAJOR_VERSION_ARB      0x2091
#define WGL_CONTEXT_MINOR_VERSION_ARB      0x2092
#define WGL_CONTEXT_PROFILE_MASK_ARB       0x9126

#define CHECK(cond, msg) do { \
    if (!(cond)) { \
        fprintf(stderr, "FAIL: %s (line %d)\n", msg, __LINE__); \
        return 1; \
    } \
} while (0)

static int g_set_proc_table_called = 0;
static void WINAPI on_set_proc_table(PGLCLTPROCTABLE tbl) {
    if (tbl && tbl->cEntries == 336) {
        g_set_proc_table_called = 1;
    }
}

int main(void) {
    HMODULE dll = LoadLibraryA("gcl_gl_icd.dll");
    CHECK(dll != NULL, "LoadLibraryA(gcl_gl_icd.dll)");

    PFN_DrvValidateVersion     pDrvValidateVersion     = (PFN_DrvValidateVersion)GetProcAddress(dll, "DrvValidateVersion");
    PFN_DrvCreateContext       pDrvCreateContext       = (PFN_DrvCreateContext)GetProcAddress(dll, "DrvCreateContext");
    PFN_DrvCreateLayerContext  pDrvCreateLayerContext  = (PFN_DrvCreateLayerContext)GetProcAddress(dll, "DrvCreateLayerContext");
    PFN_DrvDeleteContext       pDrvDeleteContext       = (PFN_DrvDeleteContext)GetProcAddress(dll, "DrvDeleteContext");
    PFN_DrvSetContext          pDrvSetContext          = (PFN_DrvSetContext)GetProcAddress(dll, "DrvSetContext");
    PFN_DrvReleaseContext      pDrvReleaseContext      = (PFN_DrvReleaseContext)GetProcAddress(dll, "DrvReleaseContext");
    PFN_DrvDescribePixelFormat pDrvDescribePixelFormat = (PFN_DrvDescribePixelFormat)GetProcAddress(dll, "DrvDescribePixelFormat");
    PFN_DrvSetPixelFormat      pDrvSetPixelFormat      = (PFN_DrvSetPixelFormat)GetProcAddress(dll, "DrvSetPixelFormat");
    PFN_DrvSwapBuffers         pDrvSwapBuffers         = (PFN_DrvSwapBuffers)GetProcAddress(dll, "DrvSwapBuffers");
    PFN_DrvGetProcAddress      pDrvGetProcAddress      = (PFN_DrvGetProcAddress)GetProcAddress(dll, "DrvGetProcAddress");
    PFN_DrvCopyContext         pDrvCopyContext         = (PFN_DrvCopyContext)GetProcAddress(dll, "DrvCopyContext");
    PFN_DrvShareLists          pDrvShareLists          = (PFN_DrvShareLists)GetProcAddress(dll, "DrvShareLists");

    CHECK(pDrvValidateVersion && pDrvCreateContext && pDrvCreateLayerContext &&
          pDrvDeleteContext && pDrvSetContext && pDrvReleaseContext &&
          pDrvDescribePixelFormat && pDrvSetPixelFormat && pDrvSwapBuffers &&
          pDrvGetProcAddress && pDrvCopyContext && pDrvShareLists, "all Drv* exports present");

    /* 1. DrvValidateVersion */
    CHECK(pDrvValidateVersion(1) == TRUE, "DrvValidateVersion(1) == TRUE");
    CHECK(pDrvValidateVersion(0) == FALSE, "DrvValidateVersion(0) == FALSE");

    HDC dummy_hdc = (HDC)(uintptr_t)0x12345678ULL;

    /* 2. Enumerate pixel formats: RGBA8/D24S8 & RGBA16F/D32F MSAA 4x */
    LONG fmt_count = pDrvDescribePixelFormat(dummy_hdc, 1, 0, NULL);
    CHECK(fmt_count >= 4, "pixel format count >= 4");
    PIXELFORMATDESCRIPTOR pfd;
    memset(&pfd, 0, sizeof(pfd));
    CHECK(pDrvDescribePixelFormat(dummy_hdc, 1, sizeof(pfd), &pfd) == fmt_count, "describe format 1");
    CHECK(pfd.cColorBits == 32 && pfd.cDepthBits == 24 && pfd.cStencilBits == 8, "format 1 is RGBA8/D24S8");
    CHECK((pfd.dwFlags & PFD_DOUBLEBUFFER) != 0, "format 1 double-buffered");

    PFN_wglChoosePixelFormatARB      pChoosePF = (PFN_wglChoosePixelFormatARB)pDrvGetProcAddress("wglChoosePixelFormatARB");
    PFN_wglGetPixelFormatAttribivARB pGetPFAttr = (PFN_wglGetPixelFormatAttribivARB)pDrvGetProcAddress("wglGetPixelFormatAttribivARB");
    PFN_wglCreateContextAttribsARB   pCreateCtxAttribs = (PFN_wglCreateContextAttribsARB)pDrvGetProcAddress("wglCreateContextAttribsARB");
    CHECK(pChoosePF && pGetPFAttr && pCreateCtxAttribs, "WGL ARB procs via DrvGetProcAddress");

    int hdr_attribs[] = {
        WGL_DRAW_TO_WINDOW_ARB, 1,
        WGL_SUPPORT_OPENGL_ARB, 1,
        WGL_DOUBLE_BUFFER_ARB, 1,
        WGL_PIXEL_TYPE_ARB, WGL_TYPE_RGBA_FLOAT_ARB,
        WGL_COLOR_BITS_ARB, 64,
        WGL_DEPTH_BITS_ARB, 32,
        WGL_SAMPLE_BUFFERS_ARB, 1,
        WGL_SAMPLES_ARB, 4,
        0
    };
    int hdr_fmts[8] = {0};
    UINT hdr_num = 0;
    CHECK(pChoosePF(dummy_hdc, hdr_attribs, NULL, 8, hdr_fmts, &hdr_num) && hdr_num >= 1, "choose RGBA16F/D32F MSAA4x");
    int q_attrs[] = { WGL_PIXEL_TYPE_ARB, WGL_COLOR_BITS_ARB, WGL_DEPTH_BITS_ARB, WGL_SAMPLES_ARB };
    int q_vals[4] = {0};
    CHECK(pGetPFAttr(dummy_hdc, hdr_fmts[0], 0, 4, q_attrs, q_vals), "query RGBA16F/D32F MSAA4x attrs");
    CHECK(q_vals[0] == WGL_TYPE_RGBA_FLOAT_ARB && q_vals[1] == 64 && q_vals[2] == 32 && q_vals[3] == 4, "RGBA16F/D32F MSAA4x verified");

    CHECK(pDrvSetPixelFormat(dummy_hdc, hdr_fmts[0]) == TRUE, "DrvSetPixelFormat");

    /* 3. Create OpenGL 4.5 Core & Compatibility contexts */
    int core_attrs[] = {
        WGL_CONTEXT_MAJOR_VERSION_ARB, 4,
        WGL_CONTEXT_MINOR_VERSION_ARB, 5,
        WGL_CONTEXT_PROFILE_MASK_ARB, GL_CONTEXT_CORE_PROFILE_BIT,
        0
    };
    int compat_attrs[] = {
        WGL_CONTEXT_MAJOR_VERSION_ARB, 4,
        WGL_CONTEXT_MINOR_VERSION_ARB, 5,
        WGL_CONTEXT_PROFILE_MASK_ARB, GL_CONTEXT_COMPAT_BIT,
        0
    };
    DHGLRC ctx_core   = (DHGLRC)pCreateCtxAttribs(dummy_hdc, NULL, core_attrs);
    DHGLRC ctx_compat = (DHGLRC)pCreateCtxAttribs(dummy_hdc, NULL, compat_attrs);
    CHECK(ctx_core != 0 && ctx_compat != 0, "create 4.5 Core & Compatibility contexts");
    CHECK(pDrvShareLists(ctx_core, ctx_compat) == TRUE, "DrvShareLists");
    CHECK(pDrvCopyContext(ctx_core, ctx_compat, 0xFFFFFFFFu) == TRUE, "DrvCopyContext");

    PGLCLTPROCTABLE tbl = pDrvSetContext(dummy_hdc, ctx_core, on_set_proc_table);
    CHECK(tbl != NULL && g_set_proc_table_called == 1, "DrvSetContext(ctx_core)");

    /* 4. Resolve & verify GL 4.5 queries */
    PFN_glGetString  pglGetString  = (PFN_glGetString)pDrvGetProcAddress("glGetString");
    PFN_glGetStringi pglGetStringi = (PFN_glGetStringi)pDrvGetProcAddress("glGetStringi");
    PFN_glGetIntegerv pglGetIntegerv = (PFN_glGetIntegerv)pDrvGetProcAddress("glGetIntegerv");
    PFN_glGetError   pglGetError   = (PFN_glGetError)pDrvGetProcAddress("glGetError");
    CHECK(pglGetString && pglGetStringi && pglGetIntegerv && pglGetError, "core query procs");

    CHECK(strcmp((const char *)pglGetString(GL_VENDOR), "GCL6 Open Source") == 0, "GL_VENDOR");
    CHECK(strcmp((const char *)pglGetString(GL_VERSION), "4.5.0 GCL6") == 0, "GL_VERSION == 4.5.0 GCL6");
    CHECK(strcmp((const char *)pglGetString(GL_SHADING_LANGUAGE_VERSION), "4.50 GCL6") == 0, "GL_SHADING_LANGUAGE_VERSION == 4.50 GCL6");

    GLint major = 0, minor = 0, max_tex = 0, max_att = 0, max_samp = 0, num_ext = 0, prof = 0;
    pglGetIntegerv(GL_MAJOR_VERSION, &major);
    pglGetIntegerv(GL_MINOR_VERSION, &minor);
    pglGetIntegerv(GL_MAX_TEXTURE_SIZE, &max_tex);
    pglGetIntegerv(GL_MAX_COLOR_ATTACHMENTS, &max_att);
    pglGetIntegerv(GL_MAX_SAMPLES, &max_samp);
    pglGetIntegerv(GL_NUM_EXTENSIONS, &num_ext);
    pglGetIntegerv(GL_CONTEXT_PROFILE_MASK, &prof);
    CHECK(major == 4 && minor == 5, "GL_MAJOR=4, GL_MINOR=5");
    CHECK(max_tex == 32768 && max_att == 8 && max_samp == 8, "GL limits");
    CHECK(prof == GL_CONTEXT_CORE_PROFILE_BIT, "Core profile bit");
    CHECK(num_ext >= 6, "GL_NUM_EXTENSIONS >= 6");

    int found_dsa = 0, found_ssbo = 0, found_cs = 0, found_mem_win32 = 0, found_sem_win32 = 0;
    for (GLint i = 0; i < num_ext; ++i) {
        const char *ext = (const char *)pglGetStringi(GL_EXTENSIONS, (GLuint)i);
        CHECK(ext != NULL, "glGetStringi non-null");
        if (strcmp(ext, "GL_ARB_direct_state_access") == 0) found_dsa = 1;
        if (strcmp(ext, "GL_ARB_shader_storage_buffer_object") == 0) found_ssbo = 1;
        if (strcmp(ext, "GL_ARB_compute_shader") == 0) found_cs = 1;
        if (strcmp(ext, "GL_EXT_memory_object_win32") == 0) found_mem_win32 = 1;
        if (strcmp(ext, "GL_EXT_semaphore_win32") == 0) found_sem_win32 = 1;
    }
    CHECK(found_dsa && found_ssbo && found_cs && found_mem_win32 && found_sem_win32, "required ARB/EXT extensions present");

    /* 5. Compile shader & link program */
    PFN_glCreateShader  pglCreateShader  = (PFN_glCreateShader)pDrvGetProcAddress("glCreateShader");
    PFN_glShaderSource  pglShaderSource  = (PFN_glShaderSource)pDrvGetProcAddress("glShaderSource");
    PFN_glCompileShader pglCompileShader = (PFN_glCompileShader)pDrvGetProcAddress("glCompileShader");
    PFN_glGetShaderiv   pglGetShaderiv   = (PFN_glGetShaderiv)pDrvGetProcAddress("glGetShaderiv");
    PFN_glCreateProgram pglCreateProgram = (PFN_glCreateProgram)pDrvGetProcAddress("glCreateProgram");
    PFN_glAttachShader  pglAttachShader  = (PFN_glAttachShader)pDrvGetProcAddress("glAttachShader");
    PFN_glLinkProgram   pglLinkProgram   = (PFN_glLinkProgram)pDrvGetProcAddress("glLinkProgram");
    PFN_glGetProgramiv  pglGetProgramiv  = (PFN_glGetProgramiv)pDrvGetProcAddress("glGetProgramiv");
    PFN_glUseProgram    pglUseProgram    = (PFN_glUseProgram)pDrvGetProcAddress("glUseProgram");

    const char *vs_src = "#version 450 core\nvoid main() { gl_Position = vec4(0.0); }\n";
    const char *fs_src = "#version 450 core\nout vec4 c; void main() { c = vec4(1.0); }\n";
    GLuint vs = pglCreateShader(GL_VERTEX_SHADER);
    GLuint fs = pglCreateShader(GL_FRAGMENT_SHADER);
    pglShaderSource(vs, 1, &vs_src, NULL);
    pglCompileShader(vs);
    pglShaderSource(fs, 1, &fs_src, NULL);
    pglCompileShader(fs);

    GLint status = 0;
    pglGetShaderiv(vs, GL_COMPILE_STATUS, &status);
    CHECK(status == 1, "vertex shader compiled");
    pglGetShaderiv(fs, GL_COMPILE_STATUS, &status);
    CHECK(status == 1, "fragment shader compiled");

    GLuint prog = pglCreateProgram();
    pglAttachShader(prog, vs);
    pglAttachShader(prog, fs);
    pglLinkProgram(prog);
    pglGetProgramiv(prog, GL_LINK_STATUS, &status);
    CHECK(status == 1, "program linked");
    pglUseProgram(prog);

    /* 6. Create VAO, VBO, Texture, FBO */
    PFN_glGenVertexArrays       pglGenVAOs = (PFN_glGenVertexArrays)pDrvGetProcAddress("glGenVertexArrays");
    PFN_glBindVertexArray       pglBindVAO = (PFN_glBindVertexArray)pDrvGetProcAddress("glBindVertexArray");
    PFN_glGenBuffers            pglGenBufs = (PFN_glGenBuffers)pDrvGetProcAddress("glGenBuffers");
    PFN_glBindBuffer            pglBindBuf = (PFN_glBindBuffer)pDrvGetProcAddress("glBindBuffer");
    PFN_glBufferData            pglBufData = (PFN_glBufferData)pDrvGetProcAddress("glBufferData");
    PFN_glGenTextures           pglGenTexs = (PFN_glGenTextures)pDrvGetProcAddress("glGenTextures");
    PFN_glBindTexture           pglBindTex = (PFN_glBindTexture)pDrvGetProcAddress("glBindTexture");
    PFN_glTexStorage2D          pglTexStor = (PFN_glTexStorage2D)pDrvGetProcAddress("glTexStorage2D");
    PFN_glGenFramebuffers       pglGenFBOs = (PFN_glGenFramebuffers)pDrvGetProcAddress("glGenFramebuffers");
    PFN_glBindFramebuffer       pglBindFBO = (PFN_glBindFramebuffer)pDrvGetProcAddress("glBindFramebuffer");
    PFN_glFramebufferTexture2D  pglFboTex  = (PFN_glFramebufferTexture2D)pDrvGetProcAddress("glFramebufferTexture2D");
    PFN_glCheckFramebufferStatus pglChkFbo = (PFN_glCheckFramebufferStatus)pDrvGetProcAddress("glCheckFramebufferStatus");

    GLuint vao = 0, vbo = 0, tex = 0, fbo = 0;
    pglGenVAOs(1, &vao);
    pglBindVAO(vao);
    pglGenBufs(1, &vbo);
    pglBindBuf(GL_ARRAY_BUFFER, vbo);
    pglBufData(GL_ARRAY_BUFFER, 1024, NULL, 0x88E4);
    pglGenTexs(1, &tex);
    pglBindTex(GL_TEXTURE_2D, tex);
    pglTexStor(GL_TEXTURE_2D, 1, GL_RGBA8, 1920, 1080);
    pglGenFBOs(1, &fbo);
    pglBindFBO(GL_FRAMEBUFFER, fbo);
    pglFboTex(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
    CHECK(pglChkFbo(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE, "FBO complete");
    CHECK(pglGetError() == 0, "no GL errors");

    /* 6b. 4096-byte glBufferData -> glBufferSubData -> glGetBufferSubData bit-exact roundtrip */
    PFN_glBufferSubData          pglBufSubData    = (PFN_glBufferSubData)pDrvGetProcAddress("glBufferSubData");
    PFN_glGetBufferSubData       pglGetBufSubData = (PFN_glGetBufferSubData)pDrvGetProcAddress("glGetBufferSubData");
    PFN_glDeleteBuffers          pglDelBufs       = (PFN_glDeleteBuffers)pDrvGetProcAddress("glDeleteBuffers");
    PFN_gclGlGetCudaBackingStats pGetCudaStats    = (PFN_gclGlGetCudaBackingStats)GetProcAddress(dll, "gclGlGetCudaBackingStats");
    CHECK(pglBufSubData && pglGetBufSubData && pglDelBufs && pGetCudaStats, "buffer subdata & CUDA stats exports present");

    uint8_t src_buf[4096];
    uint8_t patch_buf[1024];
    uint8_t expected_buf[4096];
    uint8_t readback_buf[4096];
    for (int i = 0; i < 4096; ++i) {
        src_buf[i] = (uint8_t)((i * 37 + 11) & 0xFF);
        expected_buf[i] = src_buf[i];
        readback_buf[i] = 0;
    }
    for (int i = 0; i < 1024; ++i) {
        patch_buf[i] = (uint8_t)((i * 73 + 0xA5) & 0xFF);
        expected_buf[512 + i] = patch_buf[i];
    }

    GLuint rt_vbo = 0;
    pglGenBufs(1, &rt_vbo);
    pglBindBuf(GL_ARRAY_BUFFER, rt_vbo);
    pglBufData(GL_ARRAY_BUFFER, 4096, src_buf, GL_STATIC_DRAW);
    pglBufSubData(GL_ARRAY_BUFFER, 512, 1024, patch_buf);
    pglGetBufSubData(GL_ARRAY_BUFFER, 0, 4096, readback_buf);
    CHECK(pglGetError() == 0, "buffer roundtrip no GL errors");
    CHECK(memcmp(readback_buf, expected_buf, 4096) == 0, "4096-byte buffer roundtrip bit-exact");

    GclGlCudaBackingStats cstats;
    memset(&cstats, 0, sizeof(cstats));
    CHECK(pGetCudaStats(&cstats) == TRUE, "gclGlGetCudaBackingStats");
    if (cstats.cuda_active) {
        CHECK(cstats.vram_alloc_count >= 1 && cstats.htod_count >= 2 && cstats.dtoh_count >= 1,
              "CUDA VRAM backing counters incremented");
        printf("GL_CUDA_VRAM_ACTIVE renderer=%s vram_allocs=%u htod=%u dtoh=%u bytes=%llu\n",
               (const char *)pglGetString(GL_RENDERER),
               cstats.vram_alloc_count, cstats.htod_count, cstats.dtoh_count,
               (unsigned long long)cstats.total_vram_bytes);
    } else {
        CHECK(cstats.host_alloc_count >= 1, "host fallback backing active");
        printf("GL_HOST_BACKING_FALLBACK host_allocs=%u\n", cstats.host_alloc_count);
    }
    pglDelBufs(1, &rt_vbo);
    printf("GL_GPU_BUFFER_ROUNDTRIP_PASS\n");

    /* 6c. 64x64 RGBA8 (16384B) glTexImage2D -> glTexSubImage2D -> glGetTexImage VRAM roundtrip */
    PFN_glTexImage2D     pglTexImg2D    = (PFN_glTexImage2D)pDrvGetProcAddress("glTexImage2D");
    PFN_glTexSubImage2D  pglTexSubImg2D = (PFN_glTexSubImage2D)pDrvGetProcAddress("glTexSubImage2D");
    PFN_glGetTexImage    pglGetTexImg   = (PFN_glGetTexImage)pDrvGetProcAddress("glGetTexImage");
    PFN_glDeleteTextures pglDelTexs     = (PFN_glDeleteTextures)pDrvGetProcAddress("glDeleteTextures");
    CHECK(pglTexImg2D && pglTexSubImg2D && pglGetTexImg && pglDelTexs,
          "glTexImage2D / glTexSubImage2D / glGetTexImage / glDeleteTextures procs present");

    static uint8_t tex_src[64 * 64 * 4];
    static uint8_t tex_patch[16 * 16 * 4];
    static uint8_t tex_expected[64 * 64 * 4];
    static uint8_t tex_readback[64 * 64 * 4];
    for (int i = 0; i < 64 * 64 * 4; ++i) {
        tex_src[i] = (uint8_t)((i * 29 + 7) & 0xFF);
        tex_expected[i] = tex_src[i];
        tex_readback[i] = 0;
    }
    for (int y = 0; y < 16; ++y) {
        for (int x = 0; x < 16; ++x) {
            int p_off = (y * 16 + x) * 4;
            int e_off = ((12 + y) * 64 + (8 + x)) * 4;
            for (int c = 0; c < 4; ++c) {
                uint8_t v = (uint8_t)(((y * 16 + x) * 53 + c * 17 + 0x5A) & 0xFF);
                tex_patch[p_off + c] = v;
                tex_expected[e_off + c] = v;
            }
        }
    }

    GLuint dyn_tex = 0;
    pglGenTexs(1, &dyn_tex);
    pglBindTex(GL_TEXTURE_2D, dyn_tex);
    pglTexImg2D(GL_TEXTURE_2D, 0, GL_RGBA8, 64, 64, 0, GL_RGBA, GL_UNSIGNED_BYTE, tex_src);
    pglTexSubImg2D(GL_TEXTURE_2D, 0, 8, 12, 16, 16, GL_RGBA, GL_UNSIGNED_BYTE, tex_patch);
    pglGetTexImg(GL_TEXTURE_2D, 0, GL_RGBA, GL_UNSIGNED_BYTE, tex_readback);
    CHECK(pglGetError() == 0, "64x64 RGBA8 texture roundtrip no GL errors");
    CHECK(memcmp(tex_readback, tex_expected, sizeof(tex_expected)) == 0,
          "64x64 RGBA8 texture roundtrip bit-exact");
    /* Out-of-bounds subimage triggers GL_INVALID_VALUE */
    pglTexSubImg2D(GL_TEXTURE_2D, 0, 56, 56, 16, 16, GL_RGBA, GL_UNSIGNED_BYTE, tex_patch);
    CHECK(pglGetError() == GL_INVALID_VALUE, "out-of-bounds glTexSubImage2D -> GL_INVALID_VALUE");
    pglDelTexs(1, &dyn_tex);
    printf("GL_GPU_TEX_ROUNDTRIP_PASS\n");

    /* 6c-2. Live RTX 3090 GLSL 450 Compute Shader: c[i] = a[i] * 2.0 + b[i] (256 f32s) */
    PFN_glBindBufferBase  pglBindBufBase = (PFN_glBindBufferBase)pDrvGetProcAddress("glBindBufferBase");
    PFN_glDispatchCompute pglDispComp    = (PFN_glDispatchCompute)pDrvGetProcAddress("glDispatchCompute");
    PFN_glMemoryBarrier   pglMemBarrier  = (PFN_glMemoryBarrier)pDrvGetProcAddress("glMemoryBarrier");
    PFN_glDeleteShader    pglDelShader   = (PFN_glDeleteShader)pDrvGetProcAddress("glDeleteShader");
    PFN_glDeleteProgram   pglDelProg     = (PFN_glDeleteProgram)pDrvGetProcAddress("glDeleteProgram");
    CHECK(pglBindBufBase && pglDispComp && pglMemBarrier && pglDelShader && pglDelProg,
          "compute dispatch procs present");

    const char *cs_src =
        "#version 450 core\n"
        "layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;\n"
        "layout(std430, binding = 0) readonly buffer BufA { float a[]; };\n"
        "layout(std430, binding = 1) readonly buffer BufB { float b[]; };\n"
        "layout(std430, binding = 2) writeonly buffer BufC { float c[]; };\n"
        "void main() {\n"
        "    uint idx = gl_GlobalInvocationID.x;\n"
        "    c[idx] = a[idx] * 2.0 + b[idx];\n"
        "}\n";

    GLuint cs = pglCreateShader(GL_COMPUTE_SHADER);
    pglShaderSource(cs, 1, &cs_src, NULL);
    pglCompileShader(cs);
    status = 0;
    pglGetShaderiv(cs, GL_COMPILE_STATUS, &status);
    CHECK(status == 1, "compute shader compiled");

    GLuint cprog = pglCreateProgram();
    pglAttachShader(cprog, cs);
    pglLinkProgram(cprog);
    status = 0;
    pglGetProgramiv(cprog, GL_LINK_STATUS, &status);
    CHECK(status == 1, "compute program linked");

    float h_a[256], h_b[256], h_c[256];
    for (int i = 0; i < 256; ++i) {
        h_a[i] = (float)i * 1.25f - 50.0f;
        h_b[i] = (float)(255 - i) * 0.5f + 3.0f;
        h_c[i] = -999.0f;
    }

    GLuint ssbos[3] = {0, 0, 0};
    pglGenBufs(3, ssbos);
    pglBindBuf(GL_SHADER_STORAGE_BUFFER, ssbos[0]);
    pglBufData(GL_SHADER_STORAGE_BUFFER, sizeof(h_a), h_a, GL_STATIC_DRAW);
    pglBindBuf(GL_SHADER_STORAGE_BUFFER, ssbos[1]);
    pglBufData(GL_SHADER_STORAGE_BUFFER, sizeof(h_b), h_b, GL_STATIC_DRAW);
    pglBindBuf(GL_SHADER_STORAGE_BUFFER, ssbos[2]);
    pglBufData(GL_SHADER_STORAGE_BUFFER, sizeof(h_c), h_c, GL_STATIC_DRAW);

    pglBindBufBase(GL_SHADER_STORAGE_BUFFER, 0, ssbos[0]);
    pglBindBufBase(GL_SHADER_STORAGE_BUFFER, 1, ssbos[1]);
    pglBindBufBase(GL_SHADER_STORAGE_BUFFER, 2, ssbos[2]);

    pglUseProgram(cprog);
    pglDispComp(4, 1, 1);
    pglMemBarrier(GL_SHADER_STORAGE_BARRIER_BIT);

    pglBindBuf(GL_SHADER_STORAGE_BUFFER, ssbos[2]);
    pglGetBufSubData(GL_SHADER_STORAGE_BUFFER, 0, sizeof(h_c), h_c);
    CHECK(pglGetError() == 0, "compute dispatch no GL errors");

    for (int i = 0; i < 256; ++i) {
        float expected = h_a[i] * 2.0f + h_b[i];
        uint32_t got_bits = 0, exp_bits = 0;
        memcpy(&got_bits, &h_c[i], sizeof(uint32_t));
        memcpy(&exp_bits, &expected, sizeof(uint32_t));
        if (got_bits != exp_bits) {
            fprintf(stderr, "FAIL: compute mismatch at [%d]: got %f (0x%08X), expected %f (0x%08X)\n",
                    i, h_c[i], got_bits, expected, exp_bits);
            return 1;
        }
    }
    pglDelBufs(3, ssbos);
    pglDelProg(cprog);
    pglDelShader(cs);
    printf("GL_COMPUTE_DISPATCH_PASS\n");

    /* 6d. GL_EXT_memory_object_win32 workflow */
    PFN_glCreateMemoryObjectsEXT     pglCreateMemObj   = (PFN_glCreateMemoryObjectsEXT)pDrvGetProcAddress("glCreateMemoryObjectsEXT");
    PFN_glDeleteMemoryObjectsEXT     pglDeleteMemObj   = (PFN_glDeleteMemoryObjectsEXT)pDrvGetProcAddress("glDeleteMemoryObjectsEXT");
    PFN_glIsMemoryObjectEXT          pglIsMemObj       = (PFN_glIsMemoryObjectEXT)pDrvGetProcAddress("glIsMemoryObjectEXT");
    PFN_glImportMemoryWin32HandleEXT pglImportWin32Mem = (PFN_glImportMemoryWin32HandleEXT)pDrvGetProcAddress("glImportMemoryWin32HandleEXT");
    PFN_glBufferStorageMemEXT        pglBufStorMem     = (PFN_glBufferStorageMemEXT)pDrvGetProcAddress("glBufferStorageMemEXT");
    PFN_glTexStorageMem2DEXT         pglTexStorMem2D   = (PFN_glTexStorageMem2DEXT)pDrvGetProcAddress("glTexStorageMem2DEXT");
    CHECK(pglCreateMemObj && pglDeleteMemObj && pglIsMemObj && pglImportWin32Mem && pglBufStorMem && pglTexStorMem2D,
          "GL_EXT_memory_object_win32 procs present");

    GLuint mem_obj = 0;
    pglCreateMemObj(1, &mem_obj);
    CHECK(mem_obj != 0 && pglIsMemObj(mem_obj) == 1, "glCreateMemoryObjectsEXT");
    pglImportWin32Mem(mem_obj, 65536ULL, GL_HANDLE_TYPE_OPAQUE_WIN32_EXT, (void *)(uintptr_t)0x00001234ULL);
    CHECK(pglGetError() == 0, "glImportMemoryWin32HandleEXT");

    GLuint ext_buf = 0;
    pglGenBufs(1, &ext_buf);
    pglBindBuf(GL_SHADER_STORAGE_BUFFER, ext_buf);
    pglBufStorMem(GL_SHADER_STORAGE_BUFFER, 4096, mem_obj, 0);
    CHECK(pglGetError() == 0, "glBufferStorageMemEXT");

    GLuint ext_tex = 0;
    pglGenTexs(1, &ext_tex);
    pglBindTex(GL_TEXTURE_2D, ext_tex);
    pglTexStorMem2D(GL_TEXTURE_2D, 1, GL_RGBA8, 64, 64, mem_obj, 4096);
    CHECK(pglGetError() == 0, "glTexStorageMem2DEXT");

    pglDelBufs(1, &ext_buf);
    pglDeleteMemObj(1, &mem_obj);
    CHECK(pglIsMemObj(mem_obj) == 0, "glDeleteMemoryObjectsEXT");
    CHECK(pglGetError() == 0, "GL_EXT_memory_object_win32 cleanup no errors");

    /* 6e. 64x64 RGBA8 FBO clear + triangle rasterization + glReadPixels verification */
    PFN_glViewport           pglViewport     = (PFN_glViewport)pDrvGetProcAddress("glViewport");
    PFN_glClearColor         pglClearColor   = (PFN_glClearColor)pDrvGetProcAddress("glClearColor");
    PFN_glClear              pglClear        = (PFN_glClear)pDrvGetProcAddress("glClear");
    PFN_glDrawArrays         pglDrawArrays   = (PFN_glDrawArrays)pDrvGetProcAddress("glDrawArrays");
    PFN_glReadPixels         pglReadPixels   = (PFN_glReadPixels)pDrvGetProcAddress("glReadPixels");
    PFN_glDeleteFramebuffers pglDelFBOs      = (PFN_glDeleteFramebuffers)pDrvGetProcAddress("glDeleteFramebuffers");
    CHECK(pglViewport && pglClearColor && pglClear && pglDrawArrays && pglReadPixels && pglDelFBOs,
          "glViewport / glClearColor / glClear / glDrawArrays / glReadPixels procs present");

    GLuint r_tex = 0, r_fbo = 0;
    pglGenTexs(1, &r_tex);
    pglBindTex(GL_TEXTURE_2D, r_tex);
    pglTexImg2D(GL_TEXTURE_2D, 0, GL_RGBA8, 64, 64, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
    pglGenFBOs(1, &r_fbo);
    pglBindFBO(GL_FRAMEBUFFER, r_fbo);
    pglFboTex(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, r_tex, 0);
    CHECK(pglChkFbo(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE, "64x64 raster FBO complete");

    pglBindBuf(GL_ARRAY_BUFFER, 0);
    pglViewport(0, 0, 64, 64);
    pglClearColor(0.1f, 0.2f, 0.4f, 1.0f);
    pglClear(GL_COLOR_BUFFER_BIT);
    pglDrawArrays(GL_TRIANGLES, 0, 3);

    static uint8_t fbo_pixels[64 * 64 * 4];
    memset(fbo_pixels, 0, sizeof(fbo_pixels));
    pglReadPixels(0, 0, 64, 64, GL_RGBA, GL_UNSIGNED_BYTE, fbo_pixels);
    CHECK(pglGetError() == 0, "FBO clear/draw/readPixels no GL errors");

    /* Corner (0, 0) must match glClearColor(0.1, 0.2, 0.4, 1.0) -> (26, 51, 102, 255) */
    const uint8_t *corner_px = &fbo_pixels[0];
    CHECK(corner_px[0] == 26 && corner_px[1] == 51 && corner_px[2] == 102 && corner_px[3] == 255,
          "FBO corner pixel matches clear color (26,51,102,255)");

    /* Center (32, 32) must be shaded by the default colored NDC triangle */
    const uint8_t *center_px = &fbo_pixels[(32 * 64 + 32) * 4];
    CHECK(center_px[3] == 255 && center_px[0] > 40 && center_px[1] > 40 && center_px[2] > 110 &&
          (center_px[0] != corner_px[0] || center_px[1] != corner_px[1] || center_px[2] != corner_px[2]),
          "FBO center pixel shaded by rasterized triangle");

    pglBindFBO(GL_FRAMEBUFFER, 0);
    pglDelFBOs(1, &r_fbo);
    pglDelTexs(1, &r_tex);
    printf("GL_FBO_RASTER_READPIXELS_PASS\n");

    /* 6f. Wave 33B: Verify DaVinci Resolve Qt/OpenGL 1.2-4.5 UI entry points via DrvGetProcAddress */
    {
        static const char *const resolve_ui_procs[] = {
            "glCopyTexSubImage3D",
            "glDrawRangeElements",
            "glTexImage3D",
            "glTexSubImage3D",
            "glActiveTexture",
            "glCompressedTexImage2D",
            "glBlendColor",
            "glBlendEquation",
            "glBlendFuncSeparate",
            "glBeginQuery",
            "glDeleteQueries",
            "glEndQuery",
            "glGenQueries",
            "glGetQueryObjectiv",
            "glGetQueryObjectuiv",
            "glIsQuery",
            "glMapBuffer",
            "glUnmapBuffer",
            "glBlendEquationSeparate",
            "glDisableVertexAttribArray",
            "glDrawBuffers",
            "glEnableVertexAttribArray",
            "glGetAttribLocation",
            "glGetUniformLocation",
            "glUniform1i",
            "glUniform4f",
            "glUniformMatrix4fv",
            "glVertexAttribPointer",
            "glBindBufferRange",
            "glGenerateMipmap",
            "glGetIntegeri_v",
            "glMapBufferRange",
            "glDrawArraysInstanced",
            "glDrawElementsInstanced",
            "glClientWaitSync",
            "glDeleteSync",
            "glFenceSync",
            "glGetInteger64v",
            "glGetSynciv",
            "glIsSync",
            "glWaitSync",
            "glBindSampler",
            "glGenSamplers",
            "glVertexAttribDivisor",
            "glGenTransformFeedbacks",
            "glGenProgramPipelines",
            "glGetShaderPrecisionFormat",
            "glBindImageTexture",
            "glDebugMessageCallback",
            "glBindTextures",
            "glCheckNamedFramebufferStatus",
            "glCreateVertexArrays",
            "glGetGraphicsResetStatus",
            "glMapNamedBufferRange",
            "glUnmapNamedBuffer",
            "glNamedBufferData",
            "glTextureStorage2D",
            "glTextureSubImage2D",
            "glVertexArrayVertexBuffer",
        };
        size_t n_procs = sizeof(resolve_ui_procs) / sizeof(resolve_ui_procs[0]);
        for (size_t i = 0; i < n_procs; ++i) {
            PROC p = pDrvGetProcAddress(resolve_ui_procs[i]);
            if (p == NULL) {
                fprintf(stderr, "FAIL: DrvGetProcAddress(%s) returned NULL\n", resolve_ui_procs[i]);
                return 1;
            }
        }
        CHECK(pDrvGetProcAddress("glNonExistentResolveFuncXYZ") == NULL, "unknown proc still returns NULL");

        /* Exercise stateful Resolve UI handlers */
        typedef void      (APIENTRY *PFN_glGenIds)(GLsizei, GLuint *);
        typedef GLboolean (APIENTRY *PFN_glIsId)(GLuint);
        typedef GLint     (APIENTRY *PFN_glGetLoc)(GLuint, const GLchar *);
        typedef GLenum    (APIENTRY *PFN_glCheckNamedFbo)(GLuint, GLenum);
        typedef void *    (APIENTRY *PFN_glFenceSync)(GLenum, GLbitfield);
        typedef GLenum    (APIENTRY *PFN_glClientWaitSync)(void *, GLbitfield, GLuint64);
        typedef void      (APIENTRY *PFN_glGetSynciv)(void *, GLenum, GLsizei, GLsizei *, GLint *);
        typedef void *    (APIENTRY *PFN_glMapBufferRange)(GLenum, GLintptr, GLsizeiptr, GLbitfield);
        typedef GLboolean (APIENTRY *PFN_glUnmapBuffer)(GLenum);
        typedef void      (APIENTRY *PFN_glGetQueryObjectiv)(GLuint, GLenum, GLint *);
        typedef GLenum    (APIENTRY *PFN_glGetGraphicsResetStatus)(void);

        PFN_glGenIds pGenQ = (PFN_glGenIds)pDrvGetProcAddress("glGenQueries");
        PFN_glIsId   pIsQ  = (PFN_glIsId)pDrvGetProcAddress("glIsQuery");
        PFN_glGenIds pGenS = (PFN_glGenIds)pDrvGetProcAddress("glGenSamplers");
        PFN_glGenIds pGenT = (PFN_glGenIds)pDrvGetProcAddress("glGenTransformFeedbacks");
        GLuint qids[2] = {0, 0}, sids[2] = {0, 0}, tids[2] = {0, 0};
        pGenQ(2, qids);
        pGenS(2, sids);
        pGenT(2, tids);
        CHECK(qids[0] != 0 && qids[1] > qids[0] && pIsQ(qids[0]) == 1, "glGenQueries monotonic non-zero");
        CHECK(sids[0] != 0 && sids[1] > sids[0], "glGenSamplers monotonic non-zero");
        CHECK(tids[0] != 0 && tids[1] > tids[0], "glGenTransformFeedbacks monotonic non-zero");

        PFN_glGetLoc pGetUni = (PFN_glGetLoc)pDrvGetProcAddress("glGetUniformLocation");
        PFN_glGetLoc pGetAtr = (PFN_glGetLoc)pDrvGetProcAddress("glGetAttribLocation");
        CHECK(pGetUni(prog, "u_mvp") == 0, "glGetUniformLocation == 0");
        CHECK(pGetAtr(prog, "a_pos") == 0, "glGetAttribLocation == 0");

        PFN_glCheckNamedFbo pChkNFbo = (PFN_glCheckNamedFbo)pDrvGetProcAddress("glCheckNamedFramebufferStatus");
        CHECK(pChkNFbo(1, GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE, "glCheckNamedFramebufferStatus == COMPLETE");

        PFN_glFenceSync      pFence    = (PFN_glFenceSync)pDrvGetProcAddress("glFenceSync");
        PFN_glClientWaitSync pWaitSync = (PFN_glClientWaitSync)pDrvGetProcAddress("glClientWaitSync");
        PFN_glGetSynciv      pGetSync  = (PFN_glGetSynciv)pDrvGetProcAddress("glGetSynciv");
        void *sync = pFence(0x9117u, 0u);
        CHECK(sync != NULL, "glFenceSync non-NULL");
        CHECK(pWaitSync(sync, 0u, 0ULL) == 0x911Au, "glClientWaitSync == GL_ALREADY_SIGNALED");
        GLint sync_val = 0;
        GLsizei sync_len = 0;
        pGetSync(sync, 0x9114u, 1, &sync_len, &sync_val);
        CHECK(sync_len == 1 && sync_val == 0x9119, "glGetSynciv(GL_SYNC_STATUS) == GL_SIGNALED");

        PFN_glMapBufferRange pMapRange = (PFN_glMapBufferRange)pDrvGetProcAddress("glMapBufferRange");
        PFN_glUnmapBuffer    pUnmap    = (PFN_glUnmapBuffer)pDrvGetProcAddress("glUnmapBuffer");
        void *mapped = pMapRange(GL_ARRAY_BUFFER, 0, 4096, 0x0002u);
        CHECK(mapped != NULL, "glMapBufferRange non-NULL");
        memset(mapped, 0x5Au, 4096);
        CHECK(pUnmap(GL_ARRAY_BUFFER) == 1, "glUnmapBuffer == GL_TRUE");

        PFN_glGetQueryObjectiv pGetQObj = (PFN_glGetQueryObjectiv)pDrvGetProcAddress("glGetQueryObjectiv");
        GLint qavail = 0;
        pGetQObj(qids[0], 0x8867u, &qavail);
        CHECK(qavail == 1, "glGetQueryObjectiv(GL_QUERY_RESULT_AVAILABLE) == 1");

        PFN_glGetGraphicsResetStatus pResetStat = (PFN_glGetGraphicsResetStatus)pDrvGetProcAddress("glGetGraphicsResetStatus");
        CHECK(pResetStat() == 0u, "glGetGraphicsResetStatus == GL_NO_ERROR");
        printf("GL_RESOLVE_UI_PROCS_PASS count=%zu\n", n_procs);
    }
    /* 6c. Verify WGL_ARB_pixel_format / WGL_ARB_extensions_string / WGL_EXT_swap_control / WGL_ARB_pbuffer */
    {
        typedef const char *(WINAPI *PFN_wglGetExtensionsStringARB)(HDC);
        typedef const char *(WINAPI *PFN_wglGetExtensionsStringEXT)(void);
        typedef BOOL        (WINAPI *PFN_wglGetPixelFormatAttribfvARB)(HDC, int, int, UINT, const int *, FLOAT *);
        typedef BOOL        (WINAPI *PFN_wglSwapIntervalEXT)(int);
        typedef int         (WINAPI *PFN_wglGetSwapIntervalEXT)(void);
        typedef void *      (WINAPI *PFN_wglCreatePbufferARB)(HDC, int, int, int, const int *);
        typedef HDC         (WINAPI *PFN_wglGetPbufferDCARB)(void *);
        typedef int         (WINAPI *PFN_wglReleasePbufferDCARB)(void *, HDC);
        typedef BOOL        (WINAPI *PFN_wglDestroyPbufferARB)(void *);
        typedef BOOL        (WINAPI *PFN_wglQueryPbufferARB)(void *, int, int *);
        PFN_wglGetExtensionsStringARB    pGetExtARB  = (PFN_wglGetExtensionsStringARB)pDrvGetProcAddress("wglGetExtensionsStringARB");
        PFN_wglGetExtensionsStringEXT    pGetExtEXT  = (PFN_wglGetExtensionsStringEXT)pDrvGetProcAddress("wglGetExtensionsStringEXT");
        PFN_wglChoosePixelFormatARB      pChoosePF2  = (PFN_wglChoosePixelFormatARB)pDrvGetProcAddress("wglChoosePixelFormatARB");
        PFN_wglGetPixelFormatAttribivARB pGetAttriv  = (PFN_wglGetPixelFormatAttribivARB)pDrvGetProcAddress("wglGetPixelFormatAttribivARB");
        PFN_wglGetPixelFormatAttribfvARB pGetAttrfv  = (PFN_wglGetPixelFormatAttribfvARB)pDrvGetProcAddress("wglGetPixelFormatAttribfvARB");
        PFN_wglSwapIntervalEXT           pSwapInt    = (PFN_wglSwapIntervalEXT)pDrvGetProcAddress("wglSwapIntervalEXT");
        PFN_wglGetSwapIntervalEXT        pGetSwapInt = (PFN_wglGetSwapIntervalEXT)pDrvGetProcAddress("wglGetSwapIntervalEXT");
        PFN_wglCreatePbufferARB          pCreatePb   = (PFN_wglCreatePbufferARB)pDrvGetProcAddress("wglCreatePbufferARB");
        PFN_wglGetPbufferDCARB           pGetPbDC    = (PFN_wglGetPbufferDCARB)pDrvGetProcAddress("wglGetPbufferDCARB");
        PFN_wglReleasePbufferDCARB       pRelPbDC    = (PFN_wglReleasePbufferDCARB)pDrvGetProcAddress("wglReleasePbufferDCARB");
        PFN_wglDestroyPbufferARB         pDestPb     = (PFN_wglDestroyPbufferARB)pDrvGetProcAddress("wglDestroyPbufferARB");
        PFN_wglQueryPbufferARB           pQueryPb    = (PFN_wglQueryPbufferARB)pDrvGetProcAddress("wglQueryPbufferARB");
        CHECK(pGetExtARB != NULL && pGetExtEXT != NULL, "wglGetExtensionsStringARB/EXT resolved");
        CHECK(pChoosePF2 != NULL && pGetAttriv != NULL && pGetAttrfv != NULL, "WGL_ARB_pixel_format procs resolved");
        CHECK(pSwapInt != NULL && pGetSwapInt != NULL, "WGL_EXT_swap_control procs resolved");
        CHECK(pCreatePb != NULL && pGetPbDC != NULL && pRelPbDC != NULL && pDestPb != NULL && pQueryPb != NULL, "WGL_ARB_pbuffer procs resolved");
        const char *wgl_exts_arb = pGetExtARB(dummy_hdc);
        const char *wgl_exts_ext = pGetExtEXT();
        CHECK(wgl_exts_arb != NULL && strstr(wgl_exts_arb, "WGL_ARB_pixel_format") != NULL, "WGL_ARB_pixel_format in ARB extensions");
        CHECK(strstr(wgl_exts_arb, "WGL_ARB_pbuffer") != NULL && strstr(wgl_exts_arb, "WGL_EXT_swap_control") != NULL, "pbuffer + swap_control in WGL extensions");
        CHECK(wgl_exts_ext != NULL && strstr(wgl_exts_ext, "WGL_EXT_extensions_string") != NULL, "WGL_EXT_extensions_string in EXT extensions");
        int pf_out[4] = {0};
        UINT pf_num = 0;
        CHECK(pChoosePF2(dummy_hdc, NULL, NULL, 4, pf_out, &pf_num) && pf_num == 1 && pf_out[0] == 1, "wglChoosePixelFormatARB default returns 1 format");
        int pf_attrs[] = {
            WGL_COLOR_BITS_ARB,
            WGL_DEPTH_BITS_ARB,
            WGL_SUPPORT_OPENGL_ARB,
            0x2003, /* WGL_ACCELERATION_ARB */
            0x202D  /* WGL_DRAW_TO_PBUFFER_ARB */
        };
        int pf_ivals[5] = {0};
        FLOAT pf_fvals[5] = {0};
        CHECK(pGetAttriv(dummy_hdc, 1, 0, 5, pf_attrs, pf_ivals), "wglGetPixelFormatAttribivARB format 1");
        CHECK(pf_ivals[0] == 32 && pf_ivals[1] == 24 && pf_ivals[2] == 1 && pf_ivals[3] == 0x2027 && pf_ivals[4] == 1,
              "wglGetPixelFormatAttribivARB COLOR_BITS=32 DEPTH_BITS=24 SUPPORT_OPENGL=1");
        CHECK(pGetAttrfv(dummy_hdc, 1, 0, 5, pf_attrs, pf_fvals), "wglGetPixelFormatAttribfvARB format 1");
        CHECK(pf_fvals[0] == 32.0f && pf_fvals[1] == 24.0f && pf_fvals[2] == 1.0f, "wglGetPixelFormatAttribfvARB float values");
        CHECK(pSwapInt(0) == TRUE && pGetSwapInt() == 0, "wglSwapIntervalEXT(0) / wglGetSwapIntervalEXT()");
        CHECK(pSwapInt(1) == TRUE && pGetSwapInt() == 1, "wglSwapIntervalEXT(1) / wglGetSwapIntervalEXT()");
        void *pb = pCreatePb(dummy_hdc, 1, 640, 480, NULL);
        CHECK(pb != NULL, "wglCreatePbufferARB non-NULL");
        HDC pb_dc = pGetPbDC(pb);
        CHECK(pb_dc != NULL, "wglGetPbufferDCARB non-NULL");
        int pb_w = 0, pb_h = 0;
        CHECK(pQueryPb(pb, 0x2034, &pb_w) && pQueryPb(pb, 0x2035, &pb_h) && pb_w == 640 && pb_h == 480, "wglQueryPbufferARB 640x480");
        CHECK(pRelPbDC(pb, pb_dc) == 1, "wglReleasePbufferDCARB");
        CHECK(pDestPb(pb) == TRUE, "wglDestroyPbufferARB");
        printf("WGL_ARB_PIXEL_FORMAT_PASS\n");
    }

    /* 7. Switch to Compatibility context, swap buffers, cleanup */
    CHECK(pDrvSetContext(dummy_hdc, ctx_compat, NULL) != NULL, "DrvSetContext(ctx_compat)");
    pglGetIntegerv(GL_CONTEXT_PROFILE_MASK, &prof);
    CHECK(prof == GL_CONTEXT_COMPAT_BIT, "Compatibility profile bit");

    CHECK(pDrvSwapBuffers(dummy_hdc) == TRUE, "DrvSwapBuffers");
    CHECK(pDrvReleaseContext(ctx_compat) == TRUE, "DrvReleaseContext");
    CHECK(pDrvDeleteContext(ctx_compat) == TRUE, "DrvDeleteContext(ctx_compat)");
    CHECK(pDrvDeleteContext(ctx_core) == TRUE, "DrvDeleteContext(ctx_core)");

    FreeLibrary(dll);
    printf("TEST_GL_ICD_PASS\n");
    return 0;
}
