//! A project's icon as the board draws it: decoded (PNG, ICO, JPEG, GIF,
//! WebP…), fitted inside 36×36 keeping its shape, centred on a transparent
//! square, then packed by `clawdmeter_core::icon` as RGB565A8.

use clawdmeter_core::icon::{pack_rgb565a8, ICON_SIDE};
use image::imageops::FilterType;
use image::{GenericImageView, RgbaImage};

/// The board's 3888 bytes for an image file's bytes.
pub fn icon_from_bytes(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let side = ICON_SIDE as u32;
    let fitted = img.resize(side, side, FilterType::Lanczos3);
    let (w, h) = fitted.dimensions();
    let mut canvas = RgbaImage::new(side, side);
    image::imageops::overlay(&mut canvas, &fitted.to_rgba8(), i64::from((side - w) / 2), i64::from((side - h) / 2));
    pack_rgb565a8(canvas.as_raw())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clawdmeter_core::icon::ICON_BYTES;
    use image::{ImageFormat, Rgba};
    use std::io::Cursor;

    fn encoded(w: u32, h: u32, colour: [u8; 4], format: ImageFormat) -> Vec<u8> {
        let img = RgbaImage::from_pixel(w, h, Rgba(colour));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    #[test]
    fn decode_png_and_ico() {
        for format in [ImageFormat::Png, ImageFormat::Ico] {
            let icon = icon_from_bytes(&encoded(64, 64, [0, 0x55, 0xFF, 0xFF], format)).unwrap();
            assert_eq!(icon.len(), ICON_BYTES);
            let mid = (ICON_SIDE / 2) * ICON_SIDE + ICON_SIDE / 2;
            let v = u16::from(icon[mid * 2]) | u16::from(icon[mid * 2 + 1]) << 8;
            assert_eq!(v >> 11, 0, "{format:?}: no red");
            assert!(v & 0x1F > 28, "{format:?}: blue");
            assert_eq!(icon[ICON_SIDE * ICON_SIDE * 2 + mid], 0xFF, "{format:?}: opaque");
        }
    }

    #[test]
    fn wide_image_is_letterboxed() {
        let icon = icon_from_bytes(&encoded(72, 36, [255, 255, 255, 255], ImageFormat::Png)).unwrap();
        let alpha = &icon[ICON_SIDE * ICON_SIDE * 2..];
        assert_eq!(alpha[0], 0, "the top row is padding");
        assert_eq!(alpha[(ICON_SIDE / 2) * ICON_SIDE], 0xFF, "the middle row is the picture");
    }

    #[test]
    fn junk_is_an_error() {
        assert!(icon_from_bytes(b"not an image").is_err());
    }
}
