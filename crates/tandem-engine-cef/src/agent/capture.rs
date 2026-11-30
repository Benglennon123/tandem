//! Screenshots for agents, as plain data: which clip and scale to ask
//! `Page.captureScreenshot` for, and how a point in the image maps back to the page.
//!
//! Every image is JPEG at [`JPEG_QUALITY`], and image pixels are CSS pixels unless the
//! region is wider than [`MAX_WIDTH`]. So an agent can usually click what it sees at
//! the same `x, y`. A full page is cut at [`MAX_FULL_HEIGHT`].
use base64::Engine as _;
use serde_json::{Value, json};
use tandem_core::PointMap;
use tandem_core::screenshot::{JPEG_QUALITY, MAX_FULL_HEIGHT, MAX_WIDTH};

/// A rectangle in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Area {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// What `Page.getLayoutMetrics` reported, in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Layout {
    /// The visible part of the page, in page coordinates (`cssVisualViewport`).
    pub viewport: Area,
    /// The whole page's size (`cssContentSize`).
    pub content_width: f64,
    /// The whole page's height.
    pub content_height: f64,
    /// Device pixels per CSS pixel, such as 2 on a Retina display.
    pub device_scale: f64,
}

/// What to capture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Region {
    /// What is in view.
    Viewport,
    /// The whole page, cut at [`MAX_FULL_HEIGHT`].
    FullPage,
    /// One element's border box, in page coordinates.
    Element(Area),
}

/// The `Page.captureScreenshot` call to make.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Capture {
    /// The clip, in page CSS pixels.
    pub clip: Area,
    /// The clip's `scale`. Chromium multiplies it by the device scale, so this undoes
    /// the device scale and then shrinks anything wider than [`MAX_WIDTH`].
    pub scale: f64,
    /// `captureBeyondViewport`, for content outside the view.
    pub beyond_viewport: bool,
    /// JPEG quality.
    pub quality: u8,
    /// Width and height of the image Chromium will return.
    pub size: (u32, u32),
    /// How image pixels map to viewport CSS pixels.
    pub map: PointMap,
    /// Why the image is shorter than asked, if it is.
    pub cut: Option<String>,
}

/// Plans a capture, or says in one line why there is nothing to capture.
pub(crate) fn plan(region: Region, layout: Layout) -> Result<Capture, String> {
    plan_within(region, layout, MAX_WIDTH)
}

/// Plans a capture no wider than `max_width` image pixels.
pub(crate) fn plan_within(
    region: Region,
    layout: Layout,
    max_width: f64,
) -> Result<Capture, String> {
    let view = layout.viewport;
    let page = Area {
        x: 0.0,
        y: 0.0,
        width: layout.content_width.max(view.width),
        height: layout.content_height.max(view.height),
    };
    let (wanted, beyond) = match region {
        Region::Viewport => (view, false),
        Region::FullPage => (page, true),
        Region::Element(area) => {
            let on_page = intersect(area, page)
                .ok_or_else(|| "the element has no size on the page".to_owned())?;
            let in_view = intersect(on_page, view) == Some(on_page);
            (on_page, !in_view)
        }
    };
    let mut clip = wanted;
    let mut cut = None;
    if matches!(region, Region::FullPage) && clip.height > MAX_FULL_HEIGHT {
        cut = Some(format!(
            "cut at {} of {} CSS px. Scroll and take another to see more",
            MAX_FULL_HEIGHT as u32, clip.height as u32
        ));
        clip.height = MAX_FULL_HEIGHT;
    }
    let shrink = (max_width / clip.width).min(1.0);
    let device = if layout.device_scale > 0.0 {
        layout.device_scale
    } else {
        1.0
    };
    let size = (
        (clip.width * shrink).round().max(1.0) as u32,
        (clip.height * shrink).round().max(1.0) as u32,
    );
    // The full page's top left is the page's, not the viewport's.
    let map = PointMap {
        left: clip.x - view.x,
        top: clip.y - view.y,
        css_per_px: 1.0 / shrink,
    };
    Ok(Capture {
        clip,
        scale: shrink / device,
        beyond_viewport: beyond,
        quality: JPEG_QUALITY,
        size,
        map,
        cut,
    })
}

/// Reads a `Page.getLayoutMetrics` result.
pub(crate) fn layout(reply: &Value) -> Option<Layout> {
    let num = |at: &str, key: &str| reply.get(at)?.get(key)?.as_f64();
    let css_width = num("cssContentSize", "width")?;
    // `contentSize` is in device pixels, so the two widths give the device scale.
    let device_scale = num("contentSize", "width")
        .filter(|_| css_width > 0.0)
        .map_or(1.0, |device| device / css_width);
    Some(Layout {
        viewport: Area {
            x: num("cssVisualViewport", "pageX")?,
            y: num("cssVisualViewport", "pageY")?,
            width: num("cssVisualViewport", "clientWidth")?,
            height: num("cssVisualViewport", "clientHeight")?,
        },
        content_width: css_width,
        content_height: num("cssContentSize", "height")?,
        device_scale,
    })
}

/// The `Page.captureScreenshot` parameters for a plan.
pub(crate) fn params(capture: &Capture) -> Value {
    let clip = capture.clip;
    json!({
        "format": "jpeg",
        "quality": capture.quality,
        "clip": {
            "x": clip.x, "y": clip.y, "width": clip.width, "height": clip.height,
            "scale": capture.scale,
        },
        "captureBeyondViewport": capture.beyond_viewport,
        "fromSurface": true,
    })
}

/// The image bytes in a `Page.captureScreenshot` result.
pub(crate) fn image(reply: &Value) -> Result<Vec<u8>, String> {
    let data = reply
        .get("data")
        .and_then(Value::as_str)
        .ok_or_else(|| "the screenshot came back empty".to_owned())?;
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| format!("the screenshot did not decode: {e}"))
}

fn intersect(a: Area, b: Area) -> Option<Area> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right - x >= 1.0 && bottom - y >= 1.0).then_some(Area {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    fn layout(scroll_y: f64, width: f64, content_height: f64) -> Layout {
        Layout {
            viewport: area(0.0, scroll_y, width, 800.0),
            content_width: width,
            content_height,
            device_scale: 2.0,
        }
    }

    #[test]
    fn a_viewport_image_is_in_css_pixels() {
        let capture = plan(Region::Viewport, layout(300.0, 1200.0, 5000.0)).unwrap();
        assert_eq!(capture.clip, area(0.0, 300.0, 1200.0, 800.0));
        assert_eq!(capture.size, (1200, 800));
        assert!((capture.scale - 0.5).abs() < 1e-9);
        assert!(!capture.beyond_viewport);
        assert_eq!(capture.map.to_viewport(100.0, 50.0), (100.0, 50.0));
        assert_eq!(capture.quality, JPEG_QUALITY);
    }

    #[test]
    fn a_wide_viewport_is_scaled_to_the_cap() {
        let capture = plan(Region::Viewport, layout(0.0, 3136.0, 800.0)).unwrap();
        assert_eq!(capture.size, (1568, 400));
        assert!((capture.map.css_per_px - 2.0).abs() < 1e-9);
        assert_eq!(capture.map.to_viewport(640.0, 200.0), (1280.0, 400.0));
    }

    #[test]
    fn a_long_page_is_cut() {
        let capture = plan(Region::FullPage, layout(1000.0, 1000.0, 9000.0)).unwrap();
        assert_eq!(capture.clip, area(0.0, 0.0, 1000.0, MAX_FULL_HEIGHT));
        assert!(capture.beyond_viewport);
        assert!(capture.cut.unwrap().starts_with("cut at 3200 of 9000"));
        // The page's top is 1000 px above the viewport's.
        assert_eq!(capture.map.top, -1000.0);
        let short = plan(Region::FullPage, layout(0.0, 1000.0, 600.0)).unwrap();
        assert_eq!(short.clip.height, 800.0);
        assert!(short.cut.is_none());
    }

    #[test]
    fn an_element_maps_back_to_its_place_in_view() {
        let capture = plan(
            Region::Element(area(100.0, 400.0, 200.0, 50.0)),
            layout(300.0, 1200.0, 5000.0),
        )
        .unwrap();
        assert_eq!(capture.size, (200, 50));
        assert!(!capture.beyond_viewport);
        assert_eq!(capture.map.to_viewport(10.0, 10.0), (110.0, 110.0));
        let below = plan(
            Region::Element(area(0.0, 3000.0, 100.0, 100.0)),
            layout(0.0, 1200.0, 5000.0),
        )
        .unwrap();
        assert!(below.beyond_viewport);
    }

    #[test]
    fn layout_metrics_give_the_device_scale() {
        let reply = json!({
            "cssVisualViewport": { "pageX": 0, "pageY": 120, "clientWidth": 1280, "clientHeight": 720 },
            "cssContentSize": { "width": 1280, "height": 4000 },
            "contentSize": { "width": 2560, "height": 8000 },
        });
        let layout = super::layout(&reply).unwrap();
        assert_eq!(layout.viewport, area(0.0, 120.0, 1280.0, 720.0));
        assert_eq!(layout.content_height, 4000.0);
        assert_eq!(layout.device_scale, 2.0);
        assert!(super::layout(&json!({})).is_none());
    }

    #[test]
    fn params_ask_for_a_scaled_jpeg_clip() {
        let capture = plan(Region::Viewport, layout(0.0, 1200.0, 800.0)).unwrap();
        let params = params(&capture);
        assert_eq!(params["format"], "jpeg");
        assert_eq!(params["clip"]["scale"], 0.5);
        assert_eq!(params["clip"]["width"], 1200.0);
        assert_eq!(params["captureBeyondViewport"], false);
    }

    #[test]
    fn images_decode_from_base64() {
        assert_eq!(image(&json!({ "data": "/9g=" })).unwrap(), vec![0xff, 0xd8]);
        assert!(image(&json!({})).is_err());
        assert!(image(&json!({ "data": "%%" })).is_err());
    }

    #[test]
    fn an_element_off_the_page_is_refused() {
        let err = plan(
            Region::Element(area(-500.0, 10.0, 100.0, 100.0)),
            layout(0.0, 1200.0, 5000.0),
        )
        .unwrap_err();
        assert_eq!(err, "the element has no size on the page");
    }
}
