//! Blank tiles while fast scrolling, read from Chromium's `benchmark` trace.
//!
//! Chromium's compositor tracks each run of frames of one kind, such as a wheel
//! scroll, and reports it as a `FrameSequenceTrackerV3` trace event. The report
//! sits on the event that begins the sequence, as
//! `args.name` (the kind) and `args.args.data` (the counts). A frame is
//! checkerboarded when part of the screen it showed had no rastered tile yet,
//! which the person sees as a blank patch. Only `WheelScroll` counts here: the
//! benchmark scrolls as a mouse wheel, and other kinds, such as an animation
//! running on the page at the same time, cover the same frames again.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The trace event that carries a frame sequence's report.
pub(crate) const EVENT: &str = "FrameSequenceTrackerV3";

/// The sequence kind a mouse wheel scroll makes.
pub(crate) const KIND: &str = "WheelScroll";

/// Frames of wheel scrolling, and how many of them showed blank tiles.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Tiles {
    /// Frames the display expected while scrolling.
    pub(crate) expected: u64,
    /// Frames that showed part of the page without its tiles.
    pub(crate) checkerboarded: u64,
    /// Of those, frames whose missing tiles had been recorded but not rastered,
    /// such as images still decoding.
    pub(crate) need_raster: u64,
    /// Of those, frames whose missing tiles had not even been recorded by the
    /// main thread.
    pub(crate) need_record: u64,
    /// Frames the display expected but no new frame came for.
    pub(crate) dropped: u64,
    /// Sequences reported.
    pub(crate) sequences: u64,
}

impl Tiles {
    /// Adds `other`'s frames to these.
    pub(crate) fn add(&mut self, other: Tiles) {
        self.expected += other.expected;
        self.checkerboarded += other.checkerboarded;
        self.need_raster += other.need_raster;
        self.need_record += other.need_record;
        self.dropped += other.dropped;
        self.sequences += other.sequences;
    }

    /// Checkerboarded frames as a share of expected ones, in percent.
    pub(crate) fn pct(&self) -> Option<f64> {
        #[allow(clippy::cast_precision_loss)]
        (self.expected > 0).then(|| self.checkerboarded as f64 * 100.0 / self.expected as f64)
    }
}

/// Tallies the wheel scroll sequences among trace `events`, as
/// `Tracing.dataCollected` gives them.
pub(crate) fn tally(events: &[Value]) -> Tiles {
    let mut tiles = Tiles::default();
    for event in events {
        if let Some(one) = sequence(event) {
            tiles.add(one);
        }
    }
    tiles
}

/// One event's wheel scroll report, if it carries one.
fn sequence(event: &Value) -> Option<Tiles> {
    if event["name"] != EVENT || event["args"]["name"] != KIND {
        return None;
    }
    let data = &event["args"]["args"]["data"];
    let count = |key: &str| data[key].as_u64();
    Some(Tiles {
        expected: count("expected")?,
        checkerboarded: count("checkerboarded")?,
        need_raster: count("checkerboarded_need_raster").unwrap_or(0),
        need_record: count("checkerboarded_need_record").unwrap_or(0),
        dropped: count("dropped_v4").unwrap_or(0),
        sequences: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(kind: &str, expected: u64, checkerboarded: u64) -> Value {
        json!({
            "name": EVENT,
            "ph": "b",
            "cat": "cc,benchmark",
            "args": {
                "name": kind,
                "args": { "data": {
                    "expected": expected,
                    "checkerboarded": checkerboarded,
                    "checkerboarded_need_raster": checkerboarded,
                    "checkerboarded_need_record": 0,
                    "dropped_v4": 3,
                } }
            }
        })
    }

    #[test]
    fn only_wheel_scroll_reports_count() {
        let events = vec![
            report("WheelScroll", 600, 2),
            report("CompositorAnimation", 600, 1),
            report("NativePropertyAnimation", 600, 1),
            // The end of a sequence carries nothing.
            json!({ "name": EVENT, "ph": "e", "args": {} }),
            json!({ "name": "Graphics.Pipeline", "ph": "X", "args": {} }),
            report("WheelScroll", 221, 7),
        ];
        let tiles = tally(&events);
        assert_eq!(tiles.expected, 821);
        assert_eq!(tiles.checkerboarded, 9);
        assert_eq!(tiles.need_raster, 9);
        assert_eq!(tiles.need_record, 0);
        assert_eq!(tiles.dropped, 6);
        assert_eq!(tiles.sequences, 2);
    }

    #[test]
    fn a_report_without_counts_is_skipped() {
        let mut broken = report("WheelScroll", 600, 2);
        broken["args"]["args"]["data"]
            .as_object_mut()
            .map(|d| d.remove("expected"));
        assert_eq!(tally(&[broken]), Tiles::default());
    }

    #[test]
    fn the_share_needs_expected_frames() {
        assert_eq!(Tiles::default().pct(), None);
        let tiles = Tiles {
            expected: 400,
            checkerboarded: 6,
            ..Tiles::default()
        };
        assert!(tiles.pct().is_some_and(|p| (p - 1.5).abs() < 1e-9));
    }
}
