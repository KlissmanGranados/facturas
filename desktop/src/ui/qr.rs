use base64::Engine;
use egui::ColorImage;

#[derive(Debug)]
pub enum QrError {
    Base64,
    Image,
}

const DATA_URI_SEPARATOR: &str = "base64,";

/// Decodes the PNG the server sends (base64, optionally a data URI).
pub fn decode_png_base64(encoded: &str) -> Result<ColorImage, QrError> {
    let payload = encoded
        .split_once(DATA_URI_SEPARATOR)
        .map_or(encoded, |(_, rest)| rest);
    let payload: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|_| QrError::Base64)?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|_| QrError::Image)?
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}
