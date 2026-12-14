//! Fast scrolls one page over DevTools while Chromium traces its frames, and
//! counts the frames that showed blank tiles. Runs only after the page's probe
//! finished, so the probe's own timing never has DevTools attached.

use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tandem_memstat::cdp::{self, Page};
use tandem_memstat::ws::Socket;

use crate::tiles::{self, Tiles};

/// Gesture speeds in px a second: a quick flick and a fling, as a person
/// skimming a long page does.
const SPEEDS: [u32; 2] = [3000, 8000];

/// Gestures at each speed.
const REPS: usize = 2;

/// The farthest each gesture scrolls, in px. Shorter pages scroll to the end.
const DISTANCE: u64 = 15_000;

/// A page shorter than this has nothing to fast scroll.
const SHORTEST: u64 = 1_000;

/// The pause at the top before each gesture, so tiles near the top are ready
/// and each gesture starts alike.
const SETTLE: Duration = Duration::from_millis(1_000);

/// The wait after each gesture, so the wheel scroll sequence ends and reports.
const TAIL: Duration = Duration::from_millis(1_000);

/// How long a page may take to finish loading.
const LOAD: Duration = Duration::from_secs(15);

/// The most time one page's gestures can take, for pacing the tabs: the
/// longest gestures, on a page of [`DISTANCE`], with their pauses and traces.
pub(crate) const BUDGET: Duration = Duration::from_secs(35);

/// One page's fast scrolls.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PageTiles {
    /// The page's host, such as `photos.localhost`.
    pub(crate) host: String,
    /// How far each gesture scrolled, in px.
    pub(crate) distance: u64,
    /// Every gesture's frames together.
    pub(crate) tiles: Tiles,
    /// Whether the trace buffer filled, so some reports may be missing.
    pub(crate) data_lost: bool,
}

/// Fast scrolls the page at `host` in the browser on DevTools `port`.
pub(crate) fn check(port: u16, host: &str) -> anyhow::Result<PageTiles> {
    let target = cdp::pages(port)?
        .into_iter()
        .rev()
        .find(|t| crate::run::host(&t.url) == Some(host))
        .with_context(|| format!("no tab for {host}"))?;
    let mut page = Page::attach(port, &target)?;
    wait_loaded(&mut page)?;
    let height = page
        .evaluate("document.scrollingElement.scrollHeight - innerHeight")?
        .as_f64()
        .unwrap_or(0.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let distance = (height.max(0.0) as u64).min(DISTANCE);
    if distance < SHORTEST {
        bail!("{host} is too short to fast scroll ({distance} px)");
    }
    let mut browser = cdp::browser(port)?;
    let mut tiles = Tiles::default();
    let mut data_lost = false;
    let mut next = 1;
    for speed in SPEEDS {
        for _ in 0..REPS {
            page.evaluate("window.scrollTo({ top: 0, behavior: 'instant' })")?;
            std::thread::sleep(SETTLE);
            let (one, lost) = traced(&mut browser, &mut next, || {
                page.call(
                    "Input.synthesizeScrollGesture",
                    json!({
                        "x": 400,
                        "y": 400,
                        "yDistance": -i64::try_from(distance).unwrap_or(i64::MAX),
                        "speed": speed,
                        "gestureSourceType": "mouse",
                        "preventFling": true,
                    }),
                )?;
                std::thread::sleep(TAIL);
                Ok(())
            })?;
            tracing::debug!(host, speed, ?one, "fast scroll");
            tiles.add(one);
            data_lost |= lost;
        }
    }
    Ok(PageTiles {
        host: host.to_owned(),
        distance,
        tiles,
        data_lost,
    })
}

/// Waits for the page to finish loading, and for a fixture that builds itself,
/// such as `gallery.html`, to clear `window.building`.
fn wait_loaded(page: &mut Page) -> anyhow::Result<()> {
    let deadline = Instant::now() + LOAD;
    while page.evaluate("document.readyState === 'complete' && !window.building")? != true {
        if Instant::now() >= deadline {
            bail!("the page did not finish loading");
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}

/// Runs `act` inside a `benchmark` trace and tallies its wheel scrolls. Also
/// says whether the trace lost data.
fn traced(
    browser: &mut Socket,
    next: &mut u64,
    act: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<(Tiles, bool)> {
    // `FrameSequenceTrackerV3` is in `cc,benchmark`, so `benchmark` alone turns
    // it on with the least else.
    command(
        browser,
        next,
        "Tracing.start",
        json!({
            "transferMode": "ReportEvents",
            "traceConfig": {
                "recordMode": "recordUntilFull",
                "includedCategories": ["benchmark"],
                "excludedCategories": ["*"],
            },
        }),
    )?;
    let acted = act();
    let id = send(browser, next, "Tracing.end", json!({}))?;
    let mut tiles = Tiles::default();
    let mut lost = false;
    let mut replied = false;
    let mut complete = false;
    let deadline = Instant::now() + Duration::from_secs(60);
    while !(replied && complete) {
        let wait = deadline.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            bail!("the trace never completed");
        }
        let Some(text) = browser.receive_within(wait)? else {
            continue;
        };
        // Skip the bulk of the trace without parsing it.
        if text.contains("Tracing.dataCollected") && !text.contains(tiles::EVENT) {
            continue;
        }
        let message: Value = serde_json::from_str(&text).context("reading the trace")?;
        if message["id"].as_u64() == Some(id) {
            if let Some(error) = message.get("error") {
                bail!("Tracing.end: {error}");
            }
            replied = true;
        }
        match message["method"].as_str() {
            Some("Tracing.dataCollected") => {
                if let Some(events) = message["params"]["value"].as_array() {
                    tiles.add(tiles::tally(events));
                }
            }
            Some("Tracing.tracingComplete") => {
                complete = true;
                lost = message["params"]["dataLossOccurred"].as_bool() == Some(true);
            }
            _ => {}
        }
    }
    acted?;
    Ok((tiles, lost))
}

/// Sends `method` on the browser socket and waits for its reply.
fn command(
    socket: &mut Socket,
    next: &mut u64,
    method: &str,
    params: Value,
) -> anyhow::Result<Value> {
    let id = send(socket, next, method, params)?;
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        let reply: Value = serde_json::from_str(&socket.receive()?)?;
        if reply["id"].as_u64() == Some(id) {
            if let Some(error) = reply.get("error") {
                bail!("{method}: {error}");
            }
            return Ok(reply["result"].clone());
        }
    }
    bail!("{method}: no reply")
}

/// Sends `method` on the browser socket and returns its id.
fn send(socket: &mut Socket, next: &mut u64, method: &str, params: Value) -> anyhow::Result<u64> {
    let id = *next;
    *next += 1;
    socket.send(&json!({ "id": id, "method": method, "params": params }).to_string())?;
    Ok(id)
}
