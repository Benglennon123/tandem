//! One picture of the replay: the frame fitted into the video, its mark in the
//! accent, and its caption in mono on `sheet` under it.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSView;
use objc2_core_foundation::{CFData, CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorRenderingIntent, CGColorSpace,
    CGContext, CGDataProvider, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo,
    CGInterpolationQuality,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tandem_core::trail::MarkShape;

use crate::mac::style::{label, srgb};
use crate::model::layout::Rect;
use crate::model::replay::{Placed, VideoLayout};
use crate::tokens::{Color, Face, Rgb, TypeStyle, Weight, replay, space};

/// The colors a video is drawn in, fixed when it is made.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Palette {
    /// Behind the frame and the caption.
    pub sheet: Rgb,
    /// The mark.
    pub accent: Rgb,
    /// The caption.
    pub ink: Rgb,
}

/// Bitmap layout Core Video and Core Graphics share: BGRA, alpha first, little end.
pub(super) fn bgra() -> u32 {
    CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0
}

/// A video rect, from the top left, as Core Graphics wants it, from the bottom left.
pub(super) fn cg(r: Rect, height: f64) -> CGRect {
    CGRect::new(
        CGPoint::new(r.x, height - r.y - r.height),
        CGSize::new(r.width, r.height),
    )
}

/// Draws `text` the width of the caption band, in mono `ink` on nothing, for the
/// picture to lay over `sheet`. Main thread only: it draws with AppKit. The ink is
/// fixed, not the label's own, which would follow the app's appearance rather than
/// the window's.
pub(crate) fn caption(
    mtm: MainThreadMarker,
    text: &str,
    band: Rect,
    palette: Palette,
) -> Option<Retained<CGImage>> {
    let size = NSSize::new(band.width, band.height);
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, size));
    let style = TypeStyle {
        size: replay::CAPTION_SIZE,
        line: replay::CAPTION_SIZE * 1.3,
        weight: Weight::Regular,
    };
    let line = label(mtm, text, style, Face::Mono, Color::Ink);
    line.setTextColor(Some(&srgb(palette.ink, 1.0)));
    view.addSubview(&line);
    let h = line.intrinsicContentSize().height.ceil();
    line.setFrame(NSRect::new(
        NSPoint::new(space::S24, ((band.height - h) / 2.0).round()),
        NSSize::new((band.width - space::S48).max(0.0), h),
    ));
    let bounds = view.bounds();
    let rep = view.bitmapImageRepForCachingDisplayInRect(bounds)?;
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    rep.CGImage()
}

/// Decodes a frame's JPEG.
fn jpeg(bytes: &[u8]) -> Option<CFRetained<CGImage>> {
    let data = CFData::from_bytes(bytes);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    // SAFETY: a null decode array is allowed and means "no remapping".
    unsafe {
        CGImage::with_jpeg_data_provider(
            Some(&provider),
            std::ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

/// Draws one picture: `sheet`, the frame at `placed`, its mark, and `caption` in
/// the band. `None` if Core Graphics could not make the bitmap.
pub(crate) fn picture(
    jpeg_bytes: &[u8],
    placed: Placed,
    caption: Option<&CGImage>,
    layout: &VideoLayout,
    palette: Palette,
    space: &CGColorSpace,
) -> Option<CFRetained<CGImage>> {
    let (w, h) = (layout.width as usize, layout.height as usize);
    let height = f64::from(layout.height);
    // SAFETY: a null data pointer asks Core Graphics to own the pixels.
    let ctx =
        unsafe { CGBitmapContextCreate(std::ptr::null_mut(), w, h, 8, 0, Some(space), bgra()) }?;
    let c = Some(&*ctx);
    let (r, g, b) = palette.sheet.unit();
    CGContext::set_rgb_fill_color(c, r, g, b, 1.0);
    CGContext::fill_rect(
        c,
        cg(Rect::new(0.0, 0.0, f64::from(layout.width), height), height),
    );
    if let Some(image) = jpeg(jpeg_bytes) {
        CGContext::set_interpolation_quality(c, CGInterpolationQuality::High);
        CGContext::draw_image(c, cg(placed.image, height), Some(&image));
    }
    if let Some((shape, at)) = placed.mark {
        let (r, g, b) = palette.accent.unit();
        CGContext::set_rgb_stroke_color(c, r, g, b, 1.0);
        CGContext::set_line_width(c, replay::MARK_STROKE);
        match shape {
            MarkShape::Ring => CGContext::stroke_ellipse_in_rect(c, cg(at, height)),
            MarkShape::Box => CGContext::stroke_rect(c, cg(at, height)),
        }
    }
    if let Some(caption) = caption {
        CGContext::draw_image(c, cg(layout.band, height), Some(caption));
    }
    CGBitmapContextCreateImage(c)
}
