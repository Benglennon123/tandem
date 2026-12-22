//! The song a WebKit page plays, for tandem's music player.
//!
//! A player tells macOS its song and takes the media keys through the media session. The
//! script listens in on both: it reads what the page sets, keeps the handlers the page
//! gives, and passes everything on, so the media keys work as before.

/// The song a page plays.
#[derive(Debug, Clone, PartialEq)]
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
    /// The `https` address of its cover. Empty if it has none.
    pub cover: String,
    /// How far it is, if the page tells.
    pub position: Option<Position>,
}

/// How far a song was when the page's message left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    /// Seconds from its start.
    pub at: f64,
    /// Its length in seconds. Above zero.
    pub length: f64,
    /// Seconds of song per second, while it plays.
    pub rate: f64,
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
/// The longest cover address taken, in bytes.
const LONGEST_COVER: usize = 2048;

/// The script, for a page whose hooks go by `key`. It expects `log` in scope.
pub(crate) fn watcher(key: &str) -> String {
    SCRIPT.replace("KEY", key)
}

/// The fields go out joined by a unit separator, names last. The cover is the smallest
/// that stays sharp at 64 points on a Retina screen.
const SCRIPT: &str = r"
  if (typeof MediaSession === 'function') {
    const proto = MediaSession.prototype;
    const handlers = {};
    let sound = null;
    let last = '';
    let place = null;
    let title = '';
    const session = () => navigator.mediaSession;
    // A page may leave the state unsaid. Then the sound it last played tells.
    const playing = () => {
      const said = session().playbackState;
      return said === 'none' ? !!sound && !sound.paused && !sound.ended : said === 'playing';
    };
    // The page says how far the song is now and then. In between it is worked out.
    const move = (on) => {
      if (!place) return;
      const now = performance.now();
      if (place.on) place.at += (now - place.when) / 1000 * place.rate;
      place.when = now;
      place.on = on;
    };
    const cover = (m) => {
      const size = (a) => parseInt(a.sizes, 10) || 0;
      const all = [...(m.artwork || [])].filter((a) => a.src.startsWith('https://'))
        .sort((a, b) => size(a) - size(b));
      return (all.find((a) => size(a) >= 128) || all.at(-1))?.src || '';
    };
    const tell = (moved) => {
      const m = session().metadata;
      // Between two songs there may be none. The song before stands until then.
      if (!m || !m.title) return;
      const on = playing();
      move(on);
      // A new song starts over, unless the page just placed it.
      if (m.title !== title) {
        title = m.title;
        if (place && performance.now() - place.said > 1000) place.at = 0;
      }
      const bit = (on) => (on ? '1' : '0');
      const does = [bit(on), bit(handlers.previoustrack), bit(handlers.nexttrack)];
      const names = [cover(m), m.title, m.artist];
      const said = [...does, ...names].join('\u001f');
      if (said === last && moved !== true) return;
      last = said;
      const at = place ? [place.at, place.length, place.rate] : [0, 0, 1];
      log(['track', ...does, ...at, ...names].join('\u001f'));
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
    if (proto.setPositionState) {
      proto.setPositionState = new Proxy(proto.setPositionState, { apply: (set, self, args) => {
        const done = set.apply(self, args);
        const { duration, position = 0, playbackRate = 1 } = args[0] || {};
        const now = performance.now();
        const had = !!place;
        place = Number.isFinite(duration) && duration > 0
          ? { at: position, length: duration, rate: playbackRate, when: now, said: now, on: playing() }
          : null;
        if (place || had) tell(true);
        return done;
      } });
    }
    const media = HTMLMediaElement.prototype;
    media.play = new Proxy(media.play, { apply: (play, self, args) => {
      if (!self.muted && self !== sound) {
        sound = self;
        for (const k of ['playing', 'pause', 'ended']) self.addEventListener(k, () => tell());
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
    let mut parts = message.splitn(10, '\u{1f}');
    if parts.next()? != "track" {
        return None;
    }
    let mut bit = || match parts.next()? {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    };
    let (playing, previous, next) = (bit()?, bit()?, bit()?);
    let mut number = || parts.next()?.parse::<f64>().ok().filter(|n| n.is_finite());
    let (at, length, rate) = (number()?, number()?, number()?);
    let cover = parts.next()?;
    let mut name = || Some(tidy(parts.next()?));
    let (title, artist) = (name()?, name()?);
    (!title.is_empty()).then_some(Track {
        title,
        artist,
        playing,
        previous,
        next,
        cover: if cover.starts_with("https://") && cover.len() <= LONGEST_COVER {
            cover.to_owned()
        } else {
            String::new()
        },
        position: (length > 0.0).then_some(Position { at, length, rate }),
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
#[must_use]
pub fn act_script(key: &str, action: TrackAction) -> String {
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

    /// A message with these flags, place, cover and names.
    fn message(fields: [&str; 9]) -> String {
        format!("track\u{1f}{}", fields.join("\u{1f}"))
    }

    #[test]
    fn reads_a_song() {
        let cover = "https://i.example/a";
        let said = message([
            "1",
            "0",
            "1",
            "12.5",
            "180",
            "1",
            cover,
            "Midas",
            "Wunderhorse",
        ]);
        let track = read(&said).unwrap();
        assert_eq!(
            (track.title.as_str(), track.artist.as_str()),
            ("Midas", "Wunderhorse")
        );
        assert_eq!(
            (track.playing, track.previous, track.next),
            (true, false, true)
        );
        assert_eq!(track.cover, cover);
        assert_eq!(
            track.position,
            Some(Position {
                at: 12.5,
                length: 180.0,
                rate: 1.0
            })
        );
    }

    #[test]
    fn a_song_may_have_no_place_and_only_safe_covers() {
        for cover in [
            "",
            "http://i.example/a",
            "data:image/png;base64,",
            "file:///a",
        ] {
            let said = message(["1", "1", "1", "0", "0", "1", cover, "a", ""]);
            let track = read(&said).unwrap();
            assert_eq!(
                (track.cover.as_str(), track.position),
                ("", None),
                "{cover}"
            );
        }
    }

    #[test]
    fn names_are_one_short_line() {
        let long = "a".repeat(5000);
        let said = message(["1", "1", "1", "0", "0", "1", "", &long, "b\nc"]);
        let track = read(&said).unwrap();
        assert_eq!(track.title.len(), LONGEST);
        assert_eq!(track.artist, "b c");
    }

    #[test]
    fn ignores_anything_else() {
        for said in [
            String::new(),
            "track".into(),
            "window-next".into(),
            message(["2", "1", "1", "0", "0", "1", "", "a", "b"]),
            message(["1", "1", "1", "NaN", "9", "1", "", "a", "b"]),
            message(["1", "1", "1", "0", "0", "1", "", " ", "b"]),
        ] {
            assert_eq!(read(&said), None, "{said}");
        }
    }

    #[test]
    fn both_ends_share_the_key() {
        assert!(watcher("k-1").contains("Symbol.for('k-1track')"));
        assert!(act_script("k-1", TrackAction::Next).contains("Symbol.for('k-1track')"));
    }
}
