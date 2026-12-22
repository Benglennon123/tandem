//! Picture in picture in a WebKit page: what WebKit lacks, and the way out for reports.
//!
//! The app's own watcher script floats a video, the same one its Chromium pages run. This
//! adds three things around it:
//! - `documentPictureInPicture`, which WebKit does not have. A page opens a small window
//!   with it and fills it, as Spotify does for its miniplayer. Here it is a blank window
//!   the page opens, which tandem shows in its floating window.
//! - The media session's `enterpictureinpicture` action, which WebKit refuses. A page
//!   sets a handler for it that opens its small window. The watcher keeps the handler, and
//!   runs it as you leave a tab that plays music.
//! - An answer for Spotify's check that a browser can show the miniplayer. It asks for
//!   the API and then for Chrome 119 by name, so having the API is not enough. Only that
//!   check, a function named `isSupported`, reads a user agent that says Chrome. The
//!   player's other checks still read WebKit's, which is how it picks FairPlay. If
//!   Spotify renames the function, its miniplayer button goes and nothing else changes.

/// The message handler's name, in tandem's own script world.
pub const HANDLER: &str = "tandem";

/// Says that the next window the page opens is its picture in picture window.
pub const WINDOW_NEXT: &str = "window-next";

/// The size of a window that asks for none, in points.
pub const SIZE: (u32, u32) = (400, 300);

/// Passes what [`page_script`] says to the message handler. It runs in tandem's own
/// world, so the page has no handler to find.
#[must_use]
pub fn way_out(event: &str) -> String {
    format!(
        "window.addEventListener('{event}', (e) => \
         window.webkit.messageHandlers.{HANDLER}.postMessage(String(e.detail)));"
    )
}

/// Runs in the page before its own scripts: tandem's picture in picture, then `watcher`,
/// which logs with `log`. `event` is a name the page cannot guess. A window the page
/// opened gets neither.
#[must_use]
pub fn page_script(event: &str, watcher: &str) -> String {
    let (width, height) = SIZE;
    format!(
        r"(() => {{
  if (window.opener) return;
  const Said = CustomEvent;
  const send = window.dispatchEvent.bind(window);
  const log = (detail) => {{ send(new Said('{event}', {{ detail }})); }};
  const next = () => log('{WINDOW_NEXT}');
  const usual = [{width}, {height}];
{DOCUMENT}{ACTION}{SPOTIFY}
  {watcher}
}})();"
    )
}

/// `documentPictureInPicture`, for a WebKit without it. WebKit fires no `pagehide` as a
/// script closes a window, so this does.
const DOCUMENT: &str = r"
  if (!('documentPictureInPicture' in window)) {
    let current = null;
    const refuse = (why) => Promise.reject(new DOMException(why, 'NotAllowedError'));
    class DocumentPictureInPictureEvent extends Event {
      #window;
      constructor(type, init) { super(type, init); this.#window = init.window; }
      get window() { return this.#window; }
    }
    class DocumentPictureInPicture extends EventTarget {
      onenter = null;
      get window() { return current && !current.closed ? current : null; }
      requestWindow(options) {
        const { width = 0, height = 0 } = options || {};
        if (!navigator.userActivation || !navigator.userActivation.isActive) {
          return refuse('Picture in picture needs a click or key press.');
        }
        if (this.window) this.window.close();
        const side = (asked, i) => Math.round(Number(asked)) || usual[i];
        next();
        const w = window.open('', '', `popup,width=${side(width, 0)},height=${side(height, 1)}`);
        if (!w) return refuse('The window was refused.');
        const close = w.close.bind(w);
        w.close = () => {
          if (current !== w) return;
          current = null;
          try { w.dispatchEvent(new w.PageTransitionEvent('pagehide')); } finally { close(); }
        };
        current = w;
        const e = new DocumentPictureInPictureEvent('enter', { window: w });
        if (typeof this.onenter === 'function') this.onenter(e);
        this.dispatchEvent(e);
        return Promise.resolve(w);
      }
    }
    const add = (name, value) => Object.defineProperty(window, name,
      { value, configurable: true, writable: true, enumerable: false });
    add('DocumentPictureInPictureEvent', DocumentPictureInPictureEvent);
    add('DocumentPictureInPicture', DocumentPictureInPicture);
    add('documentPictureInPicture', new DocumentPictureInPicture());
  }
";

/// Takes the action WebKit does not know, instead of throwing. The watcher, which wraps
/// this, keeps the handler.
const ACTION: &str = r"
  if (typeof MediaSession === 'function') {
    const set = MediaSession.prototype.setActionHandler;
    MediaSession.prototype.setActionHandler = new Proxy(set, { apply: (_, self, args) =>
      args[0] === 'enterpictureinpicture' ? undefined : set.apply(self, args) });
  }
";

/// Lets Spotify's check for its miniplayer pass. See the module's docs.
const SPOTIFY: &str = r"
  if (location.hostname === 'open.spotify.com') {
    const agent = Object.getOwnPropertyDescriptor(Navigator.prototype, 'userAgent');
    const asks = () => (new Error().stack || '').split('\n').slice(1, 5)
      .some((frame) => frame.startsWith('isSupported@'));
    if (agent && agent.get) {
      Object.defineProperty(Navigator.prototype, 'userAgent', { ...agent, get() {
        const own = agent.get.call(this);
        return asks() ? own.replace(/Version\/\S+/, 'Chrome/119.0.0.0') : own;
      } });
    }
  }
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_watcher_runs_last_and_never_in_a_window_the_page_opened() {
        let script = page_script("event-1", "watch(log);");
        let at = |text: &str| script.find(text).unwrap();
        assert!(at("if (window.opener) return;") < at("new Said('event-1'"));
        assert!(at("requestWindow") < at("watch(log);"));
        assert!(at("open.spotify.com") < at("watch(log);"));
        assert!(script.contains("const usual = [400, 300];"));
    }

    #[test]
    fn both_worlds_agree_on_the_event() {
        assert!(way_out("event-1").contains("addEventListener('event-1'"));
        assert!(way_out("event-1").contains("messageHandlers.tandem.postMessage"));
    }

    #[test]
    fn the_app_hears_of_a_window_before_it_opens() {
        assert!(DOCUMENT.find("next();").unwrap() < DOCUMENT.find("window.open(").unwrap());
    }
}
