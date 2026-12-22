//! The instant benchmark's driver: works the chrome from a socket, for timing the
//! command bar and returning to tabs in a background run.
//!
//! With `TANDEM_INSTANT_DRIVER` naming a socket path, the first window listens
//! there for one client. Each line it sends is one act, run on the main thread
//! inside an input stamp, through the same model path as the human's shortcut or
//! click, so the chrome times it to its frame as theirs. Nothing is simulated at
//! the OS level and focus is never taken. After each act the driver writes one
//! line back: `ok <epoch ms>` with the time the act ran, or `err <why>`. A
//! Return that opened the page loaded ahead replies `ok <epoch ms> ahead <frame
//! epoch ms>`, with the frame that showed it: that page painted while hidden, so
//! the page itself cannot tell when it came on screen. A select that covered a
//! tab loading again with its last frame replies `ok <epoch ms> frame <frame
//! epoch ms>` the same way, as does a Return that covered the page with its
//! picture, and a `back` or `forward` that covered the tab with the entry's
//! ghost.
//!
//! `covered <epoch ms>` asks whether a seen frame covered a page since that
//! time, as after a link click sent over DevTools. It replies `ok <epoch ms>
//! frame <frame epoch ms>` with the frame that showed the cover, or `ok <epoch
//! ms>` if none did.
//!
//! Acts: `open` opens the command bar for a new tab, `type <text>` sets its input
//! as typing does, `return` picks the top row, `escape` closes the bar, `select
//! <text>` brings the first tab whose URL contains `<text>` to the front, as
//! clicking its row does, `unload <text>` unloads that tab as idle unloading
//! does, `hover <text>` rests the pointer on that tab's row, `close` closes the
//! front tab, and `back` and `forward` step the front tab through its history,
//! as the toolbar buttons and their shortcuts do. `away` and `here` do what
//! another app, then tandem, coming in front does. A select of a tab that loaded
//! again under the resting pointer replies `ok <epoch ms>
//! ahead <frame epoch ms>`.
//!
//! The demo recording (`scripts/demo/`) also works the chrome as a pointer
//! would. See [`pointer`]: `where <text>` replies `ok <epoch ms> at <x> <y>` with
//! the middle of the first tab row whose URL contains `<text>`, or of the
//! approval's Allow button for `where allow`. `move <x> <y>`, `down <x> <y>` and
//! `up <x> <y>` send a pointer event to the chrome view under that window point.
//! `drag <x> <y>` moves a pressed row there, over the page or anywhere else, and
//! `cancel` ends its drag as Escape does.
//! Window points start at the top left of the window's content.

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use objc2_foundation::NSProcessInfo;
use tandem_responsiveness::recorder;

use crate::model::UnloadReason;

use super::*;

mod pointer;

/// The variable naming the socket.
const DRIVER_VAR: &str = "TANDEM_INSTANT_DRIVER";

/// One act the benchmark asks for.
#[derive(Debug, Clone, PartialEq)]
enum Act {
    Open,
    Type(String),
    Return,
    Escape,
    Select(String),
    Unload(String),
    Hover(String),
    Close,
    Back,
    Forward,
    Away,
    Here,
    Covered(f64),
    Where(String),
    Pointer(Pointer, f64, f64),
    Cancel,
}

/// Reads one line of the protocol. None for a line it does not know.
fn parse(line: &str) -> Option<Act> {
    let line = line.trim_end_matches(['\r', '\n']);
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    let needs = |rest: &str| (!rest.is_empty()).then(|| rest.to_owned());
    Some(match word {
        "open" => Act::Open,
        "type" => Act::Type(rest.to_owned()),
        "return" => Act::Return,
        "escape" => Act::Escape,
        "select" => Act::Select(needs(rest)?),
        "unload" => Act::Unload(needs(rest)?),
        "hover" => Act::Hover(needs(rest)?),
        "close" => Act::Close,
        "back" => Act::Back,
        "forward" => Act::Forward,
        "away" => Act::Away,
        "here" => Act::Here,
        "covered" => Act::Covered(rest.trim().parse().ok()?),
        "where" => Act::Where(needs(rest)?),
        "move" => pointer::parse(Pointer::Moved, rest)?,
        "down" => pointer::parse(Pointer::Down, rest)?,
        "drag" => pointer::parse(Pointer::Dragged, rest)?,
        "up" => pointer::parse(Pointer::Up, rest)?,
        "cancel" => Act::Cancel,
        _ => return None,
    })
}

/// Starts the driver for `controller`'s window if `TANDEM_INSTANT_DRIVER` is set.
pub(crate) fn schedule_from_env(controller: &ChromeController) {
    let Some(path) = std::env::var_os(DRIVER_VAR).map(PathBuf::from) else {
        return;
    };
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(error) => {
            tracing::warn!(%error, "instant driver socket unavailable");
            return;
        }
    };
    tracing::info!(path = %path.display(), "instant driver listening");
    let weak = Weak::from(controller);
    crate::mac::main_queue::spawn(
        "tandem-instant-driver",
        move || {
            let stream = listener.accept().ok()?.0;
            let writer = stream.try_clone().ok()?;
            Some((BufReader::new(stream), writer))
        },
        move |conn| {
            if let Some((reader, writer)) = conn {
                next(weak, reader, writer);
            }
        },
    );
}

/// Reads the next line off the main thread, then runs it on the main thread.
fn next(controller: Weak<ChromeController>, mut reader: BufReader<UnixStream>, writer: UnixStream) {
    crate::mac::main_queue::spawn(
        "tandem-instant-driver",
        move || {
            let mut line = String::new();
            let read = reader.read_line(&mut line).unwrap_or(0);
            (reader, (read > 0).then_some(line))
        },
        move |(reader, line)| {
            let Some(line) = line else {
                tracing::info!("instant driver done");
                return;
            };
            let Some(this) = controller.load() else {
                return;
            };
            let (reply, frame) = match parse(&line) {
                Some(act) => run(&this, &act),
                None => (format!("err unknown act {}", line.trim()), None),
            };
            drop(this);
            reply_after_frame(controller, reader, writer, reply, frame);
        },
    );
}

/// How long a reply waits for the frame that shows its act, in seconds of
/// uptime. Bounded by time, not by polls: in a background run macOS throttles
/// the app's timers, and a 2 ms sleep can take 100 ms.
const FRAME_WAIT: f64 = 0.5;

/// Between looks at the last frame.
const FRAME_POLL: std::time::Duration = std::time::Duration::from_millis(2);

/// What a reply waiting for its act's frame does next.
#[derive(Debug, Clone, Copy, PartialEq)]
enum FrameWait {
    /// No frame yet and time left: look again.
    Poll,
    /// A frame showed the act, at this epoch ms.
    Shown(f64),
    /// No frame came in [`FRAME_WAIT`]: reply without one.
    Missed,
}

/// Whether the frame at `last` uptime, read at `now` uptime, showed an act
/// input at `uptime` and `epoch` ms.
fn frame_wait(last: f64, now: f64, (uptime, epoch): (f64, f64)) -> FrameWait {
    if last > uptime {
        FrameWait::Shown(epoch + (last - uptime) * 1000.0)
    } else if now - uptime < FRAME_WAIT {
        FrameWait::Poll
    } else {
        FrameWait::Missed
    }
}

/// True while the main display sleeps. No frame reaches the screen then, so a
/// reply waiting for one would only poll for [`FRAME_WAIT`], about 250 times,
/// each on a new thread with a hop to the main thread. In an overnight run
/// with the display off that polling cost more CPU than the cover it waited
/// on, and landed on the live page's first paint. See
/// `docs/research/instant-everything/picture-cost.md`.
fn display_asleep() -> bool {
    use objc2_core_graphics::{CGDisplayIsAsleep, CGMainDisplayID};
    CGDisplayIsAsleep(CGMainDisplayID())
}

/// Sends `reply`, once a frame after `frame` (input uptime and epoch ms) showed,
/// with that frame's time, then reads the next act. With the display asleep it
/// replies at once, without a frame.
fn reply_after_frame(
    controller: Weak<ChromeController>,
    reader: BufReader<UnixStream>,
    mut writer: UnixStream,
    mut reply: String,
    frame: Option<(f64, f64)>,
) {
    if let Some(input) = frame.filter(|_| !display_asleep()) {
        let last = crate::mac::frame_watch::last_frame();
        let now = NSProcessInfo::processInfo().systemUptime();
        match frame_wait(last, now, input) {
            FrameWait::Poll => {
                crate::mac::main_queue::spawn(
                    "tandem-instant-driver",
                    || std::thread::sleep(FRAME_POLL),
                    move |()| reply_after_frame(controller, reader, writer, reply, frame),
                );
                return;
            }
            FrameWait::Shown(at) => reply.push_str(&format!(" {at:.3}")),
            FrameWait::Missed => {
                tracing::debug!(%reply, last, input = input.0, "no frame showed the act");
            }
        }
    }
    if writeln!(writer, "{reply}").is_err() {
        return;
    }
    next(controller, reader, writer);
}

/// The reply to `covered <since>`, asked at `at` epoch ms and `uptime`: the
/// frame that showed the last seen frame cover, if it was made since `since`.
fn covered_since(since: f64, at: f64, uptime: f64) -> String {
    let epoch = |t: f64| at - (uptime - t) * 1000.0;
    match crate::mac::cover_watch::last_cover() {
        Some((made, Some(frame))) if epoch(made) >= since => {
            format!("ok {at:.3} frame {:.3}", epoch(frame))
        }
        _ => format!("ok {at:.3}"),
    }
}

/// Milliseconds since the epoch.
fn epoch_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Runs `act` as an input stamped now. Returns the reply line, and the input's
/// uptime and epoch ms when the reply waits for the frame that shows it.
fn run(this: &ChromeController, act: &Act) -> (String, Option<(f64, f64)>) {
    tracing::debug!(?act, "instant driver");
    let at = epoch_ms();
    let uptime = NSProcessInfo::processInfo().systemUptime();
    if let Act::Covered(since) = act {
        return (covered_since(*since, at, uptime), None);
    }
    if let Some(reply) = pointer::run(this, act) {
        return (reply.replace("{at}", &format!("{at:.3}")), None);
    }
    let covers = crate::mac::page_veil::frame_covers();
    let done = recorder::with_input(uptime, || {
        this.with_state(|s| match act {
            Act::Open => {
                s.perform(Command::NewTab);
                Ok("")
            }
            Act::Type(text) => {
                s.driver_type(text);
                Ok("")
            }
            Act::Return => {
                let ahead = s.ahead.tab();
                s.driver_key(sel!(insertNewline:));
                let used = ahead.is_some_and(|t| s.browser.tab(t).is_some());
                Ok(if used { " ahead" } else { "" })
            }
            Act::Escape => {
                s.driver_key(sel!(cancelOperation:));
                Ok("")
            }
            Act::Select(text) => {
                let covers = crate::mac::page_veil::frame_covers();
                let ahead = s.driver_tab(text).ok() == s.tab_ahead.loaded();
                s.driver_select(text)?;
                let covered = crate::mac::page_veil::frame_covers() > covers;
                Ok(if ahead {
                    " ahead"
                } else if covered {
                    " frame"
                } else {
                    ""
                })
            }
            Act::Unload(text) => s.driver_unload(text).map(|()| ""),
            Act::Hover(text) => {
                let tab = s.driver_tab(text)?;
                s.aim_tab_ahead(Some(SidebarHit::Item(SidebarItem::Tab(tab))));
                Ok("")
            }
            Act::Close => {
                s.perform(Command::CloseTab);
                Ok("")
            }
            Act::Back => {
                s.perform(Command::Back);
                // A step under the entry's ghost shows in the chrome's next
                // frame, which no chrome action times.
                if crate::mac::page_veil::frame_covers() > covers {
                    s.frames.wake(&s.ui.root);
                }
                Ok("")
            }
            Act::Forward => {
                s.perform(Command::Forward);
                // A step under the entry's ghost shows in the chrome's next
                // frame, which no chrome action times.
                if crate::mac::page_veil::frame_covers() > covers {
                    s.frames.wake(&s.ui.root);
                }
                Ok("")
            }
            Act::Away => {
                s.pip_app_left();
                Ok("")
            }
            Act::Here => {
                s.pip_app_returned();
                Ok("")
            }
            Act::Cancel => match s.cancel_drag() {
                true => Ok(""),
                false => Err("no drag to cancel".to_owned()),
            },
            Act::Covered(_) | Act::Where(_) | Act::Pointer(..) => Ok(""),
        })
    });
    this.flush_requests();
    this.feed_command();
    // A Return whose page opened under its picture, or a history step under
    // the entry's ghost.
    let covered = crate::mac::page_veil::frame_covers() > covers;
    let done = done.map(|done| {
        done.map(|note| match note {
            "" if matches!(act, Act::Return | Act::Back | Act::Forward) && covered => " frame",
            note => note,
        })
    });
    match done {
        Some(Ok(note)) => {
            let frame = (!note.is_empty()).then_some((uptime, at));
            (format!("ok {at:.3}{note}"), frame)
        }
        Some(Err(why)) => (format!("err {why}"), None),
        None => ("err busy".to_owned(), None),
    }
}

impl State {
    /// Sets the command bar's input as typing would.
    fn driver_type(&mut self, text: &str) {
        if !self.command.is_open() {
            return;
        }
        self.ui
            .command
            .field
            .setStringValue(&NSString::from_str(text));
        self.command_text_changed();
    }

    /// Sends the command bar a key, as its text field does.
    fn driver_key(&mut self, selector: Sel) {
        self.command_key(selector);
    }

    /// The first tab in the active window whose URL contains `text`.
    fn driver_tab(&self, text: &str) -> Result<TabId, String> {
        self.browser
            .tabs()
            .find(|t| t.url.contains(text))
            .map(|t| t.id)
            .ok_or_else(|| format!("no tab at {text}"))
    }

    /// Brings the tab at `text` to the front, as clicking its row does.
    fn driver_select(&mut self, text: &str) -> Result<(), String> {
        let tab = self.driver_tab(text)?;
        self.browser.activate(tab).map_err(|e| format!("{e:?}"))?;
        self.render(0.0);
        Ok(())
    }

    /// Unloads the tab at `text`, as idle unloading does.
    fn driver_unload(&mut self, text: &str) -> Result<(), String> {
        let tab = self.driver_tab(text)?;
        if self.unload_now(tab, UnloadReason::Idle) {
            Ok(())
        } else {
            Err(format!("tab at {text} cannot unload"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_read_as_acts() {
        assert_eq!(parse("open\n"), Some(Act::Open));
        assert_eq!(parse("type go.dev\n"), Some(Act::Type("go.dev".into())));
        assert_eq!(parse("type \n"), Some(Act::Type(String::new())));
        assert_eq!(parse("select bbc.co"), Some(Act::Select("bbc.co".into())));
        assert_eq!(parse("unload x y"), Some(Act::Unload("x y".into())));
        assert_eq!(parse("hover x"), Some(Act::Hover("x".into())));
        assert_eq!(parse("covered 12.5"), Some(Act::Covered(12.5)));
        assert_eq!(parse("back"), Some(Act::Back));
        assert_eq!(parse("forward\n"), Some(Act::Forward));
        assert_eq!(parse("away"), Some(Act::Away));
        assert_eq!(parse("here"), Some(Act::Here));
        assert_eq!(
            parse("where github.com"),
            Some(Act::Where("github.com".into()))
        );
        assert_eq!(
            parse("down 120 345.5\n"),
            Some(Act::Pointer(Pointer::Down, 120.0, 345.5))
        );
        assert_eq!(parse("move 1"), None);
        assert_eq!(parse("where"), None);
        assert_eq!(parse("covered x"), None);
        assert_eq!(parse("select"), None);
        assert_eq!(parse("jump"), None);
    }

    #[test]
    fn a_reply_waits_for_its_frame_a_bounded_time() {
        let input = (100.0, 5_000.0);
        assert_eq!(frame_wait(99.0, 100.1, input), FrameWait::Poll);
        assert_eq!(
            frame_wait(100.015_625, 100.02, input),
            FrameWait::Shown(5_015.625)
        );
        // However few polls ran, as when a background app's timers are throttled.
        assert_eq!(
            frame_wait(100.0, 100.0 + FRAME_WAIT, input),
            FrameWait::Missed
        );
        assert_eq!(frame_wait(100.25, 130.0, input), FrameWait::Shown(5_250.0));
    }
}
