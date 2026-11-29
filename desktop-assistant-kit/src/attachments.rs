use std::{io::Cursor, sync::Arc};

use image::{GenericImageView, ImageDecoder, ImageReader, RgbaImage};

pub const MAX_ATTACHMENTS: usize = 4;
pub const MAX_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_PIXELS: u64 = 24_000_000;

pub struct PreparedImage {
    pub bytes: Arc<Vec<u8>>,
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
    pub thumbnail: RgbaImage,
}

pub fn prepare(bytes: Vec<u8>) -> Result<PreparedImage, String> {
    if bytes.len() > MAX_BYTES {
        return Err("图片超过 20 MiB，请缩小后重试。".into());
    }
    let reader = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|_| "无法识别图片格式。")?;
    let format = reader.format().ok_or("不支持此图片格式。")?;
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| "图片损坏或格式不支持。")?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err("图片超过 2400 万像素，请缩小后重试。".into());
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(192 * 1024 * 1024);
    decoder
        .set_limits(limits)
        .map_err(|_| "图片解码需要过多内存。")?;
    let orientation = decoder.orientation().map_err(|_| "无法读取图片方向。")?;
    let mut decoded =
        image::DynamicImage::from_decoder(decoder).map_err(|_| "图片解码失败，请重新复制。")?;
    decoded.apply_orientation(orientation);
    let (width, height) = decoded.dimensions();
    let mut thumbnail = decoded.thumbnail(480, 320).into_rgba8();
    // GPUI's RenderImage consumes BGRA, not the decoder's RGBA.
    for pixel in thumbnail.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(PreparedImage {
        bytes: Arc::new(bytes),
        mime: format.to_mime_type(),
        width,
        height,
        thumbnail,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat};

    #[test]
    fn rejects_corrupt_and_oversized_content() {
        assert!(prepare(b"not an image".to_vec()).is_err());
        assert!(
            prepare(vec![0; MAX_BYTES + 1])
                .err()
                .unwrap()
                .contains("20 MiB")
        );
    }

    #[test]
    fn decodes_in_memory_and_converts_preview_channels() {
        let image = RgbaImage::from_pixel(640, 400, image::Rgba([250, 20, 10, 255]));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        let result = prepare(bytes.into_inner()).unwrap();
        assert_eq!((result.width, result.height), (640, 400));
        assert_eq!(result.mime, "image/png");
        assert_eq!(result.thumbnail.dimensions(), (480, 300));
        assert_eq!(result.thumbnail.get_pixel(0, 0).0, [10, 20, 250, 255]);
        assert!(!result.bytes.is_empty());
    }
}
