//! The CEF download handler for embedded browsers. macOS only.
//!
//! Every download is saved without a dialog, under a name no other file or running
//! download has: the human's to `~/Downloads`, an agent's to the profile's agent
//! downloads folder, which the agent's broker hears about through its
//! [`tandem_engine::PageOwner`]. Progress goes to the app as
//! [`PageEvent::Download`]. A finished file gets the macOS quarantine attribute, as
//! Safari sets it, so Gatekeeper checks it on first open.
//!
//! CEF calls the handler on its UI thread, which on macOS is the main thread. The
//! table of running downloads lives in a thread local there, and [`cancel_download`] must be
//! called on that thread too.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use cef::*;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSDictionary, NSString, NSURL, NSURLQuarantinePropertiesKey};

use tandem_engine::{DownloadNews, DownloadProgress, PageReport};

use super::{PageEvent, PageEvents};
use crate::download::{DownloadReport, DownloadState, downloads_dir, safe_file_name, unique_path};
use crate::prompts::OwnerSlot;

/// Shown as the app that downloaded a file, in Gatekeeper's first-open prompt.
const QUARANTINE_AGENT: &str = "tandem";

/// A download CEF is still writing.
struct Running {
    /// The path we told CEF to save to.
    path: PathBuf,
    /// The page that started it, for the quarantine record.
    origin: String,
    /// An agent's page started it, and the human did not have the tab. Only then does
    /// the agent hear of it, whoever has the tab as it goes on.
    agents: bool,
    /// Cancels it. CEF hands one over with each update.
    callback: Option<DownloadItemCallback>,
}

thread_local! {
    /// Downloads in flight, by CEF download ID.
    static RUNNING: RefCell<HashMap<u32, Running>> = RefCell::new(HashMap::new());
    /// How many downloads each browser has started, by CEF browser ID.
    static STARTED: RefCell<HashMap<i32, u32>> = RefCell::new(HashMap::new());
}

/// How many downloads the browser has started. Call on the CEF UI thread.
pub(crate) fn started_in(browser: i32) -> u32 {
    STARTED.with(|s| s.borrow().get(&browser).copied().unwrap_or(0))
}

/// Cancels a running download. Does nothing if it already finished.
///
/// Call on the CEF UI thread, which on macOS is the main thread.
pub fn cancel_download(id: u32) {
    // Take the callback out first: cancelling can call back into the handler.
    let callback = RUNNING.with(|r| r.borrow().get(&id).and_then(|d| d.callback.clone()));
    match callback {
        Some(callback) => {
            tracing::info!(download = id, "download cancelled");
            callback.cancel();
        }
        None => tracing::debug!(download = id, "nothing to cancel"),
    }
}

/// Picks the path for a new download and remembers it, so a second download with
/// the same name started before this one lands gets a different path.
fn reserve(id: u32, agents: bool, suggested: &str, url: &str, origin: String) -> PathBuf {
    let dir = if agents {
        tandem_core::paths::default_agent_downloads_dir()
    } else {
        downloads_dir()
    };
    if let Err(error) = std::fs::create_dir_all(&dir) {
        tracing::warn!(%error, dir = %dir.display(), "cannot create the downloads folder");
    }
    let name = safe_file_name(suggested, url);
    RUNNING.with(|r| {
        let mut running = r.borrow_mut();
        let path = unique_path(&dir, &name, |p| {
            p.exists() || running.values().any(|d| d.path == p)
        });
        running.insert(
            id,
            Running {
                path: path.clone(),
                origin,
                agents,
                callback: None,
            },
        );
        path
    })
}

fn state_of(item: &DownloadItem) -> DownloadState {
    if item.is_complete() != 0 {
        DownloadState::Complete
    } else if item.is_canceled() != 0 {
        DownloadState::Cancelled
    } else if item.is_interrupted() != 0 {
        DownloadState::Failed
    } else {
        DownloadState::InProgress
    }
}

fn bytes(n: i64) -> Option<u64> {
    u64::try_from(n).ok().filter(|n| *n > 0)
}

/// The main frame's URL, or empty.
fn page_url(browser: Option<&mut Browser>) -> String {
    browser
        .and_then(|b| b.main_frame())
        .map(|f| CefString::from(&f.url()).to_string())
        .unwrap_or_default()
}

/// Tells the agent's broker, if an agent drives the page, how its download stands.
fn report_to_agent(owner: &OwnerSlot, id: u32, path: &Path, state: DownloadState) {
    let Some(owner) = crate::prompts::owner_of(owner) else {
        return;
    };
    let progress = match state {
        DownloadState::InProgress => DownloadProgress::Running,
        DownloadState::Complete => DownloadProgress::Done,
        DownloadState::Cancelled | DownloadState::Failed => DownloadProgress::Failed,
    };
    (owner.report)(PageReport::Download(DownloadNews {
        key: id,
        path: path.to_owned(),
        progress,
    }));
}

wrap_download_handler! {
    pub(super) struct EmbedDownloadHandler {
        events: PageEvents,
        owner: OwnerSlot,
    }

    impl DownloadHandler {
        fn can_download(
            &self,
            browser: Option<&mut Browser>,
            _url: Option<&CefString>,
            _request_method: Option<&CefString>,
        ) -> i32 {
            // A page loading ahead downloads nothing.
            let ahead = browser.is_some_and(|b| {
                crate::ahead::refuse(b.identifier(), crate::ahead::Holdback::Download)
            });
            i32::from(!ahead)
        }

        fn on_before_download(
            &self,
            browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> i32 {
            let (Some(item), Some(callback)) = (download_item, callback) else {
                return 0;
            };
            let id = item.id();
            if let Some(browser) = browser.as_deref() {
                let browser = browser.identifier();
                STARTED.with(|s| *s.borrow_mut().entry(browser).or_default() += 1);
            }
            let url = CefString::from(&item.url()).to_string();
            let suggested = suggested_name.map(CefString::to_string).unwrap_or_default();
            let agents = crate::prompts::owner_of(&self.owner)
                .is_some_and(|owner| !owner.hold.human_drives());
            let path = reserve(id, agents, &suggested, &url, page_url(browser));
            let Some(target) = path.to_str() else {
                RUNNING.with(|r| r.borrow_mut().remove(&id));
                return 0;
            };
            tracing::info!(download = id, path = %path.display(), "download started");
            callback.cont(Some(&CefString::from(target)), 0);
            if agents {
                report_to_agent(&self.owner, id, &path, DownloadState::InProgress);
            }
            (self.events)(PageEvent::Download(DownloadReport {
                id,
                url,
                path,
                received: bytes(item.received_bytes()).unwrap_or(0),
                total: bytes(item.total_bytes()),
                state: DownloadState::InProgress,
            }));
            1
        }

        fn on_download_updated(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = download_item else {
                return;
            };
            let id = item.id();
            let state = state_of(item);
            // Updates before `on_before_download`, or after the end, are not ours.
            let known = RUNNING.with(|r| {
                let mut running = r.borrow_mut();
                let entry = running.get_mut(&id)?;
                if let Some(callback) = callback {
                    entry.callback = Some(callback.clone());
                }
                let path = entry.path.clone();
                let (origin, agents) = (entry.origin.clone(), entry.agents);
                if state.is_finished() {
                    running.remove(&id);
                }
                Some((path, origin, agents))
            });
            let Some((path, origin, agents)) = known else {
                return;
            };
            let url = CefString::from(&item.url()).to_string();
            if agents {
                report_to_agent(&self.owner, id, &path, state);
            }
            if state == DownloadState::Complete {
                tracing::info!(download = id, path = %path.display(), "download complete");
                quarantine(&path, &url, &origin);
            } else if state.is_finished() {
                tracing::info!(download = id, ?state, "download ended");
            }
            (self.events)(PageEvent::Download(DownloadReport {
                id,
                url,
                path,
                received: bytes(item.received_bytes()).unwrap_or(0),
                total: bytes(item.total_bytes()),
                state,
            }));
        }
    }
}

/// Marks a downloaded file as from the internet, as Safari does, through Launch
/// Services' quarantine properties. Logs and carries on if it fails.
fn quarantine(path: &Path, data_url: &str, origin_url: &str) {
    let file = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let mut keys: Vec<Retained<NSString>> = vec![
        NSString::from_str("LSQuarantineAgentName"),
        NSString::from_str("LSQuarantineType"),
    ];
    let mut values: Vec<Retained<AnyObject>> = vec![
        any(NSString::from_str(QUARANTINE_AGENT)),
        any(NSString::from_str("LSQuarantineTypeWebDownload")),
    ];
    for (key, url) in [
        ("LSQuarantineDataURL", data_url),
        ("LSQuarantineOriginURL", origin_url),
    ] {
        // Only http and https URLs belong in the record. data: and blob: URLs can be
        // huge or meaningless outside the page.
        if (url.starts_with("http://") || url.starts_with("https://"))
            && let Some(url) = NSURL::URLWithString(&NSString::from_str(url))
        {
            keys.push(NSString::from_str(key));
            values.push(any(url));
        }
    }
    let key_refs: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
    let properties = NSDictionary::<NSString, AnyObject>::from_retained_objects(&key_refs, &values);
    // SAFETY: the quarantine key takes a dictionary of the Launch Services keys
    // above, with string and URL values.
    let set = unsafe {
        file.setResourceValue_forKey_error(Some(&properties), NSURLQuarantinePropertiesKey)
    };
    if let Err(error) = set {
        tracing::warn!(
            path = %path.display(),
            error = %error.localizedDescription(),
            "could not quarantine the download"
        );
    }
}

/// Erases an object's class, for a dictionary with mixed values.
fn any<T: objc2::Message>(object: Retained<T>) -> Retained<AnyObject> {
    // SAFETY: every Objective-C object is an `AnyObject`.
    unsafe { Retained::cast_unchecked(object) }
}
