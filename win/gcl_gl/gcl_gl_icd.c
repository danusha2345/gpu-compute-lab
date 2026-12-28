/*
 * GCL6 Universal OpenGL 4.5 Core + Compatibility Installable Client Driver (ICD)
 * Wraps the standalone #![no_std] Rust state machine (gcl_gl_rs.lib).
 */

#include <windows.h>
#include <stdint.h>
#include <stddef.h>

typedef uint32_t GLenum;
typedef uint8_t  GLboolean;
typedef uint32_t GLbitfield;
typedef int32_t  GLint;
typedef uint32_t GLuint;
typedef int32_t  GLsizei;
typedef float    GLfloat;
typedef double   GLdouble;
typedef intptr_t GLsizeiptr;
typedef intptr_t GLintptr;
typedef char     GLchar;

typedef uintptr_t DHGLRC;

typedef struct _GLCLTPROCTABLE {
    int   cEntries;
    PROC  glDispatchTable[336];
} GLCLTPROCTABLE, *PGLCLTPROCTABLE;

typedef void (WINAPI *PFN_SETPROCTABLE)(PGLCLTPROCTABLE);

/* ---- Rust FFI declarations (gcl_gl_rs.lib) ---- */
extern int32_t  gcl_gl_validate_version(uint32_t ul_version);
extern void     gcl_gl_set_renderer(const char *name_cstr);
extern int32_t  gcl_gl_describe_pixel_format(int32_t iPixelFormat, uint32_t nBytes, PIXELFORMATDESCRIPTOR *ppfd);
extern int32_t  gcl_gl_set_pixel_format(uint64_t hdc, int32_t iPixelFormat);
extern uint64_t gcl_gl_create_context(uint64_t hdc);
extern uint64_t gcl_gl_create_layer_context(uint64_t hdc, int32_t layer_plane);
extern uint64_t gcl_gl_create_context_attribs(uint64_t hdc, uint64_t share_ctx, const int32_t *attrib_list);
extern int32_t  gcl_gl_delete_context(uint64_t dhglrc);
extern int32_t  gcl_gl_set_context(uint64_t hdc, uint64_t dhglrc);
extern int32_t  gcl_gl_release_context(uint64_t dhglrc);
extern int32_t  gcl_gl_swap_buffers(uint64_t hdc);
extern int32_t  gcl_gl_copy_context(uint64_t src, uint64_t dst, uint32_t mask);
extern int32_t  gcl_gl_share_lists(uint64_t h1, uint64_t h2);
extern int32_t  gcl_gl_lookup_proc_id(const char *name_cstr);
extern int32_t  gcl_gl_choose_pixel_format_arb(const int32_t *piAttribIList, uint32_t nMaxFormats, int32_t *piFormats, uint32_t *nNumFormats);
extern int32_t  gcl_gl_get_pixel_format_attrib_iv(int32_t iPixelFormat, uint32_t nAttributes, const int32_t *piAttributes, int32_t *piValues);
extern const char *gcl_gl_get_wgl_extensions_string(void);
extern int32_t  gcl_gl_swap_interval_ext(int32_t interval);

extern const uint8_t *gcl_gl_get_string(GLenum name);
extern const uint8_t *gcl_gl_get_stringi(GLenum name, GLuint index);
extern void     gcl_gl_get_integerv(GLenum pname, GLint *data);
extern GLenum   gcl_gl_get_error(void);

extern void     gcl_gl_gen_vertex_arrays(GLsizei n, GLuint *arrays);
extern void     gcl_gl_bind_vertex_array(GLuint array);
extern void     gcl_gl_delete_vertex_arrays(GLsizei n, const GLuint *arrays);
extern GLboolean gcl_gl_is_vertex_array(GLuint array);

extern void     gcl_gl_gen_buffers(GLsizei n, GLuint *buffers);
extern void     gcl_gl_create_buffers(GLsizei n, GLuint *buffers);
extern void     gcl_gl_bind_buffer(GLenum target, GLuint buffer);
extern void     gcl_gl_buffer_data(GLenum target, ptrdiff_t size, GLenum usage);
extern void     gcl_gl_buffer_storage(GLenum target, ptrdiff_t size, GLenum flags);
extern void     gcl_gl_named_buffer_storage(GLuint buffer, ptrdiff_t size, GLenum flags);
extern void     gcl_gl_delete_buffers(GLsizei n, const GLuint *buffers);
extern GLboolean gcl_gl_is_buffer(GLuint buffer);

extern void     gcl_gl_gen_textures(GLsizei n, GLuint *textures);
extern void     gcl_gl_create_textures(GLenum target, GLsizei n, GLuint *textures);
extern void     gcl_gl_bind_texture(GLenum target, GLuint texture);
extern void     gcl_gl_tex_storage_2d(GLenum target, GLsizei levels, GLenum internalformat, GLsizei width, GLsizei height, GLsizei samples);
extern void     gcl_gl_delete_textures(GLsizei n, const GLuint *textures);
extern GLboolean gcl_gl_is_texture(GLuint texture);

extern void     gcl_gl_gen_renderbuffers(GLsizei n, GLuint *rbos);
extern void     gcl_gl_bind_renderbuffer(GLenum target, GLuint rbo);
extern void     gcl_gl_renderbuffer_storage(GLenum target, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height);
extern void     gcl_gl_delete_renderbuffers(GLsizei n, const GLuint *rbos);
extern GLboolean gcl_gl_is_renderbuffer(GLuint rbo);

extern void     gcl_gl_gen_framebuffers(GLsizei n, GLuint *fbos);
extern void     gcl_gl_bind_framebuffer(GLenum target, GLuint fbo);
extern void     gcl_gl_framebuffer_attach(GLenum target, GLenum attachment, GLuint obj_id);
extern GLenum   gcl_gl_check_framebuffer_status(GLenum target);
extern void     gcl_gl_delete_framebuffers(GLsizei n, const GLuint *fbos);
extern GLboolean gcl_gl_is_framebuffer(GLuint fbo);

extern GLuint   gcl_gl_create_shader(GLenum shader_type);
extern void     gcl_gl_shader_source(GLuint shader, GLsizei count, const char *const *string_ptrs, const GLint *lengths);
extern void     gcl_gl_compile_shader(GLuint shader);
extern void     gcl_gl_get_shaderiv(GLuint shader, GLenum pname, GLint *params);
extern void     gcl_gl_get_shader_info_log(GLuint shader, GLsizei max_length, GLsizei *length, char *info_log);
extern void     gcl_gl_delete_shader(GLuint shader);
extern GLboolean gcl_gl_is_shader(GLuint shader);

extern GLuint   gcl_gl_create_program(void);
extern void     gcl_gl_attach_shader(GLuint program, GLuint shader);
extern void     gcl_gl_detach_shader(GLuint program, GLuint shader);
extern void     gcl_gl_link_program(GLuint program);
extern void     gcl_gl_get_programiv(GLuint program, GLenum pname, GLint *params);
extern void     gcl_gl_get_program_info_log(GLuint program, GLsizei max_length, GLsizei *length, char *info_log);
extern void     gcl_gl_use_program(GLuint program);
extern void     gcl_gl_delete_program(GLuint program);
extern GLboolean gcl_gl_is_program(GLuint program);

extern void     gcl_gl_viewport(GLint x, GLint y, GLsizei width, GLsizei height);
extern void     gcl_gl_clear_color(GLfloat r, GLfloat g, GLfloat b, GLfloat a);
extern void     gcl_gl_clear_depth(GLdouble depth);
extern void     gcl_gl_record_draw(void);
extern void     gcl_gl_dispatch_compute(GLuint gx, GLuint gy, GLuint gz);

/* ---- WGL Extension Entrypoints ---- */

HGLRC WINAPI wglCreateContextAttribsARB(HDC hDC, HGLRC hShareContext, const int *attribList) {
    uint64_t h = gcl_gl_create_context_attribs((uint64_t)(uintptr_t)hDC, (uint64_t)(uintptr_t)hShareContext, attribList);
    return (HGLRC)(uintptr_t)h;
}

BOOL WINAPI wglChoosePixelFormatARB(
    HDC hdc,
    const int *piAttribIList,
    const FLOAT *pfAttribFList,
    UINT nMaxFormats,
    int *piFormats,
    UINT *nNumFormats
) {
    (void)hdc;
    (void)pfAttribFList;
    return gcl_gl_choose_pixel_format_arb(piAttribIList, nMaxFormats, piFormats, nNumFormats) ? TRUE : FALSE;
}

BOOL WINAPI wglGetPixelFormatAttribivARB(
    HDC hdc,
    int iPixelFormat,
    int iLayerPlane,
    UINT nAttributes,
    const int *piAttributes,
    int *piValues
) {
    (void)hdc;
    (void)iLayerPlane;
    return gcl_gl_get_pixel_format_attrib_iv(iPixelFormat, nAttributes, piAttributes, piValues) ? TRUE : FALSE;
}

const char *WINAPI wglGetExtensionsStringARB(HDC hdc) {
    (void)hdc;
    return gcl_gl_get_wgl_extensions_string();
}

BOOL WINAPI wglSwapIntervalEXT(int interval) {
    return gcl_gl_swap_interval_ext(interval) ? TRUE : FALSE;
}

/* ---- OpenGL 4.5 Core + Compatibility Entrypoints ---- */

const uint8_t *APIENTRY glGetString(GLenum name) {
    return gcl_gl_get_string(name);
}

const uint8_t *APIENTRY glGetStringi(GLenum name, GLuint index) {
    return gcl_gl_get_stringi(name, index);
}

void APIENTRY glGetIntegerv(GLenum pname, GLint *data) {
    gcl_gl_get_integerv(pname, data);
}

GLenum APIENTRY glGetError(void) {
    return gcl_gl_get_error();
}

void APIENTRY glGenVertexArrays(GLsizei n, GLuint *arrays) {
    gcl_gl_gen_vertex_arrays(n, arrays);
}

void APIENTRY glBindVertexArray(GLuint array) {
    gcl_gl_bind_vertex_array(array);
}

void APIENTRY glDeleteVertexArrays(GLsizei n, const GLuint *arrays) {
    gcl_gl_delete_vertex_arrays(n, arrays);
}

GLboolean APIENTRY glIsVertexArray(GLuint array) {
    return gcl_gl_is_vertex_array(array);
}

void APIENTRY glGenBuffers(GLsizei n, GLuint *buffers) {
    gcl_gl_gen_buffers(n, buffers);
}

void APIENTRY glCreateBuffers(GLsizei n, GLuint *buffers) {
    gcl_gl_create_buffers(n, buffers);
}

void APIENTRY glBindBuffer(GLenum target, GLuint buffer) {
    gcl_gl_bind_buffer(target, buffer);
}

void APIENTRY glBufferData(GLenum target, GLsizeiptr size, const void *data, GLenum usage) {
    (void)data;
    gcl_gl_buffer_data(target, (ptrdiff_t)size, usage);
}

void APIENTRY glBufferStorage(GLenum target, GLsizeiptr size, const void *data, GLbitfield flags) {
    (void)data;
    gcl_gl_buffer_storage(target, (ptrdiff_t)size, flags);
}

void APIENTRY glNamedBufferStorage(GLuint buffer, GLsizeiptr size, const void *data, GLbitfield flags) {
    (void)data;
    gcl_gl_named_buffer_storage(buffer, (ptrdiff_t)size, flags);
}

void APIENTRY glDeleteBuffers(GLsizei n, const GLuint *buffers) {
    gcl_gl_delete_buffers(n, buffers);
}

GLboolean APIENTRY glIsBuffer(GLuint buffer) {
    return gcl_gl_is_buffer(buffer);
}

void APIENTRY glGenTextures(GLsizei n, GLuint *textures) {
    gcl_gl_gen_textures(n, textures);
}

void APIENTRY glCreateTextures(GLenum target, GLsizei n, GLuint *textures) {
    gcl_gl_create_textures(target, n, textures);
}

void APIENTRY glBindTexture(GLenum target, GLuint texture) {
    gcl_gl_bind_texture(target, texture);
}

void APIENTRY glTexImage2D(
    GLenum target, GLint level, GLint internalformat,
    GLsizei width, GLsizei height, GLint border,
    GLenum format, GLenum type, const void *pixels
) {
    (void)level;
    (void)border;
    (void)format;
    (void)type;
    (void)pixels;
    gcl_gl_tex_storage_2d(target, 1, (GLenum)internalformat, width, height, 1);
}

void APIENTRY glTexStorage2D(
    GLenum target, GLsizei levels, GLenum internalformat,
    GLsizei width, GLsizei height
) {
    gcl_gl_tex_storage_2d(target, levels, internalformat, width, height, 1);
}

void APIENTRY glTexStorage2DMultisample(
    GLenum target, GLsizei samples, GLenum internalformat,
    GLsizei width, GLsizei height, GLboolean fixedsamplelocations
) {
    (void)fixedsamplelocations;
    gcl_gl_tex_storage_2d(target, 1, internalformat, width, height, samples);
}

void APIENTRY glDeleteTextures(GLsizei n, const GLuint *textures) {
    gcl_gl_delete_textures(n, textures);
}

GLboolean APIENTRY glIsTexture(GLuint texture) {
    return gcl_gl_is_texture(texture);
}

void APIENTRY glGenFramebuffers(GLsizei n, GLuint *framebuffers) {
    gcl_gl_gen_framebuffers(n, framebuffers);
}

void APIENTRY glBindFramebuffer(GLenum target, GLuint framebuffer) {
    gcl_gl_bind_framebuffer(target, framebuffer);
}

void APIENTRY glFramebufferTexture2D(
    GLenum target, GLenum attachment, GLenum textarget,
    GLuint texture, GLint level
) {
    (void)textarget;
    (void)level;
    gcl_gl_framebuffer_attach(target, attachment, texture);
}

void APIENTRY glFramebufferRenderbuffer(
    GLenum target, GLenum attachment, GLenum renderbuffertarget,
    GLuint renderbuffer
) {
    (void)renderbuffertarget;
    gcl_gl_framebuffer_attach(target, attachment, renderbuffer);
}

GLenum APIENTRY glCheckFramebufferStatus(GLenum target) {
    return gcl_gl_check_framebuffer_status(target);
}

void APIENTRY glDeleteFramebuffers(GLsizei n, const GLuint *framebuffers) {
    gcl_gl_delete_framebuffers(n, framebuffers);
}

GLboolean APIENTRY glIsFramebuffer(GLuint framebuffer) {
    return gcl_gl_is_framebuffer(framebuffer);
}

void APIENTRY glGenRenderbuffers(GLsizei n, GLuint *renderbuffers) {
    gcl_gl_gen_renderbuffers(n, renderbuffers);
}

void APIENTRY glBindRenderbuffer(GLenum target, GLuint renderbuffer) {
    gcl_gl_bind_renderbuffer(target, renderbuffer);
}

void APIENTRY glRenderbufferStorage(
    GLenum target, GLenum internalformat, GLsizei width, GLsizei height
) {
    gcl_gl_renderbuffer_storage(target, 1, internalformat, width, height);
}

void APIENTRY glRenderbufferStorageMultisample(
    GLenum target, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height
) {
    gcl_gl_renderbuffer_storage(target, samples, internalformat, width, height);
}

void APIENTRY glDeleteRenderbuffers(GLsizei n, const GLuint *renderbuffers) {
    gcl_gl_delete_renderbuffers(n, renderbuffers);
}

GLboolean APIENTRY glIsRenderbuffer(GLuint renderbuffer) {
    return gcl_gl_is_renderbuffer(renderbuffer);
}

GLuint APIENTRY glCreateShader(GLenum shaderType) {
    return gcl_gl_create_shader(shaderType);
}

void APIENTRY glShaderSource(
    GLuint shader, GLsizei count, const GLchar *const *string, const GLint *length
) {
    gcl_gl_shader_source(shader, count, string, length);
}

void APIENTRY glCompileShader(GLuint shader) {
    gcl_gl_compile_shader(shader);
}

void APIENTRY glGetShaderiv(GLuint shader, GLenum pname, GLint *params) {
    gcl_gl_get_shaderiv(shader, pname, params);
}

void APIENTRY glGetShaderInfoLog(GLuint shader, GLsizei maxLength, GLsizei *length, GLchar *infoLog) {
    gcl_gl_get_shader_info_log(shader, maxLength, length, infoLog);
}

void APIENTRY glDeleteShader(GLuint shader) {
    gcl_gl_delete_shader(shader);
}

GLboolean APIENTRY glIsShader(GLuint shader) {
    return gcl_gl_is_shader(shader);
}

GLuint APIENTRY glCreateProgram(void) {
    return gcl_gl_create_program();
}

void APIENTRY glAttachShader(GLuint program, GLuint shader) {
    gcl_gl_attach_shader(program, shader);
}

void APIENTRY glDetachShader(GLuint program, GLuint shader) {
    gcl_gl_detach_shader(program, shader);
}

void APIENTRY glLinkProgram(GLuint program) {
    gcl_gl_link_program(program);
}

void APIENTRY glGetProgramiv(GLuint program, GLenum pname, GLint *params) {
    gcl_gl_get_programiv(program, pname, params);
}

void APIENTRY glGetProgramInfoLog(GLuint program, GLsizei maxLength, GLsizei *length, GLchar *infoLog) {
    gcl_gl_get_program_info_log(program, maxLength, length, infoLog);
}

void APIENTRY glUseProgram(GLuint program) {
    gcl_gl_use_program(program);
}

void APIENTRY glDeleteProgram(GLuint program) {
    gcl_gl_delete_program(program);
}

GLboolean APIENTRY glIsProgram(GLuint program) {
    return gcl_gl_is_program(program);
}

void APIENTRY glViewport(GLint x, GLint y, GLsizei width, GLsizei height) {
    gcl_gl_viewport(x, y, width, height);
}

void APIENTRY glClearColor(GLfloat red, GLfloat green, GLfloat blue, GLfloat alpha) {
    gcl_gl_clear_color(red, green, blue, alpha);
}

void APIENTRY glClearDepth(GLdouble depth) {
    gcl_gl_clear_depth(depth);
}

void APIENTRY glClear(GLbitfield mask) {
    (void)mask;
}

void APIENTRY glDrawArrays(GLenum mode, GLint first, GLsizei count) {
    (void)mode;
    (void)first;
    (void)count;
    gcl_gl_record_draw();
}

void APIENTRY glDrawElements(GLenum mode, GLsizei count, GLenum type, const void *indices) {
    (void)mode;
    (void)count;
    (void)type;
    (void)indices;
    gcl_gl_record_draw();
}

void APIENTRY glDispatchCompute(GLuint num_groups_x, GLuint num_groups_y, GLuint num_groups_z) {
    gcl_gl_dispatch_compute(num_groups_x, num_groups_y, num_groups_z);
}

void APIENTRY glMemoryBarrier(GLbitfield barriers) {
    (void)barriers;
}

void APIENTRY glFlush(void) {
}

void APIENTRY glFinish(void) {
}

/* ---- Dispatch Table for DrvGetProcAddress (must match GlProcId order) ---- */
static const PROC g_ext_procs[68] = {
    (PROC)wglCreateContextAttribsARB,
    (PROC)wglChoosePixelFormatARB,
    (PROC)wglGetPixelFormatAttribivARB,
    (PROC)wglGetExtensionsStringARB,
    (PROC)wglSwapIntervalEXT,
    (PROC)glGetString,
    (PROC)glGetStringi,
    (PROC)glGetIntegerv,
    (PROC)glGetError,
    (PROC)glGenVertexArrays,
    (PROC)glBindVertexArray,
    (PROC)glDeleteVertexArrays,
    (PROC)glIsVertexArray,
    (PROC)glGenBuffers,
    (PROC)glBindBuffer,
    (PROC)glBufferData,
    (PROC)glBufferStorage,
    (PROC)glCreateBuffers,
    (PROC)glNamedBufferStorage,
    (PROC)glDeleteBuffers,
    (PROC)glIsBuffer,
    (PROC)glGenTextures,
    (PROC)glBindTexture,
    (PROC)glTexImage2D,
    (PROC)glTexStorage2D,
    (PROC)glTexStorage2DMultisample,
    (PROC)glCreateTextures,
    (PROC)glDeleteTextures,
    (PROC)glIsTexture,
    (PROC)glGenFramebuffers,
    (PROC)glBindFramebuffer,
    (PROC)glFramebufferTexture2D,
    (PROC)glFramebufferRenderbuffer,
    (PROC)glCheckFramebufferStatus,
    (PROC)glDeleteFramebuffers,
    (PROC)glIsFramebuffer,
    (PROC)glGenRenderbuffers,
    (PROC)glBindRenderbuffer,
    (PROC)glRenderbufferStorage,
    (PROC)glRenderbufferStorageMultisample,
    (PROC)glDeleteRenderbuffers,
    (PROC)glIsRenderbuffer,
    (PROC)glCreateShader,
    (PROC)glShaderSource,
    (PROC)glCompileShader,
    (PROC)glGetShaderiv,
    (PROC)glGetShaderInfoLog,
    (PROC)glDeleteShader,
    (PROC)glIsShader,
    (PROC)glCreateProgram,
    (PROC)glAttachShader,
    (PROC)glDetachShader,
    (PROC)glLinkProgram,
    (PROC)glGetProgramiv,
    (PROC)glGetProgramInfoLog,
    (PROC)glUseProgram,
    (PROC)glDeleteProgram,
    (PROC)glIsProgram,
    (PROC)glViewport,
    (PROC)glClearColor,
    (PROC)glClearDepth,
    (PROC)glClear,
    (PROC)glDrawArrays,
    (PROC)glDrawElements,
    (PROC)glDispatchCompute,
    (PROC)glMemoryBarrier,
    (PROC)glFlush,
    (PROC)glFinish,
};

static GLCLTPROCTABLE g_gl_proc_table;
static int g_gl_proc_table_init = 0;

static void APIENTRY gcl_gl_noop_stub(void) {
}

static void init_gl_proc_table(void) {
    if (g_gl_proc_table_init) {
        return;
    }
    g_gl_proc_table.cEntries = 336;
    for (int i = 0; i < 336; ++i) {
        g_gl_proc_table.glDispatchTable[i] = (PROC)gcl_gl_noop_stub;
    }
    /* Standard Windows opengl32.dll GL 1.1 dispatch table indices */
    g_gl_proc_table.glDispatchTable[203] = (PROC)glClear;
    g_gl_proc_table.glDispatchTable[206] = (PROC)glClearColor;
    g_gl_proc_table.glDispatchTable[208] = (PROC)glClearDepth;
    g_gl_proc_table.glDispatchTable[216] = (PROC)glFinish;
    g_gl_proc_table.glDispatchTable[217] = (PROC)glFlush;
    g_gl_proc_table.glDispatchTable[261] = (PROC)glGetError;
    g_gl_proc_table.glDispatchTable[263] = (PROC)glGetIntegerv;
    g_gl_proc_table.glDispatchTable[275] = (PROC)glGetString;
    g_gl_proc_table.glDispatchTable[305] = (PROC)glViewport;
    g_gl_proc_table.glDispatchTable[307] = (PROC)glBindTexture;
    g_gl_proc_table.glDispatchTable[310] = (PROC)glDrawArrays;
    g_gl_proc_table.glDispatchTable[311] = (PROC)glDrawElements;
    g_gl_proc_table.glDispatchTable[322] = (PROC)glDeleteTextures;
    g_gl_proc_table.glDispatchTable[323] = (PROC)glGenTextures;
    g_gl_proc_table.glDispatchTable[324] = (PROC)glIsTexture;
    g_gl_proc_table_init = 1;
}

/* ---- Windows OpenGL ICD Entrypoints (Drv*) ---- */

BOOL WINAPI DrvValidateVersion(ULONG ulVersion) {
    return gcl_gl_validate_version((uint32_t)ulVersion) ? TRUE : FALSE;
}

DHGLRC WINAPI DrvCreateContext(HDC hdc) {
    return (DHGLRC)gcl_gl_create_context((uint64_t)(uintptr_t)hdc);
}

DHGLRC WINAPI DrvCreateLayerContext(HDC hdc, int iLayerPlane) {
    return (DHGLRC)gcl_gl_create_layer_context((uint64_t)(uintptr_t)hdc, iLayerPlane);
}

BOOL WINAPI DrvDeleteContext(DHGLRC dhglrc) {
    return gcl_gl_delete_context((uint64_t)dhglrc) ? TRUE : FALSE;
}

PGLCLTPROCTABLE WINAPI DrvSetContext(HDC hdc, DHGLRC dhglrc, PFN_SETPROCTABLE pfnSetProcTable) {
    init_gl_proc_table();
    if (!gcl_gl_set_context((uint64_t)(uintptr_t)hdc, (uint64_t)dhglrc)) {
        return NULL;
    }
    if (dhglrc == 0) {
        return NULL;
    }
    if (pfnSetProcTable != NULL) {
        pfnSetProcTable(&g_gl_proc_table);
    }
    return &g_gl_proc_table;
}

BOOL WINAPI DrvReleaseContext(DHGLRC dhglrc) {
    return gcl_gl_release_context((uint64_t)dhglrc) ? TRUE : FALSE;
}

LONG WINAPI DrvDescribePixelFormat(HDC hdc, INT iPixelFormat, ULONG cjpfd, PIXELFORMATDESCRIPTOR *ppfd) {
    (void)hdc;
    return (LONG)gcl_gl_describe_pixel_format((int32_t)iPixelFormat, (uint32_t)cjpfd, ppfd);
}

BOOL WINAPI DrvSetPixelFormat(HDC hdc, LONG iPixelFormat) {
    return gcl_gl_set_pixel_format((uint64_t)(uintptr_t)hdc, (int32_t)iPixelFormat) ? TRUE : FALSE;
}

BOOL WINAPI DrvSwapBuffers(HDC hdc) {
    return gcl_gl_swap_buffers((uint64_t)(uintptr_t)hdc) ? TRUE : FALSE;
}

PROC WINAPI DrvGetProcAddress(LPCSTR lpszProc) {
    int32_t id = gcl_gl_lookup_proc_id(lpszProc);
    if (id < 0 || id >= 68) {
        return NULL;
    }
    return g_ext_procs[id];
}

BOOL WINAPI DrvCopyContext(DHGLRC dhglrcSrc, DHGLRC dhglrcDst, UINT mask) {
    return gcl_gl_copy_context((uint64_t)dhglrcSrc, (uint64_t)dhglrcDst, (uint32_t)mask) ? TRUE : FALSE;
}

BOOL WINAPI DrvShareLists(DHGLRC dhglrc1, DHGLRC dhglrc2) {
    return gcl_gl_share_lists((uint64_t)dhglrc1, (uint64_t)dhglrc2) ? TRUE : FALSE;
}

BOOL WINAPI DllMain(HINSTANCE hinstDLL, DWORD fdwReason, LPVOID lpReserved) {
    (void)lpReserved;
    if (fdwReason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(hinstDLL);
        init_gl_proc_table();
    }
    return TRUE;
}
