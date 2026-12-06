//! Shrinks a page's last frame, captured at device pixels, to one image pixel per
//! CSS pixel, so it stays small. See `TANDEM_LAST_FRAME` in `tandem_core::flags`.
//!
//! The capture reads the compositor surface as it is, with no clip. A clip makes
//! Chromium draw the page again at a new scale, which grows the renderer and the
//! GPU process for every tab captured. Shrinking here, on the capture thread,
//! costs a few milliseconds and no Chromium memory.

use std::io::Cursor;

use image::ImageReader;
use image::codecs::jpeg::JpegEncoder;

/// JPEG quality of the kept frame. It shows for a moment, until the page paints.
const QUALITY: u8 = 70;

/// The widest frame kept, in CSS pixels.
const MAX_WIDTH: u32 = 1600;

/// The width and height `jpeg`'s frame is kept at: device pixels divided by
/// `device_scale`, at most [`MAX_WIDTH`] wide, aspect kept.
fn target(width: u32, height: u32, device_scale: f64) -> (u32, u32) {
    let scale = if device_scale > 0.0 {
        device_scale
    } else {
        1.0
    };
    let css = (f64::from(width) / scale).min(f64::from(MAX_WIDTH));
    let factor = (css / f64::from(width.max(1))).min(1.0);
    let w = (f64::from(width) * factor).round().max(1.0);
    let h = (f64::from(height) * factor).round().max(1.0);
    // Both are at least 1 and at most the source size, so they fit in u32.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (w as u32, h as u32)
}

/// Decodes `jpeg`, shrinks it to CSS pixels at `device_scale`, and encodes it
/// again. `None` if it does not decode.
pub(crate) fn shrink(jpeg: &[u8], device_scale: f64) -> Option<Vec<u8>> {
    let decoded = ImageReader::new(Cursor::new(jpeg))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let (w, h) = target(decoded.width(), decoded.height(), device_scale);
    let small = if (w, h) == (decoded.width(), decoded.height()) {
        decoded.into_rgb8()
    } else {
        decoded.thumbnail_exact(w, h).into_rgb8()
    };
    let mut out = Vec::with_capacity(jpeg.len() / 3);
    JpegEncoder::new_with_quality(&mut out, QUALITY)
        .encode_image(&small)
        .ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retina_frame_halves_to_css_pixels() {
        assert_eq!(target(2560, 1640, 2.0), (1280, 820));
    }

    #[test]
    fn a_wide_frame_stops_at_the_cap() {
        assert_eq!(target(6400, 2000, 2.0), (1600, 500));
        assert_eq!(target(1280, 800, 0.0), (1280, 800));
    }

    #[test]
    fn a_frame_is_never_grown() {
        assert_eq!(target(800, 600, 0.5), (800, 600));
    }

    #[test]
    fn shrinks_a_real_jpeg() {
        let big = image::RgbImage::from_pixel(400, 200, image::Rgb([200, 120, 40]));
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode_image(&big)
            .unwrap();
        let small = shrink(&jpeg, 2.0).unwrap();
        let back = image::load_from_memory(&small).unwrap();
        assert_eq!((back.width(), back.height()), (200, 100));
        assert!(shrink(b"not a jpeg", 2.0).is_none());
    }
}
