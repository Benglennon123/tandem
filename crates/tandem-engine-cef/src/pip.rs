//! Picture in picture: a page's video in tandem's own floating window.
//!
//! tandem runs CEF in the Alloy runtime style, which does not implement Chromium's
//! picture in picture window, so `requestPictureInPicture()` would reject. Instead the
//! media watcher (see [`crate::media`]) also runs [`WATCHER_PART`] in each main frame.
//! It takes over the standard API: `HTMLVideoElement.requestPictureInPicture`,
//! `document.exitPictureInPicture` and `document.pictureInPictureElement`, with the
//! `enterpictureinpicture` and `leavepictureinpicture` events.
//!
//! The app moves the tab's whole browser view into a small floating window. The
//! script lifts the video into the page's top layer, over the whole viewport, so the
//! window shows only the video. A page that moves its player, as YouTube does when
//! it lays out for the window's size, takes the video out of the top layer, and its
//! player writes its own size and offset over the video's styles. So while it floats,
//! the script puts the video back on top and its styles back too. It keeps what the
//! page wrote meanwhile and puts that back at the end, as a page lays its player out
//! for its home size once, while the video is still lifted. The page keeps playing as
//! it was: same element, same sound, same controls in the page once it comes back.
//!
//! A floating window never shows a scroll bar. The top layer covers the page but not
//! the bars at the edges of its viewport, and a page is often wider than the window. So
//! [`scrollbars_script`] hides every bar while the page floats, and a window the page
//! opens itself gets the same as it opens. What scrolls still scrolls.
//!
//! The script reports, as marked console messages that [`parse`] reads:
//! - `request:W:H` when the page asks for picture in picture,
//! - `exit` when the page leaves it, or the video it showed is gone,
//! - `video:W:H` or `video:none` for the largest video playing with sound, the one an
//!   automatic picture in picture would show,
//! - `playing:1` or `playing:0` while a video is in picture in picture,
//! - `enters:1` or `enters:0` as the page sets or clears its own media session
//!   handler for entering picture in picture, as a call does,
//! - `nowindow` when that handler, run by [`enter_script`], opened no window,
//! - `window:W:H` as the page asks for a window of its own, 0 for no size, as CEF
//!   does not pass its size on. See [`parse_window`].
//!
//! The app answers with [`show_script`], [`refuse_script`], [`leave_script`] and
//! [`toggle_script`]. A window the page opens itself, with
//! `documentPictureInPicture.requestWindow()`, is Chromium's own API and needs no
//! script. The embedded page's `document_pip` hosts it.
//!
//! Blink adds `MediaSession` and `DocumentPictureInPicture` to a page right after the
//! watcher runs, so the script wraps them when the document gets its first node. The
//! parser runs no script of the page's before that. A page tandem shows in WebKit runs
//! the same script, from [`watcher`], and the app reads it with [`read`]. Known gap: a video inside an iframe, such as an embedded
//! player, keeps the Alloy behavior and rejects.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

/// What a page's picture in picture script reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipReport {
    /// The page asked to show a video in picture in picture. The app answers with
    /// a show or a refusal, or the page's promise never settles.
    Request(VideoSize),
    /// The page left picture in picture, or the video it showed is gone.
    Exit,
    /// The video an automatic picture in picture would show, if any: the largest one
    /// playing with sound.
    Video(Option<VideoSize>),
    /// The video in picture in picture started or stopped playing.
    Playing(bool),
    /// The page started or stopped using the camera, microphone or screen, as
    /// CEF's display handler reports it, not the script.
    Call(bool),
    /// The page set, or cleared, its own handler for entering picture in picture.
    Enters(bool),
    /// The page's handler ran and opened no window.
    NoDocument,
    /// The page opened a window of its own, of this size in points, as CEF
    /// reports it, not the script. Its view waits for the app.
    Document(VideoSize),
    /// The window the page opened closed.
    DocumentClosed,
}

/// The size of a page's own window when it asked for none, in points.
pub(crate) const WINDOW_SIZE: VideoSize = VideoSize {
    width: 400,
    height: 300,
};

/// A video's natural size, in pixels. Never zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoSize {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

impl VideoSize {
    /// A size from the page, or `None` for a zero or absurd one.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Option<Self> {
        let ok = |v: u32| (1..=16_384).contains(&v);
        (ok(width) && ok(height)).then_some(Self { width, height })
    }
}

/// The script's part of the media watcher. It needs the watcher's `log` and `tag`,
/// and runs only in the main frame.
pub(crate) const WATCHER_PART: &str = r"
  if (window === window.top) {
    const pipTag = tag + 'pip:';
    const LIFT = { position: 'fixed', inset: '0px', width: '100vw', height: '100vh',
      'max-width': 'none', 'max-height': 'none', 'min-width': '0px', 'min-height': '0px',
      margin: '0px', padding: '0px', border: '0px', transform: 'none', 'object-fit': 'contain',
      'z-index': '2147483647', opacity: '1', visibility: 'visible', display: 'block' };
    let current = null;
    let asked = null;
    let pending = null;
    let saved = null;
    let lastVideo = '';
    let again = null;
    let lastPlaying = '';
    let barless = null;
    const hideBars = (w) => {
      const sheet = new w.CSSStyleSheet();
      sheet.replaceSync('@layer { * { scrollbar-width: none !important; } ' +
        '::-webkit-scrollbar { display: none !important; } }');
      w.document.adoptedStyleSheets = [...w.document.adoptedStyleSheets, sheet];
      return sheet;
    };
    const showBars = (sheet) => {
      document.adoptedStyleSheets = [...document.adoptedStyleSheets].filter((s) => s !== sheet);
    };
    const send = (s) => log(pipTag + s);
    const size = (v) => Math.round(v.videoWidth || v.clientWidth || 16) + ':' +
      Math.round(v.videoHeight || v.clientHeight || 9);
    const candidate = () => {
      if (document.fullscreenElement) return null;
      let best = null;
      let area = 0;
      for (const v of document.querySelectorAll('video')) {
        if (v.paused || v.ended || v.readyState < 2 || v.disablePictureInPicture) continue;
        if (v.muted || v.volume === 0 || !v.videoWidth) continue;
        const r = v.getBoundingClientRect();
        const a = r.width * r.height;
        if (r.width >= 160 && r.height >= 90 && a > area) { best = v; area = a; }
      }
      return best;
    };
    const win = new EventTarget();
    Object.defineProperty(win, 'width', { get: () => (current ? window.innerWidth : 0) });
    Object.defineProperty(win, 'height', { get: () => (current ? window.innerHeight : 0) });
    win.onresize = null;
    window.addEventListener('resize', () => {
      if (!current) return;
      const e = new Event('resize');
      if (typeof win.onresize === 'function') win.onresize(e);
      win.dispatchEvent(e);
    });
    const fire = (v, type) => {
      const e = new Event(type, { bubbles: true });
      Object.defineProperty(e, 'pictureInPictureWindow', { value: win });
      v.dispatchEvent(e);
    };
    const lift = (v, bg) => {
      const probe = document.createElement('div').style;
      for (const [k, val] of Object.entries({ ...LIFT, background: bg })) probe.setProperty(k, val);
      const pins = [...probe].map((k) => [k, probe.getPropertyValue(k)]);
      saved = { pins, style: {}, popover: v.getAttribute('popover'), keep: 0, watch: null };
      if (saved.popover === null) v.setAttribute('popover', 'manual');
      raise(v);
      saved.keep = setInterval(() => { if (current === v) raise(v); }, 200);
      saved.watch = new MutationObserver(() => { if (current === v) raise(v); });
      saved.watch.observe(v, { attributes: true, attributeFilter: ['style', 'popover'] });
    };
    const keepOwn = (v, k) => {
      saved.style[k] = [v.style.getPropertyValue(k), v.style.getPropertyPriority(k)];
    };
    const pinned = (v, k, val) =>
      v.style.getPropertyValue(k) === val && v.style.getPropertyPriority(k) === 'important';
    const raise = (v) => {
      if (!saved) return;
      if (barless && ![...document.adoptedStyleSheets].includes(barless)) barless = hideBars(window);
      const moved = saved.pins.filter(([k, val]) => !pinned(v, k, val));
      for (const [k] of moved) keepOwn(v, k);
      for (const [k, val] of moved) v.style.setProperty(k, val, 'important');
      if (v.getAttribute('popover') === null) v.setAttribute('popover', 'manual');
      try { if (v.isConnected && !v.matches(':popover-open')) v.showPopover(); } catch (e) {}
    };
    const drop = (v) => {
      if (saved) { clearInterval(saved.keep); saved.watch.disconnect(); }
      try { if (v.matches(':popover-open')) v.hidePopover(); } catch (e) {}
      if (!saved) return;
      for (const [k, val] of saved.pins) if (!pinned(v, k, val)) keepOwn(v, k);
      for (const [k, [val, prio]] of Object.entries(saved.style)) {
        if (val) v.style.setProperty(k, val, prio); else v.style.removeProperty(k);
      }
      if (saved.popover === null) v.removeAttribute('popover');
      saved = null;
    };
    const leave = (pause) => {
      const v = current;
      if (!v) return;
      current = null;
      lastPlaying = '';
      drop(v);
      if (pause) v.pause();
      fire(v, 'leavepictureinpicture');
    };
    const settle = (ok, err) => {
      const p = pending;
      pending = null;
      if (p) ok ? p.resolve(win) : p.reject(err);
    };
    const pipReport = () => {
      if (current && !current.isConnected) { leave(false); send('exit'); }
      const v = current || candidate();
      // A page may take a video away with no event, as a player does between a video
      // and a song. So look again now and then while there is one.
      if (v && !again) again = setInterval(pipReport, 1000);
      if (!v && again) { clearInterval(again); again = null; }
      const s = v ? 'video:' + size(v) : 'video:none';
      if (s !== lastVideo) { lastVideo = s; send(s); }
      if (current) {
        const p = current.paused || current.ended ? '0' : '1';
        if (p !== lastPlaying) { lastPlaying = p; send('playing:' + p); }
      }
    };
    for (const k of ['play', 'playing', 'pause', 'ended', 'volumechange', 'emptied', 'loadedmetadata', 'resize', 'fullscreenchange']) {
      document.addEventListener(k, pipReport, true);
    }
    const requestWas = HTMLVideoElement.prototype.requestPictureInPicture;
    const request = function () {
      if (this.disablePictureInPicture) {
        return Promise.reject(new DOMException('Picture in picture is disabled for this video.', 'InvalidStateError'));
      }
      if (this.readyState === 0) {
        return Promise.reject(new DOMException('The video has no metadata yet.', 'InvalidStateError'));
      }
      if (navigator.userActivation && !navigator.userActivation.isActive) {
        return Promise.reject(new DOMException('Picture in picture needs a click or key press.', 'NotAllowedError'));
      }
      if (document.fullscreenElement) {
        return Promise.reject(new DOMException('Picture in picture is not available in fullscreen.', 'NotAllowedError'));
      }
      if (current === this) return Promise.resolve(win);
      settle(false, new DOMException('Another request took its place.', 'AbortError'));
      asked = this;
      send('request:' + size(this));
      return new Promise((resolve, reject) => { pending = { resolve, reject }; });
    };
    HTMLVideoElement.prototype.requestPictureInPicture = requestWas ? native(requestWas, request) : request;
    const was = Object.getOwnPropertyDescriptor(Document.prototype, 'pictureInPictureElement');
    const element = function () { return this === document ? current : null; };
    Object.defineProperty(Document.prototype, 'pictureInPictureElement', {
      configurable: true,
      enumerable: was ? was.enumerable : true,
      get: was && was.get ? native(was.get, element) : element,
    });
    const exit = function () {
      if (!current) {
        return Promise.reject(new DOMException('No video is in picture in picture.', 'InvalidStateError'));
      }
      leave(false);
      send('exit');
      return Promise.resolve();
    };
    const exitWas = Document.prototype.exitPictureInPicture;
    Document.prototype.exitPictureInPicture = exitWas ? native(exitWas, exit) : exit;
    let enter = null;
    const ownWindow = () => {
      if (typeof MediaSession === 'function') {
        const setWas = MediaSession.prototype.setActionHandler;
        MediaSession.prototype.setActionHandler = native(setWas, function (...args) {
          setWas.apply(this, args);
          if (args[0] !== 'enterpictureinpicture') return;
          enter = typeof args[1] === 'function' ? args[1] : null;
          send('enters:' + (enter ? '1' : '0'));
        });
      }
      if (typeof DocumentPictureInPicture === 'function') {
        const openWas = DocumentPictureInPicture.prototype.requestWindow;
        DocumentPictureInPicture.prototype.requestWindow = native(openWas, function (...args) {
          const o = args[0] || {};
          send('window:' + (Math.round(o.width) || 0) + ':' + (Math.round(o.height) || 0));
          const opened = openWas.apply(this, args);
          // First in line, so the bars are gone before the page fills its window.
          opened.then(hideBars).catch(() => {});
          return opened;
        });
      }
    };
    const added = new MutationObserver(() => { added.disconnect(); ownWindow(); });
    added.observe(document, { childList: true });
    Object.defineProperty(window, Symbol.for(key + 'pip'), { value: {
      enter() {
        const check = () => {
          const pip = window.documentPictureInPicture;
          if (!pip || !pip.window) send('nowindow');
        };
        if (!enter) { check(); return; }
        setTimeout(check, 1000);
        enter({ action: 'enterpictureinpicture', enterPictureInPictureReason: 'contentoccluded' });
      },
      show(bg) {
        const v = asked && asked.isConnected ? asked : candidate();
        asked = null;
        if (!v) {
          settle(false, new DOMException('The video is gone.', 'InvalidStateError'));
          send('exit');
          return;
        }
        if (current && current !== v) leave(false);
        if (current !== v) { current = v; lift(v, bg); fire(v, 'enterpictureinpicture'); }
        settle(true);
        pipReport();
      },
      refuse() {
        asked = null;
        settle(false, new DOMException('Picture in picture is not available here.', 'NotAllowedError'));
      },
      leave(pause) { leave(pause); pipReport(); },
      scrollbars(on) {
        if (!on && !barless) barless = hideBars(window);
        if (on && barless) { showBars(barless); barless = null; }
      },
      toggle() { if (current) { if (current.paused) current.play(); else current.pause(); } },
      ask(x, y) {
        let v = document.elementsFromPoint(x, y).find((el) => el instanceof HTMLVideoElement);
        if (!v) v = candidate() || [...document.querySelectorAll('video')].find((el) => el.readyState > 0);
        if (!v || v === current || v.readyState === 0 || v.disablePictureInPicture) return;
        asked = v;
        send('request:' + size(v));
      },
    } });
    pipReport();
  }
";

/// The script on its own, for the main frame of a page tandem shows in WebKit. It
/// expects a function `log` in scope, which takes each message for [`read`].
#[must_use]
pub fn watcher() -> String {
    let marker = crate::media::marker();
    format!(
        "const key = '{marker}';
  const tag = '{marker}webkit:';
  {}
{WATCHER_PART}",
        crate::media::NATIVE
    )
}

/// Reads what [`watcher`] logged.
#[must_use]
pub fn read(message: &str) -> Option<PipReport> {
    parse(message, crate::media::marker())
}

/// Reads a picture in picture message from the watcher. `None` for any other
/// console message.
#[must_use]
pub(crate) fn parse(message: &str, marker: &str) -> Option<PipReport> {
    let rest = message.strip_prefix(marker)?;
    let (frame, rest) = rest.split_once(':')?;
    let rest = rest.strip_prefix("pip:")?;
    let frame_ok = !frame.is_empty()
        && frame
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !frame_ok {
        return None;
    }
    let (kind, detail) = rest.split_once(':').unwrap_or((rest, ""));
    match kind {
        "request" => size_of(detail).map(PipReport::Request),
        "exit" if detail.is_empty() => Some(PipReport::Exit),
        "video" if detail == "none" => Some(PipReport::Video(None)),
        "video" => size_of(detail).map(|s| PipReport::Video(Some(s))),
        "playing" if detail == "1" => Some(PipReport::Playing(true)),
        "playing" if detail == "0" => Some(PipReport::Playing(false)),
        "enters" if detail == "1" => Some(PipReport::Enters(true)),
        "enters" if detail == "0" => Some(PipReport::Enters(false)),
        "nowindow" if detail.is_empty() => Some(PipReport::NoDocument),
        _ => None,
    }
}

/// Reads the size a page asked for its own window, in points: `Some(None)` when it
/// named none. `None` for any other console message.
#[must_use]
pub(crate) fn parse_window(message: &str, marker: &str) -> Option<Option<VideoSize>> {
    let (_, rest) = message.strip_prefix(marker)?.split_once(':')?;
    Some(size_of(rest.strip_prefix("pip:window:")?))
}

/// Reads `W:H`.
fn size_of(detail: &str) -> Option<VideoSize> {
    let (w, h) = detail.split_once(':')?;
    VideoSize::new(w.parse().ok()?, h.parse().ok()?)
}

/// Runs `call` on the page's picture in picture hooks, if the watcher put them there.
fn on_hooks(call: &str) -> String {
    format!(
        "(() => {{ const pip = window[Symbol.for('{}')]; if (pip) pip.{call}; }})();",
        crate::media::pip_key(crate::media::marker())
    )
}

/// Shows the video that asked, or the largest one playing with sound, over a
/// letterbox of `letterbox`, an `0xRRGGBB` color.
#[must_use]
pub fn show_script(letterbox: u32) -> String {
    on_hooks(&format!("show('#{:06x}')", letterbox & 0x00FF_FFFF))
}

/// Asks for picture in picture for the video at `x`, `y` in the viewport, or the
/// one playing, as the context menu's item does. It needs no click in the page.
pub(crate) fn ask_script(x: i32, y: i32) -> String {
    on_hooks(&format!("ask({x}, {y})"))
}

/// Runs the page's own handler for entering picture in picture. It answers with a
/// window, or with `nowindow` a second later.
pub(crate) fn enter_script() -> String {
    on_hooks("enter()")
}

/// Turns down the page's request.
#[must_use]
pub fn refuse_script() -> String {
    on_hooks("refuse()")
}

/// Puts the video back in the page. `pause` pauses it too, as closing the window does.
#[must_use]
pub fn leave_script(pause: bool) -> String {
    on_hooks(&format!("leave({pause})"))
}

/// Hides every scroll bar of a page as it floats, or brings them back.
#[must_use]
pub fn scrollbars_script(on: bool) -> String {
    on_hooks(&format!("scrollbars({on})"))
}

/// Plays or pauses the video in picture in picture.
#[must_use]
pub fn toggle_script() -> String {
    on_hooks("toggle()")
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = "tandem-media-1:";

    fn size(width: u32, height: u32) -> VideoSize {
        VideoSize { width, height }
    }

    #[test]
    fn reads_each_report() {
        assert_eq!(
            parse("tandem-media-1:4-A:pip:request:1920:1080", M),
            Some(PipReport::Request(size(1920, 1080)))
        );
        assert_eq!(
            parse("tandem-media-1:4-A:pip:exit", M),
            Some(PipReport::Exit)
        );
        assert_eq!(
            parse("tandem-media-1:4-A:pip:video:none", M),
            Some(PipReport::Video(None))
        );
        assert_eq!(
            parse("tandem-media-1:4-A:pip:video:640:360", M),
            Some(PipReport::Video(Some(size(640, 360))))
        );
        assert_eq!(
            parse("tandem-media-1:4-A:pip:playing:1", M),
            Some(PipReport::Playing(true))
        );
        assert_eq!(
            parse("tandem-media-1:4-A:pip:playing:0", M),
            Some(PipReport::Playing(false))
        );
        assert_eq!(
            parse("tandem-media-1:4-A:pip:enters:1", M),
            Some(PipReport::Enters(true))
        );
        assert_eq!(
            parse("tandem-media-1:4-A:pip:enters:0", M),
            Some(PipReport::Enters(false))
        );
        assert_eq!(
            parse("tandem-media-1:4-A:pip:nowindow", M),
            Some(PipReport::NoDocument)
        );
    }

    #[test]
    fn reads_the_size_of_a_pages_own_window() {
        let read = |m| parse_window(m, M);
        assert_eq!(
            read("tandem-media-1:4-A:pip:window:360:420"),
            Some(Some(size(360, 420)))
        );
        assert_eq!(read("tandem-media-1:4-A:pip:window:0:0"), Some(None));
        assert_eq!(read("tandem-media-1:4-A:pip:exit"), None);
        assert_eq!(read("tandem-media-2:4-A:pip:window:360:420"), None);
    }

    #[test]
    fn a_page_cannot_fake_its_own_window() {
        assert_eq!(parse("tandem-media-1:4-A:pip:document:400:300", M), None);
        assert_eq!(parse("tandem-media-1:4-A:pip:enters:2", M), None);
    }

    #[test]
    fn ignores_anything_else() {
        assert_eq!(parse("tandem-media-2:4-A:pip:exit", M), None);
        assert_eq!(parse("tandem-media-1:4-A:1", M), None);
        assert_eq!(parse("tandem-media-1:4-A:drm:session:", M), None);
        assert_eq!(parse("tandem-media-1:4-A:pip:request:0:1080", M), None);
        assert_eq!(parse("tandem-media-1:4-A:pip:request:wide:tall", M), None);
        assert_eq!(parse("tandem-media-1:4-A:pip:exit:now", M), None);
        assert_eq!(parse("tandem-media-1:4-A:pip:playing:2", M), None);
        assert_eq!(parse("tandem-media-1:4/A:pip:exit", M), None);
        assert_eq!(parse("tandem-media-1::pip:exit", M), None);
    }

    #[test]
    fn audio_and_drm_messages_do_not_read_as_pip() {
        assert_eq!(
            crate::media::parse_message("tandem-media-1:4-A:pip:playing:1", M),
            None
        );
        assert!(crate::drm::parse_event("tandem-media-1:4-A:pip:exit", M).is_none());
    }

    #[test]
    fn sizes_must_be_sane() {
        assert!(VideoSize::new(0, 10).is_none());
        assert!(VideoSize::new(10, 100_000).is_none());
        assert_eq!(VideoSize::new(16, 9), Some(size(16, 9)));
    }

    #[test]
    fn show_paints_the_letterbox_in_hex() {
        let script = show_script(0xFF1A_1917);
        assert!(
            script.ends_with("if (pip) pip.show('#1a1917'); })();"),
            "{script}"
        );
        let key = crate::media::pip_key(crate::media::marker());
        assert!(
            script.contains(&format!("window[Symbol.for('{key}')]")),
            "{script}"
        );
    }

    #[test]
    fn the_video_goes_back_on_top_after_the_page_moves_it() {
        assert!(WATCHER_PART.contains("saved.keep = setInterval"));
        assert!(WATCHER_PART.contains("clearInterval(saved.keep)"));
        assert!(WATCHER_PART.contains("attributeFilter: ['style', 'popover']"));
        assert!(WATCHER_PART.contains("saved.watch.disconnect()"));
    }

    #[test]
    fn the_page_gets_its_latest_styles_back() {
        let part = |from: &str, to: &str| {
            let rest = WATCHER_PART.split_once(from).map(|(_, r)| r);
            rest.and_then(|r| r.split_once(to)).map(|(p, _)| p)
        };
        // What the page wrote is kept before the pins cover it, and before the end.
        let raise = part("const raise =", "const drop =").unwrap();
        assert!(raise.find("keepOwn(v, k)").unwrap() < raise.find("setProperty").unwrap());
        let drop = part("const drop =", "const leave =").unwrap();
        assert!(drop.find("keepOwn(v, k)").unwrap() < drop.find("setProperty").unwrap());
    }

    #[test]
    fn a_webkit_page_runs_the_same_script() {
        let script = watcher();
        let marker = crate::media::marker();
        assert!(script.contains(&format!("const tag = '{marker}webkit:';")));
        assert!(script.ends_with(WATCHER_PART));
        assert_eq!(
            read(&format!("{marker}webkit:pip:video:640:360")),
            Some(PipReport::Video(Some(size(640, 360))))
        );
        assert_eq!(read("webkit:pip:exit"), None);
    }

    #[test]
    fn nothing_floats_out_of_fullscreen() {
        assert!(WATCHER_PART.contains("if (document.fullscreenElement) return null;"));
        assert!(WATCHER_PART.contains("'fullscreenchange'"));
    }

    /// The layout itself is checked in the app, by `just pip-check`.
    #[test]
    fn a_floating_page_and_its_own_window_hide_their_scroll_bars() {
        assert!(scrollbars_script(false).contains("pip.scrollbars(false);"));
        assert!(scrollbars_script(true).contains("pip.scrollbars(true);"));
        assert!(WATCHER_PART.contains("scrollbar-width: none !important"));
        assert!(WATCHER_PART.contains("opened.then(hideBars)"));
    }

    #[test]
    fn asking_passes_the_point() {
        assert!(ask_script(10, -4).contains("pip.ask(10, -4);"));
        assert!(leave_script(true).contains("pip.leave(true);"));
    }

    #[test]
    fn the_part_runs_only_in_the_main_frame_and_adds_no_names() {
        assert!(WATCHER_PART.contains("if (window === window.top) {"));
        assert!(!WATCHER_PART.contains("window.__"));
        assert!(WATCHER_PART.contains("Object.defineProperty(window, Symbol.for(key + 'pip')"));
        assert!(!WATCHER_PART.contains('`'));
    }
}
