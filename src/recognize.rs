use anyhow::{Context, Result, ensure};
use image::{RgbImage, RgbaImage};
use windows::{
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Security::Cryptography::CryptographicBuffer,
};

pub fn text(img: RgbaImage) -> Result<String> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().context(tr!(
        "Install OCR support for your Windows language",
        "Установите распознавание текста для языка Windows"
    ))?;
    let limit = OcrEngine::MaxImageDimension()?;
    let mut gray = image::DynamicImage::ImageRgba8(img).into_luma8();
    if gray.width().max(gray.height()) > limit {
        gray = image::imageops::thumbnail(&gray, limit, limit)
    }
    let buf = CryptographicBuffer::CreateFromByteArray(gray.as_raw())?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(
        &buf,
        BitmapPixelFormat::Gray8,
        gray.width() as i32,
        gray.height() as i32,
    )?;
    let result = engine.RecognizeAsync(&bmp)?.get()?.Text()?.to_string();
    ensure!(
        !result.is_empty(),
        tr!(
            "No text found. Try a larger selection",
            "Текст не найден. Попробуйте увеличить фрагмент"
        )
    );
    Ok(result)
}
pub fn qr(img: RgbaImage) -> Result<String> {
    let gray = image::DynamicImage::ImageRgba8(img).into_luma8();
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(
        gray.width() as usize,
        gray.height() as usize,
        |x, y| gray[(x as u32, y as u32)][0],
    );
    prepared
        .detect_grids()
        .into_iter()
        .find_map(|g| g.decode().ok().map(|(_, data)| data))
        .context(tr!("No QR code found", "QR-код не найден"))
}
pub fn encode(s: &str) -> Result<RgbImage> {
    let code = qrcode::QrCode::new(s.as_bytes()).context(tr!(
        "Too much text for a QR code",
        "Текст не помещается в QR-код"
    ))?;
    let modules = code.width() + 8;
    let scale = (360 / modules).max(3);
    let side = (modules * scale) as u32;
    Ok(RgbImage::from_fn(side, side, |x, y| {
        let (a, b) = (x as usize / scale, y as usize / scale);
        let black = a >= 4
            && b >= 4
            && a < modules - 4
            && b < modules - 4
            && code[(a - 4, b - 4)] == qrcode::Color::Dark;
        image::Rgb([if black { 0 } else { 255 }; 3])
    }))
}
#[cfg(test)]
mod tests {
    #[test]
    fn windows_ocr() {
        if let Some(path) = std::env::var_os("RUSTX_TEST_OCR") {
            let text = super::text(image::open(path).unwrap().into_rgba8()).unwrap();
            assert!(text.to_lowercase().contains("rust"));
        }
    }
    #[test]
    fn qr_round_trip() {
        let text = "https://example.org/RustX";
        let img = super::encode(text).unwrap();
        assert_eq!(
            super::qr(image::DynamicImage::ImageRgb8(img).into_rgba8()).unwrap(),
            text
        );
    }
}
