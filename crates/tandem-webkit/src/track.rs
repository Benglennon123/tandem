//! The song a WebKit page plays, for tandem's music bar.
//!
//! A player tells macOS its song and takes the media keys through the media session. The
//! script listens in on both: it reads what the page sets, keeps the handlers the page
//! gives, and passes everything on, so the media keys work as before.

/// The song a page plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// Its name. Never empty.
    pub title: String,
    /// Who plays it. May be empty.
    pub artist: String,
    /// Whether it plays now.
    pub playing: bool,
    /// The page takes "previous".
    pub previous: bool,
    /// The page takes "next".
    pub next: bool,
}

/// What to do with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackAction {
    /// Plays or pauses.
    Toggle,
    /// Goes to the song before.
    Previous,
    /// Goes to the next song.
    Next,
}

/// The longest name kept, in characters.
const LONGEST: usize = 200;

/// The script, for a page whose hooks go by `key`. It expects `log` in scope.
pub(crate) fn watcher(key: &str) -> String {
    SCRIPT.replace("KEY", key)
}

/// The fields go out joined by a unit separator, names last.
const SCRIPT: &str = r"
  if (typeof MediaSession === 'function') {
    const proto = MediaSession.prototype;
    const handlers = {};
    let sound = null;
    let last = '';
    const session = () => navigator.mediaSession;
    // A page may leave the state unsaid. Then the sound it last played tells.
    const playing = () => {
      const said = session().playbackState;
      return said === 'none' ? !!sound && !sound.paused && !sound.ended : said === 'playing';
    };
    const tell = () => {
      const m = session().metadata;
      // Between two songs there may be none. The song before stands until then.
      if (!m || !m.title) return;
      const bit = (on) => (on ? '1' : '0');
      const said = ['track', bit(playing()), bit(handlers.previoustrack), bit(handlers.nexttrack),
        m.title, m.artist].join('\u001f');
      if (said !== last) { last = said; log(said); }
    };
    const over = (name) => {
      const was = Object.getOwnPropertyDescriptor(proto, name);
      if (!was || !was.set) return;
      Object.defineProperty(proto, name, { ...was, set(value) { was.set.call(this, value); tell(); } });
    };
    over('metadata');
    over('playbackState');
    proto.setActionHandler = new Proxy(proto.setActionHandler, { apply: (set, self, args) => {
      const done = set.apply(self, args);
      handlers[args[0]] = args[1];
      tell();
      return done;
    } });
    const media = HTMLMediaElement.prototype;
    media.play = new Proxy(media.play, { apply: (play, self, args) => {
      if (!self.muted && self !== sound) {
        sound = self;
        for (const k of ['playing', 'pause', 'ended']) self.addEventListener(k, tell);
      }
      return play.apply(self, args);
    } });
    Object.defineProperty(window, Symbol.for('KEYtrack'), { value: (action) => {
      const name = action === 'toggle' ? (playing() ? 'pause' : 'play') : action;
      if (typeof handlers[name] === 'function') handlers[name]({ action: name });
      else if (sound && name === 'pause') sound.pause();
      else if (sound && name === 'play') sound.play();
    } });
  }
";

/// Reads what the script says. `None` for any other message.
#[must_use]
pub fn read(message: &str) -> Option<Track> {
    let mut parts = message.splitn(6, '\u{1f}');
    if parts.next()? != "track" {
        return None;
    }
    let mut bit = || match parts.next()? {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    };
    let (playing, previous, next) = (bit()?, bit()?, bit()?);
    let mut name = || Some(tidy(parts.next()?));
    let (title, artist) = (name()?, name()?);
    (!title.is_empty()).then_some(Track {
        title,
        artist,
        playing,
        previous,
        next,
    })
}

/// One line of a sane length.
fn tidy(name: &str) -> String {
    let line: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(LONGEST)
        .collect();
    line.trim().to_owned()
}

/// Works the song, as the page's own handlers do for the media keys.
pub(crate) fn act_script(key: &str, action: TrackAction) -> String {
    let action = match action {
        TrackAction::Toggle => "toggle",
        TrackAction::Previous => "previoustrack",
        TrackAction::Next => "nexttrack",
    };
    format!("window[Symbol.for('{key}track')]?.('{action}');")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_song() {
        let track = read("track\u{1f}1\u{1f}0\u{1f}1\u{1f}Midas\u{1f}Wunderhorse").unwrap();
        assert_eq!(
            (track.title.as_str(), track.artist.as_str()),
            ("Midas", "Wunderhorse")
        );
        assert_eq!(
            (track.playing, track.previous, track.next),
            (true, false, true)
        );
    }

    #[test]
    fn names_are_one_short_line() {
        let long = "a".repeat(5000);
        let track = read(&format!("track\u{1f}1\u{1f}1\u{1f}1\u{1f}{long}\u{1f}b\nc")).unwrap();
        assert_eq!(track.title.len(), LONGEST);
        assert_eq!(track.artist, "b c");
    }

    #[test]
    fn ignores_anything_else() {
        for message in [
            "",
            "track",
            "window-next",
            "track\u{1f}2\u{1f}1\u{1f}1\u{1f}a\u{1f}b",
            "track\u{1f}1\u{1f}1\u{1f}1\u{1f} \u{1f}b",
        ] {
            assert_eq!(read(message), None, "{message}");
        }
    }

    #[test]
    fn both_ends_share_the_key() {
        assert!(watcher("k-1").contains("Symbol.for('k-1track')"));
        assert!(act_script("k-1", TrackAction::Next).contains("Symbol.for('k-1track')"));
    }
}
