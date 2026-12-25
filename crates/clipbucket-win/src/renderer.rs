use std::collections::HashMap;
use std::ptr;

use clipbucket_platform::{DrawCommand, DrawScene, PlatformError, TextAlign};
use clipbucket_softrender::SoftCanvas;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GdiFlush,
    GetDC, ReleaseDC, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER,
    ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, HBITMAP, HDC, HFONT, HGDIOBJ,
    OUT_DEFAULT_PRECIS, TRANSPARENT, VARIABLE_PITCH,
};
use windows::Win32::System::Memory::{GetProcessHeap, HeapCompact, HEAP_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

struct DibSurface {
    hdc: HDC,
    hbitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl DibSurface {
    fn new(screen_dc: HDC, width: i32, height: i32) -> Result<Self, PlatformError> {
        let width = width.max(1);
        let height = height.max(1);
        let hdc = unsafe { CreateCompatibleDC(screen_dc) };
        if hdc.0.is_null() {
            return Err(PlatformError::OsError(0));
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down 32-bit BGRA
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut core::ffi::c_void = ptr::null_mut();
        let hbitmap = match unsafe {
            CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        } {
            Ok(bmp) => bmp,
            Err(e) => {
                unsafe {
                    let _ = DeleteDC(hdc);
                }
                return Err(PlatformError::OsError(e.code().0 as u32));
            }
        };

        if bits.is_null() {
            unsafe {
                let _ = DeleteObject(hbitmap);
                let _ = DeleteDC(hdc);
            }
            return Err(PlatformError::OsError(0));
        }

        let old_obj = unsafe { SelectObject(hdc, hbitmap) };
        Ok(Self {
            hdc,
            hbitmap,
            old_obj,
            bits: bits as *mut u8,
            width,
            height,
        })
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }

    fn pixels(&self) -> &[u8] {
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts(self.bits, len) }
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.hdc, self.old_obj);
            let _ = DeleteObject(self.hbitmap);
            let _ = DeleteDC(self.hdc);
        }
    }
}

/// Zero-Direct2D layered overlay painter using `clipbucket-softrender` for shapes/bitmaps
/// and an offscreen white-on-black GDI `ANTIALIASED_QUALITY` alpha-mask scratch DIB for text.
/// Avoids loading `d2d1.dll`, `d3d11.dll`, `D3D10Warp.dll`, and `dwrite.dll`.
pub struct GdiSoftPainter {
    target: Option<DibSurface>,
    text_scratch: Option<DibSurface>,
    fonts: HashMap<(i32, bool), HFONT>,
}

impl GdiSoftPainter {
    pub fn new() -> Result<Self, PlatformError> {
        Ok(Self {
            target: None,
            text_scratch: None,
            fonts: HashMap::new(),
        })
    }

    pub fn release_surfaces(&mut self) {
        self.target = None;
        self.text_scratch = None;
        unsafe {
            if let Ok(heap) = GetProcessHeap() {
                let _ = HeapCompact(heap, HEAP_FLAGS(0));
            }
        }
    }

    fn ensure_target(&mut self, screen_dc: HDC, w: i32, h: i32) -> Result<(), PlatformError> {
        let needs_alloc = match &self.target {
            Some(t) => t.width != w || t.height != h,
            None => true,
        };
        if needs_alloc {
            self.target = Some(DibSurface::new(screen_dc, w, h)?);
        }
        Ok(())
    }

    fn ensure_scratch(&mut self, screen_dc: HDC, min_w: i32, min_h: i32) -> Result<(), PlatformError> {
        let needs_alloc = match &self.text_scratch {
            Some(s) => s.width < min_w || s.height < min_h,
            None => true,
        };
        if needs_alloc {
            let cur_w = self.text_scratch.as_ref().map(|s| s.width).unwrap_or(0);
            let cur_h = self.text_scratch.as_ref().map(|s| s.height).unwrap_or(0);
            let new_w = min_w.max(cur_w).max(64);
            let new_h = min_h.max(cur_h).max(32);
            self.text_scratch = Some(DibSurface::new(screen_dc, new_w, new_h)?);
        }
        Ok(())
    }

    fn get_or_create_font(&mut self, height_px: i32, bold: bool) -> HFONT {
        let height_px = height_px.max(8);
        if let Some(&hf) = self.fonts.get(&(height_px, bold)) {
            return hf;
        }
        let weight = if bold { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32;
        // Negative cHeight matches DirectWrite DIP em-height cleanly.
        let hf = unsafe {
            CreateFontW(
                -height_px,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                ANTIALIASED_QUALITY.0 as u32,
                (VARIABLE_PITCH.0 | FF_SWISS.0) as u32,
                w!("Segoe UI"),
            )
        };
        self.fonts.insert((height_px, bold), hf);
        hf
    }

    pub fn render_to_layered_window(
        &mut self,
        hwnd: HWND,
        x: i32,
        y: i32,
        scale: f32,
        scene: &DrawScene,
    ) -> Result<(), PlatformError> {
        let phys_w = (scene.width * scale).ceil().max(1.0) as i32;
        let phys_h = (scene.height * scale).ceil().max(1.0) as i32;

        let screen_dc = unsafe { GetDC(None) };
        let res = self.render_inner(screen_dc, hwnd, x, y, phys_w, phys_h, scale, scene);
        unsafe {
            let _ = ReleaseDC(None, screen_dc);
        }
        res
    }

    #[allow(clippy::too_many_arguments)]
    fn render_inner(
        &mut self,
        screen_dc: HDC,
        hwnd: HWND,
        x: i32,
        y: i32,
        phys_w: i32,
        phys_h: i32,
        scale: f32,
        scene: &DrawScene,
    ) -> Result<(), PlatformError> {
        self.ensure_target(screen_dc, phys_w, phys_h)?;

        // Pre-allocate scratch DIB big enough for the largest DrawText command in this scene
        // so we don't mutate `self.text_scratch` while borrowing `self.target` inside `SoftCanvas`.
        let mut max_tw = 0i32;
        let mut max_th = 0i32;
        for cmd in &scene.commands {
            if let DrawCommand::DrawText {
                rect,
                font_size,
                bold,
                ..
            } = cmd
            {
                let tw = (rect.width * scale).ceil() as i32;
                let th = (rect.height * scale).ceil() as i32;
                max_tw = max_tw.max(tw);
                max_th = max_th.max(th);
                let px_h = (*font_size * scale).round() as i32;
                let _ = self.get_or_create_font(px_h, *bold);
            }
        }
        if max_tw > 0 && max_th > 0 {
            self.ensure_scratch(screen_dc, max_tw, max_th)?;
        }

        let target = self.target.as_mut().unwrap();
        let mut canvas = SoftCanvas::new(target.pixels_mut(), phys_w, phys_h);
        canvas.clear_transparent();

        for cmd in &scene.commands {
            match cmd {
                DrawCommand::FillRect { rect, color } => {
                    canvas.fill_rect(*rect, scale, *color);
                }
                DrawCommand::FillRoundedRect {
                    rect,
                    radius,
                    color,
                } => {
                    canvas.fill_rounded_rect(*rect, *radius, scale, *color);
                }
                DrawCommand::StrokeRoundedRect {
                    rect,
                    radius,
                    color,
                    stroke_width,
                } => {
                    canvas.stroke_rounded_rect(*rect, *radius, *stroke_width, scale, *color);
                }
                DrawCommand::DrawRgbaBitmap {
                    rect,
                    width,
                    height,
                    rgba,
                } => {
                    canvas.draw_rgba_bitmap(*rect, scale, *width, *height, rgba);
                }
                DrawCommand::PushClip { rect } => {
                    canvas.push_clip(*rect, scale);
                }
                DrawCommand::PopClip => {
                    canvas.pop_clip();
                }
                DrawCommand::DrawText {
                    rect,
                    text,
                    font_size,
                    color,
                    bold,
                    align,
                } => {
                    if text.is_empty() || color.a == 0 {
                        continue;
                    }
                    let dst_x = (rect.x * scale).floor() as i32;
                    let dst_y = (rect.y * scale).floor() as i32;
                    let tw = (rect.width * scale).ceil() as i32;
                    let th = (rect.height * scale).ceil() as i32;
                    if tw <= 0 || th <= 0 {
                        continue;
                    }
                    let px_h = (*font_size * scale).round().max(8.0) as i32;
                    let Some(&hfont) = self.fonts.get(&(px_h, *bold)) else {
                        continue;
                    };
                    let Some(scratch) = self.text_scratch.as_mut() else {
                        continue;
                    };
                    let cw = tw.min(scratch.width);
                    let ch = th.min(scratch.height);
                    let stride = scratch.width as usize;

                    // Clear only the text bounding box rows in the scratch DIB to black (0x00000000).
                    let spix = scratch.pixels_mut();
                    for row in 0..(ch as usize) {
                        let start = row * stride * 4;
                        let end = start + (cw as usize) * 4;
                        spix[start..end].fill(0);
                    }

                    let mut wide: Vec<u16> = text.encode_utf16().collect();
                    let mut rc = RECT {
                        left: 0,
                        top: 0,
                        right: cw,
                        bottom: ch,
                    };
                    let align_flag = match align {
                        TextAlign::Left => DT_LEFT,
                        TextAlign::Center => DT_CENTER,
                        TextAlign::Right => DT_RIGHT,
                    };
                    let flags = align_flag | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;

                    unsafe {
                        let old_font = SelectObject(scratch.hdc, hfont);
                        SetBkMode(scratch.hdc, TRANSPARENT);
                        SetTextColor(scratch.hdc, COLORREF(0x00FFFFFF));
                        DrawTextW(scratch.hdc, &mut wide, &mut rc, flags);
                        SelectObject(scratch.hdc, old_font);
                        let _ = GdiFlush();
                    }

                    canvas.composite_white_on_black_bgra(
                        dst_x,
                        dst_y,
                        cw,
                        ch,
                        scratch.width,
                        scratch.pixels(),
                        *color,
                    );
                }
            }
        }

        // Release `canvas` borrow before reading `target.hdc` for UpdateLayeredWindow.
        drop(canvas);

        let dst_pt = POINT { x, y };
        let src_pt = POINT { x: 0, y: 0 };
        let size = SIZE {
            cx: phys_w,
            cy: phys_h,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = unsafe {
            UpdateLayeredWindow(
                hwnd,
                screen_dc,
                Some(&dst_pt),
                Some(&size),
                target.hdc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        };

        Ok(())
    }
}

impl Drop for GdiSoftPainter {
    fn drop(&mut self) {
        self.target = None;
        self.text_scratch = None;
        for (_, hfont) in self.fonts.drain() {
            unsafe {
                let _ = DeleteObject(hfont);
            }
        }
    }
}
