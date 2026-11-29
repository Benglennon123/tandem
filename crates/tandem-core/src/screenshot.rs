//! Screenshots of an agent's tab: what to capture and the image that comes back.
//!
//! Images are kept small, since each one lands in the agent's context: JPEG, at most
//! [`MAX_WIDTH`] CSS pixels wide, and a full page cut at [`MAX_FULL_HEIGHT`].

use serde::{Deserialize, Serialize};

use crate::snapshot::NodeRef;

/// The widest image, in CSS pixels. A wider viewport is scaled down to fit. Claude
/// scales anything wider down anyway, so this keeps most windows at one to one.
pub const MAX_WIDTH: f64 = 1568.0;
/// The tallest full page image, in CSS pixels. A longer page is cut there.
pub const MAX_FULL_HEIGHT: f64 = 3200.0;
/// JPEG quality, out of 100.
pub const JPEG_QUALITY: u8 = 60;

/// What to capture.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ScreenshotOptions {
    /// One element by its snapshot ref. The viewport when absent.
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub node_ref: Option<NodeRef>,
    /// The whole page, not just what is in view. Ignored with a ref.
    #[serde(default)]
    pub full_page: bool,
}

/// A captured image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Screenshot {
    /// The media type, such as `image/jpeg`.
    pub mime: String,
    /// The encoded image.
    pub bytes: Vec<u8>,
    /// Width in image pixels.
    pub width: u32,
    /// Height in image pixels.
    pub height: u32,
    /// Where the image sits, so a point in it can be clicked.
    pub map: PointMap,
    /// Set when the image was cut short, such as a page longer than the cap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<String>,
}

/// Turns a point in an image into the viewport CSS pixels `click` takes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PointMap {
    /// The viewport x of the image's left edge, in CSS pixels.
    pub left: f64,
    /// The viewport y of the image's top edge, in CSS pixels.
    pub top: f64,
    /// CSS pixels per image pixel. 1 unless the image was scaled down.
    pub css_per_px: f64,
}

impl PointMap {
    /// The viewport point under image pixel `(x, y)`.
    #[must_use]
    pub fn to_viewport(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.left + x * self.css_per_px,
            self.top + y * self.css_per_px,
        )
    }

    /// One line telling an agent how to click what it sees.
    #[must_use]
    pub fn hint(&self) -> String {
        let same = (self.css_per_px - 1.0).abs() < 1e-6;
        match (self.left == 0.0 && self.top == 0.0, same) {
            (true, true) => "image pixels are viewport CSS pixels: click x, y as seen".to_owned(),
            (true, false) => format!(
                "click x = image x * {k}, y = image y * {k}",
                k = round(self.css_per_px)
            ),
            (false, true) => format!(
                "click x = {} + image x, y = {} + image y",
                round(self.left),
                round(self.top)
            ),
            (false, false) => format!(
                "click x = {} + image x * {k}, y = {} + image y * {k}",
                round(self.left),
                round(self.top),
                k = round(self.css_per_px)
            ),
        }
    }
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_map_to_the_viewport() {
        let map = PointMap {
            left: 10.0,
            top: 20.0,
            css_per_px: 2.0,
        };
        assert_eq!(map.to_viewport(5.0, 5.0), (20.0, 30.0));
        assert_eq!(
            map.hint(),
            "click x = 10 + image x * 2, y = 20 + image y * 2"
        );
        let element = PointMap {
            css_per_px: 1.0,
            ..map
        };
        assert_eq!(element.hint(), "click x = 10 + image x, y = 20 + image y");
    }

    #[test]
    fn a_plain_viewport_needs_no_maths() {
        let map = PointMap {
            left: 0.0,
            top: 0.0,
            css_per_px: 1.0,
        };
        assert_eq!(
            map.hint(),
            "image pixels are viewport CSS pixels: click x, y as seen"
        );
    }

    #[test]
    fn options_use_ref_on_the_wire() {
        let options: ScreenshotOptions = serde_json::from_str(r#"{"ref":"e12"}"#).unwrap();
        assert_eq!(options.node_ref, Some(NodeRef::from("e12")));
        assert!(!options.full_page);
    }
}
