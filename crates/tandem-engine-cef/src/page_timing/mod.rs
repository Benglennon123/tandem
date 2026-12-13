//! Page responsiveness: how quickly each page answers the human, by site.
//!
//! The human's tabs get `timing.js` in every main frame before the page's scripts
//! run. It watches Chromium's Event Timing, for interaction to next paint, and long
//! animation frames. When the page hides or goes away, the renderer sends what it
//! saw with the page's registrable domain, never its URL, and the browser process
//! hands it to `tandem_responsiveness`. Once per document it also sends where the
//! load's time went, from Navigation Timing and paint timing, and whether it was
//! prerendered, prefetched or from the HTTP cache. The tab gets that load as
//! `PageEvent::LoadTimed`, so the shell can count how the page was served.
//! Agents' tabs are not measured.

#[cfg(feature = "cef")]
pub(crate) mod renderer;

#[cfg(feature = "cef")]
use cef::*;
use serde::Deserialize;
use tandem_responsiveness::{PageLoad, PageView};

/// Extra info key that flags a browser for the script.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const EXTRA_KEY: &str = "tandem.timing";

/// The renderer's report: the site, then the view as JSON.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const REPORT_MESSAGE: &str = "tandem.timing";

/// The script's note that the page first painted, sent in place of a view.
pub const PAINTED: &str = "\"painted\"";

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

/// What a renderer's report said, once recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) enum Note {
    /// The page first painted.
    Painted,
    /// The document's load, recorded by site, for the tab to count how it was
    /// served.
    Load(PageLoad),
    /// A page view, or a report that did not parse.
    View,
}

/// Records a report from a renderer. None if the message was not one.
#[cfg(feature = "cef")]
pub(crate) fn on_process_message(message: Option<&ProcessMessage>) -> Option<Note> {
    let message = message?;
    if CefString::from(&message.name()).to_string() != REPORT_MESSAGE {
        return None;
    }
    let Some(args) = message.argument_list() else {
        return Some(Note::View);
    };
    let json = CefString::from(&args.string(1)).to_string();
    if json == PAINTED {
        return Some(Note::Painted);
    }
    let site = CefString::from(&args.string(0)).to_string();
    Some(record(&site, &json).unwrap_or(Note::View))
}

/// One report from the script: a document's load, or a view.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Report {
    /// Where the document's load time went, sent once.
    Load {
        /// The load.
        load: PageLoad,
    },
    /// A visible stretch of the page.
    View(PageView),
}

/// Records one report on `site` from the script's JSON. Ignores a report that
/// does not parse, or has no site.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
fn record(site: &str, json: &str) -> Option<Note> {
    if site.is_empty() {
        return None;
    }
    match serde_json::from_str(json).ok()? {
        Report::Load { load } => {
            tandem_responsiveness::recorder::record_load(site, &load);
            Some(Note::Load(load))
        }
        Report::View(view) => {
            tandem_responsiveness::recorder::record_page(site, &view);
            Some(Note::View)
        }
    }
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
    fn a_load_report_reads_as_a_load_not_a_view() {
        let json = r#"{"load":{"kind":"navigate","cached":false,"prefetched":true,"phases":{"server":90,"render":200,"first_paint":340}}}"#;
        assert!(matches!(
            record("example.com", json),
            Some(Note::Load(load)) if load.prefetched
        ));
        let report: Result<Report, _> = serde_json::from_str(json);
        assert!(matches!(
            report,
            Ok(Report::Load { load }) if load.phases.len() == 3
        ));
        let view = r#"{"count":1,"interactions":[],"long_frames":0,"long_frame_max_ms":0,"blocking_ms":0}"#;
        assert!(matches!(serde_json::from_str(view), Ok(Report::View(_))));
    }

    #[test]
    fn the_script_names_every_phase_the_browser_reads() {
        for phase in tandem_responsiveness::Phase::ALL {
            assert!(
                SCRIPT.contains(&format!("{}:", phase.name())),
                "{}",
                phase.name()
            );
        }
    }

    #[test]
    fn the_paint_note_is_what_the_script_sends() {
        assert!(SCRIPT.contains(&format!("send('{PAINTED}')")));
        assert_eq!(record("example.com", PAINTED), None);
    }

    #[test]
    fn the_script_reads_and_deletes_its_one_native_function() {
        assert!(SCRIPT.contains("globalThis.__tandemPageTiming"));
        assert!(SCRIPT.contains("delete globalThis.__tandemPageTiming"));
    }
}
