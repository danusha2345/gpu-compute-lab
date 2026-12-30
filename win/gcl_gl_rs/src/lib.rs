#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod dispatch;
pub mod entrypoints;
pub mod extensions;
pub mod ffi;
pub mod glsl_to_ptx;
pub mod pixel_format;
pub mod raster;
pub mod resolve_procs;
pub mod resolve_stubs;
pub mod state;
pub mod tex_meta;
pub mod tex_store;
pub mod types;
pub mod wgl_attr;

#[cfg(not(any(test, feature = "std")))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use core::ffi::CStr;

    use crate::dispatch::{ALL_GL_PROCS, GL_PROC_COUNT, GlProcId, lookup_proc_id};
    use crate::extensions::{GL_EXTENSIONS_LIST, GL_NUM_EXTENSIONS_COUNT};
    use crate::pixel_format::{
        PIXEL_FORMAT_COUNT, choose_pixel_format_arb, describe_pixel_format,
        get_pixel_format_attrib_iv,
    };
    use crate::state::GlState;
    use crate::types::{
        GCL_GL_MAX_COLOR_ATTACHMENTS, GCL_GL_MAX_SAMPLES, GCL_GL_MAX_TEXTURE_SIZE,
        GL_ARRAY_BUFFER, GL_ARRAY_BUFFER_BINDING, GL_ATTACHED_SHADERS, GL_COLOR_ATTACHMENT0,
        GL_COMPILE_STATUS, GL_COMPUTE_SHADER, GL_CONTEXT_COMPATIBILITY_PROFILE_BIT,
        GL_CONTEXT_CORE_PROFILE_BIT, GL_CONTEXT_PROFILE_MASK, GL_CURRENT_PROGRAM,
        GL_DEPTH_ATTACHMENT, GL_DEPTH_COMPONENT32F, GL_EXTENSIONS, GL_FALSE, GL_FRAGMENT_SHADER,
        GL_FRAMEBUFFER, GL_FRAMEBUFFER_COMPLETE, GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT,
        GL_HANDLE_TYPE_OPAQUE_WIN32_EXT, GL_INVALID_ENUM, GL_INVALID_OPERATION, GL_INVALID_VALUE,
        GL_LINK_STATUS, GL_MAJOR_VERSION, GL_MAX_COLOR_ATTACHMENTS, GL_MAX_SAMPLES,
        GL_MAX_TEXTURE_SIZE, GL_MINOR_VERSION, GL_NO_ERROR, GL_NUM_EXTENSIONS, GL_RENDERBUFFER,
        GL_RENDERER, GL_RGBA, GL_RGBA8, GL_RGBA16F, GL_SHADER_STORAGE_BUFFER,
        GL_SHADING_LANGUAGE_VERSION, GL_STATIC_DRAW, GL_TEXTURE_2D, GL_TEXTURE_2D_MULTISAMPLE,
        GL_TRUE, GL_UNSIGNED_BYTE, GL_VENDOR, GL_VERSION, GL_VERTEX_ARRAY_BINDING,
        GL_VERTEX_SHADER, GL_VIEWPORT, ICD_VERSION_1, ICD_VERSION_2, PFD_DOUBLEBUFFER,
        PFD_SUPPORT_OPENGL, PixelFormatDescriptor, WGL_COLOR_BITS_ARB,
        WGL_CONTEXT_COMPATIBILITY_PROFILE_BIT_ARB, WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
        WGL_CONTEXT_MAJOR_VERSION_ARB, WGL_CONTEXT_MINOR_VERSION_ARB,
        WGL_CONTEXT_PROFILE_MASK_ARB, WGL_DEPTH_BITS_ARB, WGL_DOUBLE_BUFFER_ARB,
        WGL_DRAW_TO_WINDOW_ARB, WGL_FRAMEBUFFER_SRGB_CAPABLE_ARB, WGL_NUMBER_PIXEL_FORMATS_ARB,
        WGL_PIXEL_TYPE_ARB, WGL_SAMPLE_BUFFERS_ARB, WGL_SAMPLES_ARB, WGL_STENCIL_BITS_ARB,
        WGL_SUPPORT_OPENGL_ARB, WGL_TYPE_RGBA_ARB, WGL_TYPE_RGBA_FLOAT_ARB,
    };

    unsafe fn ptr_to_str<'a>(p: *const u8) -> &'a str {
        assert!(!p.is_null());
        unsafe { CStr::from_ptr(p as *const i8) }.to_str().unwrap()
    }

    #[test]
    fn test_01_validate_version() {
        assert!(GlState::validate_version(ICD_VERSION_1));
        assert!(GlState::validate_version(ICD_VERSION_2));
        assert!(!GlState::validate_version(0));
        assert!(!GlState::validate_version(99));
    }

    #[test]
    fn test_02_pixel_format_descriptor_layout_and_rgba8_d24s8() {
        assert_eq!(core::mem::size_of::<PixelFormatDescriptor>(), 40);
        assert_eq!(describe_pixel_format(1, 0, None), PIXEL_FORMAT_COUNT);
        let mut pfd = PixelFormatDescriptor::zeroed();
        let count = describe_pixel_format(1, 40, Some(&mut pfd));
        assert_eq!(count, PIXEL_FORMAT_COUNT);
        assert_eq!(pfd.c_color_bits, 32);
        assert_eq!(pfd.c_red_bits, 8);
        assert_eq!(pfd.c_depth_bits, 24);
        assert_eq!(pfd.c_stencil_bits, 8);
        assert_ne!(pfd.dw_flags & PFD_DOUBLEBUFFER, 0);
        assert_ne!(pfd.dw_flags & PFD_SUPPORT_OPENGL, 0);
        // Out of range returns 0
        assert_eq!(describe_pixel_format(0, 40, Some(&mut pfd)), 0);
        assert_eq!(describe_pixel_format(999, 40, Some(&mut pfd)), 0);
    }

    #[test]
    fn test_03_choose_pixel_format_rgba8_d24s8_srgb() {
        let attribs = [
            WGL_DRAW_TO_WINDOW_ARB, 1,
            WGL_SUPPORT_OPENGL_ARB, 1,
            WGL_DOUBLE_BUFFER_ARB, 1,
            WGL_PIXEL_TYPE_ARB, WGL_TYPE_RGBA_ARB,
            WGL_COLOR_BITS_ARB, 32,
            WGL_DEPTH_BITS_ARB, 24,
            WGL_STENCIL_BITS_ARB, 8,
            WGL_FRAMEBUFFER_SRGB_CAPABLE_ARB, 1,
            0,
        ];
        let mut fmts = [0i32; 8];
        let n = choose_pixel_format_arb(&attribs, &mut fmts);
        assert!(n >= 1);
        assert_eq!(fmts[0], 1);
    }

    #[test]
    fn test_04_choose_pixel_format_rgba16f_d32f_msaa4x() {
        let attribs = [
            WGL_DRAW_TO_WINDOW_ARB, 1,
            WGL_SUPPORT_OPENGL_ARB, 1,
            WGL_DOUBLE_BUFFER_ARB, 1,
            WGL_PIXEL_TYPE_ARB, WGL_TYPE_RGBA_FLOAT_ARB,
            WGL_COLOR_BITS_ARB, 64,
            WGL_DEPTH_BITS_ARB, 32,
            WGL_SAMPLE_BUFFERS_ARB, 1,
            WGL_SAMPLES_ARB, 4,
            0,
        ];
        let mut fmts = [0i32; 8];
        let n = choose_pixel_format_arb(&attribs, &mut fmts);
        assert_eq!(n, 1);
        assert_eq!(fmts[0], 3);

        let query = [
            WGL_NUMBER_PIXEL_FORMATS_ARB,
            WGL_PIXEL_TYPE_ARB,
            WGL_COLOR_BITS_ARB,
            WGL_DEPTH_BITS_ARB,
            WGL_SAMPLES_ARB,
        ];
        let mut vals = [0i32; 5];
        assert!(get_pixel_format_attrib_iv(fmts[0], &query, &mut vals));
        assert_eq!(vals[0], PIXEL_FORMAT_COUNT);
        assert_eq!(vals[1], WGL_TYPE_RGBA_FLOAT_ARB);
        assert_eq!(vals[2], 64);
        assert_eq!(vals[3], 32);
        assert_eq!(vals[4], 4);
    }

    #[test]
    fn test_05_create_core_and_compatibility_contexts() {
        let mut st = GlState::new();
        let hdc = 0x1000u64;
        assert!(st.set_pixel_format(hdc, 1));
        assert_eq!(st.get_surface_pixel_format(hdc), 1);

        let core_attribs = [
            WGL_CONTEXT_MAJOR_VERSION_ARB, 4,
            WGL_CONTEXT_MINOR_VERSION_ARB, 5,
            WGL_CONTEXT_PROFILE_MASK_ARB, WGL_CONTEXT_CORE_PROFILE_BIT_ARB as i32,
            0,
        ];
        let core_ctx = st.create_context_attribs(hdc, 0, &core_attribs);
        assert_ne!(core_ctx, 0);
        assert!(st.set_context(hdc, core_ctx));

        let mut val = [0i32; 1];
        st.get_integerv(GL_CONTEXT_PROFILE_MASK, &mut val);
        assert_eq!(val[0], GL_CONTEXT_CORE_PROFILE_BIT as i32);

        let compat_attribs = [
            WGL_CONTEXT_MAJOR_VERSION_ARB, 4,
            WGL_CONTEXT_MINOR_VERSION_ARB, 5,
            WGL_CONTEXT_PROFILE_MASK_ARB, WGL_CONTEXT_COMPATIBILITY_PROFILE_BIT_ARB as i32,
            0,
        ];
        let compat_ctx = st.create_context_attribs(hdc, 0, &compat_attribs);
        assert_ne!(compat_ctx, 0);
        assert!(st.set_context(hdc, compat_ctx));
        st.get_integerv(GL_CONTEXT_PROFILE_MASK, &mut val);
        assert_eq!(val[0], GL_CONTEXT_COMPATIBILITY_PROFILE_BIT as i32);

        // Reject unsupported OpenGL 4.9
        let bad_attribs = [
            WGL_CONTEXT_MAJOR_VERSION_ARB, 4,
            WGL_CONTEXT_MINOR_VERSION_ARB, 9,
            0,
        ];
        assert_eq!(st.create_context_attribs(hdc, 0, &bad_attribs), 0);
    }

    #[test]
    fn test_06_gl_get_string_and_limits() {
        let mut st = GlState::new();
        let hdc = 0x2000u64;
        let ctx = st.create_layer_context(hdc, 0);
        assert!(st.set_context(hdc, ctx));

        unsafe {
            assert_eq!(ptr_to_str(st.get_string(GL_VENDOR)), "GCL6 Open Source");
            assert_eq!(ptr_to_str(st.get_string(GL_VERSION)), "4.5.0 GCL6");
            assert_eq!(
                ptr_to_str(st.get_string(GL_SHADING_LANGUAGE_VERSION)),
                "4.50 GCL6"
            );
            assert!(ptr_to_str(st.get_string(GL_RENDERER)).contains("GCL6"));
        }

        let mut v = [0i32; 1];
        st.get_integerv(GL_MAJOR_VERSION, &mut v);
        assert_eq!(v[0], 4);
        st.get_integerv(GL_MINOR_VERSION, &mut v);
        assert_eq!(v[0], 5);
        st.get_integerv(GL_MAX_TEXTURE_SIZE, &mut v);
        assert_eq!(v[0], GCL_GL_MAX_TEXTURE_SIZE);
        st.get_integerv(GL_MAX_COLOR_ATTACHMENTS, &mut v);
        assert_eq!(v[0], GCL_GL_MAX_COLOR_ATTACHMENTS);
        st.get_integerv(GL_MAX_SAMPLES, &mut v);
        assert_eq!(v[0], GCL_GL_MAX_SAMPLES);
        st.get_integerv(GL_NUM_EXTENSIONS, &mut v);
        assert_eq!(v[0], GL_NUM_EXTENSIONS_COUNT);
        assert_eq!(st.get_error(), GL_NO_ERROR);
    }

    #[test]
    fn test_07_gl_get_stringi_required_extensions() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0x3000, 0);
        st.set_context(0x3000, ctx);

        let required = [
            "GL_ARB_direct_state_access",
            "GL_ARB_shader_storage_buffer_object",
            "GL_ARB_compute_shader",
            "GL_EXT_memory_object",
            "GL_EXT_memory_object_win32",
            "GL_EXT_semaphore_win32",
        ];

        for req in required {
            let mut found = false;
            for i in 0..(GL_EXTENSIONS_LIST.len() as u32) {
                let s = unsafe { ptr_to_str(st.get_stringi(GL_EXTENSIONS, i)) };
                if s == req {
                    found = true;
                    break;
                }
            }
            assert!(found, "missing required extension {req}");
        }

        // Out-of-range index returns NULL and sets GL_INVALID_VALUE
        assert!(st.get_stringi(GL_EXTENSIONS, 9999).is_null());
        assert_ne!(st.get_error(), GL_NO_ERROR);
    }

    #[test]
    fn test_08_vao_and_buffer_lifecycle() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0x4000, 0);
        st.set_context(0x4000, ctx);

        let mut vaos = [0u32; 2];
        st.gen_vertex_arrays(&mut vaos);
        assert_ne!(vaos[0], 0);
        assert_eq!(st.is_vertex_array(vaos[0]), GL_FALSE);
        st.bind_vertex_array(vaos[0]);
        assert_eq!(st.is_vertex_array(vaos[0]), GL_TRUE);

        let mut bound = [0i32; 1];
        st.get_integerv(GL_VERTEX_ARRAY_BINDING, &mut bound);
        assert_eq!(bound[0], vaos[0] as i32);

        let mut bufs = [0u32; 2];
        st.gen_buffers(&mut bufs, false);
        st.bind_buffer(GL_ARRAY_BUFFER, bufs[0]);
        st.buffer_data(GL_ARRAY_BUFFER, 4096, 0x88E4);
        assert_eq!(st.is_buffer(bufs[0]), GL_TRUE);
        st.get_integerv(GL_ARRAY_BUFFER_BINDING, &mut bound);
        assert_eq!(bound[0], bufs[0] as i32);

        // DSA immutable storage
        let mut dsa_buf = [0u32; 1];
        st.gen_buffers(&mut dsa_buf, true);
        assert_eq!(st.is_buffer(dsa_buf[0]), GL_TRUE);
        st.named_buffer_storage(dsa_buf[0], 1024, 0x0040);
        assert_eq!(st.get_error(), GL_NO_ERROR);

        st.delete_buffers(&bufs);
        st.delete_vertex_arrays(&vaos);
        assert_eq!(st.is_buffer(bufs[0]), GL_FALSE);
        assert_eq!(st.is_vertex_array(vaos[0]), GL_FALSE);
    }

    #[test]
    fn test_09_texture_renderbuffer_fbo_completeness() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0x5000, 0);
        st.set_context(0x5000, ctx);

        let mut tex = [0u32; 1];
        st.gen_textures(&mut tex, 0);
        st.bind_texture(GL_TEXTURE_2D, tex[0]);
        st.tex_storage_2d(GL_TEXTURE_2D, 1, GL_RGBA8, 1920, 1080, 1);
        assert_eq!(st.is_texture(tex[0]), GL_TRUE);

        let mut ms_tex = [0u32; 1];
        st.gen_textures(&mut ms_tex, 0);
        st.bind_texture(GL_TEXTURE_2D_MULTISAMPLE, ms_tex[0]);
        st.tex_storage_2d(GL_TEXTURE_2D_MULTISAMPLE, 1, GL_RGBA16F, 1920, 1080, 4);
        assert_eq!(st.is_texture(ms_tex[0]), GL_TRUE);

        let mut rbo = [0u32; 1];
        st.gen_renderbuffers(&mut rbo);
        st.bind_renderbuffer(GL_RENDERBUFFER, rbo[0]);
        st.renderbuffer_storage(GL_RENDERBUFFER, 4, GL_DEPTH_COMPONENT32F, 1920, 1080);
        assert_eq!(st.is_renderbuffer(rbo[0]), GL_TRUE);

        let mut fbo = [0u32; 1];
        st.gen_framebuffers(&mut fbo);
        st.bind_framebuffer(GL_FRAMEBUFFER, fbo[0]);
        assert_eq!(
            st.check_framebuffer_status(GL_FRAMEBUFFER),
            GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT
        );

        st.framebuffer_attach(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, ms_tex[0]);
        st.framebuffer_attach(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, rbo[0]);
        assert_eq!(
            st.check_framebuffer_status(GL_FRAMEBUFFER),
            GL_FRAMEBUFFER_COMPLETE
        );
        assert_eq!(st.get_error(), GL_NO_ERROR);
    }

    #[test]
    fn test_10_shader_compile_and_program_link() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0x6000, 0);
        st.set_context(0x6000, ctx);

        let vs = st.create_shader(GL_VERTEX_SHADER);
        let fs = st.create_shader(GL_FRAGMENT_SHADER);
        assert_eq!(st.is_shader(vs), GL_TRUE);
        assert_eq!(st.is_shader(fs), GL_TRUE);

        st.shader_source(vs, 64, false);
        st.compile_shader(vs);
        assert_eq!(st.get_shaderiv(vs, GL_COMPILE_STATUS), Some(GL_TRUE as i32));

        st.shader_source(fs, 64, false);
        st.compile_shader(fs);
        assert_eq!(st.get_shaderiv(fs, GL_COMPILE_STATUS), Some(GL_TRUE as i32));

        let prog = st.create_program();
        assert_eq!(st.is_program(prog), GL_TRUE);
        st.attach_shader(prog, vs);
        st.attach_shader(prog, fs);
        assert_eq!(st.get_programiv(prog, GL_ATTACHED_SHADERS), Some(2));

        st.link_program(prog);
        assert_eq!(st.get_programiv(prog, GL_LINK_STATUS), Some(GL_TRUE as i32));

        st.use_program(prog);
        let mut cur = [0i32; 1];
        st.get_integerv(GL_CURRENT_PROGRAM, &mut cur);
        assert_eq!(cur[0], prog as i32);
        assert_eq!(st.get_error(), GL_NO_ERROR);
    }

    #[test]
    fn test_11_shader_compile_failure_blocks_link_and_use() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0x7000, 0);
        st.set_context(0x7000, ctx);

        let cs = st.create_shader(GL_COMPUTE_SHADER);
        st.shader_source(cs, 20, true); // contains #error
        st.compile_shader(cs);
        assert_eq!(st.get_shaderiv(cs, GL_COMPILE_STATUS), Some(GL_FALSE as i32));

        let prog = st.create_program();
        st.attach_shader(prog, cs);
        st.link_program(prog);
        assert_eq!(st.get_programiv(prog, GL_LINK_STATUS), Some(GL_FALSE as i32));

        st.use_program(prog);
        assert_eq!(st.get_error(), GL_INVALID_OPERATION);
    }

    #[test]
    fn test_12_share_lists_and_copy_context() {
        let mut st = GlState::new();
        let hdc = 0x8000u64;
        let c1 = st.create_layer_context(hdc, 0);
        let c2 = st.create_layer_context(hdc, 0);
        assert_ne!(st.context_share_group(c1), st.context_share_group(c2));

        assert!(st.share_lists(c1, c2));
        assert_eq!(st.context_share_group(c1), st.context_share_group(c2));

        st.set_context(hdc, c1);
        st.viewport(10, 20, 1280, 720);
        assert!(st.copy_context(c1, c2, 0xFFFF_FFFF));

        st.set_context(hdc, c2);
        let mut vp = [0i32; 4];
        st.get_integerv(GL_VIEWPORT, &mut vp);
        assert_eq!(vp, [10, 20, 1280, 720]);
    }

    #[test]
    fn test_13_swap_buffers_and_release_delete_context() {
        let mut st = GlState::new();
        let hdc = 0x9000u64;
        assert!(st.set_pixel_format(hdc, 3));
        let ctx = st.create_layer_context(hdc, 0);
        assert!(st.set_context(hdc, ctx));
        assert_eq!(st.current_context(), ctx);

        assert!(st.swap_buffers(hdc));
        assert!(st.swap_buffers(hdc));
        assert_eq!(st.swap_count(hdc), 2);

        assert!(st.release_context(ctx));
        assert_eq!(st.current_context(), 0);
        assert!(st.delete_context(ctx));
        assert!(!st.delete_context(ctx));
    }

    #[test]
    fn test_14_dispatch_proc_lookup_completeness() {
        assert_eq!(ALL_GL_PROCS.len(), GL_PROC_COUNT);
        assert_eq!(
            lookup_proc_id(b"wglCreateContextAttribsARB"),
            Some(GlProcId::WglCreateContextAttribsARB)
        );
        assert_eq!(
            lookup_proc_id(b"wglChoosePixelFormatARB"),
            Some(GlProcId::WglChoosePixelFormatARB)
        );
        assert_eq!(lookup_proc_id(b"glDispatchCompute"), Some(GlProcId::GlDispatchCompute));
        assert_eq!(lookup_proc_id(b"glNamedBufferStorage"), Some(GlProcId::GlNamedBufferStorage));
        assert_eq!(lookup_proc_id(b"glDoesNotExist"), None);
    }

    #[test]
    fn test_15_ssbo_and_compute_dispatch_and_error_handling() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xA000, 0);
        st.set_context(0xA000, ctx);

        let mut ssbo = [0u32; 1];
        st.gen_buffers(&mut ssbo, false);
        st.bind_buffer(GL_SHADER_STORAGE_BUFFER, ssbo[0]);
        st.buffer_storage(GL_SHADER_STORAGE_BUFFER, 65536, 0x0040);
        st.record_compute_dispatch(16, 16, 1);
        assert_eq!(st.get_error(), GL_NO_ERROR);

        // Invalid enum check
        assert!(st.get_string(0xDEAD).is_null());
        assert_eq!(st.get_error(), GL_INVALID_ENUM);
        assert_eq!(st.get_error(), GL_NO_ERROR);
    }

    #[test]
    fn test_16_buffer_sub_data_and_get_buffer_sub_data_bounds() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xB000, 0);
        st.set_context(0xB000, ctx);

        let mut buf = [0u32; 1];
        st.gen_buffers(&mut buf, false);
        st.bind_buffer(GL_ARRAY_BUFFER, buf[0]);
        assert_eq!(st.buffer_data(GL_ARRAY_BUFFER, 4096, GL_STATIC_DRAW), Some(buf[0]));
        assert_eq!(st.buffer_sub_data(GL_ARRAY_BUFFER, 512, 1024), Some(buf[0]));
        assert_eq!(st.get_buffer_sub_data(GL_ARRAY_BUFFER, 0, 4096), Some(buf[0]));
        assert_eq!(st.get_error(), GL_NO_ERROR);

        let info = st.buffer_info(buf[0]).expect("buffer metadata");
        assert_eq!(info.size, 4096);
        assert_eq!(info.upload_count, 2);
        assert_eq!(info.readback_count, 1);
        assert_eq!(info.last_subdata_offset, 512);
        assert_eq!(info.last_subdata_size, 1024);

        // Out-of-bounds subdata write -> GL_INVALID_VALUE
        assert_eq!(st.buffer_sub_data(GL_ARRAY_BUFFER, 3584, 1024), None);
        assert_eq!(st.get_error(), GL_INVALID_VALUE);

        // Negative offset readback -> GL_INVALID_VALUE
        assert_eq!(st.get_buffer_sub_data(GL_ARRAY_BUFFER, -16, 64), None);
        assert_eq!(st.get_error(), GL_INVALID_VALUE);

        // Unbound buffer -> GL_INVALID_OPERATION
        st.bind_buffer(GL_ARRAY_BUFFER, 0);
        assert_eq!(st.buffer_sub_data(GL_ARRAY_BUFFER, 0, 64), None);
        assert_eq!(st.get_error(), GL_INVALID_OPERATION);
    }

    #[test]
    fn test_17_tex_image_2d_and_tex_sub_image_2d_validation() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xB100, 0);
        st.set_context(0xB100, ctx);

        let mut tex = [0u32; 1];
        st.gen_textures(&mut tex, 0);
        st.bind_texture(GL_TEXTURE_2D, tex[0]);
        assert!(st.tex_image_2d(
            GL_TEXTURE_2D,
            0,
            GL_RGBA8,
            256,
            128,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE
        ));
        assert!(st.tex_sub_image_2d(
            GL_TEXTURE_2D,
            0,
            32,
            16,
            64,
            48,
            GL_RGBA,
            GL_UNSIGNED_BYTE
        ));
        assert_eq!(st.get_error(), GL_NO_ERROR);

        let tinfo = st.texture_info(tex[0]).expect("texture metadata");
        assert_eq!(tinfo.width, 256);
        assert_eq!(tinfo.height, 128);
        assert_eq!(tinfo.internal_format, GL_RGBA8);
        assert_eq!(tinfo.format, GL_RGBA);
        assert_eq!(tinfo.pixel_type, GL_UNSIGNED_BYTE);
        assert_eq!(tinfo.upload_count, 2);
        assert_eq!(tinfo.last_subimage_rect, [32, 16, 64, 48]);

        // Out-of-bounds subimage rect -> GL_INVALID_VALUE
        assert!(!st.tex_sub_image_2d(
            GL_TEXTURE_2D,
            0,
            200,
            0,
            64,
            16,
            GL_RGBA,
            GL_UNSIGNED_BYTE
        ));
        assert_eq!(st.get_error(), GL_INVALID_VALUE);

        // Non-zero border -> GL_INVALID_VALUE
        assert!(!st.tex_image_2d(
            GL_TEXTURE_2D,
            0,
            GL_RGBA8,
            64,
            64,
            1,
            GL_RGBA,
            GL_UNSIGNED_BYTE
        ));
        assert_eq!(st.get_error(), GL_INVALID_VALUE);

        // Invalid pixel format -> GL_INVALID_ENUM
        assert!(!st.tex_sub_image_2d(
            GL_TEXTURE_2D,
            0,
            0,
            0,
            16,
            16,
            0xDEAD,
            GL_UNSIGNED_BYTE
        ));
        assert_eq!(st.get_error(), GL_INVALID_ENUM);
    }

    #[test]
    fn test_18_memory_object_win32_lifecycle_and_import() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xB200, 0);
        st.set_context(0xB200, ctx);

        let mut mems = [0u32; 2];
        st.create_memory_objects_ext(&mut mems);
        assert_ne!(mems[0], 0);
        assert_ne!(mems[1], 0);
        assert_eq!(st.is_memory_object_ext(mems[0]), GL_TRUE);

        // Invalid handle type -> GL_INVALID_ENUM
        assert!(!st.import_memory_win32_handle_ext(mems[0], 65536, 0xBAD0, 0x1234));
        assert_eq!(st.get_error(), GL_INVALID_ENUM);

        // Null handle -> GL_INVALID_VALUE
        assert!(!st.import_memory_win32_handle_ext(
            mems[0],
            65536,
            GL_HANDLE_TYPE_OPAQUE_WIN32_EXT,
            0
        ));
        assert_eq!(st.get_error(), GL_INVALID_VALUE);

        // Valid import
        assert!(st.import_memory_win32_handle_ext(
            mems[0],
            65536,
            GL_HANDLE_TYPE_OPAQUE_WIN32_EXT,
            0x0000_0400
        ));
        assert_eq!(st.get_error(), GL_NO_ERROR);
        let minfo = st.memory_object_info(mems[0]).expect("memory object");
        assert!(minfo.imported);
        assert_eq!(minfo.size, 65536);
        assert_eq!(minfo.win32_handle, 0x0000_0400);

        // Re-importing same object -> GL_INVALID_OPERATION
        assert!(!st.import_memory_win32_handle_ext(
            mems[0],
            65536,
            GL_HANDLE_TYPE_OPAQUE_WIN32_EXT,
            0x0000_0800
        ));
        assert_eq!(st.get_error(), GL_INVALID_OPERATION);

        st.delete_memory_objects_ext(&mems);
        assert_eq!(st.is_memory_object_ext(mems[0]), GL_FALSE);
    }

    #[test]
    fn test_19_buffer_storage_mem_ext_bounds_and_immutability() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xB300, 0);
        st.set_context(0xB300, ctx);

        let mut mem = [0u32; 1];
        st.create_memory_objects_ext(&mut mem);
        assert!(st.import_memory_win32_handle_ext(
            mem[0],
            16384,
            GL_HANDLE_TYPE_OPAQUE_WIN32_EXT,
            0xCAFE_BABE
        ));

        let mut buf = [0u32; 1];
        st.gen_buffers(&mut buf, false);
        st.bind_buffer(GL_SHADER_STORAGE_BUFFER, buf[0]);

        // Exceeds memory object size -> GL_INVALID_VALUE
        assert_eq!(
            st.buffer_storage_mem_ext(GL_SHADER_STORAGE_BUFFER, 8192, mem[0], 12288),
            None
        );
        assert_eq!(st.get_error(), GL_INVALID_VALUE);

        // Valid memory-backed immutable buffer storage
        assert_eq!(
            st.buffer_storage_mem_ext(GL_SHADER_STORAGE_BUFFER, 4096, mem[0], 4096),
            Some(buf[0])
        );
        assert_eq!(st.get_error(), GL_NO_ERROR);
        let binfo = st.buffer_info(buf[0]).expect("buffer info");
        assert!(binfo.immutable);
        assert_eq!(binfo.size, 4096);
        assert_eq!(binfo.backed_memory_obj, mem[0]);
        assert_eq!(binfo.backed_memory_offset, 4096);

        // Cannot re-allocate immutable buffer with glBufferData
        assert_eq!(
            st.buffer_data(GL_SHADER_STORAGE_BUFFER, 1024, GL_STATIC_DRAW),
            None
        );
        assert_eq!(st.get_error(), GL_INVALID_OPERATION);
    }

    #[test]
    fn test_20_tex_storage_mem_2d_ext_validation() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xB400, 0);
        st.set_context(0xB400, ctx);

        let mut mem = [0u32; 1];
        st.create_memory_objects_ext(&mut mem);

        let mut tex = [0u32; 1];
        st.gen_textures(&mut tex, 0);
        st.bind_texture(GL_TEXTURE_2D, tex[0]);

        // Unimported memory object -> GL_INVALID_OPERATION
        assert!(!st.tex_storage_mem_2d_ext(GL_TEXTURE_2D, 1, GL_RGBA8, 512, 512, mem[0], 0));
        assert_eq!(st.get_error(), GL_INVALID_OPERATION);

        assert!(st.import_memory_win32_handle_ext(
            mem[0],
            1024 * 1024,
            GL_HANDLE_TYPE_OPAQUE_WIN32_EXT,
            0xDEAD_BEEF
        ));
        // Offset >= size -> GL_INVALID_VALUE
        assert!(!st.tex_storage_mem_2d_ext(
            GL_TEXTURE_2D,
            1,
            GL_RGBA8,
            512,
            512,
            mem[0],
            1024 * 1024
        ));
        assert_eq!(st.get_error(), GL_INVALID_VALUE);

        // Valid memory-backed 2D texture
        assert!(st.tex_storage_mem_2d_ext(GL_TEXTURE_2D, 1, GL_RGBA8, 512, 512, mem[0], 4096));
        assert_eq!(st.get_error(), GL_NO_ERROR);
        let tinfo = st.texture_info(tex[0]).expect("tex info");
        assert!(tinfo.immutable);
        assert_eq!(tinfo.width, 512);
        assert_eq!(tinfo.height, 512);
        assert_eq!(tinfo.backed_memory_obj, mem[0]);
        assert_eq!(tinfo.backed_memory_offset, 4096);

        // Immutable texture rejects glTexImage2D
        assert!(!st.tex_image_2d(
            GL_TEXTURE_2D,
            0,
            GL_RGBA8,
            256,
            256,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE
        ));
        assert_eq!(st.get_error(), GL_INVALID_OPERATION);
    }

    #[test]
    fn test_21_dispatch_new_buffer_tex_and_memobj_procs() {
        assert_eq!(lookup_proc_id(b"glBufferSubData"), Some(GlProcId::GlBufferSubData));
        assert_eq!(
            lookup_proc_id(b"glGetBufferSubData"),
            Some(GlProcId::GlGetBufferSubData)
        );
        assert_eq!(lookup_proc_id(b"glTexSubImage2D"), Some(GlProcId::GlTexSubImage2D));
        assert_eq!(
            lookup_proc_id(b"glCreateMemoryObjectsEXT"),
            Some(GlProcId::GlCreateMemoryObjectsEXT)
        );
        assert_eq!(
            lookup_proc_id(b"glDeleteMemoryObjectsEXT"),
            Some(GlProcId::GlDeleteMemoryObjectsEXT)
        );
        assert_eq!(
            lookup_proc_id(b"glImportMemoryWin32HandleEXT"),
            Some(GlProcId::GlImportMemoryWin32HandleEXT)
        );
        assert_eq!(
            lookup_proc_id(b"glBufferStorageMemEXT"),
            Some(GlProcId::GlBufferStorageMemEXT)
        );
        assert_eq!(
            lookup_proc_id(b"glTexStorageMem2DEXT"),
            Some(GlProcId::GlTexStorageMem2DEXT)
        );
        assert_eq!(
            lookup_proc_id(b"glIsMemoryObjectEXT"),
            Some(GlProcId::GlIsMemoryObjectEXT)
        );
        assert_eq!(
            lookup_proc_id(b"glBindBufferBase"),
            Some(GlProcId::GlBindBufferBase)
        );
        assert_eq!(
            lookup_proc_id(b"glGetTexImage"),
            Some(GlProcId::GlGetTexImage)
        );
    }

    #[test]
    fn test_22_glsl_compute_to_ptx_saxpy() {
        use crate::glsl_to_ptx::translate_glsl_compute_to_ptx;
        let glsl = br#"
            #version 450 core
            layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;
            layout(std430, binding = 0) readonly buffer BufA { float a[]; };
            layout(std430, binding = 1) readonly buffer BufB { float b[]; };
            layout(std430, binding = 2) writeonly buffer BufC { float c[]; };
            void main() {
                uint idx = gl_GlobalInvocationID.x;
                c[idx] = a[idx] * 2.0 + b[idx];
            }
        "#;
        let mut ptx = [0u8; 4096];
        let (len, meta) = translate_glsl_compute_to_ptx(glsl, &mut ptx).expect("translate ok");
        assert!(len > 64);
        assert_eq!(meta.local_size_x, 64);
        assert_eq!(meta.local_size_y, 1);
        assert_eq!(meta.local_size_z, 1);
        assert_eq!(meta.binding_count, 3);
        assert_eq!(&meta.bindings[..3], &[0, 1, 2]);
        let ptx_str = core::str::from_utf8(&ptx[..len]).unwrap();
        assert!(ptx_str.contains(".version 7.8"));
        assert!(ptx_str.contains(".target sm_75"));
        assert!(ptx_str.contains(".address_size 64"));
        assert!(ptx_str.contains(".visible .entry gcl_gl_compute_main"));
        assert!(ptx_str.contains("mul.f32"));
        assert!(ptx_str.contains("add.f32"));
        assert!(ptx_str.contains("st.global.f32"));
    }

    #[test]
    fn test_23_glsl_compute_to_ptx_clamp_and_div_and_guard() {
        use crate::glsl_to_ptx::translate_glsl_compute_to_ptx;
        let glsl = br#"
            #version 450 core
            layout(local_size_x = 32) in;
            layout(std430, binding = 0) buffer In { float x[]; };
            layout(std430, binding = 1) buffer Out { float y[]; };
            void main() {
                uint i = gl_GlobalInvocationID.x;
                if (i >= 256u) return;
                float t = (x[i] - 1.0) / 2.0;
                y[i] = clamp(t, 0.0, 1.0);
            }
        "#;
        let mut ptx = [0u8; 4096];
        let (len, meta) = translate_glsl_compute_to_ptx(glsl, &mut ptx).expect("translate ok");
        assert_eq!(meta.local_size_x, 32);
        assert_eq!(meta.binding_count, 2);
        let ptx_str = core::str::from_utf8(&ptx[..len]).unwrap();
        assert!(ptx_str.contains("setp.ge.u32 %p0, %r3, 256;"));
        assert!(ptx_str.contains("sub.f32"));
        assert!(ptx_str.contains("div.rn.f32"));
        assert!(ptx_str.contains("max.f32"));
        assert!(ptx_str.contains("min.f32"));
    }

    #[test]
    fn test_24_ssbo_bind_buffer_base_table_and_cleanup() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xC000, 0);
        st.set_context(0xC000, ctx);

        let mut bufs = [0u32; 3];
        st.gen_buffers(&mut bufs, false);
        assert!(st.bind_buffer_base(GL_SHADER_STORAGE_BUFFER, 0, bufs[0]));
        assert!(st.bind_buffer_base(GL_SHADER_STORAGE_BUFFER, 1, bufs[1]));
        assert!(st.bind_buffer_base(GL_SHADER_STORAGE_BUFFER, 15, bufs[2]));
        assert_eq!(st.bound_ssbo_at(0), bufs[0]);
        assert_eq!(st.bound_ssbo_at(1), bufs[1]);
        assert_eq!(st.bound_ssbo_at(15), bufs[2]);
        assert_eq!(st.get_error(), GL_NO_ERROR);

        // Index >= 16 -> GL_INVALID_VALUE
        assert!(!st.bind_buffer_base(GL_SHADER_STORAGE_BUFFER, 16, bufs[0]));
        assert_eq!(st.get_error(), GL_INVALID_VALUE);

        // Invalid target -> GL_INVALID_ENUM
        assert!(!st.bind_buffer_base(GL_ARRAY_BUFFER, 0, bufs[0]));
        assert_eq!(st.get_error(), GL_INVALID_ENUM);

        // Deleting buffer clears indexed SSBO binding
        st.delete_buffers(&[bufs[1]]);
        assert_eq!(st.bound_ssbo_at(1), 0);
    }

    #[test]
    fn test_25_dispatch_compute_validation_and_memory_barrier() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xC100, 0);
        st.set_context(0xC100, ctx);

        // No active program -> GL_INVALID_OPERATION
        assert_eq!(st.dispatch_compute(4, 1, 1), None);
        assert_eq!(st.get_error(), GL_INVALID_OPERATION);

        let cs = st.create_shader(GL_COMPUTE_SHADER);
        st.shader_source(cs, 64, false);
        st.compile_shader(cs);
        let prog = st.create_program();
        st.attach_shader(prog, cs);
        st.link_program(prog);
        st.use_program(prog);

        // Exceeding workgroup limit -> GL_INVALID_VALUE
        assert_eq!(st.dispatch_compute(70000, 1, 1), None);
        assert_eq!(st.get_error(), GL_INVALID_VALUE);

        // Valid dispatch + barrier
        assert_eq!(st.dispatch_compute(4, 1, 1), Some(prog));
        st.memory_barrier(0x2000);
        assert_eq!(st.compute_dispatch_count(), 1);
        assert_eq!(st.memory_barrier_count(), 1);
        assert_eq!(st.get_error(), GL_NO_ERROR);
    }

    #[test]
    fn test_26_get_tex_image_validation() {
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xC200, 0);
        st.set_context(0xC200, ctx);

        // Unbound texture -> GL_INVALID_OPERATION
        assert_eq!(st.get_tex_image(GL_TEXTURE_2D, 0, GL_RGBA, GL_UNSIGNED_BYTE), None);
        assert_eq!(st.get_error(), GL_INVALID_OPERATION);

        let mut tex = [0u32; 1];
        st.gen_textures(&mut tex, 0);
        st.bind_texture(GL_TEXTURE_2D, tex[0]);
        assert!(st.tex_image_2d(
            GL_TEXTURE_2D,
            0,
            GL_RGBA8,
            64,
            64,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE
        ));
        assert_eq!(
            st.get_tex_image(GL_TEXTURE_2D, 0, GL_RGBA, GL_UNSIGNED_BYTE),
            Some(tex[0])
        );
        assert_eq!(st.texture_info(tex[0]).unwrap().readback_count, 1);
        assert_eq!(st.get_error(), GL_NO_ERROR);

        // Out-of-range mip level -> GL_INVALID_VALUE
        assert_eq!(st.get_tex_image(GL_TEXTURE_2D, 5, GL_RGBA, GL_UNSIGNED_BYTE), None);
        assert_eq!(st.get_error(), GL_INVALID_VALUE);

        // Invalid pixel format -> GL_INVALID_ENUM
        assert_eq!(st.get_tex_image(GL_TEXTURE_2D, 0, 0xDEAD, GL_UNSIGNED_BYTE), None);
        assert_eq!(st.get_error(), GL_INVALID_ENUM);
    }

    #[test]
    fn test_27_raster_clear_rgba8_clamping_and_fill() {
        use crate::raster::clear_rgba8;
        let mut fb = [0u8; 8 * 8 * 4];
        clear_rgba8(&mut fb, 8, 8, [0.1, 0.2, 0.4, 1.0]);
        for px in fb.chunks_exact(4) {
            assert_eq!(px, &[26, 51, 102, 255]);
        }
        // Out-of-range floats clamp cleanly to [0, 255]
        clear_rgba8(&mut fb, 8, 8, [-0.5, 1.5, f32::NAN, 0.0]);
        assert_eq!(&fb[0..4], &[0, 255, 0, 0]);
    }

    #[test]
    fn test_28_raster_triangle_center_and_corners() {
        use crate::raster::{DEFAULT_TRIANGLE_VERTS, clear_rgba8, rasterize_triangle_rgba8};
        let (w, h) = (64u32, 64u32);
        let mut fb = [0u8; 64 * 64 * 4];
        clear_rgba8(&mut fb, w, h, [0.1, 0.2, 0.4, 1.0]);
        let shaded = rasterize_triangle_rgba8(
            &mut fb,
            w,
            h,
            [0, 0, 64, 64],
            DEFAULT_TRIANGLE_VERTS[0],
            DEFAULT_TRIANGLE_VERTS[1],
            DEFAULT_TRIANGLE_VERTS[2],
        );
        assert!(shaded > 400, "expected triangle to cover >400 pixels, got {shaded}");

        // Corner (0, 0) stays clear color
        assert_eq!(&fb[0..4], &[26, 51, 102, 255]);
        // Center (32, 32) is shaded by interpolated RGB triangle
        let center_off = (32 * 64 + 32) * 4;
        let c = &fb[center_off..center_off + 4];
        assert!(c[2] > 110, "expected strong blue weight at center, got {c:?}");
        assert!(c[0] > 40 && c[1] > 40, "expected red & green weights at center, got {c:?}");
        assert_eq!(c[3], 255);
    }

    #[test]
    fn test_29_raster_viewport_clipping_and_cw_winding() {
        use crate::raster::{Vertex2D, clear_rgba8, rasterize_triangle_rgba8};
        let (w, h) = (32u32, 32u32);
        let mut fb = [0u8; 32 * 32 * 4];
        clear_rgba8(&mut fb, w, h, [0.0, 0.0, 0.0, 1.0]);

        // Fullscreen CW triangle restricted to viewport [8, 8, 16, 16]
        let v0 = Vertex2D::new(-1.0, -1.0, 1.0, 1.0, 0.0, 1.0);
        let v1 = Vertex2D::new(-1.0, 3.0, 1.0, 1.0, 0.0, 1.0);
        let v2 = Vertex2D::new(3.0, -1.0, 1.0, 1.0, 0.0, 1.0);
        let shaded = rasterize_triangle_rgba8(&mut fb, w, h, [8, 8, 16, 16], v0, v1, v2);
        assert_eq!(shaded, 16 * 16);

        // Outside viewport remains black
        assert_eq!(&fb[0..4], &[0, 0, 0, 255]);
        assert_eq!(&fb[(7 * 32 + 7) * 4..(7 * 32 + 7) * 4 + 4], &[0, 0, 0, 255]);
        assert_eq!(&fb[(24 * 32 + 24) * 4..(24 * 32 + 24) * 4 + 4], &[0, 0, 0, 255]);
        // Inside viewport is yellow
        assert_eq!(&fb[(8 * 32 + 8) * 4..(8 * 32 + 8) * 4 + 4], &[255, 255, 0, 255]);
        assert_eq!(&fb[(23 * 32 + 23) * 4..(23 * 32 + 23) * 4 + 4], &[255, 255, 0, 255]);
    }

    #[test]
    fn test_30_state_clear_draw_arrays_and_read_pixels_default_tri() {
        use crate::types::{GL_COLOR_BUFFER_BIT, GL_TRIANGLES};
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xD000, 0);
        st.set_context(0xD000, ctx);

        let mut fb = [0u8; 64 * 64 * 4];
        st.viewport(0, 0, 64, 64);
        st.clear_color(0.1, 0.2, 0.4, 1.0);
        assert!(st.clear_into(GL_COLOR_BUFFER_BIT, Some((&mut fb, 64, 64))));
        assert!(st.draw_arrays_into(GL_TRIANGLES, 0, 3, None, Some((&mut fb, 64, 64))));
        assert_eq!(st.draw_call_count(), 1);

        let mut corner = [0u8; 4];
        let mut center = [0u8; 4];
        assert!(st.read_pixels_from(
            0,
            0,
            1,
            1,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            Some((&fb, 64, 64)),
            &mut corner
        ));
        assert!(st.read_pixels_from(
            32,
            32,
            1,
            1,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            Some((&fb, 64, 64)),
            &mut center
        ));
        assert_eq!(corner, [26, 51, 102, 255]);
        assert_ne!(center, corner);
        assert_eq!(center[3], 255);
        assert_eq!(st.get_error(), GL_NO_ERROR);
    }

    #[test]
    fn test_31_state_draw_arrays_with_vbo_vertices() {
        use crate::types::{GL_COLOR_BUFFER_BIT, GL_TRIANGLES};
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xD100, 0);
        st.set_context(0xD100, ctx);

        // Build packed Vertex2D VBO: solid green fullscreen triangle
        let verts: [[f32; 6]; 3] = [
            [-1.0, -1.0, 0.0, 1.0, 0.0, 1.0],
            [3.0, -1.0, 0.0, 1.0, 0.0, 1.0],
            [-1.0, 3.0, 0.0, 1.0, 0.0, 1.0],
        ];
        let mut vbo = [0u8; 3 * 24];
        for (i, v) in verts.iter().enumerate() {
            for (j, &f) in v.iter().enumerate() {
                let b = f.to_le_bytes();
                let off = i * 24 + j * 4;
                vbo[off..off + 4].copy_from_slice(&b);
            }
        }

        let mut fb = [0u8; 16 * 16 * 4];
        st.viewport(0, 0, 16, 16);
        st.clear_color(1.0, 0.0, 0.0, 1.0);
        assert!(st.clear_into(GL_COLOR_BUFFER_BIT, Some((&mut fb, 16, 16))));
        assert!(st.draw_arrays_into(GL_TRIANGLES, 0, 3, Some(&vbo), Some((&mut fb, 16, 16))));

        let mut px = [0u8; 4];
        assert!(st.read_pixels_from(
            8,
            8,
            1,
            1,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            Some((&fb, 16, 16)),
            &mut px
        ));
        assert_eq!(px, [0, 255, 0, 255]);
        assert_eq!(st.get_error(), GL_NO_ERROR);
    }

    #[test]
    fn test_32_state_blit_framebuffer_and_error_validation() {
        use crate::types::{GL_COLOR_BUFFER_BIT, GL_NEAREST, GL_TRIANGLES};
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xD200, 0);
        st.set_context(0xD200, ctx);

        let mut src = [0u8; 16 * 16 * 4];
        let mut dst = [0u8; 16 * 16 * 4];
        st.clear_color(0.0, 0.5, 1.0, 1.0);
        assert!(st.clear_into(GL_COLOR_BUFFER_BIT, Some((&mut src, 16, 16))));
        assert!(st.blit_framebuffer_into(
            0,
            0,
            16,
            16,
            0,
            0,
            16,
            16,
            GL_COLOR_BUFFER_BIT,
            GL_NEAREST,
            Some((&src, 16, 16)),
            Some((&mut dst, 16, 16)),
        ));
        assert_eq!(&dst[0..4], &[0, 128, 255, 255]);
        assert_eq!(st.get_error(), GL_NO_ERROR);

        // Invalid clear mask -> GL_INVALID_VALUE
        assert!(!st.clear_into(0xDEAD_0000, Some((&mut dst, 16, 16))));
        assert_eq!(st.get_error(), GL_INVALID_VALUE);

        // Invalid draw mode -> GL_INVALID_ENUM
        assert!(!st.draw_arrays_into(0x9999, 0, 3, None, Some((&mut dst, 16, 16))));
        assert_eq!(st.get_error(), GL_INVALID_ENUM);

        // Negative read_pixels size -> GL_INVALID_VALUE
        let mut out = [0u8; 4];
        assert!(!st.read_pixels_from(
            0,
            0,
            -1,
            1,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            Some((&dst, 16, 16)),
            &mut out
        ));
        assert_eq!(st.get_error(), GL_INVALID_VALUE);
        assert!(st.draw_arrays_into(GL_TRIANGLES, 0, 0, None, Some((&mut dst, 16, 16))));
        assert_eq!(st.get_error(), GL_NO_ERROR);
    }

    #[test]
    fn test_33_dispatch_read_pixels_and_blit_framebuffer() {
        assert_eq!(lookup_proc_id(b"glReadPixels"), Some(GlProcId::GlReadPixels));
        assert_eq!(
            lookup_proc_id(b"glBlitFramebuffer"),
            Some(GlProcId::GlBlitFramebuffer)
        );
    }

    #[test]
    fn test_34_tex_meta_struct_layouts_and_target_slot_mappings() {
        use crate::tex_meta::{
            GclGlRboMeta, GclGlTexMeta, proxy_tex_target_to_slot, tex_binding_pname_to_slot,
            tex_target_to_slot,
        };
        assert_eq!(core::mem::size_of::<GclGlTexMeta>(), 40);
        assert_eq!(core::mem::size_of::<GclGlRboMeta>(), 28);

        assert_eq!(tex_target_to_slot(0x0DE0, false), 0); // 1D
        assert_eq!(tex_target_to_slot(0x0DE1, false), 1); // 2D
        assert_eq!(tex_target_to_slot(0x806F, false), 2); // 3D
        assert_eq!(tex_target_to_slot(0x8513, false), 4); // CUBE_MAP
        assert_eq!(tex_target_to_slot(0x8515, false), -1); // cube face disallowed
        assert_eq!(tex_target_to_slot(0x8515, true), 4); // cube face allowed
        assert_eq!(tex_target_to_slot(0x851A, true), 4);
        assert_eq!(tex_target_to_slot(0x9102, false), 10); // 2D_MULTISAMPLE_ARRAY
        assert_eq!(tex_target_to_slot(0xDEAD, true), -1);

        assert_eq!(proxy_tex_target_to_slot(0x8064), 1); // PROXY_TEXTURE_2D
        assert_eq!(proxy_tex_target_to_slot(0x851B), 4); // PROXY_TEXTURE_CUBE_MAP
        assert_eq!(proxy_tex_target_to_slot(0x9103), 10);
        assert_eq!(proxy_tex_target_to_slot(0x0DE1), -1);

        assert_eq!(tex_binding_pname_to_slot(0x8069), 1); // GL_TEXTURE_BINDING_2D
        assert_eq!(tex_binding_pname_to_slot(0x8514), 4); // GL_TEXTURE_BINDING_CUBE_MAP
        assert_eq!(tex_binding_pname_to_slot(0x9105), 10);
        assert_eq!(tex_binding_pname_to_slot(0xFFFF), -1);
    }

    #[test]
    fn test_35_internal_format_normalization_compat_and_bpp() {
        use crate::tex_meta::{
            internal_format_bpp, normalize_internal_format, rust_compat_internal_format,
            rust_compat_pixel_format, rust_compat_pixel_type,
        };
        assert_eq!(normalize_internal_format(1), 0x8229); // GL_R8
        assert_eq!(normalize_internal_format(2), 0x822B); // GL_RG8
        assert_eq!(normalize_internal_format(3), 0x8051); // GL_RGB8
        assert_eq!(normalize_internal_format(4), 0x8058); // GL_RGBA8
        assert_eq!(normalize_internal_format(0x1908), 0x8058); // GL_RGBA -> GL_RGBA8
        assert_eq!(normalize_internal_format(0x1902), 0x81A6); // GL_DEPTH_COMPONENT -> D24
        assert_eq!(normalize_internal_format(0x84F9), 0x88F0); // GL_DEPTH_STENCIL -> D24S8
        assert_eq!(normalize_internal_format(0x881A), 0x881A); // GL_RGBA16F passthrough

        assert_eq!(rust_compat_internal_format(0x881A), 0x881A);
        assert_eq!(rust_compat_internal_format(0x8059), 0x8058); // RGB10_A2 -> RGBA8 fallback
        assert_eq!(rust_compat_internal_format(0), 0);

        assert_eq!(rust_compat_pixel_format(0x8D99), 0x1908); // RGBA_INTEGER -> RGBA
        assert_eq!(rust_compat_pixel_format(0x80E0), 0x1907); // BGR -> RGB
        assert_eq!(rust_compat_pixel_type(0x8367), 0x1401); // 8_8_8_8_REV -> UNSIGNED_BYTE
        assert_eq!(rust_compat_pixel_type(0x1404), 0x1405); // INT -> UNSIGNED_INT

        assert_eq!(internal_format_bpp(0x8229), 1); // R8
        assert_eq!(internal_format_bpp(0x822D), 2); // R16F
        assert_eq!(internal_format_bpp(0x8051), 3); // RGB8
        assert_eq!(internal_format_bpp(0x8058), 4); // RGBA8
        assert_eq!(internal_format_bpp(0x822E), 4); // R32F
        assert_eq!(internal_format_bpp(0x881B), 6); // RGB16F
        assert_eq!(internal_format_bpp(0x881A), 8); // RGBA16F
        assert_eq!(internal_format_bpp(0x8CAD), 8); // DEPTH32F_STENCIL8
        assert_eq!(internal_format_bpp(0x8815), 12); // RGB32F
        assert_eq!(internal_format_bpp(0x8814), 16); // RGBA32F
    }

    #[test]
    fn test_36_format_component_bits_all_families() {
        use crate::tex_meta::{
            GL_FLOAT_TYPE, GL_INT_TYPE, GL_SIGNED_NORMALIZED, GL_UNSIGNED_INT_TYPE,
            GL_UNSIGNED_NORMALIZED, format_component_bits,
        };
        let rgba8 = format_component_bits(0x8058);
        assert_eq!((rgba8.r, rgba8.g, rgba8.b, rgba8.a, rgba8.d, rgba8.s), (8, 8, 8, 8, 0, 0));
        assert_eq!(rgba8.comp_type, GL_UNSIGNED_NORMALIZED);

        let r16_snorm = format_component_bits(0x8F98);
        assert_eq!((r16_snorm.r, r16_snorm.g), (16, 0));
        assert_eq!(r16_snorm.comp_type, GL_SIGNED_NORMALIZED);

        let r11g11b10f = format_component_bits(0x8C3A);
        assert_eq!((r11g11b10f.r, r11g11b10f.g, r11g11b10f.b, r11g11b10f.a), (11, 11, 10, 0));
        assert_eq!(r11g11b10f.comp_type, GL_FLOAT_TYPE);

        let rgb10a2ui = format_component_bits(0x906F);
        assert_eq!((rgb10a2ui.r, rgb10a2ui.g, rgb10a2ui.b, rgb10a2ui.a), (10, 10, 10, 2));
        assert_eq!(rgb10a2ui.comp_type, GL_UNSIGNED_INT_TYPE);

        let rgba32i = format_component_bits(0x8D82);
        assert_eq!((rgba32i.r, rgba32i.g, rgba32i.b, rgba32i.a), (32, 32, 32, 32));
        assert_eq!(rgba32i.comp_type, GL_INT_TYPE);

        let d24s8 = format_component_bits(0x88F0);
        assert_eq!((d24s8.r, d24s8.d, d24s8.s), (0, 24, 8));
        assert_eq!(d24s8.comp_type, GL_UNSIGNED_NORMALIZED);

        let d32fs8 = format_component_bits(0x8CAD);
        assert_eq!((d32fs8.d, d32fs8.s), (32, 8));
        assert_eq!(d32fs8.comp_type, GL_FLOAT_TYPE);

        let zero = format_component_bits(0);
        assert_eq!((zero.r, zero.d, zero.s, zero.comp_type), (0, 0, 0, 0));
    }

    #[test]
    fn test_37_eval_tex_level_and_obj_params_mip_and_immutable() {
        use crate::tex_meta::{
            GL_FLOAT_TYPE, GclGlTexMeta, eval_tex_level_param, eval_tex_obj_param,
        };
        let meta = GclGlTexMeta {
            active: 1,
            tex_id: 7,
            target: 0x0DE1, // GL_TEXTURE_2D
            internal_format: 0x881A, // GL_RGBA16F
            width: 256,
            height: 128,
            depth: 1,
            levels: 4,
            samples: 4,
            immutable: 1,
            fixed_sample_locations: 1,
            ever_bound: 1,
        };
        assert_eq!(eval_tex_level_param(Some(&meta), 0, 0x1000), 256); // WIDTH
        assert_eq!(eval_tex_level_param(Some(&meta), 0, 0x1001), 128); // HEIGHT
        assert_eq!(eval_tex_level_param(Some(&meta), 1, 0x1000), 128); // mip 1
        assert_eq!(eval_tex_level_param(Some(&meta), 1, 0x1001), 64);
        assert_eq!(eval_tex_level_param(Some(&meta), 3, 0x1000), 32); // mip 3
        assert_eq!(eval_tex_level_param(Some(&meta), 4, 0x1000), 0); // out of immutable range
        assert_eq!(eval_tex_level_param(Some(&meta), -1, 0x1000), 0); // negative level
        assert_eq!(eval_tex_level_param(Some(&meta), 0, 0x1003), 0x881A); // INTERNAL_FORMAT
        assert_eq!(eval_tex_level_param(Some(&meta), 0, 0x805C), 16); // RED_SIZE
        assert_eq!(eval_tex_level_param(Some(&meta), 0, 0x8C10), GL_FLOAT_TYPE as i32); // RED_TYPE
        assert_eq!(eval_tex_level_param(Some(&meta), 0, 0x884A), 0); // DEPTH_SIZE
        assert_eq!(eval_tex_level_param(Some(&meta), 0, 0x8C16), 0); // DEPTH_TYPE
        assert_eq!(eval_tex_level_param(Some(&meta), 0, 0x9106), 4); // SAMPLES
        assert_eq!(eval_tex_level_param(Some(&meta), 0, 0x9107), 1); // FIXED_SAMPLE_LOCATIONS

        // 3D texture shrinks depth per mip, 2D_ARRAY does not
        let tex3d = GclGlTexMeta {
            target: 0x806F,
            depth: 16,
            immutable: 0,
            ..meta
        };
        assert_eq!(eval_tex_level_param(Some(&tex3d), 2, 0x8071), 4);
        let tex2d_arr = GclGlTexMeta {
            target: 0x8C1A,
            depth: 16,
            immutable: 0,
            ..meta
        };
        assert_eq!(eval_tex_level_param(Some(&tex2d_arr), 2, 0x8071), 16);

        // Object params
        assert_eq!(eval_tex_obj_param(Some(&meta), 0x2800), 0x2601); // GL_LINEAR
        assert_eq!(eval_tex_obj_param(Some(&meta), 0x2802), 0x2901); // GL_REPEAT
        assert_eq!(eval_tex_obj_param(Some(&meta), 0x813D), 3); // MAX_LEVEL = levels - 1
        assert_eq!(eval_tex_obj_param(Some(&meta), 0x912F), 1); // IMMUTABLE_FORMAT
        assert_eq!(eval_tex_obj_param(Some(&meta), 0x82DF), 4); // IMMUTABLE_LEVELS
        assert_eq!(eval_tex_obj_param(Some(&meta), 0x8D45), 0x0DE1); // TEXTURE_TARGET
        assert_eq!(eval_tex_obj_param(None, 0x813D), 1000);
    }

    #[test]
    fn test_38_eval_rbo_param_color_and_depth_stencil() {
        use crate::tex_meta::{GclGlRboMeta, eval_rbo_param};
        let rbo = GclGlRboMeta {
            active: 1,
            rbo_id: 3,
            internal_format: 0x88F0, // GL_DEPTH24_STENCIL8
            width: 1920,
            height: 1080,
            samples: 4,
            ever_bound: 1,
        };
        assert_eq!(eval_rbo_param(Some(&rbo), 0x8D42), 1920);
        assert_eq!(eval_rbo_param(Some(&rbo), 0x8D43), 1080);
        assert_eq!(eval_rbo_param(Some(&rbo), 0x8D44), 0x88F0);
        assert_eq!(eval_rbo_param(Some(&rbo), 0x8CAB), 4);
        assert_eq!(eval_rbo_param(Some(&rbo), 0x8D50), 0); // RED_SIZE
        assert_eq!(eval_rbo_param(Some(&rbo), 0x8D54), 24); // DEPTH_SIZE
        assert_eq!(eval_rbo_param(Some(&rbo), 0x8D55), 8); // STENCIL_SIZE
        assert_eq!(eval_rbo_param(None, 0x8D42), 0);
    }

    #[test]
    fn test_39_wgl_attr_fallback_iv_fv_and_choose() {
        use crate::wgl_attr::{
            wgl_choose_pixel_format_with_fallback, wgl_default_pixel_format_attrib,
            wgl_get_pixel_format_attrib_fv_fallback, wgl_get_pixel_format_attrib_iv_fallback,
        };
        // Default fallback table
        assert_eq!(wgl_default_pixel_format_attrib(0x202D), 1); // WGL_DRAW_TO_PBUFFER_ARB
        assert_eq!(wgl_default_pixel_format_attrib(0x2003), 0x2027); // FULL_ACCELERATION
        assert_eq!(wgl_default_pixel_format_attrib(0x9999), 0);

        // Query format 1 including fallback-only attribute 0x202D (WGL_DRAW_TO_PBUFFER_ARB)
        let attrs = [
            WGL_COLOR_BITS_ARB,
            WGL_DEPTH_BITS_ARB,
            WGL_SUPPORT_OPENGL_ARB,
            0x2003,
            0x202D,
            WGL_NUMBER_PIXEL_FORMATS_ARB,
        ];
        let mut ivals = [0i32; 6];
        assert!(wgl_get_pixel_format_attrib_iv_fallback(1, &attrs, &mut ivals));
        assert_eq!(ivals, [32, 24, 1, 0x2027, 1, PIXEL_FORMAT_COUNT]);

        let mut fvals = [0.0f32; 6];
        assert!(wgl_get_pixel_format_attrib_fv_fallback(1, &attrs, &mut fvals));
        assert_eq!(fvals[0], 32.0);
        assert_eq!(fvals[1], 24.0);
        assert_eq!(fvals[4], 1.0);

        // Choose with NULL attribs -> fallback to format 1
        let mut fmts = [0i32; 4];
        assert_eq!(wgl_choose_pixel_format_with_fallback(None, Some(&mut fmts)), 1);
        assert_eq!(fmts[0], 1);

        // Choose with impossible requirement -> fallback to format 1
        let impossible = [WGL_COLOR_BITS_ARB, 256, 0];
        let mut fmts2 = [0i32; 4];
        assert_eq!(
            wgl_choose_pixel_format_with_fallback(Some(&impossible), Some(&mut fmts2)),
            1
        );
        assert_eq!(fmts2[0], 1);
    }

    #[test]
    fn test_40_resolve_procs_sorted_unique_and_complete() {
        use crate::resolve_procs::{
            RESOLVE_C_PROC_COUNT, RESOLVE_GL_PROC_COUNT, RESOLVE_GL_PROCS, ResolveTarget,
            lookup_resolve_proc, rust_stub_ptr,
        };
        assert_eq!(RESOLVE_GL_PROCS.len(), RESOLVE_GL_PROC_COUNT);
        assert_eq!(RESOLVE_GL_PROC_COUNT, 544);

        // Verify strict ascending lexicographical order (no duplicates)
        for i in 1..RESOLVE_GL_PROCS.len() {
            assert!(
                RESOLVE_GL_PROCS[i - 1].0 < RESOLVE_GL_PROCS[i].0,
                "out of order at index {}: {:?} >= {:?}",
                i,
                core::str::from_utf8(RESOLVE_GL_PROCS[i - 1].0),
                core::str::from_utf8(RESOLVE_GL_PROCS[i].0)
            );
        }

        // Verify every entry resolves to itself with valid target
        for &(name, expected) in RESOLVE_GL_PROCS {
            let found = lookup_resolve_proc(name);
            assert_eq!(found, Some(expected));
            match expected {
                ResolveTarget::Rust(rid) => {
                    assert!(!rust_stub_ptr(rid).is_null(), "null stub ptr for rid={rid}");
                }
                ResolveTarget::C(cid) => {
                    assert!((cid as usize) < RESOLVE_C_PROC_COUNT);
                }
            }
        }
        assert_eq!(lookup_resolve_proc(b"glDoesNotExistFooBar"), None);
    }

    #[test]
    fn test_41_resolve_stubs_queries_sync_fbo_and_internalformat() {
        use crate::resolve_stubs::{
            res_check_named_fbo_status, res_client_wait_sync, res_fence_sync, res_gen_queries,
            res_gen_samplers, res_get_active_var, res_get_fbo_attach_param_iv,
            res_get_internalformat_i64v, res_get_internalformat_iv, res_get_query_iv,
            res_get_query_obj_i64v, res_get_query_obj_iv, res_get_shader_precision_format,
            res_get_synciv, res_get_uniform_indices, res_is_nonzero_u32, res_is_sync,
            res_unmap_buffer,
        };

        let mut qids = [0u32; 3];
        unsafe { res_gen_queries(3, qids.as_mut_ptr()) };
        assert!(qids[0] > 0 && qids[1] == qids[0] + 1 && qids[2] == qids[1] + 1);

        let mut sids = [0u32; 2];
        unsafe { res_gen_samplers(2, sids.as_mut_ptr()) };
        assert!(sids[0] > 0 && sids[1] == sids[0] + 1);

        let sync = res_fence_sync(0x9117, 0);
        assert_eq!(res_is_sync(sync), 1);
        assert_eq!(res_is_sync(core::ptr::null_mut()), 0);
        assert_eq!(res_client_wait_sync(sync, 0, 0), 0x911A);

        let mut len = 0;
        let mut val = 0;
        unsafe { res_get_synciv(sync, 0x9114, 1, &mut len, &mut val) };
        assert_eq!(len, 1);
        assert_eq!(val, 0x9119);

        let mut qavail = 0;
        unsafe { res_get_query_obj_iv(qids[0], 0x8867, &mut qavail) };
        assert_eq!(qavail, 1);
        let mut qavail64 = 0i64;
        unsafe { res_get_query_obj_i64v(qids[0], 0x8867, &mut qavail64) };
        assert_eq!(qavail64, 1);
        let mut qbits = 0;
        unsafe { res_get_query_iv(0x88BF, 0x8864, &mut qbits) };
        assert_eq!(qbits, 64);

        let mut fbo_p = 0;
        unsafe { res_get_fbo_attach_param_iv(1, GL_COLOR_ATTACHMENT0, 0x8CD0, &mut fbo_p) };
        assert_eq!(fbo_p, 0x1702);
        unsafe { res_get_fbo_attach_param_iv(1, GL_DEPTH_ATTACHMENT, 0x8216, &mut fbo_p) };
        assert_eq!(fbo_p, 24);

        let mut ifmt_v = [99i32; 2];
        unsafe { res_get_internalformat_iv(GL_TEXTURE_2D, GL_RGBA8, 0x80A9, 2, ifmt_v.as_mut_ptr()) };
        assert_eq!(ifmt_v, [4, 0]);
        let mut ifmt_v64 = [99i64; 2];
        unsafe { res_get_internalformat_i64v(GL_TEXTURE_2D, GL_RGBA8, 0x826F, 2, ifmt_v64.as_mut_ptr()) };
        assert_eq!(ifmt_v64, [1, 0]);

        let mut range = [0i32; 2];
        let mut prec = 0i32;
        unsafe { res_get_shader_precision_format(GL_FRAGMENT_SHADER, 0x8DF2, range.as_mut_ptr(), &mut prec) };
        assert_eq!(range, [127, 127]);
        assert_eq!(prec, 23);

        let mut uidx = [99u32; 3];
        unsafe { res_get_uniform_indices(1, 3, core::ptr::null(), uidx.as_mut_ptr()) };
        assert_eq!(uidx, [0, 1, 2]);

        let mut vlen = 7;
        let mut vsize = 0;
        let mut vtype = 0;
        let mut vname = [b'x'; 4];
        unsafe {
            res_get_active_var(1, 0, 4, &mut vlen, &mut vsize, &mut vtype, vname.as_mut_ptr());
        }
        assert_eq!(vlen, 0);
        assert_eq!(vsize, 1);
        assert_eq!(vtype, 0x1406);
        assert_eq!(vname[0], 0);

        assert_eq!(res_check_named_fbo_status(1, GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(res_unmap_buffer(1), GL_TRUE);
        assert_eq!(res_is_nonzero_u32(42), GL_TRUE);
        assert_eq!(res_is_nonzero_u32(0), GL_FALSE);
    }

    #[test]
    fn test_42_tex_store_per_context_bindings_and_metadata() {
        use crate::tex_meta::{eval_rbo_param, eval_tex_level_param, eval_tex_obj_param};
        use crate::tex_store::TexRboStore;

        let mut store = Box::new(TexRboStore::new());
        let ctx1 = 0x1111u64;
        let ctx2 = 0x2222u64;

        // Per-context active texture unit and binding isolation
        store.active_texture(ctx1, 0x84C0 + 3);
        store.bind_texture(ctx1, GL_TEXTURE_2D, 101);
        store.bind_texture(ctx2, GL_TEXTURE_2D, 202);

        assert_eq!(store.get_integerv_override(ctx1, 0x84E0), Some(0x84C3));
        assert_eq!(store.get_integerv_override(ctx1, 0x8069), Some(101));
        assert_eq!(store.get_integerv_override(ctx2, 0x84E0), Some(0x84C0));
        assert_eq!(store.get_integerv_override(ctx2, 0x8069), Some(202));

        // Record texture metadata and verify level/object param evaluation
        store.record_tex_id_meta(101, GL_TEXTURE_2D, 0, GL_RGBA16F, 1920, 1080, 1, 4, 1, 1, 1);
        let m101 = store.tex_meta_find(101).unwrap();
        assert_eq!(eval_tex_level_param(Some(m101), 0, 0x1000), 1920);
        assert_eq!(eval_tex_level_param(Some(m101), 1, 0x1000), 960);
        assert_eq!(eval_tex_obj_param(Some(m101), 0x912F), 1); // IMMUTABLE_FORMAT
        assert_eq!(eval_tex_obj_param(Some(m101), 0x82DF), 4); // IMMUTABLE_LEVELS

        // Proxy texture metadata
        store.record_proxy_tex_meta(1, 0x8064, 0, GL_RGBA8, 512, 256, 1, 1, 1, 0, 1);
        assert_eq!(eval_tex_level_param(Some(&store.proxy_tex_meta[1]), 0, 0x1000), 512);
        assert_eq!(eval_tex_level_param(Some(&store.proxy_tex_meta[1]), 0, 0x1001), 256);

        // Delete texture unbinds across all contexts
        store.delete_textures(&[101]);
        assert!(store.tex_meta_find(101).is_none());
        assert_eq!(store.get_integerv_override(ctx1, 0x8069), Some(0));
        assert_eq!(store.get_integerv_override(ctx2, 0x8069), Some(202));

        // Renderbuffer binding, storage, query, and delete unbinding
        store.bind_renderbuffer(ctx1, GL_RENDERBUFFER, 77);
        store.record_rbo_storage(77, 4, GL_DEPTH_COMPONENT32F, 1280, 720);
        assert_eq!(store.get_integerv_override(ctx1, 0x8CA7), Some(77));
        let r77 = store.rbo_meta_find(77).unwrap();
        assert_eq!(eval_rbo_param(Some(r77), 0x8D42), 1280);
        assert_eq!(eval_rbo_param(Some(r77), 0x8CAB), 4);

        store.delete_renderbuffers(&[77]);
        assert!(store.rbo_meta_find(77).is_none());
        assert_eq!(store.get_integerv_override(ctx1, 0x8CA7), Some(0));

        // Context deletion clears bindings
        store.ctx_bindings_delete(ctx2);
        assert_eq!(store.get_integerv_override(ctx2, 0x8069), Some(0));
    }

    #[test]
    fn test_43_entrypoints_pixel_bpp_and_tls_dhglrc() {
        use crate::entrypoints::{gcl_gl_get_tls_dhglrc, gcl_gl_set_tls_dhglrc, pixel_bpp};
        assert_eq!(pixel_bpp(0x1903, 0x1401), 1); // GL_RED, UNSIGNED_BYTE
        assert_eq!(pixel_bpp(0x8227, 0x140B), 4); // GL_RG, HALF_FLOAT
        assert_eq!(pixel_bpp(0x1907, 0x1401), 3); // GL_RGB, UNSIGNED_BYTE
        assert_eq!(pixel_bpp(0x1908, 0x1401), 4); // GL_RGBA, UNSIGNED_BYTE
        assert_eq!(pixel_bpp(0x1908, 0x1406), 16); // GL_RGBA, FLOAT

        gcl_gl_set_tls_dhglrc(0x474C_0005);
        assert_eq!(gcl_gl_get_tls_dhglrc(), 0x474C_0005);
        gcl_gl_set_tls_dhglrc(0);
        assert_eq!(gcl_gl_get_tls_dhglrc(), 0);
    }

    #[test]
    fn test_44_entrypoints_wgl_pbuffer_swap_and_drv_version() {
        use crate::entrypoints::{
            DrvValidateVersion, wglCreatePbufferARB, wglDestroyPbufferARB,
            wglGetExtensionsStringARB, wglGetPbufferDCARB, wglGetSwapIntervalEXT,
            wglQueryPbufferARB, wglReleasePbufferDCARB, wglSwapIntervalEXT,
        };
        assert_eq!(DrvValidateVersion(0x0000_1000), 1);
        assert_eq!(DrvValidateVersion(0x0001_0000), 1);
        assert_eq!(DrvValidateVersion(0x0004_0005), 1);
        assert_eq!(DrvValidateVersion(1), 1);
        assert_eq!(DrvValidateVersion(999), 0);

        let ext = unsafe { ptr_to_str(wglGetExtensionsStringARB(core::ptr::null_mut())) };
        assert!(ext.contains("WGL_ARB_pbuffer"));
        assert!(ext.contains("WGL_EXT_swap_control_tear"));

        assert_eq!(wglSwapIntervalEXT(0), 1);
        assert_eq!(wglGetSwapIntervalEXT(), 0);
        assert_eq!(wglSwapIntervalEXT(1), 1);
        assert_eq!(wglGetSwapIntervalEXT(), 1);

        let pb = unsafe { wglCreatePbufferARB(core::ptr::null_mut(), 1, 320, 240, core::ptr::null()) };
        assert!(!pb.is_null());
        let dc = wglGetPbufferDCARB(pb);
        assert!(!dc.is_null());
        let mut w = 0i32;
        let mut h = 0i32;
        let mut lost = -1i32;
        assert_eq!(unsafe { wglQueryPbufferARB(pb, 0x2034, &mut w) }, 1);
        assert_eq!(unsafe { wglQueryPbufferARB(pb, 0x2035, &mut h) }, 1);
        assert_eq!(unsafe { wglQueryPbufferARB(pb, 0x2036, &mut lost) }, 1);
        assert_eq!((w, h, lost), (320, 240, 0));
        assert_eq!(wglReleasePbufferDCARB(pb, dc), 1);
        assert_eq!(wglDestroyPbufferARB(pb), 1);
        assert_eq!(wglDestroyPbufferARB(pb), 0);
    }

    #[test]
    fn test_45_entrypoints_unified_proc_lookup_completeness() {
        use crate::entrypoints::{C_PROC_COUNT, lookup_any_proc};
        use crate::resolve_procs::RESOLVE_GL_PROCS;

        let wgl_names: &[&[u8]] = &[
            b"wglCreateContextAttribsARB",
            b"wglGetExtensionsStringARB",
            b"wglGetExtensionsStringEXT",
            b"wglChoosePixelFormatARB",
            b"wglGetPixelFormatAttribivARB",
            b"wglGetPixelFormatAttribfvARB",
            b"wglSwapIntervalEXT",
            b"wglGetSwapIntervalEXT",
            b"wglCreatePbufferARB",
            b"wglGetPbufferDCARB",
            b"wglReleasePbufferDCARB",
            b"wglDestroyPbufferARB",
            b"wglQueryPbufferARB",
        ];
        for &name in wgl_names {
            match lookup_any_proc(name) {
                Some(Ok(p)) => assert!(!p.is_null()),
                Some(Err(cid)) => assert!((0..C_PROC_COUNT as i32).contains(&cid)),
                None => panic!("missing WGL proc"),
            }
        }
        for &(name, _) in ALL_GL_PROCS {
            match lookup_any_proc(name) {
                Some(Ok(p)) => assert!(!p.is_null()),
                Some(Err(cid)) => assert!((0..C_PROC_COUNT as i32).contains(&cid)),
                None => panic!("missing core GL proc"),
            }
        }
        for &(name, _) in RESOLVE_GL_PROCS {
            match lookup_any_proc(name) {
                Some(Ok(p)) => assert!(!p.is_null()),
                Some(Err(cid)) => assert!((0..C_PROC_COUNT as i32).contains(&cid)),
                None => panic!("missing resolve GL proc"),
            }
        }
        assert!(lookup_any_proc(b"glDoesNotExistAtAll").is_none());
    }

    #[test]
    fn test_46_entrypoints_compute_shader_source_to_ptx() {
        use crate::entrypoints::{
            gcl_gl_compute_prog_delete, gcl_gl_translate_program_compute_to_ptx, glAttachShader,
            glCompileShader, glCreateProgram, glCreateShader, glDeleteShader, glShaderSource,
        };
        use crate::glsl_to_ptx::GclGlComputeMetadata;

        let sh = glCreateShader(GL_COMPUTE_SHADER);
        assert_ne!(sh, 0);
        let src = b"#version 450\nlayout(local_size_x = 64) in;\nlayout(std430, binding = 0) buffer Out { float data[]; };\nvoid main() { uint idx = gl_GlobalInvocationID.x; data[idx] = data[idx] * 2.0 + 1.0; }\0";
        let ptrs = [src.as_ptr()];
        unsafe {
            glShaderSource(sh, 1, ptrs.as_ptr(), core::ptr::null());
        }
        glCompileShader(sh);
        let prog = glCreateProgram();
        assert_ne!(prog, 0);
        glAttachShader(prog, sh);

        let mut ptx = [0u8; 4096];
        let mut out_len = 0usize;
        let mut meta = GclGlComputeMetadata::empty();
        let ok = unsafe {
            gcl_gl_translate_program_compute_to_ptx(
                prog,
                ptx.as_mut_ptr(),
                ptx.len(),
                &mut out_len,
                &mut meta,
            )
        };
        assert_eq!(ok, 1);
        assert!(out_len > 32);
        assert_eq!(meta.local_size_x, 64);
        assert_eq!(meta.binding_count, 1);

        gcl_gl_compute_prog_delete(prog);
        glDeleteShader(sh);
    }

    #[test]
    fn test_47_quadro_cad_state_line_smooth_twoside_and_polygon_mode() {
        use crate::types::*;
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xCA01, 0);
        assert!(st.set_context(0xCA01, ctx));

        assert_eq!(st.is_enabled(GL_LINE_SMOOTH), GL_FALSE);
        st.enable(GL_LINE_SMOOTH);
        st.enable(GL_LIGHTING);
        st.enable(GL_LIGHT0);
        st.enable(GL_BLEND);
        st.enable(GL_DEPTH_TEST);
        assert_eq!(st.is_enabled(GL_LINE_SMOOTH), GL_TRUE);
        assert_eq!(st.is_enabled(GL_LIGHTING), GL_TRUE);
        assert_eq!(st.is_enabled(GL_LIGHT0), GL_TRUE);

        st.light_model_i(GL_LIGHT_MODEL_TWO_SIDE, 1);
        st.polygon_mode(GL_FRONT_AND_BACK, GL_LINE);
        st.line_width(2.5);
        st.hint(GL_LINE_SMOOTH_HINT, GL_NICEST);

        let mut iv = [0i32; 2];
        st.get_integerv(GL_LIGHT_MODEL_TWO_SIDE, &mut iv[..1]);
        assert_eq!(iv[0], 1);
        st.get_integerv(GL_POLYGON_MODE, &mut iv);
        assert_eq!(iv, [GL_LINE as i32, GL_LINE as i32]);
        st.get_integerv(GL_LINE_SMOOTH_HINT, &mut iv[..1]);
        assert_eq!(iv[0], GL_NICEST as i32);

        let mut fv = [0.0f32; 1];
        st.get_floatv(GL_LINE_WIDTH, &mut fv);
        assert!((fv[0] - 2.5).abs() < 1e-5);

        let mut bv = [0u8; 1];
        st.get_booleanv(GL_LINE_SMOOTH, &mut bv);
        assert_eq!(bv[0], GL_TRUE);

        st.disable(GL_LINE_SMOOTH);
        assert_eq!(st.is_enabled(GL_LINE_SMOOTH), GL_FALSE);
        assert_eq!(st.get_error(), GL_NO_ERROR);

        // Invalid values set errors cleanly
        st.line_width(0.0);
        assert_eq!(st.get_error(), GL_INVALID_VALUE);
        st.polygon_mode(GL_FRONT_AND_BACK, 0xDEAD);
        assert_eq!(st.get_error(), GL_INVALID_ENUM);
    }

    #[test]
    fn test_48_quadro_cad_draw_arrays_smooth_lines_nonblack() {
        use crate::raster::Vertex2D;
        use crate::types::*;
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xCA02, 0);
        assert!(st.set_context(0xCA02, ctx));
        st.viewport(0, 0, 64, 64);
        st.clear_color(0.0, 0.0, 0.0, 1.0);
        st.enable(GL_LINE_SMOOTH);
        st.hint(GL_LINE_SMOOTH_HINT, GL_NICEST);
        st.line_width(1.5);

        let mut fb = [0u8; 64 * 64 * 4];
        assert!(st.clear_into(GL_COLOR_BUFFER_BIT, Some((&mut fb, 64, 64))));

        let verts = [
            Vertex2D::new(-0.8, -0.8, 0.1, 0.9, 1.0, 1.0),
            Vertex2D::new(0.8, 0.8, 1.0, 0.6, 0.1, 1.0),
        ];
        let vbytes = unsafe {
            core::slice::from_raw_parts(
                verts.as_ptr() as *const u8,
                core::mem::size_of_val(&verts),
            )
        };
        assert!(st.draw_arrays_into(GL_LINES, 0, 2, Some(vbytes), Some((&mut fb, 64, 64))));
        assert_eq!(st.get_error(), GL_NO_ERROR);

        let nonblack = fb.chunks_exact(4).filter(|p| p[0] > 0 || p[1] > 0 || p[2] > 0).count();
        assert!(nonblack >= 40, "expected >= 40 lit smooth-line pixels, got {nonblack}");
    }

    #[test]
    fn test_49_quadro_cad_wireframe_polygon_mode_and_twosided_lighting() {
        use crate::types::*;
        let mut st = GlState::new();
        let ctx = st.create_layer_context(0xCA03, 0);
        assert!(st.set_context(0xCA03, ctx));
        st.viewport(0, 0, 64, 64);
        st.clear_color(0.0, 0.0, 0.0, 1.0);
        st.enable(GL_LIGHTING);
        st.light_model_i(GL_LIGHT_MODEL_TWO_SIDE, 1);
        st.enable(GL_LINE_SMOOTH);
        st.polygon_mode(GL_FRONT_AND_BACK, GL_LINE);

        let mut fb = [0u8; 64 * 64 * 4];
        assert!(st.clear_into(GL_COLOR_BUFFER_BIT, Some((&mut fb, 64, 64))));
        assert!(st.draw_arrays_into(GL_TRIANGLES, 0, 3, None, Some((&mut fb, 64, 64))));

        // Center of wireframe triangle should stay background (black), edges should be non-black!
        let center_off = (32 * 64 + 32) * 4;
        assert_eq!(&fb[center_off..center_off + 3], &[0, 0, 0]);
        let nonblack = fb.chunks_exact(4).filter(|p| p[0] > 0 || p[1] > 0 || p[2] > 0).count();
        assert!(nonblack >= 50, "expected >= 50 wireframe edge pixels, got {nonblack}");
    }

    #[test]
    fn test_50_quadro_cad_dispatch_table_slots_populated() {
        use crate::entrypoints::{
            gcl_gl_fill_rust_proc_table, glDisable, glEnable, glGetBooleanv, glGetFloatv, glHint,
            glIsEnabled, glLightModelf, glLightModeli, glLineWidth, glPolygonMode,
        };
        let mut tbl: [*const core::ffi::c_void; 336] = [core::ptr::null(); 336];
        unsafe { gcl_gl_fill_rust_proc_table(tbl.as_mut_ptr(), 336) };
        assert_eq!(tbl[158], glHint as *const () as *const core::ffi::c_void);
        assert_eq!(tbl[163], glLightModelf as *const () as *const core::ffi::c_void);
        assert_eq!(tbl[165], glLightModeli as *const () as *const core::ffi::c_void);
        assert_eq!(tbl[168], glLineWidth as *const () as *const core::ffi::c_void);
        assert_eq!(tbl[174], glPolygonMode as *const () as *const core::ffi::c_void);
        assert_eq!(tbl[214], glDisable as *const () as *const core::ffi::c_void);
        assert_eq!(tbl[215], glEnable as *const () as *const core::ffi::c_void);
        assert_eq!(tbl[258], glGetBooleanv as *const () as *const core::ffi::c_void);
        assert_eq!(tbl[262], glGetFloatv as *const () as *const core::ffi::c_void);
        assert_eq!(tbl[286], glIsEnabled as *const () as *const core::ffi::c_void);
    }
}
