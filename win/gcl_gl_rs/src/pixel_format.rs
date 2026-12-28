//! Pixel format table matching DaVinci Resolve Studio 21 & Windows OpenGL ICD requirements.
//!
//! Includes:
//! 1. RGBA8_UNorm + D24_UNorm_S8_UInt (double-buffered, sRGB)
//! 2. RGBA8_UNorm + D24_UNorm_S8_UInt + 4x MSAA (double-buffered, sRGB)
//! 3. RGBA16_Float + D32_Float + 4x MSAA (double-buffered, HDR float)
//! 4. RGBA16_Float + D32_Float (double-buffered, HDR float, 1x)
//! 5. RGBA16_Float + D24_UNorm_S8_UInt + 4x MSAA (double-buffered, HDR float)
//! 6. RGBA8_UNorm + D32_Float (double-buffered, sRGB)

use crate::types::{
    PFD_DOUBLEBUFFER, PFD_DRAW_TO_WINDOW, PFD_MAIN_PLANE, PFD_SUPPORT_COMPOSITION,
    PFD_SUPPORT_OPENGL, PFD_SWAP_EXCHANGE, PFD_TYPE_RGBA, PixelFormatDescriptor,
    WGL_ACCELERATION_ARB, WGL_ALPHA_BITS_ARB, WGL_ALPHA_SHIFT_ARB, WGL_BLUE_BITS_ARB,
    WGL_BLUE_SHIFT_ARB, WGL_COLOR_BITS_ARB, WGL_DEPTH_BITS_ARB, WGL_DOUBLE_BUFFER_ARB,
    WGL_DRAW_TO_WINDOW_ARB, WGL_FRAMEBUFFER_SRGB_CAPABLE_ARB, WGL_FULL_ACCELERATION_ARB,
    WGL_GREEN_BITS_ARB, WGL_GREEN_SHIFT_ARB, WGL_NUMBER_PIXEL_FORMATS_ARB, WGL_PIXEL_TYPE_ARB,
    WGL_RED_BITS_ARB, WGL_RED_SHIFT_ARB, WGL_SAMPLE_BUFFERS_ARB, WGL_SAMPLES_ARB,
    WGL_STENCIL_BITS_ARB, WGL_SUPPORT_OPENGL_ARB, WGL_SWAP_EXCHANGE_ARB, WGL_SWAP_METHOD_ARB,
    WGL_TYPE_RGBA_ARB, WGL_TYPE_RGBA_FLOAT_ARB,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelFormatEntry {
    pub id: i32,
    pub is_float: bool,
    pub srgb: bool,
    pub double_buffer: bool,
    pub color_bits: u8,
    pub red_bits: u8,
    pub red_shift: u8,
    pub green_bits: u8,
    pub green_shift: u8,
    pub blue_bits: u8,
    pub blue_shift: u8,
    pub alpha_bits: u8,
    pub alpha_shift: u8,
    pub depth_bits: u8,
    pub stencil_bits: u8,
    pub samples: u8,
}

impl PixelFormatEntry {
    pub const fn to_pfd(&self) -> PixelFormatDescriptor {
        let mut flags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_SUPPORT_COMPOSITION;
        if self.double_buffer {
            flags |= PFD_DOUBLEBUFFER | PFD_SWAP_EXCHANGE;
        }
        PixelFormatDescriptor {
            n_size: 40,
            n_version: 1,
            dw_flags: flags,
            i_pixel_type: PFD_TYPE_RGBA,
            c_color_bits: self.color_bits,
            c_red_bits: self.red_bits,
            c_red_shift: self.red_shift,
            c_green_bits: self.green_bits,
            c_green_shift: self.green_shift,
            c_blue_bits: self.blue_bits,
            c_blue_shift: self.blue_shift,
            c_alpha_bits: self.alpha_bits,
            c_alpha_shift: self.alpha_shift,
            c_accum_bits: 0,
            c_accum_red_bits: 0,
            c_accum_green_bits: 0,
            c_accum_blue_bits: 0,
            c_accum_alpha_bits: 0,
            c_depth_bits: self.depth_bits,
            c_stencil_bits: self.stencil_bits,
            c_aux_buffers: 0,
            i_layer_type: PFD_MAIN_PLANE,
            b_reserved: 0,
            dw_layer_mask: 0,
            dw_visible_mask: 0,
            dw_damage_mask: 0,
        }
    }

    pub const fn query_attrib(&self, attrib: i32) -> Option<i32> {
        match attrib {
            WGL_NUMBER_PIXEL_FORMATS_ARB => Some(PIXEL_FORMATS.len() as i32),
            WGL_DRAW_TO_WINDOW_ARB => Some(1),
            WGL_SUPPORT_OPENGL_ARB => Some(1),
            WGL_ACCELERATION_ARB => Some(WGL_FULL_ACCELERATION_ARB),
            WGL_DOUBLE_BUFFER_ARB => Some(if self.double_buffer { 1 } else { 0 }),
            WGL_SWAP_METHOD_ARB => Some(WGL_SWAP_EXCHANGE_ARB),
            WGL_PIXEL_TYPE_ARB => Some(if self.is_float {
                WGL_TYPE_RGBA_FLOAT_ARB
            } else {
                WGL_TYPE_RGBA_ARB
            }),
            WGL_COLOR_BITS_ARB => Some(self.color_bits as i32),
            WGL_RED_BITS_ARB => Some(self.red_bits as i32),
            WGL_RED_SHIFT_ARB => Some(self.red_shift as i32),
            WGL_GREEN_BITS_ARB => Some(self.green_bits as i32),
            WGL_GREEN_SHIFT_ARB => Some(self.green_shift as i32),
            WGL_BLUE_BITS_ARB => Some(self.blue_bits as i32),
            WGL_BLUE_SHIFT_ARB => Some(self.blue_shift as i32),
            WGL_ALPHA_BITS_ARB => Some(self.alpha_bits as i32),
            WGL_ALPHA_SHIFT_ARB => Some(self.alpha_shift as i32),
            WGL_DEPTH_BITS_ARB => Some(self.depth_bits as i32),
            WGL_STENCIL_BITS_ARB => Some(self.stencil_bits as i32),
            WGL_SAMPLE_BUFFERS_ARB => Some(if self.samples > 1 { 1 } else { 0 }),
            WGL_SAMPLES_ARB => Some(if self.samples > 1 { self.samples as i32 } else { 0 }),
            WGL_FRAMEBUFFER_SRGB_CAPABLE_ARB => Some(if self.srgb { 1 } else { 0 }),
            _ => None,
        }
    }
}

pub const PIXEL_FORMATS: [PixelFormatEntry; 6] = [
    // 1: RGBA8_UNorm + D24_UNorm_S8_UInt (double-buffered, sRGB)
    PixelFormatEntry {
        id: 1,
        is_float: false,
        srgb: true,
        double_buffer: true,
        color_bits: 32,
        red_bits: 8,
        red_shift: 16,
        green_bits: 8,
        green_shift: 8,
        blue_bits: 8,
        blue_shift: 0,
        alpha_bits: 8,
        alpha_shift: 24,
        depth_bits: 24,
        stencil_bits: 8,
        samples: 1,
    },
    // 2: RGBA8_UNorm + D24_UNorm_S8_UInt + 4x MSAA (double-buffered, sRGB)
    PixelFormatEntry {
        id: 2,
        is_float: false,
        srgb: true,
        double_buffer: true,
        color_bits: 32,
        red_bits: 8,
        red_shift: 16,
        green_bits: 8,
        green_shift: 8,
        blue_bits: 8,
        blue_shift: 0,
        alpha_bits: 8,
        alpha_shift: 24,
        depth_bits: 24,
        stencil_bits: 8,
        samples: 4,
    },
    // 3: RGBA16_Float + D32_Float + 4x MSAA (double-buffered, HDR Resolve pipeline)
    PixelFormatEntry {
        id: 3,
        is_float: true,
        srgb: true,
        double_buffer: true,
        color_bits: 64,
        red_bits: 16,
        red_shift: 0,
        green_bits: 16,
        green_shift: 16,
        blue_bits: 16,
        blue_shift: 32,
        alpha_bits: 16,
        alpha_shift: 48,
        depth_bits: 32,
        stencil_bits: 0,
        samples: 4,
    },
    // 4: RGBA16_Float + D32_Float (double-buffered, 1x)
    PixelFormatEntry {
        id: 4,
        is_float: true,
        srgb: true,
        double_buffer: true,
        color_bits: 64,
        red_bits: 16,
        red_shift: 0,
        green_bits: 16,
        green_shift: 16,
        blue_bits: 16,
        blue_shift: 32,
        alpha_bits: 16,
        alpha_shift: 48,
        depth_bits: 32,
        stencil_bits: 0,
        samples: 1,
    },
    // 5: RGBA16_Float + D24_UNorm_S8_UInt + 4x MSAA (double-buffered)
    PixelFormatEntry {
        id: 5,
        is_float: true,
        srgb: true,
        double_buffer: true,
        color_bits: 64,
        red_bits: 16,
        red_shift: 0,
        green_bits: 16,
        green_shift: 16,
        blue_bits: 16,
        blue_shift: 32,
        alpha_bits: 16,
        alpha_shift: 48,
        depth_bits: 24,
        stencil_bits: 8,
        samples: 4,
    },
    // 6: RGBA8_UNorm + D32_Float (double-buffered, sRGB)
    PixelFormatEntry {
        id: 6,
        is_float: false,
        srgb: true,
        double_buffer: true,
        color_bits: 32,
        red_bits: 8,
        red_shift: 16,
        green_bits: 8,
        green_shift: 8,
        blue_bits: 8,
        blue_shift: 0,
        alpha_bits: 8,
        alpha_shift: 24,
        depth_bits: 32,
        stencil_bits: 0,
        samples: 1,
    },
];

pub const PIXEL_FORMAT_COUNT: i32 = PIXEL_FORMATS.len() as i32;

pub fn get_pixel_format(i_pixel_format: i32) -> Option<&'static PixelFormatEntry> {
    if i_pixel_format < 1 || i_pixel_format > PIXEL_FORMAT_COUNT {
        return None;
    }
    Some(&PIXEL_FORMATS[(i_pixel_format - 1) as usize])
}

pub fn describe_pixel_format(
    i_pixel_format: i32,
    n_bytes: u32,
    ppfd: Option<&mut PixelFormatDescriptor>,
) -> i32 {
    if let Some(pfd) = ppfd {
        if (n_bytes as usize) < core::mem::size_of::<PixelFormatDescriptor>() {
            return 0;
        }
        let Some(entry) = get_pixel_format(i_pixel_format) else {
            return 0;
        };
        *pfd = entry.to_pfd();
    }
    PIXEL_FORMAT_COUNT
}

pub fn matches_attribs(entry: &PixelFormatEntry, attribs: &[i32]) -> bool {
    let mut i = 0usize;
    while i + 1 < attribs.len() {
        let key = attribs[i];
        if key == 0 {
            break;
        }
        let val = attribs[i + 1];
        i += 2;

        match key {
            WGL_DRAW_TO_WINDOW_ARB | WGL_SUPPORT_OPENGL_ARB => {
                if val == 0 {
                    return false;
                }
            }
            WGL_ACCELERATION_ARB => {
                if val != WGL_FULL_ACCELERATION_ARB {
                    return false;
                }
            }
            WGL_DOUBLE_BUFFER_ARB => {
                let want = val != 0;
                if entry.double_buffer != want {
                    return false;
                }
            }
            WGL_PIXEL_TYPE_ARB => {
                let actual = if entry.is_float {
                    WGL_TYPE_RGBA_FLOAT_ARB
                } else {
                    WGL_TYPE_RGBA_ARB
                };
                if actual != val {
                    return false;
                }
            }
            WGL_COLOR_BITS_ARB => {
                if (entry.color_bits as i32) < val {
                    return false;
                }
            }
            WGL_RED_BITS_ARB => {
                if (entry.red_bits as i32) < val {
                    return false;
                }
            }
            WGL_GREEN_BITS_ARB => {
                if (entry.green_bits as i32) < val {
                    return false;
                }
            }
            WGL_BLUE_BITS_ARB => {
                if (entry.blue_bits as i32) < val {
                    return false;
                }
            }
            WGL_ALPHA_BITS_ARB => {
                if (entry.alpha_bits as i32) < val {
                    return false;
                }
            }
            WGL_DEPTH_BITS_ARB => {
                if (entry.depth_bits as i32) < val {
                    return false;
                }
            }
            WGL_STENCIL_BITS_ARB => {
                if (entry.stencil_bits as i32) < val {
                    return false;
                }
            }
            WGL_SAMPLE_BUFFERS_ARB => {
                let actual = if entry.samples > 1 { 1 } else { 0 };
                if actual < val {
                    return false;
                }
            }
            WGL_SAMPLES_ARB => {
                let actual = if entry.samples > 1 { entry.samples as i32 } else { 0 };
                if actual < val {
                    return false;
                }
            }
            WGL_FRAMEBUFFER_SRGB_CAPABLE_ARB => {
                let want = val != 0;
                if want && !entry.srgb {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}

pub fn choose_pixel_format_arb(attribs: &[i32], out_formats: &mut [i32]) -> usize {
    let mut count = 0usize;
    for entry in &PIXEL_FORMATS {
        if matches_attribs(entry, attribs) {
            if count < out_formats.len() {
                out_formats[count] = entry.id;
            }
            count += 1;
        }
    }
    count.min(out_formats.len())
}

pub fn get_pixel_format_attrib_iv(
    i_pixel_format: i32,
    attribs: &[i32],
    out_values: &mut [i32],
) -> bool {
    if out_values.len() < attribs.len() {
        return false;
    }
    for (idx, &attr) in attribs.iter().enumerate() {
        if attr == WGL_NUMBER_PIXEL_FORMATS_ARB {
            out_values[idx] = PIXEL_FORMAT_COUNT;
            continue;
        }
        let Some(entry) = get_pixel_format(i_pixel_format) else {
            return false;
        };
        let Some(v) = entry.query_attrib(attr) else {
            return false;
        };
        out_values[idx] = v;
    }
    true
}
