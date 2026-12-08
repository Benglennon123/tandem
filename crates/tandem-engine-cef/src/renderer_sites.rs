//! Which sites each renderer process hosts, so memory can be told by site.
//!
//! Chromium's renderer command line names no site, and no CEF or DevTools call maps
//! a renderer's process ID to its pages. So the browser asks: when a frame finishes
//! loading, `embed::process_sites` sends it a message, and the renderer answers
//! from its own process with its process ID. This module keeps the answers, by
//! browser and frame, and turns them into sites by process for the memory sampler,
//! which reads them from its own thread.
//!
//! A site is the registrable domain, such as `github.com`, never a URL, path or
//! title. Pages that are not on the web get their kind: `file`, `extension`, `chrome`.
//! No CEF types, so it is tested in every build.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Mutex, PoisonError};

use url::{Host, Url};

/// The sites one renderer process hosts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RendererSites {
    /// Sites of the tab pages it runs, sorted.
    pub pages: Vec<String>,
    /// Sites it runs only in frames inside other sites' pages, such as an embedded
    /// video or an ad, sorted.
    pub frames: Vec<String>,
}

/// The sites each live renderer hosts, by process ID. Any thread may call it.
#[must_use]
pub fn renderer_sites() -> BTreeMap<i32, RendererSites> {
    with(|frames| frames.by_pid())
}

/// Where each frame said it runs, by browser and frame.
#[derive(Debug, Default)]
pub(crate) struct Frames {
    frames: HashMap<(i32, String), Hosted>,
}

#[derive(Debug)]
struct Hosted {
    pid: i32,
    main: bool,
    site: String,
}

static FRAMES: Mutex<Option<Frames>> = Mutex::new(None);

/// Runs `f` on the shared table.
pub(crate) fn with<R>(f: impl FnOnce(&mut Frames) -> R) -> R {
    let mut frames = FRAMES.lock().unwrap_or_else(PoisonError::into_inner);
    f(frames.get_or_insert_with(Frames::default))
}

impl Frames {
    /// A frame of `browser` at `url` answered from process `pid`. Frames with no
    /// site, such as `about:blank`, are left out.
    pub(crate) fn note(&mut self, browser: i32, frame: &str, main: bool, pid: i32, url: &str) {
        let key = (browser, frame.to_owned());
        match site_of(url) {
            Some(site) if pid > 0 => {
                self.frames.insert(key, Hosted { pid, main, site });
            }
            _ => {
                self.frames.remove(&key);
            }
        }
    }

    /// The browser closed, its renderer ended, or its main frame started a new
    /// document. Its frames report again as they load.
    pub(crate) fn forget(&mut self, browser: i32) {
        self.frames.retain(|(id, _), _| *id != browser);
    }

    /// The process that runs `browser`'s main frame, once it has answered.
    pub(crate) fn page_process(&self, browser: i32) -> Option<i32> {
        self.frames
            .iter()
            .find(|((id, _), hosted)| *id == browser && hosted.main)
            .map(|(_, hosted)| hosted.pid)
    }

    /// The other browsers whose page runs in the same process as `browser`'s,
    /// sorted. A crash or an End there ends them too. Empty until `browser`'s
    /// main frame has answered.
    pub(crate) fn sharing_page_process(&self, browser: i32) -> Vec<i32> {
        let Some(pid) = self.page_process(browser) else {
            return Vec::new();
        };
        let others: BTreeSet<i32> = self
            .frames
            .iter()
            .filter(|((id, _), hosted)| *id != browser && hosted.main && hosted.pid == pid)
            .map(|((id, _), _)| *id)
            .collect();
        others.into_iter().collect()
    }

    /// Sites by process ID. A site a process runs as a page is not listed again
    /// among its frames.
    fn by_pid(&self) -> BTreeMap<i32, RendererSites> {
        let mut pages: BTreeMap<i32, BTreeSet<&str>> = BTreeMap::new();
        let mut frames: BTreeMap<i32, BTreeSet<&str>> = BTreeMap::new();
        for hosted in self.frames.values() {
            let into = if hosted.main { &mut pages } else { &mut frames };
            into.entry(hosted.pid).or_default().insert(&hosted.site);
        }
        let pids: BTreeSet<i32> = pages.keys().chain(frames.keys()).copied().collect();
        pids.into_iter()
            .map(|pid| {
                let main = pages.remove(&pid).unwrap_or_default();
                let sub = frames.remove(&pid).unwrap_or_default();
                let sites = RendererSites {
                    frames: sub.difference(&main).map(|s| (*s).to_owned()).collect(),
                    pages: main.into_iter().map(str::to_owned).collect(),
                };
                (pid, sites)
            })
            .collect()
    }
}

/// The site of `url`: the registrable domain for the web, the kind of page for
/// anything else. None for pages with no site of their own, such as `about:blank`.
pub(crate) fn site_of(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    match url.scheme() {
        "http" | "https" | "ws" | "wss" => match url.host()? {
            Host::Domain(domain) => {
                let domain = domain.trim_end_matches('.').to_ascii_lowercase();
                let site = psl::domain_str(&domain).unwrap_or(&domain);
                Some(site.to_owned())
            }
            Host::Ipv4(ip) => Some(ip.to_string()),
            Host::Ipv6(ip) => Some(format!("[{ip}]")),
        },
        "about" | "data" | "blob" | "javascript" => None,
        "chrome-extension" => Some("extension".to_owned()),
        "chrome" | "devtools" => Some("chrome".to_owned()),
        "file" => Some("file".to_owned()),
        other => Some(other.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_sharing_a_page_process_are_the_other_pages_in_it() {
        let mut frames = Frames::default();
        frames.note(1, "m1", true, 100, "https://mail.example.com/");
        frames.note(2, "m2", true, 100, "https://example.com/inbox");
        frames.note(3, "m3", true, 200, "https://example.com/other");
        // A frame of browser 4 in process 100 is not a page there.
        frames.note(4, "m4", true, 300, "https://news.test/");
        frames.note(4, "f4", false, 100, "https://example.com/embed");
        assert_eq!(frames.sharing_page_process(1), vec![2]);
        assert_eq!(frames.sharing_page_process(2), vec![1]);
        assert!(frames.sharing_page_process(3).is_empty());
        assert!(frames.sharing_page_process(9).is_empty());
        frames.forget(2);
        assert!(frames.sharing_page_process(1).is_empty());
    }

    #[test]
    fn sites_are_registrable_domains_only() {
        let site = |u| site_of(u);
        assert_eq!(
            site("https://mail.google.com/mail/u/0/#inbox"),
            Some("google.com".to_owned())
        );
        assert_eq!(
            site("https://news.bbc.co.uk/x?y=1"),
            Some("bbc.co.uk".to_owned())
        );
        assert_eq!(
            site("http://wiki7.localhost:8123/a"),
            Some("wiki7.localhost".to_owned())
        );
        assert_eq!(site("http://127.0.0.1:9/x"), Some("127.0.0.1".to_owned()));
        assert_eq!(site("https://GitHub.COM./a"), Some("github.com".to_owned()));
        assert_eq!(
            site("file:///Users/me/secret.html"),
            Some("file".to_owned())
        );
        assert_eq!(
            site("chrome-extension://abc/popup.html"),
            Some("extension".to_owned())
        );
        assert_eq!(site("about:blank"), None);
        assert_eq!(site("data:text/html,hi"), None);
        assert_eq!(site("not a url"), None);
    }

    #[test]
    fn processes_list_their_pages_then_frame_only_sites() {
        let mut frames = Frames::default();
        frames.note(1, "m1", true, 100, "https://www.github.com/a");
        frames.note(2, "m2", true, 100, "https://gist.github.com/b");
        frames.note(1, "f1", false, 100, "https://github.com/embed");
        frames.note(1, "f2", false, 200, "https://www.youtube.com/embed/x");
        frames.note(3, "m3", true, 300, "https://news.ycombinator.com/");
        frames.note(3, "f3", false, 300, "about:blank");
        let sites = frames.by_pid();
        assert_eq!(frames.page_process(1), Some(100));
        assert_eq!(frames.page_process(3), Some(300));
        assert_eq!(frames.page_process(4), None);
        assert_eq!(sites.len(), 3);
        assert_eq!(sites[&100].pages, ["github.com"]);
        assert!(sites[&100].frames.is_empty());
        assert!(sites[&200].pages.is_empty());
        assert_eq!(sites[&200].frames, ["youtube.com"]);
        assert_eq!(sites[&300].pages, ["ycombinator.com"]);
    }

    #[test]
    fn a_new_document_or_a_close_forgets_the_browser() {
        let mut frames = Frames::default();
        frames.note(1, "m1", true, 100, "https://a.com/");
        frames.note(1, "f1", false, 200, "https://ads.example/");
        frames.note(2, "m2", true, 300, "https://b.com/");
        frames.forget(1);
        assert_eq!(frames.by_pid().keys().copied().collect::<Vec<_>>(), [300]);
        // The same frame moving to another process replaces its entry.
        frames.note(2, "m2", true, 400, "https://c.com/");
        assert_eq!(frames.by_pid()[&400].pages, ["c.com"]);
        assert!(!frames.by_pid().contains_key(&300));
        frames.forget(2);
        assert!(frames.by_pid().is_empty());
    }
}
