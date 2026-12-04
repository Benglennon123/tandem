//! The sites each renderer hosts, for memory samples.
//!
//! The engine knows which sites each renderer process runs, and the sampler runs on
//! its own thread. The app sets a source once at startup, and each sample asks it.
//! A site is a registrable domain, such as `github.com`, never a URL or title.

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// The sites one process hosts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hosted {
    /// Sites of the tab pages it runs.
    pub pages: Vec<String>,
    /// Sites it runs only in frames inside other sites' pages.
    pub frames: Vec<String>,
}

/// Sites by process ID.
pub type Sites = BTreeMap<i32, Hosted>;

type Source = Box<dyn Fn() -> Sites + Send + Sync>;

static SOURCE: OnceLock<Source> = OnceLock::new();

/// Sets where samples read each renderer's sites. Only the first call counts.
pub fn set_site_source(source: impl Fn() -> Sites + Send + Sync + 'static) {
    let _ = SOURCE.set(Box::new(source));
}

/// The sites now, empty if no source was set.
pub(crate) fn current() -> Sites {
    SOURCE.get().map(|source| source()).unwrap_or_default()
}
