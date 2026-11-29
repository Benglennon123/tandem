//! DRM diagnostics: what a page's Widevine sessions and license requests did.
//!
//! Logs only, under the `tandem::drm` target, so a "can't play this" or a pause
//! can be traced to its cause: a refused license, a key the CDM will not use, a
//! media error, or a pause the page asked for. Two sources:
//!
//! - The media watcher (see [`crate::media`]) also runs [`WATCHER_PART`], which
//!   reports EME session events and media errors as marked console messages.
//!   [`parse_event`] reads them.
//! - License requests seen on the network: [`license_host`] picks them out, and
//!   `embed::license_watch` logs each response's status.
//!
//! Neither logs a URL, a title or a license. Only hosts, statuses and short
//! names, which [`clean`] keeps to a safe alphabet.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use url::Url;

/// The longest detail an event keeps.
const MAX_DETAIL: usize = 80;

/// The watcher's DRM part. Pasted inside the watcher script, where `log` sends a
/// console message and `tag` is the frame's marked prefix. It defines `drmWatch`,
/// which the watcher calls for each media element it sees, since a player's
/// element is often never added to the page. Media events are reported only for
/// encrypted media. At most 300 events per document.
pub(crate) const WATCHER_PART: &str = r"
  let drmLeft = 300;
  const drm = (kind, detail) => {
    if (drmLeft-- > 0) log(tag + 'drm:' + kind + ':' + String(detail ?? '').slice(0, 80));
  };
  const errName = (e) => (e && e.name) || 'Error';
  if (window.MediaKeys && !MediaKeys.prototype.__tandemDrm) {
    MediaKeys.prototype.__tandemDrm = true;
    const createSession = MediaKeys.prototype.createSession;
    MediaKeys.prototype.createSession = function (...args) {
      const s = createSession.apply(this, args);
      drm('session', args[0] || 'temporary');
      s.addEventListener('message', (e) => drm('message', e.messageType));
      s.addEventListener('keystatuseschange', () => {
        const statuses = new Set();
        s.keyStatuses.forEach((status) => statuses.add(status));
        drm('keys', [...statuses].sort().join(' ') || 'none');
      });
      const update = s.update;
      s.update = function (...u) {
        return update.apply(this, u).then(
          (r) => { drm('update', 'ok'); return r; },
          (e) => { drm('update', errName(e)); throw e; });
      };
      s.closed.then((reason) => drm('closed', reason || 'closed'), () => {});
      return s;
    };
  }
  const near = (m) => Math.round(m.currentTime) + 's of ' + (isFinite(m.duration) ? Math.round(m.duration) + 's' : 'live');
  const drmSeen = new WeakSet();
  const drmWatch = (m) => {
    if (drmSeen.has(m)) return;
    drmSeen.add(m);
    for (const k of ['error', 'stalled', 'waitingforkey', 'pause', 'ended']) {
      m.addEventListener(k, () => {
        if (!m.mediaKeys) return;
        if (k === 'error') drm('media-error', m.error ? m.error.code + ' ' + m.error.message : 'unknown');
        else drm(k, near(m));
      });
    }
  };
";

/// One DRM event from a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Event<'a> {
    /// The frame it came from.
    pub frame: &'a str,
    /// What happened, such as `update` or `keys`.
    pub kind: &'a str,
    /// Its detail, such as `ok` or `output-restricted`, kept to a safe alphabet.
    pub detail: String,
}

impl Event<'_> {
    /// True when the event means the media will not play: the page's license was
    /// rejected, or the CDM refused a key it was given.
    #[must_use]
    pub(crate) fn blocks_playback(&self) -> bool {
        match self.kind {
            "update" => self.detail != "ok",
            "keys" => self
                .detail
                .split(' ')
                .any(|s| matches!(s, "internal-error" | "output-restricted")),
            _ => false,
        }
    }
}

/// True for an HTTP status that refuses a license request. 0, a request that
/// never got an answer, is a network problem rather than a refusal.
#[must_use]
pub(crate) fn refuses(http: i32) -> bool {
    http >= 400
}

/// The kinds [`WATCHER_PART`] sends.
const KINDS: &[&str] = &[
    "session",
    "message",
    "keys",
    "update",
    "closed",
    "media-error",
    "stalled",
    "waitingforkey",
    "pause",
    "ended",
];

/// Reads a watcher DRM message. `None` for any other console message.
#[must_use]
pub(crate) fn parse_event<'a>(message: &'a str, marker: &str) -> Option<Event<'a>> {
    let rest = message.strip_prefix(marker)?;
    let (frame, rest) = rest.split_once(':')?;
    let rest = rest.strip_prefix("drm:")?;
    let (kind, detail) = rest.split_once(':')?;
    let kind = KINDS.iter().find(|k| **k == kind)?;
    let frame_ok = !frame.is_empty()
        && frame
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    frame_ok.then(|| Event {
        frame,
        kind,
        detail: clean(detail),
    })
}

/// Keeps letters, digits, spaces and `-_.`, and at most [`MAX_DETAIL`] of them.
/// Anything else, such as a URL's `/` or `:`, becomes `_`.
#[must_use]
pub(crate) fn clean(text: &str) -> String {
    text.chars()
        .take(MAX_DETAIL)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The host of a request that looks like a DRM license request, or `None`.
///
/// A guess from the URL, since a license request has no mark of its own: a POST
/// whose path names a license or Widevine, such as Spotify's
/// `/widevine-license/v1/audio/license`.
#[must_use]
pub(crate) fn license_host(url: &str, method: &str) -> Option<String> {
    if !method.eq_ignore_ascii_case("POST") {
        return None;
    }
    let url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    let path = url.path().to_ascii_lowercase();
    let named = ["license", "widevine", "drm"]
        .iter()
        .any(|w| path.contains(w));
    named.then(|| url.host_str().map(str::to_owned)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = "tandem-media-1:";

    #[test]
    fn reads_watcher_events() {
        let e = parse_event("tandem-media-1:4-A:drm:update:NotSupportedError", M);
        assert_eq!(
            e,
            Some(Event {
                frame: "4-A",
                kind: "update",
                detail: "NotSupportedError".into()
            })
        );
        let e = parse_event("tandem-media-1:4-A:drm:keys:output-restricted usable", M);
        assert_eq!(e.map(|e| e.detail), Some("output-restricted usable".into()));
    }

    #[test]
    fn ignores_other_messages() {
        assert_eq!(parse_event("tandem-media-1:4-A:1", M), None);
        assert_eq!(parse_event("tandem-media-2:4-A:drm:update:ok", M), None);
        assert_eq!(parse_event("tandem-media-1:4-A:drm:surprise:ok", M), None);
        assert_eq!(parse_event("tandem-media-1:x y:drm:update:ok", M), None);
        assert_eq!(parse_event("hello", M), None);
    }

    #[test]
    fn details_never_carry_a_url() {
        let e = parse_event("tandem-media-1:1:drm:media-error:3 https://a.test/x?q=1", M);
        let detail = e.map(|e| e.detail).unwrap_or_default();
        assert!(!detail.contains('/') && !detail.contains(':') && !detail.contains('?'));
        assert!(clean(&"a".repeat(500)).len() <= MAX_DETAIL);
    }

    #[test]
    fn knows_what_blocks_playback() {
        let blocks = |m: &str| parse_event(m, M).is_some_and(|e| e.blocks_playback());
        assert!(blocks("tandem-media-1:1:drm:update:NotSupportedError"));
        assert!(blocks("tandem-media-1:1:drm:keys:internal-error"));
        assert!(blocks("tandem-media-1:1:drm:keys:output-restricted usable"));
        assert!(!blocks("tandem-media-1:1:drm:update:ok"));
        assert!(!blocks("tandem-media-1:1:drm:keys:usable"));
        assert!(!blocks("tandem-media-1:1:drm:keys:expired"));
        assert!(!blocks("tandem-media-1:1:drm:pause:10s of 269s"));
    }

    #[test]
    fn only_an_answer_can_refuse() {
        assert!(refuses(403));
        assert!(refuses(500));
        assert!(!refuses(200));
        assert!(!refuses(0));
    }

    #[test]
    fn finds_license_requests() {
        let spotify = "https://gew4-spclient.spotify.com/widevine-license/v1/audio/license";
        assert_eq!(
            license_host(spotify, "POST").as_deref(),
            Some("gew4-spclient.spotify.com")
        );
        assert_eq!(
            license_host("https://lic.test/drm/v1", "post").as_deref(),
            Some("lic.test")
        );
        assert_eq!(license_host(spotify, "GET"), None);
        assert_eq!(license_host("https://a.test/api/play", "POST"), None);
        assert_eq!(license_host("not a url", "POST"), None);
    }
}
