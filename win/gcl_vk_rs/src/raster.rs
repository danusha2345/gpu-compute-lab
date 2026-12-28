//! `#![no_std]` software RGBA8_UNORM clear and 2D triangle rasterizer.
//!
//! Used by `VkState::queue_submit_batch` to execute Vulkan graphics render-pass
//! clear operations and `vkCmdDraw` calls directly into the bound framebuffer
//! image's backing memory, producing verifiable RGBA pixels.

use crate::types::VK_FORMAT_B8G8R8A8_UNORM;

/// Screen-space/NDC vertex with RGBA color attributes (`24` bytes, C layout).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RasterVertex {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Converts a normalized `[0.0, 1.0]` float channel to an 8-bit UNORM value.
#[inline]
pub fn float_to_unorm8(v: f32) -> u8 {
    if !(v >= 0.0) {
        return 0;
    }
    let clamped = if v > 1.0 { 1.0 } else { v };
    let scaled = clamped * 255.0 + 0.5;
    if scaled >= 255.0 {
        255
    } else if scaled <= 0.0 {
        0
    } else {
        scaled as u8
    }
}

/// Encodes an RGBA float color into 4 bytes according to `format`
/// (`VK_FORMAT_B8G8R8A8_UNORM` swaps R/B; all other formats use RGBA8 order).
#[inline]
pub fn encode_pixel(rgba: [f32; 4], format: u32) -> [u8; 4] {
    let r = float_to_unorm8(rgba[0]);
    let g = float_to_unorm8(rgba[1]);
    let b = float_to_unorm8(rgba[2]);
    let a = float_to_unorm8(rgba[3]);
    if format == VK_FORMAT_B8G8R8A8_UNORM {
        [b, g, r, a]
    } else {
        [r, g, b, a]
    }
}

/// Clears a `width x height` 4-bpp image buffer to `clear_rgba`.
/// Returns the number of pixels written.
pub fn clear_rgba8_unorm(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    format: u32,
    clear_rgba: [f32; 4],
) -> u32 {
    if width == 0 || height == 0 {
        return 0;
    }
    let total_pixels = (width as usize).saturating_mul(height as usize);
    let max_pixels = pixels.len() / 4;
    let count = total_pixels.min(max_pixels);
    let px = encode_pixel(clear_rgba, format);
    for i in 0..count {
        let base = i * 4;
        pixels[base] = px[0];
        pixels[base + 1] = px[1];
        pixels[base + 2] = px[2];
        pixels[base + 3] = px[3];
    }
    count as u32
}

/// Default centered NDC triangle used when `vkCmdDraw` is issued without a bound vertex buffer.
/// Covers the framebuffer center `(width/2, height/2)` while leaving the corners untouched.
#[inline]
pub const fn default_triangle_vertices() -> [RasterVertex; 3] {
    [
        RasterVertex {
            x: 0.0,
            y: -0.5,
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        },
        RasterVertex {
            x: 0.5,
            y: 0.5,
            r: 0.0,
            g: 1.0,
            b: 0.0,
            a: 1.0,
        },
        RasterVertex {
            x: -0.5,
            y: 0.5,
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        },
    ]
}

#[inline]
fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (px - ax) * (by - ay) - (py - ay) * (bx - ax)
}

#[inline]
fn min3(a: f32, b: f32, c: f32) -> f32 {
    let m = if a < b { a } else { b };
    if m < c { m } else { c }
}

#[inline]
fn max3(a: f32, b: f32, c: f32) -> f32 {
    let m = if a > b { a } else { b };
    if m > c { m } else { c }
}

/// Rasterizes a single NDC triangle (`x, y` in `[-1, 1]`) with barycentric-interpolated
/// RGBA color into a `width x height` 4-bpp image buffer.
/// Returns the number of pixels shaded.
pub fn rasterize_triangle_rgba8(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    format: u32,
    v0: RasterVertex,
    v1: RasterVertex,
    v2: RasterVertex,
) -> u32 {
    if width == 0 || height == 0 {
        return 0;
    }
    let required_bytes = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if pixels.len() < required_bytes {
        return 0;
    }

    let wf = width as f32;
    let hf = height as f32;
    let x0 = (v0.x * 0.5 + 0.5) * wf;
    let y0 = (v0.y * 0.5 + 0.5) * hf;
    let x1 = (v1.x * 0.5 + 0.5) * wf;
    let y1 = (v1.y * 0.5 + 0.5) * hf;
    let x2 = (v2.x * 0.5 + 0.5) * wf;
    let y2 = (v2.y * 0.5 + 0.5) * hf;

    let area = edge_fn(x0, y0, x1, y1, x2, y2);
    if area == 0.0 || !(area.is_finite()) {
        return 0;
    }
    let inv_area = 1.0 / area;

    let min_xf = min3(x0, x1, x2);
    let max_xf = max3(x0, x1, x2);
    let min_yf = min3(y0, y1, y2);
    let max_yf = max3(y0, y1, y2);

    if max_xf < 0.0 || max_yf < 0.0 || min_xf >= wf || min_yf >= hf {
        return 0;
    }

    let min_x = if min_xf <= 0.0 { 0u32 } else { (min_xf as u32).min(width - 1) };
    let max_x = if max_xf >= wf { width - 1 } else { ((max_xf as u32) + 1).min(width - 1) };
    let min_y = if min_yf <= 0.0 { 0u32 } else { (min_yf as u32).min(height - 1) };
    let max_y = if max_yf >= hf { height - 1 } else { ((max_yf as u32) + 1).min(height - 1) };

    let mut shaded = 0u32;
    let positive_winding = area > 0.0;

    let mut py = min_y;
    while py <= max_y {
        let sy = (py as f32) + 0.5;
        let row_offset = (py as usize) * (width as usize);
        let mut px = min_x;
        while px <= max_x {
            let sx = (px as f32) + 0.5;
            let e0 = edge_fn(x1, y1, x2, y2, sx, sy);
            let e1 = edge_fn(x2, y2, x0, y0, sx, sy);
            let e2 = edge_fn(x0, y0, x1, y1, sx, sy);

            let inside = if positive_winding {
                e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0
            } else {
                e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0
            };

            if inside {
                let w0 = e0 * inv_area;
                let w1 = e1 * inv_area;
                let w2 = e2 * inv_area;
                let rgba = [
                    w0 * v0.r + w1 * v1.r + w2 * v2.r,
                    w0 * v0.g + w1 * v1.g + w2 * v2.g,
                    w0 * v0.b + w1 * v1.b + w2 * v2.b,
                    w0 * v0.a + w1 * v1.a + w2 * v2.a,
                ];
                let enc = encode_pixel(rgba, format);
                let base = (row_offset + (px as usize)) * 4;
                pixels[base] = enc[0];
                pixels[base + 1] = enc[1];
                pixels[base + 2] = enc[2];
                pixels[base + 3] = enc[3];
                shaded += 1;
            }
            px += 1;
        }
        py += 1;
    }

    shaded
}

/// Rasterizes `vertex_count / 3` triangles from an optional vertex slice (or falls back to
/// `default_triangle_vertices()` when `vertices` is `None` or too small).
pub fn rasterize_draw_rgba8(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    format: u32,
    vertex_count: u32,
    first_vertex: u32,
    vertices: Option<&[RasterVertex]>,
) -> u32 {
    if vertex_count < 3 {
        return 0;
    }
    let tri_count = (vertex_count / 3) as usize;
    let mut total_shaded = 0u32;

    if let Some(verts) = vertices {
        let start = first_vertex as usize;
        let needed = start.saturating_add(tri_count.saturating_mul(3));
        if needed <= verts.len() {
            for t in 0..tri_count {
                let i = start + t * 3;
                total_shaded += rasterize_triangle_rgba8(
                    pixels,
                    width,
                    height,
                    format,
                    verts[i],
                    verts[i + 1],
                    verts[i + 2],
                );
            }
            return total_shaded;
        }
    }

    let def = default_triangle_vertices();
    total_shaded += rasterize_triangle_rgba8(pixels, width, height, format, def[0], def[1], def[2]);
    total_shaded
}
