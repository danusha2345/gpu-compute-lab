//! `#![no_std]` OpenGL 4.5 RGBA8 framebuffer clear, barycentric 2D NDC triangle
//! rasterizer, `glReadPixels`, and `glBlitFramebuffer` routines.
//!
//! Zero `std` / `alloc` dependencies — operates directly on caller-provided
//! RGBA8 pixel slices of arbitrary resolution.

/// 2D NDC vertex with per-vertex RGBA float color (`x, y` in `[-1.0, 1.0]`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex2D {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Vertex2D {
    pub const fn new(x: f32, y: f32, r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { x, y, r, g, b, a }
    }
}

/// Default colored NDC triangle used when `glDrawArrays(GL_TRIANGLES, ...)` is
/// invoked without a populated VBO / vertex attribute array.
///
/// Center `(0.0, 0.0)` lies strictly inside the triangle with barycentric
/// weights `(0.25, 0.25, 0.50)` -> RGB `(64, 64, 128, 255)`, while all four
/// framebuffer corners lie outside and preserve the clear color.
pub const DEFAULT_TRIANGLE_VERTS: [Vertex2D; 3] = [
    Vertex2D::new(-0.5, -0.5, 1.0, 0.0, 0.0, 1.0),
    Vertex2D::new(0.5, -0.5, 0.0, 1.0, 0.0, 1.0),
    Vertex2D::new(0.0, 0.5, 0.0, 0.0, 1.0, 1.0),
];

/// Default NDC crosshair line segments used when `glDrawArrays(GL_LINES, ...)` is
/// invoked without a populated VBO.
pub const DEFAULT_LINE_VERTS: [Vertex2D; 4] = [
    Vertex2D::new(-0.6, -0.6, 0.2, 0.85, 1.0, 1.0),
    Vertex2D::new(0.6, 0.6, 1.0, 0.85, 0.2, 1.0),
    Vertex2D::new(-0.6, 0.6, 0.2, 1.0, 0.4, 1.0),
    Vertex2D::new(0.6, -0.6, 1.0, 0.4, 0.2, 1.0),
];

#[inline]
pub fn f32_to_u8_clamped(v: f32) -> u8 {
    if v.is_nan() || v <= 0.0 {
        return 0;
    }
    if v >= 1.0 {
        return 255;
    }
    let scaled = v * 255.0 + 0.5;
    if scaled >= 255.0 {
        255
    } else {
        scaled as u8
    }
}

#[inline]
pub fn rgba_f32_to_u8(color: [f32; 4]) -> [u8; 4] {
    [
        f32_to_u8_clamped(color[0]),
        f32_to_u8_clamped(color[1]),
        f32_to_u8_clamped(color[2]),
        f32_to_u8_clamped(color[3]),
    ]
}

#[inline]
fn f32_abs(v: f32) -> f32 {
    if v < 0.0 { -v } else { v }
}

#[inline]
fn f32_min(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

#[inline]
fn f32_max(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

#[inline]
fn floor_to_i32(v: f32) -> i32 {
    let i = v as i32;
    if (i as f32) > v { i - 1 } else { i }
}

#[inline]
fn ceil_to_i32(v: f32) -> i32 {
    let i = v as i32;
    if (i as f32) < v { i + 1 } else { i }
}

#[inline]
fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (bx - ax) * (py - ay) - (by - ay) * (px - ax)
}

/// Fill an `RGBA8` framebuffer (`width * height * 4` bytes) with `color`.
pub fn clear_rgba8(fb: &mut [u8], width: u32, height: u32, color: [f32; 4]) {
    let pixel_count = (width as usize).saturating_mul(height as usize);
    let max_pixels = fb.len() / 4;
    let count = pixel_count.min(max_pixels);
    if count == 0 {
        return;
    }
    let px = rgba_f32_to_u8(color);
    let mut i = 0usize;
    while i < count {
        let off = i * 4;
        fb[off] = px[0];
        fb[off + 1] = px[1];
        fb[off + 2] = px[2];
        fb[off + 3] = px[3];
        i += 1;
    }
}

/// Rasterize a single 2D NDC triangle into an `RGBA8` framebuffer using
/// barycentric edge functions, clipped to both framebuffer and `viewport`
/// (`[vx, vy, vw, vh]`). Both CCW and CW windings are rasterized.
pub fn rasterize_triangle_rgba8(
    fb: &mut [u8],
    fb_width: u32,
    fb_height: u32,
    viewport: [i32; 4],
    v0: Vertex2D,
    mut v1: Vertex2D,
    mut v2: Vertex2D,
) -> usize {
    if fb_width == 0 || fb_height == 0 {
        return 0;
    }
    let required = (fb_width as usize)
        .saturating_mul(fb_height as usize)
        .saturating_mul(4);
    if fb.len() < required {
        return 0;
    }
    let [vx, vy, vw, vh] = viewport;
    if vw <= 0 || vh <= 0 {
        return 0;
    }

    let vxf = vx as f32;
    let vyf = vy as f32;
    let vwf = vw as f32;
    let vhf = vh as f32;

    let x0 = vxf + (v0.x + 1.0) * 0.5 * vwf;
    let y0 = vyf + (v0.y + 1.0) * 0.5 * vhf;
    let mut x1 = vxf + (v1.x + 1.0) * 0.5 * vwf;
    let mut y1 = vyf + (v1.y + 1.0) * 0.5 * vhf;
    let mut x2 = vxf + (v2.x + 1.0) * 0.5 * vwf;
    let mut y2 = vyf + (v2.y + 1.0) * 0.5 * vhf;

    let mut area = edge_fn(x0, y0, x1, y1, x2, y2);
    if f32_abs(area) < 1e-6 || area.is_nan() {
        return 0;
    }
    // Normalize clockwise triangles to CCW so both windings rasterize.
    if area < 0.0 {
        core::mem::swap(&mut x1, &mut x2);
        core::mem::swap(&mut y1, &mut y2);
        core::mem::swap(&mut v1, &mut v2);
        area = -area;
    }

    let inv_area = 1.0 / area;

    // Clipped scissor = intersection of framebuffer [0..fb_w, 0..fb_h] and viewport.
    let clip_min_x = vx.max(0);
    let clip_min_y = vy.max(0);
    let clip_max_x = vx.saturating_add(vw).min(fb_width as i32);
    let clip_max_y = vy.saturating_add(vh).min(fb_height as i32);
    if clip_min_x >= clip_max_x || clip_min_y >= clip_max_y {
        return 0;
    }

    let min_xf = f32_min(x0, f32_min(x1, x2));
    let max_xf = f32_max(x0, f32_max(x1, x2));
    let min_yf = f32_min(y0, f32_min(y1, y2));
    let max_yf = f32_max(y0, f32_max(y1, y2));

    let min_x = floor_to_i32(min_xf).max(clip_min_x);
    let max_x = ceil_to_i32(max_xf).min(clip_max_x - 1);
    let min_y = floor_to_i32(min_yf).max(clip_min_y);
    let max_y = ceil_to_i32(max_yf).min(clip_max_y - 1);

    if min_x > max_x || min_y > max_y {
        return 0;
    }

    let stride = fb_width as usize;
    let mut shaded = 0usize;
    let mut py = min_y;
    while py <= max_y {
        let sy = (py as f32) + 0.5;
        let row_base = (py as usize) * stride;
        let mut px = min_x;
        while px <= max_x {
            let sx = (px as f32) + 0.5;
            let w0 = edge_fn(x1, y1, x2, y2, sx, sy);
            let w1 = edge_fn(x2, y2, x0, y0, sx, sy);
            let w2 = edge_fn(x0, y0, x1, y1, sx, sy);
            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                let b0 = w0 * inv_area;
                let b1 = w1 * inv_area;
                let b2 = w2 * inv_area;
                let r = b0 * v0.r + b1 * v1.r + b2 * v2.r;
                let g = b0 * v0.g + b1 * v1.g + b2 * v2.g;
                let b = b0 * v0.b + b1 * v1.b + b2 * v2.b;
                let a = b0 * v0.a + b1 * v1.a + b2 * v2.a;
                let off = (row_base + (px as usize)) * 4;
                fb[off] = f32_to_u8_clamped(r);
                fb[off + 1] = f32_to_u8_clamped(g);
                fb[off + 2] = f32_to_u8_clamped(b);
                fb[off + 3] = f32_to_u8_clamped(a);
                shaded += 1;
            }
            px += 1;
        }
        py += 1;
    }

    shaded
}

/// Rasterize a slice of triangles (every 3 vertices form one triangle).
/// Returns the number of triangles processed.
pub fn rasterize_triangles_rgba8(
    fb: &mut [u8],
    fb_width: u32,
    fb_height: u32,
    viewport: [i32; 4],
    vertices: &[Vertex2D],
) -> usize {
    let tri_count = vertices.len() / 3;
    let mut t = 0usize;
    while t < tri_count {
        let base = t * 3;
        rasterize_triangle_rgba8(
            fb,
            fb_width,
            fb_height,
            viewport,
            vertices[base],
            vertices[base + 1],
            vertices[base + 2],
        );
        t += 1;
    }
    tri_count
}

#[inline]
fn blend_pixel_rgba8(fb: &mut [u8], off: usize, r: u8, g: u8, b: u8, a: u8, cov_u8: u8) {
    if cov_u8 == 0 {
        return;
    }
    if cov_u8 == 255 {
        fb[off] = r;
        fb[off + 1] = g;
        fb[off + 2] = b;
        fb[off + 3] = a;
        return;
    }
    let alpha = cov_u8 as u32;
    let inv = 255u32 - alpha;
    fb[off] = (((r as u32) * alpha + (fb[off] as u32) * inv + 127) / 255) as u8;
    fb[off + 1] = (((g as u32) * alpha + (fb[off + 1] as u32) * inv + 127) / 255) as u8;
    fb[off + 2] = (((b as u32) * alpha + (fb[off + 2] as u32) * inv + 127) / 255) as u8;
    let out_a = (a as u32).max(fb[off + 3] as u32);
    fb[off + 3] = out_a as u8;
}

/// Fast `#![no_std]` Quadro CAD line segment rasterizer supporting `GL_LINE_SMOOTH`
/// anti-aliased edge coverage and arbitrary `glLineWidth >= 1.0`.
#[allow(clippy::too_many_arguments)]
pub fn rasterize_line_rgba8(
    fb: &mut [u8],
    fb_width: u32,
    fb_height: u32,
    viewport: [i32; 4],
    v0: Vertex2D,
    v1: Vertex2D,
    line_width: f32,
    smooth: bool,
) -> usize {
    if fb_width == 0 || fb_height == 0 {
        return 0;
    }
    let required = (fb_width as usize)
        .saturating_mul(fb_height as usize)
        .saturating_mul(4);
    if fb.len() < required {
        return 0;
    }
    let [vx, vy, vw, vh] = viewport;
    if vw <= 0 || vh <= 0 {
        return 0;
    }
    let clip_min_x = vx.max(0);
    let clip_min_y = vy.max(0);
    let clip_max_x = vx.saturating_add(vw).min(fb_width as i32);
    let clip_max_y = vy.saturating_add(vh).min(fb_height as i32);
    if clip_min_x >= clip_max_x || clip_min_y >= clip_max_y {
        return 0;
    }

    let x0 = (vx as f32) + (v0.x + 1.0) * 0.5 * (vw as f32);
    let y0 = (vy as f32) + (v0.y + 1.0) * 0.5 * (vh as f32);
    let x1 = (vx as f32) + (v1.x + 1.0) * 0.5 * (vw as f32);
    let y1 = (vy as f32) + (v1.y + 1.0) * 0.5 * (vh as f32);
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return 0;
    }

    let dx = x1 - x0;
    let dy = y1 - y0;
    let adx = f32_abs(dx);
    let ady = f32_abs(dy);
    let steps = ceil_to_i32(f32_max(adx, ady)).max(1);
    let inv_steps = 1.0 / (steps as f32);
    let radius = if line_width > 1.5 {
        floor_to_i32((line_width - 1.0) * 0.5).clamp(0, 8)
    } else {
        0
    };
    let stride = fb_width as usize;
    let mut shaded = 0usize;

    let mut s = 0i32;
    while s <= steps {
        let t = (s as f32) * inv_steps;
        let fx = x0 + dx * t;
        let fy = y0 + dy * t;
        let ix = floor_to_i32(fx);
        let iy = floor_to_i32(fy);
        let r = f32_to_u8_clamped(v0.r + (v1.r - v0.r) * t);
        let g = f32_to_u8_clamped(v0.g + (v1.g - v0.g) * t);
        let b = f32_to_u8_clamped(v0.b + (v1.b - v0.b) * t);
        let a = f32_to_u8_clamped(v0.a + (v1.a - v0.a) * t);

        if smooth && radius == 0 {
            let minor_frac = if adx >= ady {
                fy - (iy as f32)
            } else {
                fx - (ix as f32)
            };
            let c0 = f32_to_u8_clamped(1.0 - minor_frac);
            let c1 = f32_to_u8_clamped(minor_frac);
            if ix >= clip_min_x && ix < clip_max_x && iy >= clip_min_y && iy < clip_max_y {
                let off = ((iy as usize) * stride + (ix as usize)) * 4;
                blend_pixel_rgba8(fb, off, r, g, b, a, c0);
                shaded += 1;
            }
            let (nx, ny) = if adx >= ady { (ix, iy + 1) } else { (ix + 1, iy) };
            if c1 > 0 && nx >= clip_min_x && nx < clip_max_x && ny >= clip_min_y && ny < clip_max_y
            {
                let off = ((ny as usize) * stride + (nx as usize)) * 4;
                blend_pixel_rgba8(fb, off, r, g, b, a, c1);
                shaded += 1;
            }
        } else {
            let mut oy = -radius;
            while oy <= radius {
                let py = iy + oy;
                if py >= clip_min_y && py < clip_max_y {
                    let row_base = (py as usize) * stride;
                    let mut ox = -radius;
                    while ox <= radius {
                        let px = ix + ox;
                        if px >= clip_min_x && px < clip_max_x {
                            let off = (row_base + (px as usize)) * 4;
                            let cov = if smooth && (ox.abs() == radius || oy.abs() == radius) && radius > 0 {
                                192
                            } else {
                                255
                            };
                            blend_pixel_rgba8(fb, off, r, g, b, a, cov);
                            shaded += 1;
                        }
                        ox += 1;
                    }
                }
                oy += 1;
            }
        }
        s += 1;
    }
    shaded
}

/// Rasterize wireframe edges of a triangle (`GL_POLYGON_MODE == GL_LINE`).
#[allow(clippy::too_many_arguments)]
pub fn rasterize_triangle_wireframe_rgba8(
    fb: &mut [u8],
    fb_width: u32,
    fb_height: u32,
    viewport: [i32; 4],
    v0: Vertex2D,
    v1: Vertex2D,
    v2: Vertex2D,
    line_width: f32,
    smooth: bool,
) -> usize {
    let mut n = rasterize_line_rgba8(fb, fb_width, fb_height, viewport, v0, v1, line_width, smooth);
    n += rasterize_line_rgba8(fb, fb_width, fb_height, viewport, v1, v2, line_width, smooth);
    n += rasterize_line_rgba8(fb, fb_width, fb_height, viewport, v2, v0, line_width, smooth);
    n
}

/// Rasterize a slice of independent line segments (every 2 vertices form one line).
pub fn rasterize_lines_rgba8(
    fb: &mut [u8],
    fb_width: u32,
    fb_height: u32,
    viewport: [i32; 4],
    vertices: &[Vertex2D],
    line_width: f32,
    smooth: bool,
) -> usize {
    let seg_count = vertices.len() / 2;
    let mut i = 0usize;
    while i < seg_count {
        let base = i * 2;
        rasterize_line_rgba8(
            fb,
            fb_width,
            fb_height,
            viewport,
            vertices[base],
            vertices[base + 1],
            line_width,
            smooth,
        );
        i += 1;
    }
    seg_count
}

/// Copy a `(x, y, width, height)` rectangle from an `RGBA8` framebuffer into
/// tightly-packed `out`. When `swap_rb` is true, writes `BGRA8` order.
pub fn read_pixels_rgba8(
    fb: &[u8],
    fb_width: u32,
    fb_height: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    swap_rb: bool,
    out: &mut [u8],
) -> bool {
    if width < 0 || height < 0 {
        return false;
    }
    if width == 0 || height == 0 {
        return true;
    }
    let out_needed = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    let fb_needed = (fb_width as usize)
        .saturating_mul(fb_height as usize)
        .saturating_mul(4);
    if out.len() < out_needed || fb.len() < fb_needed {
        return false;
    }

    let fb_w = fb_width as i32;
    let fb_h = fb_height as i32;
    let w = width as usize;

    let mut row = 0i32;
    while row < height {
        let sy = y.saturating_add(row);
        let dst_row_off = (row as usize) * w * 4;
        let mut col = 0i32;
        while col < width {
            let sx = x.saturating_add(col);
            let dst_off = dst_row_off + (col as usize) * 4;
            if sx >= 0 && sx < fb_w && sy >= 0 && sy < fb_h {
                let src_off = ((sy as usize) * (fb_width as usize) + (sx as usize)) * 4;
                if swap_rb {
                    out[dst_off] = fb[src_off + 2];
                    out[dst_off + 1] = fb[src_off + 1];
                    out[dst_off + 2] = fb[src_off];
                    out[dst_off + 3] = fb[src_off + 3];
                } else {
                    out[dst_off] = fb[src_off];
                    out[dst_off + 1] = fb[src_off + 1];
                    out[dst_off + 2] = fb[src_off + 2];
                    out[dst_off + 3] = fb[src_off + 3];
                }
            } else {
                out[dst_off] = 0;
                out[dst_off + 1] = 0;
                out[dst_off + 2] = 0;
                out[dst_off + 3] = 0;
            }
            col += 1;
        }
        row += 1;
    }
    true
}

/// Nearest-neighbor blit from `src` `[sx0..sx1, sy0..sy1]` to `dst` `[dx0..dx1, dy0..dy1]`.
#[allow(clippy::too_many_arguments)]
pub fn blit_framebuffer_rgba8(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    sx0: i32,
    sy0: i32,
    sx1: i32,
    sy1: i32,
    dx0: i32,
    dy0: i32,
    dx1: i32,
    dy1: i32,
) -> bool {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return false;
    }
    let src_needed = (src_w as usize).saturating_mul(src_h as usize).saturating_mul(4);
    let dst_needed = (dst_w as usize).saturating_mul(dst_h as usize).saturating_mul(4);
    if src.len() < src_needed || dst.len() < dst_needed {
        return false;
    }
    let dst_span_x = dx1 - dx0;
    let dst_span_y = dy1 - dy0;
    if dst_span_x == 0 || dst_span_y == 0 {
        return true;
    }
    let src_span_x = sx1 - sx0;
    let src_span_y = sy1 - sy0;

    let step_x: i32 = if dst_span_x > 0 { 1 } else { -1 };
    let step_y: i32 = if dst_span_y > 0 { 1 } else { -1 };
    let abs_dx = dst_span_x.unsigned_abs() as i32;
    let abs_dy = dst_span_y.unsigned_abs() as i32;

    let mut iy = 0i32;
    while iy < abs_dy {
        let dy = if step_y > 0 { dy0 + iy } else { dy0 - 1 - iy };
        if dy >= 0 && dy < (dst_h as i32) {
            let sy = sy0 + ((iy as i64 * src_span_y as i64) / (abs_dy as i64)) as i32;
            if sy >= 0 && sy < (src_h as i32) {
                let mut ix = 0i32;
                while ix < abs_dx {
                    let dx = if step_x > 0 { dx0 + ix } else { dx0 - 1 - ix };
                    if dx >= 0 && dx < (dst_w as i32) {
                        let sx = sx0 + ((ix as i64 * src_span_x as i64) / (abs_dx as i64)) as i32;
                        if sx >= 0 && sx < (src_w as i32) {
                            let soff = ((sy as usize) * (src_w as usize) + (sx as usize)) * 4;
                            let doff = ((dy as usize) * (dst_w as usize) + (dx as usize)) * 4;
                            dst[doff] = src[soff];
                            dst[doff + 1] = src[soff + 1];
                            dst[doff + 2] = src[soff + 2];
                            dst[doff + 3] = src[soff + 3];
                        }
                    }
                    ix += 1;
                }
            }
        }
        iy += 1;
    }
    true
}
