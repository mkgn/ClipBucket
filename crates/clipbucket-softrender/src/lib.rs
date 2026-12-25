use clipbucket_platform::{Rect, Rgba};

#[derive(Debug, Clone, Copy)]
struct IntRect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl IntRect {
    fn intersect(self, other: Self) -> Self {
        let x0 = self.x0.max(other.x0);
        let y0 = self.y0.max(other.y0);
        let x1 = self.x1.min(other.x1).max(x0);
        let y1 = self.y1.min(other.y1).max(y0);
        Self { x0, y0, x1, y1 }
    }

    fn is_empty(self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }
}

/// Pure-Rust premultiplied BGRA8888 2D software canvas.
///
/// Pixel layout `[B, G, R, A]` with premultiplied RGB (`B, G, R <= A`) matches
/// Win32 `CreateDIBSection` (`UpdateLayeredWindow` + `ULW_ALPHA`), Wayland
/// `WL_SHM_FORMAT_ARGB8888`, and X11 32-bit `ZPixmap` directly with zero swizzle.
pub struct SoftCanvas<'a> {
    buf: &'a mut [u8],
    width: i32,
    height: i32,
    clip_stack: Vec<IntRect>,
}

impl<'a> SoftCanvas<'a> {
    pub fn new(buf: &'a mut [u8], width: i32, height: i32) -> Self {
        debug_assert!(width >= 0 && height >= 0);
        debug_assert!(buf.len() >= (width as usize) * (height as usize) * 4);
        let bounds = IntRect {
            x0: 0,
            y0: 0,
            x1: width,
            y1: height,
        };
        Self {
            buf,
            width,
            height,
            clip_stack: vec![bounds],
        }
    }

    pub fn clear_transparent(&mut self) {
        let len = (self.width as usize) * (self.height as usize) * 4;
        self.buf[..len].fill(0);
    }

    fn active_clip(&self) -> IntRect {
        *self.clip_stack.last().unwrap()
    }

    pub fn push_clip(&mut self, rect: Rect, scale: f32) {
        let r = IntRect {
            x0: (rect.x * scale).floor() as i32,
            y0: (rect.y * scale).floor() as i32,
            x1: ((rect.x + rect.width) * scale).ceil() as i32,
            y1: ((rect.y + rect.height) * scale).ceil() as i32,
        };
        let next = self.active_clip().intersect(r);
        self.clip_stack.push(next);
    }

    pub fn pop_clip(&mut self) {
        if self.clip_stack.len() > 1 {
            self.clip_stack.pop();
        }
    }

    pub fn fill_rect(&mut self, rect: Rect, scale: f32, color: Rgba) {
        if color.a == 0 {
            return;
        }
        let x0 = rect.x * scale;
        let y0 = rect.y * scale;
        let x1 = (rect.x + rect.width) * scale;
        let y1 = (rect.y + rect.height) * scale;
        let bounds = self.active_clip().intersect(IntRect {
            x0: x0.floor() as i32,
            y0: y0.floor() as i32,
            x1: x1.ceil() as i32,
            y1: y1.ceil() as i32,
        });
        if bounds.is_empty() {
            return;
        }

        for py in bounds.y0..bounds.y1 {
            let cy = ((py as f32 + 1.0).min(y1) - (py as f32).max(y0)).clamp(0.0, 1.0);
            if cy <= 0.0 {
                continue;
            }
            for px in bounds.x0..bounds.x1 {
                let cx = ((px as f32 + 1.0).min(x1) - (px as f32).max(x0)).clamp(0.0, 1.0);
                let cov = cx * cy;
                if cov > 0.0 {
                    let eff_a = ((color.a as f32) * cov + 0.5) as u8;
                    if eff_a > 0 {
                        self.blend_pixel(px, py, color.r, color.g, color.b, eff_a);
                    }
                }
            }
        }
    }

    pub fn fill_rounded_rect(&mut self, rect: Rect, radius: f32, scale: f32, color: Rgba) {
        if color.a == 0 || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let x0 = rect.x * scale;
        let y0 = rect.y * scale;
        let w = rect.width * scale;
        let h = rect.height * scale;
        let r = (radius * scale).clamp(0.0, (w * 0.5).min(h * 0.5));

        let cx = x0 + w * 0.5;
        let cy = y0 + h * 0.5;
        let half_w = w * 0.5;
        let half_h = h * 0.5;

        let bounds = self.active_clip().intersect(IntRect {
            x0: (x0 - 1.0).floor() as i32,
            y0: (y0 - 1.0).floor() as i32,
            x1: (x0 + w + 1.0).ceil() as i32,
            y1: (y0 + h + 1.0).ceil() as i32,
        });
        if bounds.is_empty() {
            return;
        }

        for py in bounds.y0..bounds.y1 {
            let dy = (py as f32 + 0.5 - cy).abs();
            for px in bounds.x0..bounds.x1 {
                let dx = (px as f32 + 0.5 - cx).abs();
                let dist = rounded_box_sdf(dx, dy, half_w, half_h, r);
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let eff_a = ((color.a as f32) * cov + 0.5) as u8;
                    if eff_a > 0 {
                        self.blend_pixel(px, py, color.r, color.g, color.b, eff_a);
                    }
                }
            }
        }
    }

    pub fn stroke_rounded_rect(
        &mut self,
        rect: Rect,
        radius: f32,
        stroke_width: f32,
        scale: f32,
        color: Rgba,
    ) {
        if color.a == 0 || rect.width <= 0.0 || rect.height <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        let x0 = rect.x * scale;
        let y0 = rect.y * scale;
        let w = rect.width * scale;
        let h = rect.height * scale;
        let sw = (stroke_width * scale).max(0.5);
        let half_sw = sw * 0.5;
        let r = (radius * scale).clamp(0.0, (w * 0.5).min(h * 0.5));

        let cx = x0 + w * 0.5;
        let cy = y0 + h * 0.5;
        let half_w = w * 0.5;
        let half_h = h * 0.5;

        let pad = half_sw + 1.0;
        let bounds = self.active_clip().intersect(IntRect {
            x0: (x0 - pad).floor() as i32,
            y0: (y0 - pad).floor() as i32,
            x1: (x0 + w + pad).ceil() as i32,
            y1: (y0 + h + pad).ceil() as i32,
        });
        if bounds.is_empty() {
            return;
        }

        for py in bounds.y0..bounds.y1 {
            let dy = (py as f32 + 0.5 - cy).abs();
            for px in bounds.x0..bounds.x1 {
                let dx = (px as f32 + 0.5 - cx).abs();
                let dist = rounded_box_sdf(dx, dy, half_w, half_h, r);
                let ring_dist = dist.abs() - half_sw;
                let cov = (0.5 - ring_dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let eff_a = ((color.a as f32) * cov + 0.5) as u8;
                    if eff_a > 0 {
                        self.blend_pixel(px, py, color.r, color.g, color.b, eff_a);
                    }
                }
            }
        }
    }

    /// Bilinearly resamples and alpha-composites a straight-alpha RGBA8888 bitmap onto the canvas.
    pub fn draw_rgba_bitmap(
        &mut self,
        rect: Rect,
        scale: f32,
        src_w: u32,
        src_h: u32,
        rgba: &[u8],
    ) {
        if src_w == 0 || src_h == 0 || rgba.len() < (src_w as usize) * (src_h as usize) * 4 {
            return;
        }
        let x0 = rect.x * scale;
        let y0 = rect.y * scale;
        let dst_w = (rect.width * scale).max(1.0);
        let dst_h = (rect.height * scale).max(1.0);

        let bounds = self.active_clip().intersect(IntRect {
            x0: x0.floor() as i32,
            y0: y0.floor() as i32,
            x1: (x0 + dst_w).ceil() as i32,
            y1: (y0 + dst_h).ceil() as i32,
        });
        if bounds.is_empty() {
            return;
        }

        let sw_f = src_w as f32;
        let sh_f = src_h as f32;
        let max_sx = (src_w - 1) as usize;
        let max_sy = (src_h - 1) as usize;

        for py in bounds.y0..bounds.y1 {
            let v = (((py as f32 + 0.5 - y0) / dst_h) * sh_f - 0.5).clamp(0.0, sh_f - 1.0);
            let sy0 = (v.floor() as usize).min(max_sy);
            let sy1 = (sy0 + 1).min(max_sy);
            let fy = v - sy0 as f32;

            for px in bounds.x0..bounds.x1 {
                let u = (((px as f32 + 0.5 - x0) / dst_w) * sw_f - 0.5).clamp(0.0, sw_f - 1.0);
                let sx0 = (u.floor() as usize).min(max_sx);
                let sx1 = (sx0 + 1).min(max_sx);
                let fx = u - sx0 as f32;

                let p00 = sample_premul_rgba(rgba, src_w as usize, sx0, sy0);
                let p10 = sample_premul_rgba(rgba, src_w as usize, sx1, sy0);
                let p01 = sample_premul_rgba(rgba, src_w as usize, sx0, sy1);
                let p11 = sample_premul_rgba(rgba, src_w as usize, sx1, sy1);

                let w00 = (1.0 - fx) * (1.0 - fy);
                let w10 = fx * (1.0 - fy);
                let w01 = (1.0 - fx) * fy;
                let w11 = fx * fy;

                let pr = (p00[0] * w00 + p10[0] * w10 + p01[0] * w01 + p11[0] * w11).clamp(0.0, 255.0);
                let pg = (p00[1] * w00 + p10[1] * w10 + p01[1] * w01 + p11[1] * w11).clamp(0.0, 255.0);
                let pb = (p00[2] * w00 + p10[2] * w10 + p01[2] * w01 + p11[2] * w11).clamp(0.0, 255.0);
                let pa = (p00[3] * w00 + p10[3] * w10 + p01[3] * w01 + p11[3] * w11).clamp(0.0, 255.0);

                let a_u8 = (pa + 0.5) as u8;
                if a_u8 > 0 {
                    let r_u8 = ((pr + 0.5) as u8).min(a_u8);
                    let g_u8 = ((pg + 0.5) as u8).min(a_u8);
                    let b_u8 = ((pb + 0.5) as u8).min(a_u8);
                    self.blend_premul_bgra(px, py, b_u8, g_u8, r_u8, a_u8);
                }
            }
        }
    }

    /// Composites a white-on-black grayscale antialiased BGRA scratch buffer (such as GDI
    /// `DrawTextW` with `ANTIALIASED_QUALITY` and `RGB(255,255,255)` on black) using the
    /// red channel as coverage `[0..255]`, tinted by `color` and clipped to the active clip rect.
    pub fn composite_white_on_black_bgra(
        &mut self,
        dst_x: i32,
        dst_y: i32,
        mask_w: i32,
        mask_h: i32,
        mask_stride_pixels: i32,
        mask_bgra: &[u8],
        color: Rgba,
    ) {
        if color.a == 0 || mask_w <= 0 || mask_h <= 0 {
            return;
        }
        let bounds = self.active_clip().intersect(IntRect {
            x0: dst_x,
            y0: dst_y,
            x1: dst_x + mask_w,
            y1: dst_y + mask_h,
        });
        if bounds.is_empty() {
            return;
        }

        for py in bounds.y0..bounds.y1 {
            let my = (py - dst_y) as usize;
            let row_base = my * (mask_stride_pixels as usize);
            for px in bounds.x0..bounds.x1 {
                let mx = (px - dst_x) as usize;
                let midx = (row_base + mx) * 4;
                if midx + 2 >= mask_bgra.len() {
                    continue;
                }
                // R channel of white-on-black BGRA scratch buffer = exact [0..255] glyph coverage.
                let cov = mask_bgra[midx + 2] as u32;
                if cov == 0 {
                    continue;
                }
                let src_a = ((cov * color.a as u32 + 127) / 255) as u8;
                if src_a > 0 {
                    self.blend_pixel(px, py, color.r, color.g, color.b, src_a);
                }
            }
        }
    }

    #[inline]
    fn blend_pixel(&mut self, px: i32, py: i32, r: u8, g: u8, b: u8, a: u8) {
        let a32 = a as u32;
        let sr = ((r as u32 * a32 + 127) / 255) as u8;
        let sg = ((g as u32 * a32 + 127) / 255) as u8;
        let sb = ((b as u32 * a32 + 127) / 255) as u8;
        self.blend_premul_bgra(px, py, sb, sg, sr, a);
    }

    #[inline]
    fn blend_premul_bgra(&mut self, px: i32, py: i32, sb: u8, sg: u8, sr: u8, sa: u8) {
        let idx = ((py as usize) * (self.width as usize) + (px as usize)) * 4;
        if sa == 255 {
            self.buf[idx] = sb;
            self.buf[idx + 1] = sg;
            self.buf[idx + 2] = sr;
            self.buf[idx + 3] = 255;
            return;
        }
        let inv_a = 255u32 - sa as u32;
        let db = self.buf[idx] as u32;
        let dg = self.buf[idx + 1] as u32;
        let dr = self.buf[idx + 2] as u32;
        let da = self.buf[idx + 3] as u32;

        let out_a = (sa as u32 + ((da * inv_a + 127) / 255)).min(255) as u8;
        let out_b = (sb as u32 + ((db * inv_a + 127) / 255)).min(out_a as u32) as u8;
        let out_g = (sg as u32 + ((dg * inv_a + 127) / 255)).min(out_a as u32) as u8;
        let out_r = (sr as u32 + ((dr * inv_a + 127) / 255)).min(out_a as u32) as u8;

        self.buf[idx] = out_b;
        self.buf[idx + 1] = out_g;
        self.buf[idx + 2] = out_r;
        self.buf[idx + 3] = out_a;
    }
}

#[inline]
fn rounded_box_sdf(dx: f32, dy: f32, half_w: f32, half_h: f32, r: f32) -> f32 {
    let qx = dx - (half_w - r);
    let qy = dy - (half_h - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    outside + inside - r
}

#[inline]
fn sample_premul_rgba(rgba: &[u8], stride: usize, x: usize, y: usize) -> [f32; 4] {
    let idx = (y * stride + x) * 4;
    let a = rgba[idx + 3] as f32;
    let af = a / 255.0;
    [
        rgba[idx] as f32 * af,
        rgba[idx + 1] as f32 * af,
        rgba[idx + 2] as f32 * af,
        a,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_rect_small_width_clamps_radius_and_keeps_premul_invariant() {
        let mut buf = vec![0u8; 32 * 32 * 4];
        let mut canvas = SoftCanvas::new(&mut buf, 32, 32);
        // CopyHud progress bar edge case: width=0.5, radius=1.5
        canvas.fill_rounded_rect(Rect::new(4.0, 4.0, 0.5, 3.0), 1.5, 1.0, Rgba::new(59, 130, 246, 255));
        canvas.fill_rounded_rect(Rect::new(0.0, 0.0, 32.0, 32.0), 8.0, 1.0, Rgba::new(24, 24, 27, 242));
        canvas.stroke_rounded_rect(Rect::new(0.5, 0.5, 31.0, 31.0), 8.0, 1.0, 1.0, Rgba::new(63, 63, 70, 220));

        for px in buf.chunks_exact(4) {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
    }

    #[test]
    fn white_on_black_mask_preserves_alpha_on_translucent_bg() {
        let mut buf = vec![0u8; 8 * 8 * 4];
        let mut canvas = SoftCanvas::new(&mut buf, 8, 8);
        canvas.fill_rect(Rect::new(0.0, 0.0, 8.0, 8.0), 1.0, Rgba::new(245, 158, 11, 220));

        // Simulate a 4x4 white glyph pixel at (1, 1) with coverage 255 in R channel.
        let mut mask = vec![0u8; 4 * 4 * 4];
        let i = (1 * 4 + 1) * 4;
        mask[i] = 255;
        mask[i + 1] = 255;
        mask[i + 2] = 255;
        mask[i + 3] = 0; // GDI leaves alpha 0!

        // Dark text on translucent amber badge.
        canvas.composite_white_on_black_bgra(2, 2, 4, 4, 4, &mask, Rgba::new(24, 24, 27, 255));
        let dst = ((3 * 8) + 3) * 4;
        assert_eq!(buf[dst + 3], 255); // Alpha stays opaque, never corrupted to 0!
        assert_eq!(buf[dst + 2], 24);  // R
        assert_eq!(buf[dst + 1], 24);  // G
        assert_eq!(buf[dst], 27);      // B
    }
}
