//! A spike behind `TANDEM_CHROME_STYLE=1`: CEF's Chrome runtime style. See ADR 0040.
//!
//! The default is Alloy, for every tab. With the flag set, tabs ask CEF for Chrome
//! style. CEF on macOS ignores that for a browser with a native parent view, which
//! every tandem tab has, and makes it Alloy anyway (CEF issue 3294). The embed logs
//! which style each browser got.
//!
//! So the flag can also open one Chrome style browser the only way that ran: in a
//! default window CEF owns, with Chrome's own toolbar. [`open_probe`] does that for
//! the URL in `TANDEM_CHROME_STYLE_PROBE`. It is for comparing the two styles in one
//! process, not for use.

use cef::*;

use crate::browsers;

/// Set to `1` to ask for Chrome style.
const FLAG: &str = "TANDEM_CHROME_STYLE";
/// The URL the probe window loads. No probe without it.
const PROBE: &str = "TANDEM_CHROME_STYLE_PROBE";

/// True when the spike flag is set.
fn requested() -> bool {
    std::env::var(FLAG).is_ok_and(|v| v == "1")
}

/// The style tabs ask CEF for: Alloy unless the spike flag is set.
pub(crate) fn tab_style() -> RuntimeStyle {
    if requested() {
        RuntimeStyle::CHROME
    } else {
        RuntimeStyle::ALLOY
    }
}

/// The style a browser got, for logs.
pub(crate) fn style_of(browser: &Browser) -> &'static str {
    match browser.host().map(|h| h.runtime_style()) {
        Some(RuntimeStyle::CHROME) => "chrome",
        Some(RuntimeStyle::ALLOY) => "alloy",
        _ => "unknown",
    }
}

/// Opens the Chrome style probe window, when the flag and a probe URL are set.
/// Call on the UI thread once the message loop runs.
pub(crate) fn open_probe() {
    if !requested() {
        return;
    }
    let Ok(url) = std::env::var(PROBE) else {
        return;
    };
    // No parent view, so CEF makes a Chrome window of its own, toolbar and all.
    let info = WindowInfo {
        runtime_style: RuntimeStyle::CHROME,
        bounds: Rect {
            x: 80,
            y: 80,
            width: 1100,
            height: 760,
        },
        ..Default::default()
    };
    let started = browser_host_create_browser(
        Some(&info),
        Some(&mut ProbeClient::new()),
        Some(&CefString::from(url.as_str())),
        Some(&BrowserSettings::default()),
        None,
        None,
    );
    tracing::info!(url, started, "chrome style probe requested");
}

wrap_client! {
    struct ProbeClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(ProbeLifeSpan::new())
        }
    }
}

wrap_life_span_handler! {
    struct ProbeLifeSpan;

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            let id = browser.identifier();
            tracing::info!(browser = id, style = style_of(browser), "chrome style probe created");
            browsers::register_browser(browser.clone());
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                tracing::info!(browser = browser.identifier(), "chrome style probe closed");
                browsers::unregister_browser(browser.identifier(), crate::embed::is_quitting());
            }
        }
    }
}
