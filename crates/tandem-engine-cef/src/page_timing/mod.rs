//! Page responsiveness: how quickly each page answers the human, by site.
//!
//! The human's tabs get `timing.js` in every main frame before the page's scripts
//! run. It watches Chromium's Event Timing, for interaction to next paint, and long
//! animation frames. When the page hides or goes away, the renderer sends what it
//! saw with the page's registrable domain, never its URL, and the browser process
//! hands it to `tandem_responsiveness`. Agents' tabs are not measured.

#[cfg(feature = "cef")]
pub(crate) mod renderer;

#[cfg(feature = "cef")]
use cef::*;
use tandem_responsiveness::PageView;

/// Extra info key that flags a browser for the script.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const EXTRA_KEY: &str = "tandem.timing";

/// The renderer's report: the site, then the view as JSON.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const REPORT_MESSAGE: &str = "tandem.timing";

/// The script, shared with the benchmark, which runs it in other browsers too.
pub const SCRIPT: &str = include_str!("timing.js");

/// Flags a new human tab for the script.
#[cfg(feature = "cef")]
pub(crate) fn add_extra_info(extra: &mut Option<DictionaryValue>) {
    if extra.is_none() {
        *extra = dictionary_value_create();
    }
    if let Some(extra) = extra.as_ref() {
        extra.set_bool(Some(&CefString::from(EXTRA_KEY)), 1);
    }
}

/// Records a report from a renderer. Returns true if the message was one.
#[cfg(feature = "cef")]
pub(crate) fn on_process_message(message: Option<&ProcessMessage>) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != REPORT_MESSAGE {
        return false;
    }
    let Some(args) = message.argument_list() else {
        return true;
    };
    let site = CefString::from(&args.string(0)).to_string();
    let json = CefString::from(&args.string(1)).to_string();
    record(&site, &json);
    true
}

/// Records one view on `site` from the script's JSON. Ignores a report that does
/// not parse, or has no site.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
fn record(site: &str, json: &str) -> Option<()> {
    if site.is_empty() {
        return None;
    }
    let view: PageView = serde_json::from_str(json).ok()?;
    tandem_responsiveness::recorder::record_page(site, &view);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scripts_report_reads_as_a_page_view() {
        let json = r#"{"count":4,"interactions":[24,180],"long_frames":1,"long_frame_max_ms":90,"blocking_ms":40}"#;
        let view: Result<PageView, _> = serde_json::from_str(json);
        assert!(view.is_ok_and(|v| v.count == 4 && v.interactions == [24, 180]));
        assert_eq!(record("", json), None);
        assert_eq!(record("example.com", "nope"), None);
    }

    #[test]
    fn the_script_reads_and_deletes_its_one_native_function() {
        assert!(SCRIPT.contains("globalThis.__tandemPageTiming"));
        assert!(SCRIPT.contains("delete globalThis.__tandemPageTiming"));
    }
}
