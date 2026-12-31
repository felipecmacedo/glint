//! A Direct2D target that draws into a bitmap with per-pixel alpha.

use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
        },
    },
    core::*,
};
use windows_numerics::{Matrix3x2, Vector2};

pub type Rgb = [f32; 3];

pub fn rgb(color: COLORREF) -> Rgb {
    [0, 8, 16].map(|shift| (color.0 >> shift & 0xFF) as f32 / 255.0)
}

pub fn colorref(color: Rgb) -> COLORREF {
    let [r, g, b] = color.map(|c| (c * 255.0).round() as u32);
    COLORREF(r | g << 8 | b << 16)
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| mix(a[i], b[i], t))
}

/// A square picture, with smaller copies so that it looks good at any size.
pub struct Image(Vec<(usize, Vec<u8>)>);

impl Image {
    /// `pixels` has 4 bytes for each pixel: blue, green, red and alpha, premultiplied.
    pub fn new(side: usize, pixels: Vec<u8>) -> Self {
        let mut copies = vec![(side, pixels)];
        while let Some((side, pixels)) = copies.last()
            && *side >= 64
        {
            let half = side / 2;
            let byte = |x: usize, y: usize, c: usize| pixels[(y * side + x) * 4 + c] as u16;
            let mut smaller = Vec::with_capacity(half * half * 4);
            for (y, x) in (0..half).flat_map(|y| (0..half).map(move |x| (2 * y, 2 * x))) {
                for c in 0..4 {
                    let sum = byte(x, y, c) + byte(x + 1, y, c) + byte(x, y + 1, c) + byte(x + 1, y + 1, c);
                    smaller.push((sum / 4) as u8);
                }
            }
            copies.push((half, smaller));
        }
        Image(copies)
    }
}

pub struct Font {
    family: HSTRING,
    pub weight: DWRITE_FONT_WEIGHT,
    style: DWRITE_FONT_STYLE,
    stretch: DWRITE_FONT_STRETCH,
}

impl Font {
    pub fn regular(family: &str) -> Self {
        Font {
            family: family.into(),
            weight: DWRITE_FONT_WEIGHT_NORMAL,
            style: DWRITE_FONT_STYLE_NORMAL,
            stretch: DWRITE_FONT_STRETCH_NORMAL,
        }
    }

    /// GDI calls "Arial Black" a family; DirectWrite calls it a weight of Arial.
    fn from_logfont(write: &IDWriteFactory, font: &LOGFONTW) -> Result<Self> {
        unsafe {
            let font = write.GetGdiInterop()?.CreateFontFromLOGFONT(font)?;
            Ok(Font {
                family: first_name(&font.GetFontFamily()?.GetFamilyNames()?)?.into(),
                weight: font.GetWeight(),
                style: font.GetStyle(),
                stretch: font.GetStretch(),
            })
        }
    }
}

pub fn first_name(names: &IDWriteLocalizedStrings) -> Result<String> {
    unsafe {
        let mut name = vec![0; names.GetStringLength(0)? as usize + 1];
        names.GetString(0, &mut name)?;
        name.pop();
        Ok(String::from_utf16_lossy(&name))
    }
}

/// Sizes and positions are in 96-dpi pixels, except `size`.
pub struct Canvas {
    pub size: SIZE,
    pub dc: HDC,
    /// The font that the user chose, and the one for the panel itself.
    pub font: Font,
    pub ui_font: Font,
    bitmap: HBITMAP,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    write: IDWriteFactory,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            _ = DeleteDC(self.dc);
            _ = DeleteObject(self.bitmap.into());
        }
    }
}

impl Canvas {
    pub fn new(width: f32, height: f32, dpi: u32, font: &LOGFONTW) -> Result<Self> {
        let px = |v: f32| (v * dpi as f32 / 96.0) as i32;
        let size = SIZE { cx: px(width), cy: px(height) };
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            // Software rendering: these small bitmaps do not justify loading the GPU driver.
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi as f32,
                dpiY: dpi as f32,
                ..Default::default()
            })?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // The chosen font may have been uninstalled since.
            let font = Font::from_logfont(&write, font).unwrap_or_else(|_| Font::regular("Segoe UI"));

            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size.cx,
                    biHeight: -size.cy,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut std::ptr::null_mut(), None, 0)?;
            let dc = CreateCompatibleDC(None);
            SelectObject(dc, bitmap.into());
            Ok(Canvas { size, dc, font, ui_font: Font::regular("Segoe UI"), bitmap, target, brush, write })
        }
    }

    pub fn draw(&self, paint: impl FnOnce(&Self)) -> Result<()> {
        unsafe {
            self.target.BindDC(self.dc, &RECT { left: 0, top: 0, right: self.size.cx, bottom: self.size.cy })?;
            self.target.BeginDraw();
            paint(self);
            self.target.EndDraw(None, None)
        }
    }

    pub fn clear(&self) {
        unsafe { self.target.Clear(Some(&D2D1_COLOR_F::default())) };
    }

    /// Scales and moves whatever is drawn next.
    pub fn place(&self, scale: f32, x: f32, y: f32) {
        unsafe { self.target.SetTransform(&Matrix3x2 { m11: scale, m22: scale, m31: x, m32: y, ..Default::default() }) };
    }

    pub fn color(&self, [r, g, b]: Rgb, a: f32) {
        unsafe { self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a }) };
    }

    pub fn fill(&self, left: f32, top: f32, width: f32, height: f32, radius: f32) {
        unsafe { self.target.FillRoundedRectangle(&rounded(left, top, width, height, radius), &self.brush) };
    }

    /// A rounded rectangle whose color changes from left to right, or from top to bottom.
    /// The stops are evenly spaced colors with their opacity.
    pub fn gradient(&self, rect: D2D_RECT_F, radius: f32, vertical: bool, stops: &[(Rgb, f32)]) -> Result<()> {
        let stops: Vec<_> = stops
            .iter()
            .enumerate()
            .map(|(i, &([r, g, b], a))| D2D1_GRADIENT_STOP {
                position: i as f32 / (stops.len() - 1) as f32,
                color: D2D1_COLOR_F { r, g, b, a },
            })
            .collect();
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { x: rect.left, y: rect.top },
            endPoint: if vertical {
                Vector2 { x: rect.left, y: rect.bottom }
            } else {
                Vector2 { x: rect.right, y: rect.top }
            },
        };
        let shape = rounded(rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top, radius);
        unsafe {
            let stops = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let brush = self.target.CreateLinearGradientBrush(&line, None, &stops)?;
            self.target.FillRoundedRectangle(&shape, &brush);
        }
        Ok(())
    }

    /// Fills a rounded rectangle with the middle of a picture.
    pub fn image(&self, image: &Image, rect: D2D_RECT_F, radius: f32) -> Result<()> {
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        let shown = width.max(height);
        unsafe {
            let mut dpi = [0.0; 2];
            let [x, y] = &mut dpi;
            self.target.GetDpi(x, y);
            let needed = (shown * dpi[0] / 96.0) as usize;
            let (side, pixels) = image.0.iter().rev().find(|(side, _)| *side >= needed).unwrap_or(&image.0[0]);
            let size = D2D_SIZE_U { width: *side as u32, height: *side as u32 };
            let format = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bitmap = self.target.CreateBitmap(size, Some(pixels.as_ptr() as _), size.width * 4, &format)?;
            let scale = shown / *side as f32;
            let place = D2D1_BRUSH_PROPERTIES {
                opacity: 1.0,
                transform: Matrix3x2 {
                    m11: scale, m22: scale,
                    m31: rect.left + (width - shown) / 2.0, m32: rect.top + (height - shown) / 2.0,
                    ..Default::default()
                },
            };
            let brush = self.target.CreateBitmapBrush(&bitmap, None, Some(&place))?;
            brush.SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
            self.target.FillRoundedRectangle(&rounded(rect.left, rect.top, width, height, radius), &brush);
        }
        Ok(())
    }

    pub fn line(&self, from: Vector2, to: Vector2, width: f32) {
        unsafe { self.target.DrawLine(from, to, &self.brush, width, None) };
    }

    pub fn stroke(&self, left: f32, top: f32, width: f32, height: f32, radius: f32, line: f32) {
        let half = line / 2.0;
        let shape = rounded(left + half, top + half, width - line, height - line, radius - half);
        unsafe { self.target.DrawRoundedRectangle(&shape, &self.brush, line, None) };
    }

    fn geometry(&self, outlines: &[Vec<Vector2>]) -> Result<ID2D1PathGeometry> {
        unsafe {
            let geometry = self.target.GetFactory()?.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            // Parts that overlap stay filled.
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            for outline in outlines {
                sink.BeginFigure(outline[0], D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&outline[1..]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            }
            sink.Close()?;
            Ok(geometry)
        }
    }

    pub fn polygon(&self, outline: &[Vector2]) -> Result<()> {
        let geometry = self.geometry(&[outline.to_vec()])?;
        unsafe { self.target.FillGeometry(&geometry, &self.brush, None) };
        Ok(())
    }

    /// Shows what `paint` draws only inside some polygons.
    pub fn within(&self, outlines: &[Vec<Vector2>], paint: impl FnOnce()) -> Result<()> {
        let geometry = self.geometry(outlines)?;
        unsafe {
            let mut layer = D2D1_LAYER_PARAMETERS {
                contentBounds: area(-1e6, -1e6, 2e6, 2e6),
                geometricMask: ManuallyDrop::new(Some(geometry.cast()?)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2 { m11: 1.0, m22: 1.0, ..Default::default() },
                opacity: 1.0,
                ..Default::default()
            };
            self.target.PushLayer(&layer, None);
            paint();
            self.target.PopLayer();
            ManuallyDrop::drop(&mut layer.geometricMask);
        }
        Ok(())
    }

    /// One line of text, centered vertically in `rect`.
    pub fn text(&self, text: &str, font: &Font, size: f32, align: DWRITE_TEXT_ALIGNMENT, rect: D2D_RECT_F) -> Result<()> {
        self.write_text(text, font, size, align, rect, false)
    }

    /// The same, but text that does not fit ends in "…".
    pub fn short_text(
        &self, text: &str, font: &Font, size: f32, align: DWRITE_TEXT_ALIGNMENT, rect: D2D_RECT_F,
    ) -> Result<()> {
        self.write_text(text, font, size, align, rect, true)
    }

    fn write_text(
        &self, text: &str, font: &Font, size: f32, align: DWRITE_TEXT_ALIGNMENT, rect: D2D_RECT_F, trim: bool,
    ) -> Result<()> {
        unsafe {
            let format = self.write.CreateTextFormat(
                &font.family, None, font.weight, font.style, font.stretch, size, w!(""),
            )?;
            format.SetTextAlignment(align)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if trim {
                let trimming =
                    DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                format.SetTrimming(&trimming, &self.write.CreateEllipsisTrimmingSign(&format)?)?;
            }
            let text: Vec<u16> = text.encode_utf16().collect();
            self.target.DrawText(
                &text, &format, &rect, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }
}

pub fn area(left: f32, top: f32, width: f32, height: f32) -> D2D_RECT_F {
    D2D_RECT_F { left, top, right: left + width, bottom: top + height }
}

fn rounded(left: f32, top: f32, width: f32, height: f32, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(width / 2.0).min(height / 2.0);
    D2D1_ROUNDED_RECT { rect: area(left, top, width, height), radiusX: radius, radiusY: radius }
}

#[cfg(test)]
mod tests {
    use super::Image;

    #[test]
    fn smaller_copies_average_the_picture() {
        let side = 101;
        let pixels = (0..side * side).flat_map(|i| [(i % side % 2 * 200) as u8, 10, 20, 255]).collect();
        let sizes: Vec<_> = Image::new(side, pixels).0.iter().map(|(side, p)| (*side, p.len(), p[..4].to_vec())).collect();
        assert_eq!(sizes[0], (101, 101 * 101 * 4, vec![0, 10, 20, 255]));
        assert_eq!(sizes[1..], [(50, 50 * 50 * 4, vec![100, 10, 20, 255])]);
    }
}
