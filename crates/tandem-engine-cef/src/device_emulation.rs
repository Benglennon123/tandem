//! The DevTools calls that show a page as another device would: its viewport,
//! pixel density, touch and user agent. The app's device view asks for these.
//!
//! Pure, so the messages are tested without CEF. See ADR 0077.

use serde_json::{Value, json};

use crate::mobile_agent;

/// What the page is told it runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmulatedAgent {
    /// The Mac's own browser.
    Desktop,
    /// Chrome on Android.
    Android,
    /// Safari on an iPhone or iPad.
    Ios,
}

/// A device to show the page as.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Emulation {
    /// The viewport's width, in CSS pixels.
    pub width: u32,
    /// The viewport's height, in CSS pixels.
    pub height: u32,
    /// Device pixels per CSS pixel, or `None` for the Mac's own.
    pub scale_factor: Option<f64>,
    /// A phone or tablet: a mobile viewport, touch and overlay scrollbars.
    pub mobile: bool,
    /// What the page is told it runs in.
    pub agent: EmulatedAgent,
    /// How much smaller the page is drawn than its size, 1 when it fits.
    pub scale: f64,
}

/// Safari's user agent on an iPhone.
const IOS_AGENT: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) \
     AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";

/// The calls that show the page as `emulation`, or as itself again for `None`.
pub(crate) fn calls(emulation: Option<&Emulation>) -> Vec<(&'static str, Value)> {
    let Some(e) = emulation else {
        return vec![
            ("Emulation.clearDeviceMetricsOverride", json!({})),
            (
                "Emulation.setTouchEmulationEnabled",
                json!({ "enabled": false }),
            ),
            (
                "Emulation.setEmitTouchEventsForMouse",
                json!({ "enabled": false }),
            ),
            (mobile_agent::METHOD, mobile_agent::params(false)),
        ];
    };
    let agent = match e.agent {
        EmulatedAgent::Desktop => mobile_agent::params(false),
        EmulatedAgent::Android => mobile_agent::params(true),
        EmulatedAgent::Ios => json!({ "userAgent": IOS_AGENT, "platform": "iPhone" }),
    };
    vec![
        (
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": e.width,
                "height": e.height,
                // Zero keeps the Mac's own density.
                "deviceScaleFactor": e.scale_factor.unwrap_or(0.0),
                "mobile": e.mobile,
                "scale": e.scale,
                "screenWidth": e.width,
                "screenHeight": e.height,
            }),
        ),
        (
            "Emulation.setTouchEmulationEnabled",
            json!({ "enabled": e.mobile, "maxTouchPoints": 5 }),
        ),
        (
            "Emulation.setEmitTouchEventsForMouse",
            json!({ "enabled": e.mobile, "configuration": "mobile" }),
        ),
        (mobile_agent::METHOD, agent),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone(agent: EmulatedAgent) -> Emulation {
        Emulation {
            width: 393,
            height: 852,
            scale_factor: Some(3.0),
            mobile: true,
            agent,
            scale: 0.5,
        }
    }

    #[test]
    fn a_phone_gets_its_size_touch_and_agent() {
        let calls = calls(Some(&phone(EmulatedAgent::Ios)));
        let metrics = &calls[0].1;
        assert_eq!(calls[0].0, "Emulation.setDeviceMetricsOverride");
        assert_eq!(metrics["width"], 393);
        assert_eq!(metrics["deviceScaleFactor"], 3.0);
        assert_eq!(metrics["mobile"], true);
        assert_eq!(metrics["scale"], 0.5);
        assert_eq!(calls[1].1["enabled"], true);
        assert_eq!(calls[2].1["enabled"], true);
        let ua = calls[3].1["userAgent"].as_str().unwrap_or_default();
        assert!(ua.contains("iPhone"), "{ua}");
    }

    #[test]
    fn android_uses_the_phone_agent() {
        let calls = calls(Some(&phone(EmulatedAgent::Android)));
        assert_eq!(calls[3].1, mobile_agent::params(true));
    }

    #[test]
    fn responsive_keeps_the_macs_density_and_agent() {
        let e = Emulation {
            scale_factor: None,
            mobile: false,
            agent: EmulatedAgent::Desktop,
            ..phone(EmulatedAgent::Desktop)
        };
        let calls = calls(Some(&e));
        assert_eq!(calls[0].1["deviceScaleFactor"], 0.0);
        assert_eq!(calls[1].1["enabled"], false);
        assert_eq!(calls[3].1, json!({ "userAgent": "" }));
    }

    #[test]
    fn none_puts_the_page_back() {
        let calls = calls(None);
        let methods: Vec<&str> = calls.iter().map(|(m, _)| *m).collect();
        assert!(methods.contains(&"Emulation.clearDeviceMetricsOverride"));
        assert!(
            calls
                .iter()
                .all(|(_, p)| p.get("enabled") != Some(&json!(true)))
        );
    }
}
