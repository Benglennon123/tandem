//! Where things go in the replay: the video's size, each frame fitted into it with
//! its mark, the caption band under it, and the card on the page.
//!
//! Video coordinates are pixels from the top left. The card is in chrome points.

use tandem_core::trail::{Frame, MarkShape};

use crate::model::layout::Rect;
use crate::tokens::replay;

/// The video's size and its two parts: the picture on top and the caption band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoLayout {
    /// Video width in pixels, even.
    pub width: u32,
    /// Video height in pixels, even.
    pub height: u32,
    /// Where frames go.
    pub picture: Rect,
    /// Where the caption goes, under the picture.
    pub band: Rect,
}

/// A frame placed in the video.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// Where the frame's image is drawn.
    pub image: Rect,
    /// Its mark, if any, in video pixels.
    pub mark: Option<(MarkShape, Rect)>,
}

/// Rounds up to an even number, at least 2. H.264 wants even sides.
fn even(v: f64) -> u32 {
    // Sizes are a few thousand pixels at most.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let v = v.ceil().max(2.0) as u32;
    v + v % 2
}

impl VideoLayout {
    /// A video wide enough for the widest frame, at most [`replay::MAX_WIDTH`], and
    /// tall enough for the tallest once scaled to that width. `None` with no frames.
    #[must_use]
    pub fn for_frames(frames: &[&Frame]) -> Option<Self> {
        let widest = frames.iter().map(|f| f.width.max(1)).max()?;
        let width = even(f64::from(widest.min(replay::MAX_WIDTH)));
        let w = f64::from(width);
        let tallest = frames
            .iter()
            .map(|f| f64::from(f.height.max(1)) * w / f64::from(f.width.max(1)))
            .fold(0.0, f64::max)
            .min(w * 2.0);
        let picture_h = f64::from(even(tallest));
        let height = even(picture_h + replay::BAND);
        Some(Self {
            width,
            height,
            picture: Rect::new(0.0, 0.0, w, picture_h),
            band: Rect::new(0.0, picture_h, w, f64::from(height) - picture_h),
        })
    }

    /// Fits `frame` into the picture, centred, keeping its shape, with its mark.
    #[must_use]
    pub fn place(&self, frame: &Frame) -> Placed {
        let (fw, fh) = (
            f64::from(frame.width.max(1)),
            f64::from(frame.height.max(1)),
        );
        let p = self.picture;
        let scale = (p.width / fw).min(p.height / fh);
        let (w, h) = (fw * scale, fh * scale);
        let image = Rect::new(p.x + (p.width - w) / 2.0, p.y + (p.height - h) / 2.0, w, h);
        let mark = frame.mark.map(|m| {
            let pad = if m.shape == MarkShape::Box {
                replay::MARK_PAD
            } else {
                0.0
            };
            let rect = Rect::new(
                image.x + m.x * scale - pad,
                image.y + m.y * scale - pad,
                m.width * scale + pad * 2.0,
                m.height * scale + pad * 2.0,
            );
            (m.shape, rect)
        });
        Placed { image, mark }
    }
}

/// The replay card over the page `content`, for a video of `video` pixels: as big
/// as fits inside [`replay::INSET`], never bigger than the video, under its header,
/// centred. Chrome points, from the top left.
#[must_use]
pub fn card_rect(content: Rect, video: (u32, u32)) -> Rect {
    let (vw, vh) = (f64::from(video.0.max(1)), f64::from(video.1.max(1)));
    let room_w = (content.width - replay::INSET * 2.0).max(0.0);
    let room_h = (content.height - replay::INSET * 2.0 - replay::HEADER).max(0.0);
    let scale = (room_w / vw).min(room_h / vh).min(1.0);
    let (w, h) = ((vw * scale).round(), (vh * scale).round() + replay::HEADER);
    Rect::new(
        (content.x + (content.width - w) / 2.0).round(),
        (content.y + (content.height - h) / 2.0).round(),
        w,
        h,
    )
}

#[cfg(test)]
mod tests {
    use tandem_core::trail::Mark;

    use super::*;

    fn frame(width: u32, height: u32, mark: Option<Mark>) -> Frame {
        Frame {
            jpeg: Vec::new(),
            width,
            height,
            mark,
        }
    }

    #[test]
    fn the_video_fits_the_widest_frame_and_the_band() {
        let a = frame(1280, 800, None);
        let b = frame(1001, 600, None);
        let video = VideoLayout::for_frames(&[&a, &b]).unwrap();
        assert_eq!(video.width, 1280);
        assert_eq!(video.picture.height, 800.0);
        assert_eq!(video.band.y, 800.0);
        assert_eq!(video.height % 2, 0);
        assert!(video.band.height >= replay::BAND);

        let odd = frame(1001, 601, None);
        let video = VideoLayout::for_frames(&[&odd]).unwrap();
        assert_eq!((video.width % 2, video.height % 2), (0, 0));
        assert!(VideoLayout::for_frames(&[]).is_none());
    }

    #[test]
    fn a_smaller_frame_is_centred_and_its_mark_moves_with_it() {
        let wide = frame(1280, 800, None);
        let small = frame(
            640,
            400,
            Some(Mark {
                shape: MarkShape::Box,
                x: 100.0,
                y: 50.0,
                width: 200.0,
                height: 20.0,
            }),
        );
        let video = VideoLayout::for_frames(&[&wide, &small]).unwrap();
        let placed = video.place(&small);
        // Twice the size, filling the picture.
        assert_eq!(placed.image, Rect::new(0.0, 0.0, 1280.0, 800.0));
        let (shape, mark) = placed.mark.unwrap();
        assert_eq!(shape, MarkShape::Box);
        let pad = replay::MARK_PAD;
        assert_eq!(
            mark,
            Rect::new(
                200.0 - pad,
                100.0 - pad,
                400.0 + 2.0 * pad,
                40.0 + 2.0 * pad
            )
        );

        let short = frame(1280, 400, None);
        let placed = video.place(&short);
        assert_eq!(placed.image, Rect::new(0.0, 200.0, 1280.0, 400.0));
    }

    #[test]
    fn the_card_fits_the_page_and_never_grows_the_video() {
        let page = Rect::new(100.0, 50.0, 1400.0, 900.0);
        let card = card_rect(page, (1280, 856));
        assert!(card.width <= 1400.0 - 2.0 * replay::INSET);
        assert!(card.height <= 900.0 - 2.0 * replay::INSET);
        assert_eq!(card.x + card.width / 2.0, 800.0);
        let big = card_rect(Rect::new(0.0, 0.0, 4000.0, 3000.0), (640, 400));
        assert_eq!((big.width, big.height), (640.0, 400.0 + replay::HEADER));
    }
}
