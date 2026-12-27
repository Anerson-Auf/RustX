use anyhow::{Result, ensure};
use image::RgbaImage;
use windows::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        System::Com::*,
    },
    core::w,
};

struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

// This runs on a pool thread. Keep COM, the drawing surface and its brushes on
// that thread and return just the pixels used by the annotation.
pub(in crate::region) fn rasterize(glyph: &str, budget: usize) -> Result<RgbaImage> {
    ensure!(emojis::get(glyph).is_some());
    let side = ((budget / 4) as f64).sqrt().min(384.) as u32;
    ensure!(side >= 32);
    let extent = side as f32;
    let mut bytes = vec![0; (side * side * 4) as usize];
    unsafe {
        let status = CoInitializeEx(None, COINIT_MULTITHREADED);
        if status != RPC_E_CHANGED_MODE {
            status.ok()?;
        }
        let _apartment = Apartment(status.is_ok());
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let font = dwrite.CreateTextFormat(
            w!("Segoe UI Emoji"),
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            extent * 0.65,
            w!("en-US"),
        )?;
        font.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        font.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let text: Vec<u16> = glyph.encode_utf16().collect();
        let layout = dwrite.CreateTextLayout(&text, &font, extent, extent)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut metrics)?;
        // An older system font can split an unsupported sequence into several glyphs.
        ensure!(metrics.lineCount == 1 && metrics.width <= extent);
        let imaging: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = imaging.CreateBitmap(
            side,
            side,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapCacheOnLoad,
        )?;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let target = factory.CreateWicBitmapRenderTarget(
            &bitmap,
            &D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.,
                dpiY: 96.,
                ..Default::default()
            },
        )?;
        let brush = target.CreateSolidColorBrush(
            &D2D1_COLOR_F {
                r: 1.,
                g: 1.,
                b: 1.,
                a: 1.,
            },
            None,
        )?;
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        target.BeginDraw();
        target.Clear(None);
        target.DrawTextLayout(
            Default::default(),
            &layout,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
        );
        target.EndDraw(None, None)?;
        drop(target);
        bitmap.CopyPixels(std::ptr::null(), side * 4, &mut bytes)?;
    }
    trim(bytes, side)
}

fn trim(bytes: Vec<u8>, side: u32) -> Result<RgbaImage> {
    let mut frame =
        RgbaImage::from_raw(side, side, bytes).ok_or_else(|| anyhow::anyhow!("Invalid bitmap"))?;
    let (mut left, mut top, mut right, mut bottom) = (side, side, 0, 0);
    let mut painted = false;
    for (x, y, p) in frame.enumerate_pixels_mut() {
        let a = u16::from(p[3]);
        if a == 0 {
            continue;
        }
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
        painted |= p.0[..3].iter().any(|&v| u16::from(v) + 4 < a);
        p.0.swap(0, 2);
        for c in &mut p.0[..3] {
            *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8;
        }
    }
    // A missing glyph is drawn as a white fallback box by the default brush.
    ensure!(painted && right > left && bottom > top);
    Ok(image::imageops::crop_imm(&frame, left, top, right - left, bottom - top).to_image())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_straight_alpha_and_channel_order_while_removing_padding() {
        let mut bytes = vec![0; 36];
        bytes[16..20].copy_from_slice(&[0, 64, 128, 128]);
        let out = trim(bytes, 3).unwrap();
        assert_eq!(out.dimensions(), (1, 1));
        assert_eq!(out.as_raw(), &[255, 128, 0, 128]);
        assert!(trim(vec![255; 16], 2).is_err());
    }
    #[test]
    fn system_font_outputs_a_bounded_color_layer() {
        for glyph in ["😀", "👍", "🚀", "❤️"] {
            let frame = rasterize(glyph, 128 * 128 * 4).unwrap();
            assert!(frame.len() <= 128 * 128 * 4);
            assert!(frame.pixels().any(|c| c[0].abs_diff(c[2]) > 30));
            assert!(frame.pixels().any(|c| c[3] == 0));
        }
        assert!(rasterize("abc", 1 << 20).is_err());
        assert!(rasterize("😀😀", 1 << 20).is_err());
        assert!(rasterize("😀", 4000).is_err());
    }
}
