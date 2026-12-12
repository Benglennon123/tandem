//! What docked DevTools change on a page, and how to take it all off when they
//! close, so the page is as it was before: its size, touch, user agent, network
//! and CPU throttling, zoom, emulated media, overrides, highlights and paused scripts.
//!
//! DevTools share the page's one DevTools channel with agents and the password
//! manager, so closing them does not end their session as it would in Chrome. The
//! bridge notes each call the frontend makes, in the frame session it made it in,
//! and sends the undoing calls when the frontend goes. While an agent's session
//! listens, what the agent needs stays on. Pure, so it is tested without CEF.

use serde_json::{Value, json};

/// Domains an agent's session needs on, which stay on while one listens.
const AGENT_DOMAINS: [&str; 4] = ["DOM", "Accessibility", "Page", "Network"];

/// A call that undoes a change: its method, its parameters, and the frame session
/// to send it in, or `None` for the page.
pub(crate) type Undo = (String, Value, Option<String>);

/// The call that undoes `method`, a call that leaves a setting on the page.
fn undo_of(method: &str) -> Option<(&'static str, Value)> {
    Some(match method {
        "Emulation.setDeviceMetricsOverride" => ("Emulation.clearDeviceMetricsOverride", json!({})),
        "Emulation.setTouchEmulationEnabled" => (
            "Emulation.setTouchEmulationEnabled",
            json!({ "enabled": false }),
        ),
        "Emulation.setEmitTouchEventsForMouse" => (
            "Emulation.setEmitTouchEventsForMouse",
            json!({ "enabled": false }),
        ),
        "Emulation.setUserAgentOverride" => {
            ("Emulation.setUserAgentOverride", json!({ "userAgent": "" }))
        }
        "Network.setUserAgentOverride" => {
            ("Network.setUserAgentOverride", json!({ "userAgent": "" }))
        }
        "Emulation.setEmulatedMedia" => (
            "Emulation.setEmulatedMedia",
            json!({ "media": "", "features": [] }),
        ),
        "Emulation.setCPUThrottlingRate" => {
            ("Emulation.setCPUThrottlingRate", json!({ "rate": 1 }))
        }
        "Emulation.setDataSaverOverride" => ("Emulation.setDataSaverOverride", json!({})),
        "Emulation.setGeolocationOverride" => ("Emulation.clearGeolocationOverride", json!({})),
        "Emulation.setTimezoneOverride" => {
            ("Emulation.setTimezoneOverride", json!({ "timezoneId": "" }))
        }
        "Emulation.setLocaleOverride" => ("Emulation.setLocaleOverride", json!({})),
        "Emulation.setIdleOverride" => ("Emulation.clearIdleOverride", json!({})),
        "Emulation.setEmulatedVisionDeficiency" => (
            "Emulation.setEmulatedVisionDeficiency",
            json!({ "type": "none" }),
        ),
        "Emulation.setAutoDarkModeOverride" => ("Emulation.setAutoDarkModeOverride", json!({})),
        "Emulation.setScrollbarsHidden" => {
            ("Emulation.setScrollbarsHidden", json!({ "hidden": false }))
        }
        "Emulation.setDocumentCookieDisabled" => (
            "Emulation.setDocumentCookieDisabled",
            json!({ "disabled": false }),
        ),
        "Emulation.setFocusEmulationEnabled" => (
            "Emulation.setFocusEmulationEnabled",
            json!({ "enabled": false }),
        ),
        "Emulation.setDefaultBackgroundColorOverride" => {
            ("Emulation.setDefaultBackgroundColorOverride", json!({}))
        }
        "Emulation.setAutomationOverride" => (
            "Emulation.setAutomationOverride",
            json!({ "enabled": false }),
        ),
        "Network.emulateNetworkConditions" => (
            "Network.emulateNetworkConditions",
            json!({ "offline": false, "latency": 0, "downloadThroughput": -1, "uploadThroughput": -1 }),
        ),
        "Network.setCacheDisabled" => (
            "Network.setCacheDisabled",
            json!({ "cacheDisabled": false }),
        ),
        "Network.setBlockedURLs" => ("Network.setBlockedURLs", json!({ "urls": [] })),
        "Network.setExtraHTTPHeaders" => ("Network.setExtraHTTPHeaders", json!({ "headers": {} })),
        "Network.setBypassServiceWorker" => {
            ("Network.setBypassServiceWorker", json!({ "bypass": false }))
        }
        "Page.setBypassCSP" => ("Page.setBypassCSP", json!({ "enabled": false })),
        "Animation.setPlaybackRate" => ("Animation.setPlaybackRate", json!({ "playbackRate": 1 })),
        "Overlay.setShowPaintRects" => ("Overlay.setShowPaintRects", json!({ "result": false })),
        "Overlay.setShowLayoutShiftRegions" => (
            "Overlay.setShowLayoutShiftRegions",
            json!({ "result": false }),
        ),
        "Overlay.setShowFPSCounter" => ("Overlay.setShowFPSCounter", json!({ "show": false })),
        "Overlay.setShowScrollBottleneckRects" => (
            "Overlay.setShowScrollBottleneckRects",
            json!({ "show": false }),
        ),
        "Overlay.setShowAdHighlights" => ("Overlay.setShowAdHighlights", json!({ "show": false })),
        "Overlay.setShowWebVitals" => ("Overlay.setShowWebVitals", json!({ "show": false })),
        "Overlay.setPausedInDebuggerMessage" => ("Overlay.setPausedInDebuggerMessage", json!({})),
        _ => return None,
    })
}

/// What one DevTools changed on its page.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Changes {
    /// Calls that leave something on, with their frame session, oldest first.
    noted: Vec<(String, Option<String>)>,
}

impl Changes {
    /// Notes a call the frontend made, if it leaves something on the page.
    pub(crate) fn note(&mut self, method: &str, session: Option<&str>) {
        let leaves = undo_of(method).is_some()
            || method.ends_with(".enable")
            || method == "Target.setAutoAttach";
        let entry = (method.to_owned(), session.map(str::to_owned));
        if leaves && !self.noted.contains(&entry) {
            self.noted.push(entry);
        }
    }

    /// The calls that undo every change, newest first: settings, then domains, then
    /// auto-attach. `agent` keeps what a listening agent's session needs, and gives
    /// auto-attach back as `agent_attach`.
    pub(crate) fn undo(&self, agent: bool, agent_attach: &Value) -> Vec<Undo> {
        let mut settings = Vec::new();
        let mut domains = Vec::new();
        let mut attach = Vec::new();
        for (method, session) in self.noted.iter().rev() {
            let page = session.is_none();
            if let Some(domain) = method.strip_suffix(".enable") {
                if !(agent && page && AGENT_DOMAINS.contains(&domain)) {
                    domains.push((format!("{domain}.disable"), json!({}), session.clone()));
                }
            } else if method == "Target.setAutoAttach" {
                let params = if agent && page {
                    agent_attach.clone()
                } else {
                    json!({ "autoAttach": false, "waitForDebuggerOnStart": false, "flatten": true })
                };
                attach.push((method.clone(), params, session.clone()));
            } else if let Some((undo, params)) = undo_of(method) {
                let agents_own = method == "Emulation.setFocusEmulationEnabled";
                if !(agent && page && agents_own) {
                    settings.push((undo.to_owned(), params, session.clone()));
                }
                // A zoom pinched in at the device's size is no zoom the page had.
                if method == "Emulation.setDeviceMetricsOverride" {
                    let reset = "Emulation.resetPageScaleFactor".to_owned();
                    settings.push((reset, json!({}), session.clone()));
                }
            }
        }
        settings.into_iter().chain(domains).chain(attach).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn methods(undo: &[Undo]) -> Vec<(&str, Option<&str>)> {
        undo.iter()
            .map(|(m, _, s)| (m.as_str(), s.as_deref()))
            .collect()
    }

    #[test]
    fn device_mode_comes_off() {
        let mut c = Changes::default();
        for m in [
            "Emulation.setDeviceMetricsOverride",
            "Emulation.setTouchEmulationEnabled",
            "Emulation.setEmitTouchEventsForMouse",
            "Network.setUserAgentOverride",
            "Network.emulateNetworkConditions",
            "Emulation.setCPUThrottlingRate",
        ] {
            c.note(m, None);
        }
        let undo = c.undo(false, &json!({}));
        let got = methods(&undo);
        assert!(got.contains(&("Emulation.clearDeviceMetricsOverride", None)));
        assert!(got.contains(&("Emulation.resetPageScaleFactor", None)));
        assert!(got.contains(&("Emulation.setTouchEmulationEnabled", None)));
        assert!(got.contains(&("Network.setUserAgentOverride", None)));
        assert!(got.contains(&("Emulation.setCPUThrottlingRate", None)));
        let touch = undo
            .iter()
            .find(|(m, _, _)| m == "Emulation.setEmitTouchEventsForMouse")
            .expect("touch");
        assert_eq!(touch.1["enabled"], false);
    }

    #[test]
    fn calls_that_change_nothing_are_not_noted() {
        let mut c = Changes::default();
        c.note("DOM.getDocument", None);
        c.note("Runtime.evaluate", None);
        assert!(c.undo(false, &json!({})).is_empty());
    }

    #[test]
    fn each_frame_is_undone_in_its_own_session() {
        let mut c = Changes::default();
        c.note("Emulation.setDeviceMetricsOverride", None);
        c.note("Emulation.setDeviceMetricsOverride", Some("frame"));
        c.note("Emulation.setDeviceMetricsOverride", Some("frame"));
        let undo = c.undo(false, &json!({}));
        let got = methods(&undo);
        assert_eq!(
            got,
            [
                ("Emulation.clearDeviceMetricsOverride", Some("frame")),
                ("Emulation.resetPageScaleFactor", Some("frame")),
                ("Emulation.clearDeviceMetricsOverride", None),
                ("Emulation.resetPageScaleFactor", None),
            ]
        );
    }

    #[test]
    fn settings_go_before_domains_and_auto_attach_last() {
        let mut c = Changes::default();
        c.note("Target.setAutoAttach", None);
        c.note("Runtime.enable", None);
        c.note("Emulation.setDeviceMetricsOverride", None);
        let undo = c.undo(false, &json!({}));
        let got = methods(&undo);
        assert_eq!(
            got,
            [
                ("Emulation.clearDeviceMetricsOverride", None),
                ("Emulation.resetPageScaleFactor", None),
                ("Runtime.disable", None),
                ("Target.setAutoAttach", None),
            ]
        );
        let attach = &c.undo(false, &json!({}))[3].1;
        assert_eq!(attach["autoAttach"], false);
        assert_eq!(attach["waitForDebuggerOnStart"], false);
    }

    #[test]
    fn an_agent_keeps_what_it_needs() {
        let mut c = Changes::default();
        for m in [
            "DOM.enable",
            "Runtime.enable",
            "Emulation.setFocusEmulationEnabled",
            "Target.setAutoAttach",
        ] {
            c.note(m, None);
        }
        c.note("DOM.enable", Some("frame"));
        let agent_attach = json!({ "autoAttach": true });
        let undo = c.undo(true, &agent_attach);
        let got = methods(&undo);
        assert!(!got.contains(&("DOM.disable", None)));
        assert!(got.contains(&("DOM.disable", Some("frame"))));
        assert!(got.contains(&("Runtime.disable", None)));
        assert!(!got.contains(&("Emulation.setFocusEmulationEnabled", None)));
        let attach = undo
            .iter()
            .find(|(m, _, _)| m == "Target.setAutoAttach")
            .expect("attach");
        assert_eq!(attach.1, agent_attach);
    }
}
