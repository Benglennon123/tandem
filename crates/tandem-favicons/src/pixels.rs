//! Icon pixels: decoding fetched bytes, and encoding an icon the chrome redrew.
//!
//! Everything here is plain data. The chrome only ever sees PNG bytes, so an
//! icon that was tinted or put on a plate goes back to PNG before it is shown.

use std::io::Cursor;

use image::{ImageFormat, RgbaImage, imageops};

/// Longest side an icon is measured or redrawn at. Larger icons are scaled down
/// first: a tile is 20 pt, so 64 px is sharp on any screen and quick to scan.
pub const WORK_PX: u32 = 64;

/// An sRGB color, one byte per channel.
pub type Rgb = [u8; 3];

/// Straight (not premultiplied) RGBA pixels, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Four bytes per pixel: red, green, blue, alpha.
    pub rgba: Vec<u8>,
}

impl Pixels {
    /// A `width` by `height` image filled with one RGBA color.
    #[must_use]
    pub fn filled(width: u32, height: u32, rgba: [u8; 4]) -> Self {
        let count = (width * height) as usize;
        Self {
            width,
            height,
            rgba: rgba.repeat(count),
        }
    }

    /// Each pixel's four channels.
    pub fn iter(&self) -> impl Iterator<Item = [u8; 4]> + '_ {
        self.rgba.as_chunks::<4>().0.iter().copied()
    }

    /// Number of pixels.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rgba.len() / 4
    }

    /// True when there are no pixels.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rgba.is_empty()
    }

    /// The same image, scaled so its longest side is at most `side`.
    #[must_use]
    pub fn fit_within(self, side: u32) -> Self {
        if self.width.max(self.height) <= side {
            return self;
        }
        let scale = f64::from(side) / f64::from(self.width.max(self.height));
        let w = scaled(self.width, scale);
        let h = scaled(self.height, scale);
        self.resized(w, h)
    }

    /// The image scaled to exactly `width` by `height`.
    #[must_use]
    pub fn resized(self, width: u32, height: u32) -> Self {
        if (width, height) == (self.width, self.height) {
            return self;
        }
        let Some(img) = self.into_image() else {
            return Self::filled(width, height, [0; 4]);
        };
        from_image(imageops::resize(
            &img,
            width,
            height,
            imageops::FilterType::Triangle,
        ))
    }

    fn into_image(self) -> Option<RgbaImage> {
        RgbaImage::from_raw(self.width, self.height, self.rgba)
    }
}

fn scaled(side: u32, scale: f64) -> u32 {
    // Sides are at most a few thousand pixels, so the cast is exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let s = (f64::from(side) * scale).round() as u32;
    s.max(1)
}

fn from_image(img: RgbaImage) -> Pixels {
    Pixels {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    }
}

/// Decodes PNG, ICO, JPEG, GIF or WebP bytes, scaled to at most [`WORK_PX`].
/// An ICO gives its largest image. `None` for anything else, or a broken file.
#[must_use]
pub fn decode(bytes: &[u8]) -> Option<Pixels> {
    let format = image::guess_format(bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Ico
            | ImageFormat::Jpeg
            | ImageFormat::Gif
            | ImageFormat::WebP
    ) {
        return None;
    }
    let img = image::load_from_memory_with_format(bytes, format).ok()?;
    let pixels = from_image(img.into_rgba8());
    (!pixels.is_empty()).then(|| pixels.fit_within(WORK_PX))
}

/// Encodes pixels as PNG. `None` only if the encoder fails.
#[must_use]
pub fn encode_png(pixels: &Pixels) -> Option<Vec<u8>> {
    let img = pixels.clone().into_image()?;
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_round_trips() {
        let mut px = Pixels::filled(16, 16, [10, 20, 30, 255]);
        px.rgba[3] = 0;
        let png = encode_png(&px).unwrap();
        assert_eq!(decode(&png), Some(px));
    }

    #[test]
    fn large_icons_are_scaled_down() {
        let png = encode_png(&Pixels::filled(256, 128, [0, 0, 0, 255])).unwrap();
        let px = decode(&png).unwrap();
        assert_eq!((px.width, px.height), (64, 32));
    }

    #[test]
    fn pages_and_svg_are_not_pixels() {
        assert_eq!(decode(b"<!doctype html>"), None);
        assert_eq!(decode(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), None);
        assert_eq!(decode(b""), None);
    }
}
