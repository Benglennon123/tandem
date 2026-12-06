//! Drives one tab over DevTools the same way in every browser: open a start
//! page, click a link as a person does, go back and forward, and wait for the
//! new page's first frame, read by the probe.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use serde_json::{Value, json};
use tandem_memstat::cdp::Page;

use crate::timing::{self, Reading, Shown};

/// The probe, run in every document before its own scripts.
const PROBE: &str = include_str!("probe.js");

/// Reads what the probe saw, with the page's clock.
const READ: &str = "(() => { const s = globalThis.__instant || {}; return {\
 now: performance.timeOrigin + performance.now(), url: location.href,\
 vis: document.visibilityState, fcp: s.fcp ?? null, shows: s.shows || [], unhides: s.unhides || [], marks: s.marks || [], nav: s.nav || null }; })()";

/// How long a page gets to show after the input.
pub(crate) const SHOW_WAIT: Duration = Duration::from_secs(5);
/// How long a page gets to finish loading before the next input.
const LOAD_WAIT: Duration = Duration::from_secs(3);
/// The pause after a page loads, as a person reads before acting.
const READ_PAUSE: Duration = Duration::from_millis(150);
/// Between polls of the page.
const POLL: Duration = Duration::from_millis(10);

/// The pointer's way to a link: moves 16 ms apart, then a hover, then the
/// button held, as a person clicks.
const MOVES: u32 = 6;
const MOVE_GAP: Duration = Duration::from_millis(16);
const HOVER: Duration = Duration::from_millis(120);
const HOLD: Duration = Duration::from_millis(100);

/// The benchmark's clock: ms since the epoch.
pub(crate) fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Puts the probe in every document the tab loads from now on, and in this one.
pub(crate) fn prepare(page: &mut Page) -> anyhow::Result<()> {
    page.call("Page.enable", json!({}))?;
    page.call(
        "Page.addScriptToEvaluateOnNewDocument",
        json!({ "source": PROBE }),
    )?;
    page.evaluate(PROBE).context("adding the probe")?;
    // Counts pages the browser loads ahead, from Chromium's own reports.
    page.keep_events();
    let _ = page.call("Preload.enable", json!({}));
    Ok(())
}

/// Pages loaded ahead and pages opened from them since the last call, from the
/// `Preload` events the browser sent. Takes the page's kept events.
pub(crate) fn ahead_since(page: &mut Page) -> (usize, usize) {
    let statuses = page.take_events().into_iter().filter_map(|e| {
        let method = e["method"].as_str()?;
        let preload = matches!(
            method,
            "Preload.prefetchStatusUpdated" | "Preload.prerenderStatusUpdated"
        );
        preload.then(|| e["params"]["status"].as_str().map(str::to_owned))?
    });
    timing::count_ahead(statuses)
}

/// One read of the probe, with the page clock's offset from ours.
fn read(page: &mut Page) -> anyhow::Result<(Reading, f64)> {
    let sent = now_ms();
    let value = page.evaluate(READ)?;
    let received = now_ms();
    let reading: Reading = serde_json::from_value(value).context("reading the probe")?;
    let offset = timing::offset(reading.now, sent, received);
    Ok((reading, offset))
}

/// Waits for the first frame of a new page after `input`. Returns it with the
/// last reading and its clock offset.
pub(crate) fn wait_shown(
    page: &mut Page,
    input: f64,
) -> anyhow::Result<(Option<Shown>, Reading, f64)> {
    let deadline = Instant::now() + SHOW_WAIT;
    let mut last = (Reading::default(), 0.0);
    while Instant::now() < deadline {
        // While the page commits, its context may be gone for a moment.
        if let Ok((reading, offset)) = read(page) {
            if let Some(shown) = timing::shown(&reading, offset, input) {
                return Ok((Some(shown), reading, offset));
            }
            last = (reading, offset);
        }
        std::thread::sleep(POLL);
    }
    Ok((None, last.0, last.1))
}

/// Waits for the page to finish loading, then pauses as a person reading.
pub(crate) fn settle(page: &mut Page) {
    let deadline = Instant::now() + LOAD_WAIT;
    while Instant::now() < deadline {
        let done = page
            .evaluate("document.readyState === 'complete'")
            .is_ok_and(|v| v.as_bool() == Some(true));
        if done {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    std::thread::sleep(READ_PAUSE);
}

/// Opens `url` in the tab, as typed, without timing it. Returns the input time.
pub(crate) fn open(page: &mut Page, url: &str) -> anyhow::Result<f64> {
    let input = now_ms();
    page.call(
        "Page.navigate",
        json!({ "url": url, "transitionType": "typed" }),
    )?;
    Ok(input)
}

/// Finds the first visible link matching `selector` that leads elsewhere,
/// scrolls it into the middle of the view, and returns where to click it.
fn locate(page: &mut Page, selector: &str) -> anyhow::Result<(f64, f64, String)> {
    let script = format!(
        r#"(() => {{
  const here = location.href.split('#')[0];
  const why = [];
  for (const a of document.querySelectorAll({sel})) {{
    if (!a.href || !a.href.startsWith('http') || a.href.split('#')[0] === here) continue;
    if (a.target && a.target !== '_self') continue;
    if (!a.getClientRects().length) continue;
    a.scrollIntoView({{ block: 'center', inline: 'nearest', behavior: 'instant' }});
    const r = a.getClientRects()[0];
    if (r.width < 2 || r.height < 2) continue;
    const x = r.left + r.width / 2, y = r.top + r.height / 2;
    const hit = document.elementFromPoint(x, y);
    if (!hit || !(hit === a || a.contains(hit))) {{
      if (why.length < 3) why.push(`covered by ${{hit ? hit.tagName + '.' + hit.className : 'nothing'}} at ${{Math.round(x)}},${{Math.round(y)}}`);
      continue;
    }}
    return {{ x, y, href: a.href }};
  }}
  const n = document.querySelectorAll({sel}).length;
  return {{ why: why.join('; ') || `none of ${{n}} matches on ${{location.href}}, ${{document.title}}` }};
}})()"#,
        sel = serde_json::to_string(selector)?
    );
    let found = page.evaluate(&script)?;
    if let Some(why) = found["why"].as_str() {
        bail!("no visible link matches {selector}: {why}");
    }
    let num = |v: &Value| v.as_f64().unwrap_or_default();
    Ok((
        num(&found["x"]),
        num(&found["y"]),
        found["href"].as_str().unwrap_or_default().to_owned(),
    ))
}

fn mouse(page: &mut Page, kind: &str, x: f64, y: f64) -> anyhow::Result<()> {
    let (button, count) = if kind == "mouseMoved" {
        ("none", 0)
    } else {
        ("left", 1)
    };
    page.call(
        "Input.dispatchMouseEvent",
        json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": count }),
    )?;
    Ok(())
}

/// Clicks the link `selector` finds as a person does: the pointer moves to it,
/// hovers, presses and lets go 100 ms later. Returns the link's address and the
/// time the button went up, which is when the click asks for the page.
pub(crate) fn click_link(page: &mut Page, selector: &str) -> anyhow::Result<(String, f64)> {
    let (x, y, href) = locate(page, selector)?;
    // Let the scroll settle before the pointer moves.
    std::thread::sleep(Duration::from_millis(100));
    let (x0, y0) = ((x - 120.0).max(1.0), (y + 80.0).max(1.0));
    for i in 1..=MOVES {
        let f = f64::from(i) / f64::from(MOVES);
        mouse(page, "mouseMoved", x0 + (x - x0) * f, y0 + (y - y0) * f)?;
        std::thread::sleep(MOVE_GAP);
    }
    std::thread::sleep(HOVER);
    mouse(page, "mousePressed", x, y)?;
    std::thread::sleep(HOLD);
    let input = now_ms();
    mouse(page, "mouseReleased", x, y)?;
    Ok((href, input))
}

/// Goes `delta` steps through the tab's history, as the back and forward
/// buttons do. Returns the input time.
pub(crate) fn history(page: &mut Page, delta: i64) -> anyhow::Result<f64> {
    let list = page.call("Page.getNavigationHistory", json!({}))?;
    let current = list["currentIndex"].as_i64().unwrap_or_default();
    let entries = list["entries"].as_array().cloned().unwrap_or_default();
    let target = usize::try_from(current + delta)
        .ok()
        .and_then(|i| entries.get(i))
        .context("no history entry that way")?;
    let id = target["id"].as_i64().unwrap_or_default();
    let input = now_ms();
    page.call("Page.navigateToHistoryEntry", json!({ "entryId": id }))?;
    Ok(input)
}
