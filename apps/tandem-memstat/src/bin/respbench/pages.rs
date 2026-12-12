//! The page phase: the same input on the same pages in every browser, measured by
//! the same script.
//!
//! Each page opens in a new tab in front. Once it has loaded, the benchmark puts
//! tandem's own page timing script in it over DevTools, waits for it to settle,
//! scrolls it with the mouse wheel and presses scrolling keys, then reads what the
//! script saw. Input goes in through DevTools in every browser, tandem included,
//! so no browser gets a different path. No page is clicked, so no page navigates.

use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde_json::{Value, json};
use tandem_responsiveness::PageView;

use tandem_memstat::cdp::{self, Page};

/// tandem's page timing script, the one its human tabs run.
const SCRIPT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../crates/tandem-engine-cef/src/page_timing/timing.js"
));

/// Collects the script's reports in the page instead of sending them to tandem.
const COLLECT: &str = "globalThis.__tandemBenchViews = [];\
globalThis.__tandemPageTiming = (json) => globalThis.__tandemBenchViews.push(json);";

/// Asks the script for its report and returns everything it reported.
const READ: &str = "dispatchEvent(new Event('tandem-timing-flush'));\
JSON.stringify(globalThis.__tandemBenchViews || [])";

/// How long a page gets to load.
const LOAD_WAIT: Duration = Duration::from_secs(15);
/// The wait after loading and between inputs.
const SETTLE: Duration = Duration::from_millis(1000);
const BETWEEN: Duration = Duration::from_millis(150);

/// Keys pressed on every page, with their Windows and macOS key codes. Each scrolls
/// and none activates anything.
const KEYS: [(&str, i64, i64); 6] = [
    ("ArrowDown", 40, 125),
    ("ArrowDown", 40, 125),
    ("PageDown", 34, 121),
    ("ArrowUp", 38, 126),
    ("PageUp", 33, 116),
    ("ArrowDown", 40, 125),
];

/// How many wheel scrolls each page gets.
const WHEELS: usize = 6;

/// What one page did.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct PageResult {
    /// Its host, without `www.`.
    pub(crate) site: String,
    /// What the script saw, summed over its reports.
    pub(crate) view: PageView,
}

/// Waits for a page target not in `seen` to appear with a web page in it, then
/// measures it. A tab still on `about:blank` has not committed its page yet.
pub(crate) fn measure_next(
    port: u16,
    seen: &mut Vec<String>,
    wait: Duration,
) -> anyhow::Result<PageResult> {
    let deadline = Instant::now() + wait;
    let target = loop {
        let fresh = cdp::pages(port)
            .unwrap_or_default()
            .into_iter()
            .find(|t| !seen.contains(&t.id) && !t.socket.is_empty() && t.url.starts_with("http"));
        if let Some(target) = fresh {
            break target;
        }
        if Instant::now() >= deadline {
            bail!("no new tab appeared");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    seen.push(target.id.clone());
    let mut page = Page::attach(port, &target)?;
    wait_loaded(&mut page)?;
    let url = page
        .evaluate("location.href")?
        .as_str()
        .unwrap_or_default()
        .to_owned();
    page.evaluate(&format!("{COLLECT}\n{SCRIPT}"))
        .context("adding the timing script")?;
    std::thread::sleep(SETTLE);
    drive(&mut page)?;
    std::thread::sleep(SETTLE);
    let reports = page.evaluate(READ)?;
    Ok(PageResult {
        site: host(&url),
        view: sum(&reports)?,
    })
}

fn wait_loaded(page: &mut Page) -> anyhow::Result<()> {
    let deadline = Instant::now() + LOAD_WAIT;
    while Instant::now() < deadline {
        let ready = page.evaluate(
            "location.protocol.startsWith('http') && document.readyState === 'complete'",
        )?;
        if ready.as_bool() == Some(true) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // A page that never finishes loading still gets measured, as a person would
    // still scroll it.
    Ok(())
}

/// Scrolls with the wheel at the middle of the page, then presses the keys.
fn drive(page: &mut Page) -> anyhow::Result<()> {
    let size = page.evaluate("[innerWidth, innerHeight]")?;
    let (x, y) = (
        size[0].as_f64().unwrap_or(800.0) / 2.0,
        size[1].as_f64().unwrap_or(600.0) / 2.0,
    );
    for i in 0..WHEELS {
        let delta = if i < WHEELS / 2 { 360 } else { -240 };
        page.call(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": delta }),
        )?;
        std::thread::sleep(BETWEEN);
    }
    for (key, windows, mac) in KEYS {
        for kind in ["rawKeyDown", "keyUp"] {
            page.call(
                "Input.dispatchKeyEvent",
                json!({
                    "type": kind,
                    "key": key,
                    "code": key,
                    "windowsVirtualKeyCode": windows,
                    "nativeVirtualKeyCode": mac,
                }),
            )?;
        }
        std::thread::sleep(BETWEEN);
    }
    Ok(())
}

/// Sums the script's reports, a JSON array of JSON strings.
fn sum(reports: &Value) -> anyhow::Result<PageView> {
    let list: Vec<String> = serde_json::from_str(reports.as_str().unwrap_or("[]"))?;
    let mut total = PageView::default();
    // The script's first paint note and its load report carry no view.
    let is_view = |j: &&String| j.as_str() != "\"painted\"" && !j.starts_with("{\"load\"");
    for json in list.iter().filter(is_view) {
        let view: PageView = serde_json::from_str(json)?;
        total.count += view.count;
        total.interactions.extend(view.interactions);
        total.long_frames += view.long_frames;
        total.long_frame_max_ms = total.long_frame_max_ms.max(view.long_frame_max_ms);
        total.blocking_ms += view.blocking_ms;
    }
    Ok(total)
}

/// The host of `url`, without `www.`.
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_drop_www_paths_and_ports() {
        assert_eq!(host("https://www.bbc.com/news"), "bbc.com");
        assert_eq!(
            host("http://wiki.localhost:8123/article.html"),
            "wiki.localhost"
        );
    }

    #[test]
    fn reports_sum_into_one_view() -> anyhow::Result<()> {
        let reports = Value::String(
            r#"["{\"count\":3,\"interactions\":[40],\"long_frames\":1,\"long_frame_max_ms\":80,\"blocking_ms\":30}","{\"count\":2,\"interactions\":[],\"long_frames\":0,\"long_frame_max_ms\":0,\"blocking_ms\":0}"]"#
                .to_owned(),
        );
        let view = sum(&reports)?;
        assert_eq!(view.count, 5);
        assert_eq!(view.interactions, [40]);
        assert_eq!(view.long_frame_max_ms, 80);
        Ok(())
    }

    #[test]
    fn the_script_is_tandems() {
        assert!(SCRIPT.contains("__tandemPageTiming"));
        assert!(SCRIPT.contains("tandem-timing-flush"));
    }
}
