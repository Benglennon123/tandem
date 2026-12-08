//! [`Picture`]: a page's picture decoded ahead, on any thread, so showing it
//! costs the main thread no decode.
//!
//! A JPEG given to `NSImage` decodes when it is first drawn, on the main thread.
//! [`Picture::decode`] has ImageIO decode it on the calling thread instead, so
//! the image the veil shows is already pixels.

use objc2::AnyThread as _;
use objc2::rc::Retained;
use objc2_app_kit::NSImage;
use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFRetained, CFString};
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSData, NSSize};
use objc2_image_io::{
    CGImageSource, kCGImageSourceShouldCache, kCGImageSourceShouldCacheImmediately,
};

/// A decoded picture. It can move between threads.
#[derive(Debug, Clone)]
pub struct Picture {
    image: CFRetained<CGImage>,
}

impl Picture {
    /// Decodes `jpeg` into pixels, on the calling thread. `None` if it does not
    /// read.
    ///
    /// ImageIO decodes it at once, with the hardware JPEG decoder, straight
    /// into the image it hands back: about 1.6 ms at 1280 by 820 on an M4 Pro.
    /// A JPEG image drawn into a bitmap context decodes and then copies every
    /// pixel, about 4.2 ms. See
    /// `docs/research/instant-everything/picture-cost.md`.
    #[must_use]
    pub fn decode(jpeg: &[u8]) -> Option<Self> {
        let data = CFData::from_bytes(jpeg);
        // SAFETY: no options, which is allowed.
        let source = unsafe { CGImageSource::with_data(&data, None) }?;
        // SAFETY: the keys are ImageIO's own option names, the values booleans,
        // as `CGImageSourceCreateImageAtIndex` expects.
        let options = unsafe {
            CFDictionary::<CFString, CFBoolean>::from_slices(
                &[
                    kCGImageSourceShouldCacheImmediately,
                    kCGImageSourceShouldCache,
                ],
                &[CFBoolean::new(true), CFBoolean::new(true)],
            )
        };
        // SAFETY: index 0 is the JPEG's one image; the options are as above.
        let image = unsafe { source.image_at_index(0, Some(options.as_opaque())) }?;
        Some(Self { image })
    }

    /// Its size in pixels.
    #[must_use]
    pub fn pixels(&self) -> (usize, usize) {
        (
            CGImage::width(Some(&self.image)),
            CGImage::height(Some(&self.image)),
        )
    }

    /// An image of it drawn at one point per pixel, as page frames are taken.
    #[must_use]
    pub fn image(&self) -> Retained<NSImage> {
        let (w, h) = self.pixels();
        NSImage::initWithCGImage_size(
            NSImage::alloc(),
            &self.image,
            NSSize::new(w as f64, h as f64),
        )
    }

    /// An image of `jpeg` that decodes when first drawn, for a picture not
    /// decoded ahead. `None` if it does not read.
    #[must_use]
    pub fn lazy_image(jpeg: &[u8]) -> Option<Retained<NSImage>> {
        NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(jpeg))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junk_does_not_decode() {
        assert!(Picture::decode(b"not a jpeg").is_none());
    }

    #[test]
    fn a_jpeg_decodes_to_its_size() {
        let jpeg = include_bytes!("../../tests/fixtures/picture-40x24.jpg");
        assert_eq!(Picture::decode(jpeg).map(|p| p.pixels()), Some((40, 24)));
    }
}
