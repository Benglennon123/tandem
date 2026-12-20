//! The `tandem-telemetry` thread: collects events, sends them in batches, and
//! keeps what it could not send for the next launch.
//!
//! Events go out at most once a minute, or sooner once [`BATCH`] are waiting.
//! A failed send keeps them for the next try, up to [`MAX_QUEUED`]. Nothing here
//! ever blocks the caller: [`crate::record`] only puts a message on a channel.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::consent::Endpoint;
use crate::crash;
use crate::store::Folder;
use crate::wire::{self, Context, Record};

/// Events sent in one request, and the count that sends early.
const BATCH: usize = 50;
/// Events kept while sending fails. Older ones are dropped first.
const MAX_QUEUED: usize = 1000;
/// How often waiting events go out.
const INTERVAL: Duration = Duration::from_secs(60);
/// How long one request may take.
const TIMEOUT: Duration = Duration::from_secs(10);

/// A message to the thread.
pub(crate) enum Msg {
    /// Queue an event.
    Event {
        /// Its name.
        name: &'static str,
        /// Its properties.
        properties: Map<String, Value>,
    },
    /// Everything was turned off: drop what waits and forget the install ID.
    Forget,
    /// Send what waits, save the rest, then reply and stop.
    Shutdown(Sender<()>),
}

/// What the thread starts with.
pub(crate) struct Setup {
    pub(crate) folder: Folder,
    pub(crate) endpoint: Option<Endpoint>,
    pub(crate) version: String,
    pub(crate) session: String,
    /// Where macOS writes crash reports.
    pub(crate) reports: Option<PathBuf>,
}

struct Worker {
    folder: Folder,
    endpoint: Option<Endpoint>,
    client: Option<reqwest::blocking::Client>,
    context: Option<Context>,
    version: String,
    session: String,
    queue: Vec<Record>,
}

/// Runs the thread until shutdown or until every sender is gone.
pub(crate) fn run(setup: Setup, rx: Receiver<Msg>) {
    let client = setup.endpoint.as_ref().and_then(|_| {
        reqwest::blocking::Client::builder()
            .timeout(TIMEOUT)
            .build()
            .map_err(|error| tracing::warn!(%error, "telemetry cannot send"))
            .ok()
    });
    let mut w = Worker {
        folder: setup.folder,
        endpoint: setup.endpoint,
        client,
        context: None,
        version: setup.version,
        session: setup.session,
        queue: Vec::new(),
    };
    w.startup(setup.reports);
    let mut last = Instant::now();
    loop {
        let wait = INTERVAL.saturating_sub(last.elapsed());
        match rx.recv_timeout(wait) {
            Ok(Msg::Event { name, properties }) => {
                w.push(name, properties);
                if w.queue.len() >= BATCH {
                    w.send();
                    last = Instant::now();
                }
            }
            Ok(Msg::Forget) => {
                w.queue.clear();
                w.context = None;
                w.folder.forget();
            }
            Ok(Msg::Shutdown(done)) => {
                w.send();
                w.save();
                let _ = done.send(());
                return;
            }
            Err(RecvTimeoutError::Timeout) => {
                w.send();
                last = Instant::now();
            }
            Err(RecvTimeoutError::Disconnected) => {
                w.save();
                return;
            }
        }
    }
}

impl Worker {
    /// Picks up what the last launch left: unsent events and crash reports.
    fn startup(&mut self, reports: Option<PathBuf>) {
        let usage = crate::usage_allowed();
        let crashes = crate::crash_reports_allowed();
        let pending = self.folder.take_pending();
        if usage || crashes {
            self.queue.extend(pending);
        }
        let mut found = crash::take_panic_reports(&self.folder.crashes());
        if let Some(dir) = reports {
            let marker = self.folder.dir().join("native-seen");
            found.extend(crash::native_reports(
                &dir,
                &marker,
                crashes,
                crate::channel(),
            ));
        }
        if crashes {
            for c in found {
                tracing::info!(kind = %c.kind, process = %c.process, "sending a crash report");
                self.push("$exception", c.properties());
            }
        }
    }

    fn context(&mut self) -> Option<&Context> {
        if self.context.is_none() {
            let install = self
                .folder
                .install_id()
                .map_err(|error| tracing::warn!(%error, "no telemetry install id"))
                .ok()?;
            self.context = Some(Context {
                install,
                session: self.session.clone(),
                version: self.version.clone(),
                os_version: os_version(),
                install_week: self.folder.install_week(),
                install_kind: crate::install_kind::InstallKind::detect().name(),
            });
        }
        self.context.as_ref()
    }

    fn push(&mut self, name: &str, properties: Map<String, Value>) {
        let Some(record) = self.context().map(|cx| cx.record(name, properties)) else {
            return;
        };
        if self.endpoint.is_none() {
            // This build sends nothing. The log still shows what would have gone.
            let _ = self.folder.append_log(std::slice::from_ref(&record));
            return;
        }
        if self.queue.len() >= MAX_QUEUED {
            self.queue.remove(0);
        }
        self.queue.push(record);
    }

    /// Sends what waits, a batch at a time. Stops at the first failure.
    fn send(&mut self) {
        let (Some(endpoint), Some(client)) = (&self.endpoint, &self.client) else {
            return;
        };
        while !self.queue.is_empty() {
            let n = self.queue.len().min(BATCH);
            let Ok(body) = wire::batch_body(&endpoint.key, &self.queue[..n]) else {
                self.queue.drain(..n);
                continue;
            };
            let sent = client
                .post(endpoint.batch_url())
                .header("content-type", "application/json")
                .body(body)
                .send()
                .and_then(reqwest::blocking::Response::error_for_status);
            match sent {
                Ok(_) => {
                    let done: Vec<Record> = self.queue.drain(..n).collect();
                    if let Err(error) = self.folder.append_log(&done) {
                        tracing::debug!(%error, "telemetry log not written");
                    }
                }
                Err(error) => {
                    tracing::debug!(%error, waiting = self.queue.len(), "telemetry not sent yet");
                    return;
                }
            }
        }
    }

    fn save(&self) {
        if let Err(error) = self.folder.save_pending(&self.queue) {
            tracing::debug!(%error, "unsent telemetry dropped");
        }
    }
}

/// The macOS version, such as `15.2`, from the system's version file.
pub(crate) fn os_version() -> String {
    let text = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist")
        .unwrap_or_default();
    product_version(&text).unwrap_or_default()
}

fn product_version(plist: &str) -> Option<String> {
    let after = plist.split("<key>ProductVersion</key>").nth(1)?;
    let start = after.find("<string>")? + "<string>".len();
    let end = after[start..].find("</string>")? + start;
    Some(after[start..end].trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sender_wakes_at_most_once_a_minute() {
        // Energy guard: the thread runs for as long as tandem does, so it must not
        // wake an idle Mac often. See docs/performance.md, energy.
        assert!(INTERVAL >= Duration::from_secs(60));
    }

    #[test]
    fn reads_the_product_version() {
        let plist = "<dict><key>ProductName</key><string>macOS</string>\
                     <key>ProductVersion</key>\n\t<string>15.2</string></dict>";
        assert_eq!(product_version(plist).as_deref(), Some("15.2"));
        assert_eq!(product_version("<dict/>"), None);
    }
}
