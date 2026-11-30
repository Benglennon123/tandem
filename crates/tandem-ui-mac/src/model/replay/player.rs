//! The replay player's geometry and its clock: where the video, the header and the
//! transport go, one tick per step, and which step shows at a time in the video.
//!
//! Chrome points, from the top left.

use crate::model::layout::Rect;
use crate::model::pill::Span;
use crate::tokens::replay;

/// The player card and its parts. Parts are relative to the card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Player {
    /// The card, in the page's coordinates.
    pub card: Rect,
    /// The row with the title and "Close".
    pub header: Rect,
    /// Where the video plays.
    pub screen: Rect,
    /// The row with play, the ticks and the count.
    pub transport: Rect,
}

/// The player over the page `content`, below `top`, for a video of `video` pixels.
/// As big as fits inside [`replay::INSET`], never bigger than the video, with a
/// `header` row above the video and a `transport` row under it, `pad` round the
/// video. Centred across the page.
#[must_use]
pub fn player(
    content: Rect,
    top: f64,
    video: (u32, u32),
    header: f64,
    transport: f64,
    pad: f64,
) -> Player {
    let (vw, vh) = (f64::from(video.0.max(1)), f64::from(video.1.max(1)));
    let top = top.max(content.y + replay::INSET);
    let bars = header + transport + pad;
    let room_w = (content.width - replay::INSET * 2.0 - pad * 2.0).max(0.0);
    let room_h = (content.max_y() - replay::INSET - top - bars).max(0.0);
    let scale = (room_w / vw).min(room_h / vh).min(1.0);
    let (w, h) = ((vw * scale).round(), (vh * scale).round());
    let card_w = w + pad * 2.0;
    let card_h = h + bars;
    // Centred in the room under `top`.
    let y = top + ((content.max_y() - replay::INSET - top - card_h) / 2.0).max(0.0);
    let card = Rect::new(
        (content.x + (content.width - card_w) / 2.0).round(),
        y.round(),
        card_w,
        card_h,
    );
    Player {
        card,
        header: Rect::new(0.0, 0.0, card_w, header),
        screen: Rect::new(pad, header, w, h),
        transport: Rect::new(0.0, header + h, card_w, transport),
    }
}

/// One tick per step across `width` points, [`replay::TICK_GAP`] apart. Ticks
/// never get thinner than [`replay::TICK_MIN`]; past that the gap closes up,
/// and the ticks run together into one bar.
#[must_use]
pub fn ticks(width: f64, steps: usize) -> Vec<Span> {
    if steps == 0 || width <= 0.0 {
        return Vec::new();
    }
    // A few hundred steps at most, so the cast is exact.
    #[allow(clippy::cast_precision_loss)]
    let n = steps as f64;
    let mut gap = replay::TICK_GAP;
    if (width - gap * (n - 1.0)) / n < replay::TICK_MIN {
        gap = 0.0;
    }
    let tick = (width - gap * (n - 1.0)) / n;
    (0..steps)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let x = i as f64 * (tick + gap);
            Span { x, width: tick }
        })
        .collect()
}

/// The step showing `at` seconds into a video of `steps` steps.
#[must_use]
pub fn step_at(at: f64, steps: usize) -> usize {
    if steps == 0 {
        return 0;
    }
    // Hold times are fractions of a second, so the cast is exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let step = (at.max(0.0) / replay::HOLD).floor() as usize;
    step.min(steps - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_fits_under_the_pill_and_never_grows_the_video() {
        let page = Rect::new(100.0, 50.0, 1400.0, 900.0);
        let p = player(page, 120.0, (1280, 856), 40.0, 48.0, 8.0);
        assert!(p.card.y >= 120.0);
        assert!(p.card.max_y() <= page.max_y() - replay::INSET);
        assert!(p.card.width <= page.width - 2.0 * replay::INSET);
        assert_eq!(p.card.x + p.card.width / 2.0, 800.0);
        assert_eq!(p.screen.y, 40.0);
        assert_eq!(p.transport.y, p.screen.max_y());
        assert_eq!(p.card.height, 40.0 + p.screen.height + 48.0 + 8.0);
        // The picture keeps the video's shape.
        let shape = p.screen.width / p.screen.height;
        assert!((shape - 1280.0 / 856.0).abs() < 0.01);

        let big = player(
            Rect::new(0.0, 0.0, 4000.0, 3000.0),
            0.0,
            (640, 400),
            40.0,
            48.0,
            8.0,
        );
        assert_eq!((big.screen.width, big.screen.height), (640.0, 400.0));
        assert_eq!(big.card.width, 656.0);
    }

    #[test]
    fn a_tiny_page_leaves_no_room_rather_than_less_than_none() {
        let p = player(
            Rect::new(0.0, 0.0, 50.0, 50.0),
            0.0,
            (1280, 800),
            40.0,
            48.0,
            8.0,
        );
        assert_eq!((p.screen.width, p.screen.height), (0.0, 0.0));
    }

    #[test]
    fn ticks_share_the_width_and_run_together_when_crowded() {
        let t = ticks(100.0, 4);
        assert_eq!(t.len(), 4);
        assert_eq!(t[0].x, 0.0);
        let last = t[3];
        assert!((last.end() - 100.0).abs() < 1e-9);
        assert!((t[1].x - t[0].end() - replay::TICK_GAP).abs() < 1e-9);

        let crowded = ticks(100.0, 120);
        assert!((crowded[1].x - crowded[0].end()).abs() < 1e-9);
        assert!((crowded[119].end() - 100.0).abs() < 1e-9);

        assert!(ticks(100.0, 0).is_empty());
        assert!(ticks(0.0, 3).is_empty());
    }

    #[test]
    fn each_step_holds_then_the_next_shows() {
        assert_eq!(step_at(0.0, 5), 0);
        assert_eq!(step_at(replay::HOLD - 0.01, 5), 0);
        assert_eq!(step_at(replay::HOLD, 5), 1);
        assert_eq!(step_at(100.0, 5), 4);
        assert_eq!(step_at(-1.0, 5), 0);
        assert_eq!(step_at(3.0, 0), 0);
    }
}
