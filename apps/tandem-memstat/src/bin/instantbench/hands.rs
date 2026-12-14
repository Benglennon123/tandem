//! The human's hands on the browser's own interface, where DevTools cannot
//! reach in tandem: typing an address in a new tab, switching tabs, a tab the
//! browser unloaded, and the back and forward buttons. tandem is worked through its instant driver, a socket
//! into its chrome (`TANDEM_INSTANT_DRIVER`), and Chrome over DevTools, the
//! closest it allows. Every act returns the input time on the benchmark's
//! clock, taken just before the act is sent, the same way in both.

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde_json::json;
use tandem_memstat::cdp::{self, Page};

use crate::drive;

/// Between typed characters.
const TYPE_GAP: Duration = Duration::from_millis(50);
/// After the last character, before Return.
const THINK: Duration = Duration::from_millis(300);

/// What an address is typed as: without its scheme or `www.`.
pub(crate) fn typed_text(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.strip_prefix("www.").unwrap_or(rest)
}

/// What a typed page said about how it opened.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Opened {
    /// The input time: Return.
    pub(crate) input: f64,
    /// tandem opened the page it loaded ahead.
    pub(crate) ahead: bool,
    /// For a page loaded ahead, or a tab covered with its last frame, the
    /// frame that showed it, from tandem's chrome.
    pub(crate) frame: Option<f64>,
    /// tandem covered the tab loading again with its last frame.
    pub(crate) last_frame: bool,
}

/// The pointer's way to an unloaded tab's row and its rest there before the
/// press, as a link click's in the link phase: six moves 16 ms apart, then 120
/// ms. Both browsers wait it. tandem also hears the hover.
const ROW_REST: Duration = Duration::from_millis(6 * 16 + 120);

/// Reads a reply's note: `ahead` or `frame`, then the frame's time.
fn opened(input: f64, note: &str) -> Opened {
    let mut words = note.split_whitespace();
    let what = words.next();
    Opened {
        input,
        ahead: what == Some("ahead"),
        last_frame: what == Some("frame"),
        frame: words.next().and_then(|w| w.parse().ok()),
    }
}

/// The acts the tab phase needs.
pub(crate) trait Hands {
    /// Opens a new tab, types `url` at a person's pace, and presses Return.
    fn typed(&mut self, url: &str) -> anyhow::Result<Opened>;
    /// Brings the tab showing `host` to the front.
    fn select(&mut self, host: &str, id: &str) -> anyhow::Result<f64>;
    /// Unloads the hidden tab showing `host`.
    fn unload(&mut self, host: &str, id: &str) -> anyhow::Result<()>;
    /// Returns to the unloaded tab that showed `url`.
    fn return_unloaded(&mut self, host: &str, url: &str) -> anyhow::Result<Opened>;
    /// Closes the front tab, `id`.
    fn close(&mut self, id: &str) -> anyhow::Result<()>;
    /// Steps the front tab, shown in `page`, one entry back or forward through
    /// its history, as the toolbar buttons do. Returns the input time, and for
    /// a step tandem covered with the entry's picture, the frame that showed it.
    fn history(&mut self, page: &mut Page, forward: bool) -> anyhow::Result<Opened>;
    /// The frame that showed a seen frame covering a page since `since`, as
    /// after a link click, if one did.
    fn covered(&mut self, since: f64) -> anyhow::Result<Option<f64>>;
}

/// tandem, through its instant driver.
pub(crate) struct Tandem {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
    /// Rest on an unloaded tab's row before the press, as a pointer does. Off,
    /// the press comes cold, as a keyboard switch does.
    hover: bool,
}

impl Tandem {
    /// Connects to the driver at `socket`, waiting for the app to listen.
    pub(crate) fn connect(socket: &Path, hover: bool) -> anyhow::Result<Self> {
        let deadline = Instant::now() + Duration::from_secs(20);
        let stream = loop {
            match UnixStream::connect(socket) {
                Ok(s) => break s,
                Err(error) if Instant::now() >= deadline => {
                    return Err(error).context("connecting to the instant driver");
                }
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        Ok(Self {
            writer: stream.try_clone()?,
            reader: BufReader::new(stream),
            hover,
        })
    }

    /// Sends one act and waits for its reply. Returns the input time, taken
    /// just before sending, and the reply's note.
    fn act(&mut self, line: &str) -> anyhow::Result<(f64, String)> {
        let input = drive::now_ms();
        writeln!(self.writer, "{line}")?;
        let mut reply = String::new();
        self.reader.read_line(&mut reply)?;
        let reply = reply.trim();
        match reply.split_once(' ') {
            Some(("ok", rest)) => {
                let note = rest.split_once(' ').map_or("", |(_, n)| n);
                Ok((input, note.to_owned()))
            }
            _ if reply == "ok" => Ok((input, String::new())),
            _ => bail!("the driver said {reply} to {line}"),
        }
    }
}

impl Hands for Tandem {
    fn typed(&mut self, url: &str) -> anyhow::Result<Opened> {
        self.act("open")?;
        let text = typed_text(url);
        for end in text.char_indices().map(|(i, c)| i + c.len_utf8()) {
            std::thread::sleep(TYPE_GAP);
            self.act(&format!("type {}", &text[..end]))?;
        }
        std::thread::sleep(THINK);
        let (input, note) = self.act("return")?;
        Ok(opened(input, &note))
    }

    fn select(&mut self, host: &str, _id: &str) -> anyhow::Result<f64> {
        Ok(self.act(&format!("select {host}"))?.0)
    }

    fn unload(&mut self, host: &str, _id: &str) -> anyhow::Result<()> {
        self.act(&format!("unload {host}"))?;
        Ok(())
    }

    fn return_unloaded(&mut self, host: &str, _url: &str) -> anyhow::Result<Opened> {
        if self.hover {
            self.act(&format!("hover {host}"))?;
            std::thread::sleep(ROW_REST);
        }
        let (input, note) = self.act(&format!("select {host}"))?;
        Ok(opened(input, &note))
    }

    fn close(&mut self, _id: &str) -> anyhow::Result<()> {
        self.act("close")?;
        Ok(())
    }

    fn history(&mut self, _page: &mut Page, forward: bool) -> anyhow::Result<Opened> {
        let (input, note) = self.act(if forward { "forward" } else { "back" })?;
        Ok(opened(input, &note))
    }

    fn covered(&mut self, since: f64) -> anyhow::Result<Option<f64>> {
        let (_, note) = self.act(&format!("covered {since:.3}"))?;
        Ok(opened(since, &note).frame)
    }
}

/// Chrome over DevTools. Its omnibox and tab strip are out of reach, so a typed
/// address is a new blank tab, a wait as long as the typing, then a navigation
/// marked typed. It gets no omnibox preconnect or prerender from the typing.
/// A tab it unloads is closed, and returning to it opens its address in a new
/// tab in front, which loads in a new renderer from the HTTP cache, as Chrome
/// reloads a discarded tab.
pub(crate) struct Chrome {
    /// The DevTools port.
    pub(crate) port: u16,
}

impl Hands for Chrome {
    fn typed(&mut self, url: &str) -> anyhow::Result<Opened> {
        let target = cdp::new_tab(self.port, "about:blank")?;
        let mut page = Page::attach(self.port, &target)?;
        let chars = u32::try_from(typed_text(url).chars().count()).unwrap_or(u32::MAX);
        std::thread::sleep(TYPE_GAP * chars + THINK);
        let input = drive::now_ms();
        page.call(
            "Page.navigate",
            json!({ "url": url, "transitionType": "typed" }),
        )?;
        Ok(Opened {
            input,
            ..Opened::default()
        })
    }

    fn select(&mut self, _host: &str, id: &str) -> anyhow::Result<f64> {
        let input = drive::now_ms();
        cdp::activate(self.port, id)?;
        Ok(input)
    }

    fn unload(&mut self, _host: &str, id: &str) -> anyhow::Result<()> {
        cdp::close(self.port, id)
    }

    fn return_unloaded(&mut self, _host: &str, url: &str) -> anyhow::Result<Opened> {
        // Its tab strip is out of reach, so the pointer's rest is only a wait.
        std::thread::sleep(ROW_REST);
        let input = drive::now_ms();
        cdp::new_tab(self.port, url)?;
        Ok(Opened {
            input,
            ..Opened::default()
        })
    }

    fn close(&mut self, id: &str) -> anyhow::Result<()> {
        cdp::close(self.port, id)
    }

    fn history(&mut self, page: &mut Page, forward: bool) -> anyhow::Result<Opened> {
        let input = drive::history(page, if forward { 1 } else { -1 })?;
        Ok(Opened {
            input,
            ..Opened::default()
        })
    }

    fn covered(&mut self, _since: f64) -> anyhow::Result<Option<f64>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_note_says_how_the_page_showed() {
        let o = opened(10.0, "frame 25.5");
        assert!(o.last_frame && !o.ahead);
        assert_eq!(o.frame, Some(25.5));
        assert!(opened(10.0, "ahead 12").ahead);
        assert_eq!(opened(10.0, "").frame, None);
    }

    #[test]
    fn an_address_is_typed_without_its_scheme_or_www() {
        assert_eq!(typed_text("https://www.bbc.co.uk/news"), "bbc.co.uk/news");
        assert_eq!(typed_text("https://go.dev/doc/"), "go.dev/doc/");
        assert_eq!(typed_text("lobste.rs/"), "lobste.rs/");
    }
}
