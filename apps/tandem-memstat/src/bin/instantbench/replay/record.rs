//! Records the live sites once: Chrome visits each in the background, as a run
//! does, with the network watched over DevTools and every response kept.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use base64::Engine as _;
use serde_json::{Value, json};
use tandem_memstat::browser::Browser;
use tandem_memstat::cdp::Page;

use super::archive::{Archive, Entry, keep_header};
use crate::drive;
use crate::run;
use crate::sites::Site;

/// Bodies larger than this are kept empty: video and the like, which no page
/// needs for its first paint.
const MAX_BODY: usize = 8 << 20;
/// How long a page gets to load while recording, and the wait after, for late
/// requests.
const LOAD_WAIT: Duration = Duration::from_secs(15);
const LATE: Duration = Duration::from_secs(2);

/// Records every site into the archive in `dir`, keeping what it held for
/// other sites.
pub(crate) fn record(chrome: &Browser, sites: &[Site], dir: &Path) -> anyhow::Result<()> {
    let bodies = dir.join("bodies");
    std::fs::create_dir_all(&bodies)?;
    let mut archive = Archive::read(dir).unwrap_or_default();
    let first = sites.first().context("no sites")?;
    let started = run::start(chrome, &first.start, &[], None)?;
    let result = (|| -> anyhow::Result<()> {
        let mut page = run::first_page(started.port)?;
        page.keep_events();
        page.call(
            "Network.enable",
            json!({ "maxTotalBufferSize": 400_000_000, "maxResourceBufferSize": 50_000_000 }),
        )?;
        page.call("Network.setCacheDisabled", json!({ "cacheDisabled": true }))?;
        page.call("Page.enable", json!({}))?;
        let mut recorder = Recorder {
            archive: &mut archive,
            bodies: &bodies,
            requests: HashMap::new(),
            prefix: format!("{}-", drive::now_ms() as u64),
            next: 0,
        };
        for (i, site) in sites.iter().enumerate() {
            tracing::info!(site = site.start, "recording");
            if i > 0 {
                drive::open(&mut page, &site.start)?;
            }
            wait_loaded(&mut page);
            recorder.collect(&mut page);
            // The human pointer may click another link than the straight one.
            let human = drive::human_href(&mut page, &site.link).ok().flatten();
            match drive::click_link(&mut page, &site.link) {
                Ok((href, _)) => {
                    tracing::info!(href, "clicked");
                    wait_loaded(&mut page);
                    recorder.collect(&mut page);
                    if let Some(other) = human.filter(|h| *h != href) {
                        tracing::info!(href = other, "opened, as the human pointer clicks it");
                        drive::open(&mut page, &other)?;
                        wait_loaded(&mut page);
                        recorder.collect(&mut page);
                    }
                }
                Err(error) => tracing::warn!(site = site.start, %error, "no link to record"),
            }
        }
        Ok(())
    })();
    run::stop(&started);
    result?;
    archive.write(dir)?;
    tracing::info!(responses = archive.len(), dir = %dir.display(), "recorded");
    Ok(())
}

/// Waits for the page to load, then a little more for late requests.
fn wait_loaded(page: &mut Page) {
    let deadline = Instant::now() + LOAD_WAIT;
    while Instant::now() < deadline {
        let done = page
            .evaluate("location.href.startsWith('http') && document.readyState === 'complete'")
            .is_ok_and(|v| v.as_bool() == Some(true));
        if done {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(LATE);
}

/// Turns network events into archive entries.
struct Recorder<'a> {
    archive: &'a mut Archive,
    bodies: &'a Path,
    /// Each GET request's response, by request ID, until it finishes.
    requests: HashMap<String, Value>,
    /// Body files are named by this recording's start and a count, so a
    /// recording of one site never overwrites another's.
    prefix: String,
    next: usize,
}

impl Recorder<'_> {
    /// Keeps every response the page finished since the last call.
    fn collect(&mut self, page: &mut Page) {
        loop {
            let events = page.take_events();
            if events.is_empty() {
                // Pump the socket once more, then stop when nothing new came.
                let _ = page.evaluate("1");
                if page.take_events().is_empty() {
                    return;
                }
                continue;
            }
            for event in events {
                self.event(page, &event);
            }
        }
    }

    fn event(&mut self, page: &mut Page, event: &Value) {
        let params = &event["params"];
        let id = params["requestId"].as_str().unwrap_or_default().to_owned();
        match event["method"].as_str().unwrap_or_default() {
            "Network.requestWillBeSent" => {
                if params["redirectResponse"].is_object() {
                    self.keep(&params["redirectResponse"], None);
                }
            }
            "Network.responseReceived" => {
                self.requests.insert(id, params["response"].clone());
            }
            "Network.loadingFinished" => {
                let Some(response) = self.requests.remove(&id) else {
                    return;
                };
                let body = page
                    .call("Network.getResponseBody", json!({ "requestId": id }))
                    .ok()
                    .and_then(|reply| {
                        let text = reply["body"].as_str()?;
                        if reply["base64Encoded"].as_bool() == Some(true) {
                            base64::engine::general_purpose::STANDARD.decode(text).ok()
                        } else {
                            Some(text.as_bytes().to_vec())
                        }
                    });
                self.keep(&response, body);
            }
            _ => {}
        }
    }

    /// Adds a response, writing its body to its own file.
    fn keep(&mut self, response: &Value, body: Option<Vec<u8>>) {
        let url = response["url"].as_str().unwrap_or_default();
        if !url.starts_with("http") {
            return;
        }
        let headers = response["headers"]
            .as_object()
            .map(|all| {
                all.iter()
                    .filter(|(name, _)| keep_header(name))
                    .map(|(name, value)| {
                        (
                            name.to_ascii_lowercase(),
                            value.as_str().unwrap_or_default().to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let file = body.filter(|b| b.len() <= MAX_BODY).and_then(|b| {
            let name = format!("{}{}", self.prefix, self.next);
            self.next += 1;
            std::fs::write(self.bodies.join(&name), b).ok()?;
            Some(name)
        });
        self.archive.add(Entry {
            url: url.to_owned(),
            status: response["status"]
                .as_u64()
                .and_then(|s| u16::try_from(s).ok())
                .unwrap_or(200),
            headers,
            body: file,
        });
    }
}
