//! [`Picture`]: a page's picture decoded ahead, on any thread, so showing it
//! costs the main thread no decode.
//!
//! A JPEG given to `NSImage` decodes when it is first drawn, on the main thread.
//! [`Picture::decode`] draws it into a bitmap on the calling thread instead, so
//! the image the veil shows is already pixels.

use objc2::AnyThread as _;
use objc2::rc::Retained;
use objc2_app_kit::NSImage;
use objc2_core_foundation::{CFData, CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorRenderingIntent, CGColorSpace,
    CGContext, CGDataProvider, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo,
};
use objc2_foundation::{NSData, NSSize};

/// A decoded picture. It can move between threads.
#[derive(Debug, Clone)]
pub struct Picture {
    image: CFRetained<CGImage>,
}

impl Picture {
    /// Decodes `jpeg` into pixels, on the calling thread. `None` if it does not
    /// read.
    #[must_use]
    pub fn decode(jpeg: &[u8]) -> Option<Self> {
        let data = CFData::from_bytes(jpeg);
        let provider = CGDataProvider::with_cf_data(Some(&data))?;
        // SAFETY: a null decode array is allowed and means "no remapping".
        let source = unsafe {
            CGImage::with_jpeg_data_provider(
                Some(&provider),
                std::ptr::null(),
                false,
                CGColorRenderingIntent::RenderingIntentDefault,
            )
        }?;
        let (w, h) = (
            CGImage::width(Some(&source)),
            CGImage::height(Some(&source)),
        );
        let space = CGColorSpace::new_device_rgb()?;
        let info = CGImageAlphaInfo::NoneSkipFirst.0 | CGImageByteOrderInfo::Order32Little.0;
        // SAFETY: a null data pointer asks Core Graphics to own the pixels.
        let ctx =
            unsafe { CGBitmapContextCreate(std::ptr::null_mut(), w, h, 8, 0, Some(&space), info) }?;
        let rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64));
        CGContext::draw_image(Some(&ctx), rect, Some(&source));
        let image = CGBitmapContextCreateImage(Some(&ctx))?;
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

    /// The bytes its pixels hold in memory.
    #[must_use]
    pub fn bytes(&self) -> usize {
        let (w, h) = self.pixels();
        w * h * 4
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
}
