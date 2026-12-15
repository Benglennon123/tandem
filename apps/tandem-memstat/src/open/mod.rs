//! Opens a run's tabs after the first, on the schedule, in a browser driven from
//! outside: a Chromium browser over DevTools, Firefox and Zen over WebDriver BiDi,
//! Ardia through its `ardia` command. Each tab opens in front, so it is on screen until the next, as tandem's launch
//! tabs are. tandem paces its own (`TANDEM_LAUNCH_TAB_GAP_MS`).

mod ardia;
mod bidi;
mod devtools;

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};

/// How long a browser gets to start its remote control.
const READY_WAIT: Duration = Duration::from_secs(30);

/// How the benchmark reaches a browser's tabs.
#[derive(Debug, Clone)]
pub enum Driver {
    /// Chromium's DevTools HTTP endpoints on this port.
    Devtools(u16),
    /// WebDriver BiDi on this port, for Firefox and Zen.
    Bidi(u16),
    /// Ardia's `ardia` command, for the Ardia on this data folder.
    Ardia(PathBuf),
}

impl Driver {
    /// Whether the driver opens the first tab too. Every other browser gets the
    /// first URL at launch, but Ardia puts a launch URL in Little Ardia.
    pub fn opens_first_tab(&self) -> bool {
        matches!(self, Driver::Ardia(_))
    }
}

/// A free local port for a browser's remote control.
pub fn free_port() -> anyhow::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").context("finding a free port")?;
    Ok(listener.local_addr()?.port())
}

/// Opens `urls` in order, waiting `gaps[i]` before the `i`th, timed from when the
/// browser answers. Stops early when `stop` is set.
pub fn open_tabs(
    driver: &Driver,
    urls: &[String],
    gaps: &[Duration],
    stop: &Arc<AtomicBool>,
    activate: bool,
) -> anyhow::Result<()> {
    let mut opener = match driver {
        Driver::Devtools(port) => {
            ready(stop, || devtools::ready(*port))?;
            Opener::Devtools(*port, activate)
        }
        Driver::Bidi(port) => Opener::Bidi(ready(stop, || bidi::Session::connect(*port))?),
        // Ardia shows a tab in front of its window without activating the app.
        Driver::Ardia(dir) => Opener::Ardia(ready(stop, || ardia::Ardia::connect(dir))?),
    };
    let start = Instant::now();
    let mut at = Duration::ZERO;
    for (url, gap) in urls.iter().zip(gaps) {
        at += *gap;
        if !sleep_until(start + at, stop) {
            return Ok(());
        }
        opener.open(url).with_context(|| format!("opening {url}"))?;
    }
    Ok(())
}

/// Minimizes the browser's window, as a person sends it to the Dock. Only
/// Chromium browsers can be asked to from outside.
pub fn minimize(driver: &Driver) -> anyhow::Result<()> {
    match driver {
        Driver::Devtools(port) => devtools::minimize(*port),
        Driver::Bidi(_) => bail!("Firefox and Zen cannot be minimized from outside"),
        Driver::Ardia(_) => bail!("Ardia cannot be minimized from outside"),
    }
}

/// Where an off screen window goes, as `--window-position` puts it.
pub const OFF_SCREEN: (i64, i64) = (-32000, -32000);

/// Waits for a Chromium browser's remote control, then moves its window to
/// [`OFF_SCREEN`] if the browser clamped it back on screen. Returns where it
/// was. Firefox and Zen cannot be moved from outside, and Ardia keeps its
/// window on a display.
pub fn keep_off_screen(driver: &Driver, stop: &AtomicBool) -> anyhow::Result<(i64, i64)> {
    match driver {
        Driver::Devtools(port) => {
            ready(stop, || devtools::ready(*port))?;
            devtools::move_to(*port, OFF_SCREEN.0, OFF_SCREEN.1)
        }
        Driver::Bidi(_) => bail!("Firefox and Zen cannot be moved from outside"),
        Driver::Ardia(_) => bail!("Ardia keeps its window on a display, so it runs hidden"),
    }
}

/// A browser ready to take tabs.
enum Opener {
    Devtools(u16, bool),
    Bidi(bidi::Session),
    Ardia(ardia::Ardia),
}

impl Opener {
    fn open(&mut self, url: &str) -> anyhow::Result<()> {
        match self {
            Opener::Devtools(port, activate) => devtools::open(*port, url, *activate),
            Opener::Bidi(session) => session.open(url),
            Opener::Ardia(ardia) => ardia.open(url),
        }
    }
}

/// Tries `connect` until it works, the wait runs out or `stop` is set.
fn ready<T>(
    stop: &AtomicBool,
    mut connect: impl FnMut() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let deadline = Instant::now() + READY_WAIT;
    loop {
        match connect() {
            Ok(value) => return Ok(value),
            Err(error) if Instant::now() >= deadline || stop.load(Ordering::Relaxed) => {
                return Err(error.context("the browser's remote control never answered"));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// Sleeps until `when`, in short naps so `stop` is seen. False if stopped.
fn sleep_until(when: Instant, stop: &AtomicBool) -> bool {
    loop {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let now = Instant::now();
        if now >= when {
            return true;
        }
        std::thread::sleep((when - now).min(Duration::from_millis(250)));
    }
}
