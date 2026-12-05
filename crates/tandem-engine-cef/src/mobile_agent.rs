//! The phone user agent a web panel can ask for, so a site sends the layout that
//! fits a narrow panel.
//!
//! The page tells sites it is Chrome on Android, as this Chromium really would on a
//! phone: the reduced user agent string and matching client hints. Turning it off
//! clears the override, so the page is the desktop browser again. Pure, so the
//! messages are tested without CEF.

use serde_json::{Value, json};

/// The Chromium major version CEF ships, as the user agent names it.
pub(crate) const CHROME_MAJOR: &str = "158";

/// The DevTools method that sets or clears the user agent.
pub(crate) const METHOD: &str = "Emulation.setUserAgentOverride";

/// Chrome's reduced user agent on Android, which every Android phone now sends.
#[must_use]
pub(crate) fn user_agent() -> String {
    format!(
        "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) \
         Chrome/{CHROME_MAJOR}.0.0.0 Mobile Safari/537.36"
    )
}

/// Parameters for [`METHOD`]: the phone user agent when `mobile`, or none, which
/// gives the page its own back.
#[must_use]
pub(crate) fn params(mobile: bool) -> Value {
    if !mobile {
        return json!({ "userAgent": "" });
    }
    json!({
        "userAgent": user_agent(),
        "platform": "Linux armv81",
        "userAgentMetadata": {
            "brands": [
                { "brand": "Chromium", "version": CHROME_MAJOR },
                { "brand": "Not-A.Brand", "version": "24" },
            ],
            "platform": "Android",
            "platformVersion": "10.0.0",
            "architecture": "",
            "model": "K",
            "mobile": true,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phone_agent_names_android_and_mobile() {
        let p = params(true);
        let ua = p["userAgent"].as_str().unwrap_or_default();
        assert!(ua.contains("Android"), "{ua}");
        assert!(ua.contains("Mobile Safari"), "{ua}");
        assert!(ua.contains(&format!("Chrome/{CHROME_MAJOR}.0.0.0")), "{ua}");
        assert_eq!(p["userAgentMetadata"]["mobile"], json!(true));
        assert_eq!(p["userAgentMetadata"]["platform"], json!("Android"));
    }

    #[test]
    fn off_clears_the_override() {
        assert_eq!(params(false), json!({ "userAgent": "" }));
    }

    /// The version in the user agent follows the CEF build, so a CEF bump that
    /// forgets it fails here.
    #[test]
    fn the_version_matches_the_cef_dependency() {
        let manifest = include_str!("../../../Cargo.toml");
        let pinned = format!("cef = {{ version = \"={CHROME_MAJOR}.");
        assert!(
            manifest.contains(&pinned),
            "update CHROME_MAJOR to the cef version"
        );
    }
}
