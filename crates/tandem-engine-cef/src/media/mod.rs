//! Media in visible pages: whether a page is playing sound.
//!
//! CEF has no "this tab is audible" callback. Its `AudioHandler` captures the audio
//! stream instead of playing it, so it cannot be used to watch. Instead each frame
//! gets a small script that watches its `<audio>` and `<video>` elements and reports
//! changes through a console message carrying a per-process marker. The display
//! handler picks those up and hides them from the page's console.
//!
//! The renderer runs the script when a frame's script context is made, before the
//! page's own scripts (`renderer`). A sandboxed frame that may not run script makes no
//! context, so it is never asked to run the watcher and logs nothing. The script adds
//! no names to the page: what it replaces still reads as native code, and picture in
//! picture's hooks hang off a symbol named by the marker.
//!
//! Known gaps: Web Audio API sound is not seen, nor media inside closed shadow roots.
//! A page that replaces `console.debug` before load ends hides its audio from us.
//! A page can fake its own state, which only changes its own tab's indicator.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

#[cfg(feature = "cef")]
pub(crate) mod renderer;

use std::collections::HashMap;
use std::hash::{BuildHasher as _, Hasher as _};
use std::sync::LazyLock;

/// Prefix of the console messages the watcher script sends. Random per process, so
/// ordinary page logs never match by accident.
static MARKER: LazyLock<String> = LazyLock::new(|| {
    let state = std::collections::hash_map::RandomState::new();
    let mut a = state.build_hasher();
    a.write_u64(u64::from(std::process::id()));
    format!("tandem-media-{:016x}:", a.finish())
});

/// The marker for this process.
#[must_use]
pub(crate) fn marker() -> &'static str {
    &MARKER
}

/// Extra info key holding the marker, which flags a browser for the watcher.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
const EXTRA_KEY: &str = "tandem.media";

/// Flags a new browser for the watcher, with this process's marker.
#[cfg(feature = "cef")]
pub(crate) fn add_extra_info(extra: &mut Option<cef::DictionaryValue>) {
    use cef::{CefString, ImplDictionaryValue as _};
    if extra.is_none() {
        *extra = cef::dictionary_value_create();
    }
    if let Some(extra) = extra.as_ref() {
        extra.set_string(
            Some(&CefString::from(EXTRA_KEY)),
            Some(&CefString::from(marker())),
        );
    }
}

/// Defines `native`, which wraps a function the watcher replaces in a proxy of it, so it
/// still reads as native code.
pub(crate) const NATIVE: &str = "const native = (orig, impl) => new Proxy(orig, { apply: (_, self, args) => impl.apply(self, args) });";

/// The symbol name picture in picture's hooks hang off, in a page's `Symbol.for`.
#[must_use]
pub(crate) fn pip_key(marker: &str) -> String {
    format!("{marker}pip")
}

/// True for a frame ID that is safe to paste into the watcher script.
fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The watcher script for one frame. `None` for a frame ID we will not embed.
///
/// It records every media element that plays, including ones never added to the
/// DOM such as `new Audio()`, and reports `1` when any of them is audible and `0`
/// when none is. It runs once per script context. It also reports DRM events,
/// through [`crate::drm::WATCHER_PART`]. A function it replaces is wrapped by
/// `native`, a proxy of the original, so it still reads as native code.
#[must_use]
pub(crate) fn watcher_script(frame_id: &str, marker: &str) -> Option<String> {
    if !safe_id(frame_id) || !safe_id(marker.trim_end_matches(':')) {
        return None;
    }
    Some(format!(
        r"(() => {{
  const log = console.debug.bind(console);
  const key = '{marker}';
  const tag = '{marker}{frame_id}:';
  {NATIVE}
{drm}
  const kinds = ['play', 'playing', 'pause', 'ended', 'volumechange', 'emptied'];
  const seen = new Set();
  let last = null;
  const audible = (m) => !m.paused && !m.ended && !m.muted && m.volume > 0;
  const report = () => {{
    let on = false;
    for (const m of seen) {{ if (audible(m)) {{ on = true; break; }} }}
    if (on !== last) {{ last = on; log(tag + (on ? '1' : '0')); }}
  }};
  const watch = (m) => {{
    if (!(m instanceof HTMLMediaElement) || seen.has(m)) return;
    seen.add(m);
    drmWatch(m);
    for (const k of kinds) m.addEventListener(k, report);
  }};
  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = native(play, function (...args) {{
    watch(this);
    const done = play.apply(this, args);
    report();
    return done;
  }});
  for (const k of kinds) document.addEventListener(k, (e) => {{ watch(e.target); report(); }}, true);
  document.querySelectorAll('audio, video').forEach(watch);
  report();
{pip}
}})();",
        drm = crate::drm::WATCHER_PART,
        pip = crate::pip::WATCHER_PART,
    ))
}

/// Reads a watcher message: the frame ID and whether it is audible.
/// `None` for any other console message.
#[must_use]
pub(crate) fn parse_message<'a>(message: &'a str, marker: &str) -> Option<(&'a str, bool)> {
    let rest = message.strip_prefix(marker)?;
    let (frame, state) = rest.rsplit_once(':')?;
    let on = match state {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    safe_id(frame).then_some((frame, on))
}

/// Which frames of one page are audible.
#[derive(Debug, Default)]
pub(crate) struct Audible {
    frames: HashMap<String, bool>,
}

impl Audible {
    /// True when any frame plays sound.
    #[must_use]
    pub(crate) fn playing(&self) -> bool {
        self.frames.values().any(|on| *on)
    }

    /// Records one frame's state. Returns the page's new state if it changed.
    pub(crate) fn set(&mut self, frame: &str, on: bool) -> Option<bool> {
        let before = self.playing();
        if on {
            self.frames.insert(frame.to_owned(), true);
        } else {
            self.frames.remove(frame);
        }
        let after = self.playing();
        (before != after).then_some(after)
    }

    /// Forgets every frame, as when the main frame loads a new page.
    /// Returns `Some(false)` if the page was audible.
    pub(crate) fn clear(&mut self) -> Option<bool> {
        let was = self.playing();
        self.frames.clear();
        was.then_some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_embeds_the_frame_and_marker() {
        let script = watcher_script("4-ABC", "tandem-media-00ff:").unwrap_or_default();
        assert!(script.contains("'tandem-media-00ff:4-ABC:'"));
    }

    #[test]
    fn script_adds_no_names_to_the_page() {
        let script = watcher_script("4-ABC", "tandem-media-00ff:").unwrap_or_default();
        assert!(!script.contains("window.__"), "{script}");
        assert!(!script.contains(".__tandem"), "{script}");
        assert!(script.contains("native(play,"));
    }

    #[test]
    fn script_refuses_unsafe_ids() {
        assert!(watcher_script("x'); alert(1); ('", "m:").is_none());
        assert!(watcher_script("", "m:").is_none());
        assert!(watcher_script("1", "m'):").is_none());
    }

    #[test]
    fn parses_only_marked_messages() {
        let m = "tandem-media-1:";
        assert_eq!(
            parse_message("tandem-media-1:4-A:1", m),
            Some(("4-A", true))
        );
        assert_eq!(
            parse_message("tandem-media-1:4-A:0", m),
            Some(("4-A", false))
        );
        assert_eq!(parse_message("tandem-media-2:4-A:1", m), None);
        assert_eq!(parse_message("tandem-media-1:4-A:2", m), None);
        assert_eq!(parse_message("hello", m), None);
    }

    #[test]
    fn marker_is_stable_and_safe() {
        assert_eq!(marker(), marker());
        assert!(parse_message(&format!("{}1:1", marker()), marker()).is_some());
    }

    #[test]
    fn page_is_audible_while_any_frame_is() {
        let mut a = Audible::default();
        assert_eq!(a.set("main", true), Some(true));
        assert_eq!(a.set("ad", true), None);
        assert_eq!(a.set("main", false), None);
        assert_eq!(a.set("ad", false), Some(false));
        assert_eq!(a.set("ad", false), None);
    }

    #[test]
    fn clearing_reports_silence_once() {
        let mut a = Audible::default();
        assert_eq!(a.clear(), None);
        a.set("main", true);
        assert_eq!(a.clear(), Some(false));
        assert!(!a.playing());
    }
}
