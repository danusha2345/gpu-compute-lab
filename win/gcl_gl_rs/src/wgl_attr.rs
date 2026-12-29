//! WGL_ARB_pixel_format attribute query & selection with fallback defaults.
//!
//! Migrated from `win/gcl_gl/gcl_gl_icd.c` (`gcl_wgl_default_pixel_format_attrib`,
//! `wglChoosePixelFormatARB`, `wglGetPixelFormatAttribivARB`,
//! `wglGetPixelFormatAttribfvARB`) into `#![no_std]` Rust.

use crate::pixel_format::{PIXEL_FORMAT_COUNT, choose_pixel_format_arb, get_pixel_format};
use crate::types::WGL_NUMBER_PIXEL_FORMATS_ARB;

/// Default fallback value for WGL_ARB_pixel_format attributes not directly
/// backed by `PixelFormatEntry::query_attrib` (or for out-of-range format indices).
pub const fn wgl_default_pixel_format_attrib(attr: i32) -> i32 {
    match attr {
        0x2000 => 2,      // WGL_NUMBER_PIXEL_FORMATS_ARB
        0x2001 => 1,      // WGL_DRAW_TO_WINDOW_ARB
        0x2003 => 0x2027, // WGL_ACCELERATION_ARB -> WGL_FULL_ACCELERATION_ARB
        0x2007 => 0x2028, // WGL_SWAP_METHOD_ARB -> WGL_SWAP_EXCHANGE_ARB
        0x2008 => 0,      // WGL_NUMBER_OVERLAYS_ARB
        0x2009 => 0,      // WGL_NUMBER_UNDERLAYS_ARB
        0x2010 => 1,      // WGL_SUPPORT_OPENGL_ARB
        0x2011 => 1,      // WGL_DOUBLE_BUFFER_ARB
        0x2012 => 0,      // WGL_STEREO_ARB
        0x2013 => 0x202B, // WGL_PIXEL_TYPE_ARB -> WGL_TYPE_RGBA_ARB
        0x2014 => 32,     // WGL_COLOR_BITS_ARB
        0x2015 => 8,      // WGL_RED_BITS_ARB
        0x2016 => 0,      // WGL_RED_SHIFT_ARB
        0x2017 => 8,      // WGL_GREEN_BITS_ARB
        0x2018 => 8,      // WGL_GREEN_SHIFT_ARB
        0x2019 => 8,      // WGL_BLUE_BITS_ARB
        0x201A => 16,     // WGL_BLUE_SHIFT_ARB
        0x201B => 8,      // WGL_ALPHA_BITS_ARB
        0x201C => 24,     // WGL_ALPHA_SHIFT_ARB
        0x2022 => 24,     // WGL_DEPTH_BITS_ARB
        0x2023 => 8,      // WGL_STENCIL_BITS_ARB
        0x202D => 1,      // WGL_DRAW_TO_PBUFFER_ARB
        0x2041 => 0,      // WGL_SAMPLE_BUFFERS_ARB
        0x2042 => 0,      // WGL_SAMPLES_ARB
        _ => 0,
    }
}

/// Resolves a single WGL pixel format attribute, falling back to `wgl_default_pixel_format_attrib`.
pub fn wgl_query_pixel_format_attrib(i_pixel_format: i32, attr: i32) -> i32 {
    if attr == WGL_NUMBER_PIXEL_FORMATS_ARB {
        return PIXEL_FORMAT_COUNT;
    }
    if let Some(entry) = get_pixel_format(i_pixel_format) {
        if let Some(val) = entry.query_attrib(attr) {
            return val;
        }
    }
    wgl_default_pixel_format_attrib(attr)
}

/// Evaluates `wglGetPixelFormatAttribivARB` over a slice of attributes with fallback defaults.
pub fn wgl_get_pixel_format_attrib_iv_fallback(
    i_pixel_format: i32,
    attribs: &[i32],
    out_values: &mut [i32],
) -> bool {
    if out_values.len() < attribs.len() {
        return false;
    }
    for (dst, &attr) in out_values.iter_mut().zip(attribs.iter()) {
        *dst = wgl_query_pixel_format_attrib(i_pixel_format, attr);
    }
    true
}

/// Evaluates `wglGetPixelFormatAttribfvARB` over a slice of attributes with fallback defaults.
pub fn wgl_get_pixel_format_attrib_fv_fallback(
    i_pixel_format: i32,
    attribs: &[i32],
    out_values: &mut [f32],
) -> bool {
    if out_values.len() < attribs.len() {
        return false;
    }
    for (dst, &attr) in out_values.iter_mut().zip(attribs.iter()) {
        *dst = wgl_query_pixel_format_attrib(i_pixel_format, attr) as f32;
    }
    true
}

/// Evaluates `wglChoosePixelFormatARB` with the ICD default fallback (format 1) when
/// `attribs` is `None` or no explicit format matches.
pub fn wgl_choose_pixel_format_with_fallback(
    attribs: Option<&[i32]>,
    out_formats: Option<&mut [i32]>,
) -> u32 {
    match (attribs, out_formats) {
        (Some(list), Some(out)) if !out.is_empty() => {
            let matched = choose_pixel_format_arb(list, out);
            if matched > 0 {
                return matched as u32;
            }
            if let Some(first) = out.first_mut() {
                *first = 1;
            }
            1
        }
        (_, Some(out)) => {
            if let Some(first) = out.first_mut() {
                *first = 1;
            }
            1
        }
        (_, None) => 1,
    }
}
