//! The WebKit page and what serves it. Everything here runs on the main thread.

mod delegate;
mod dialogs;
mod document;
mod favicon;
mod page;
mod picture;
mod popup;
mod private_api;
mod store;

use std::sync::Arc;

use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo};

pub use page::{SavedPage, WebPage};
pub use store::Store;

use crate::track::Track;

/// What a page tells the app.
#[derive(Debug, Clone, PartialEq)]
pub enum WebEvent {
    /// The page title changed.
    Title(String),
    /// The page moved to a new URL, with or without a load.
    Address(String),
    /// The site's icon, as PNG bytes.
    Favicon(Vec<u8>),
    /// Loading or history changed.
    Loading {
        /// A load is on its way.
        loading: bool,
        /// Back has somewhere to go.
        can_go_back: bool,
        /// Forward has somewhere to go.
        can_go_forward: bool,
    },
    /// A new page started to show.
    Committed,
    /// Sound started or stopped.
    Audio(bool),
    /// The page asked for this URL in a new tab.
    OpenTab(String),
    /// The page failed to load, with the Chromium code that means the same.
    LoadFailed {
        /// The page that failed.
        url: String,
        /// A Chromium net error.
        code: i32,
    },
    /// The page's process ended.
    Crashed,
    /// The page has no match for the text being searched.
    NotFound,
    /// The app's watcher script logged this.
    Watched(String),
    /// The song the page plays, or its state, changed.
    Track(Track),
    /// The song's cover came, or could not be had.
    Cover {
        /// Its address, as in [`Track::cover`].
        url: String,
        /// The picture.
        png: Option<Vec<u8>>,
    },
    /// The page opened a picture in picture window of its own, of this size in points.
    /// [`WebPage::document_view`] shows it.
    Document {
        /// Width.
        width: u32,
        /// Height.
        height: u32,
    },
    /// The window the page opened closed.
    DocumentClosed,
}

/// Receives a page's events, on the main thread or, for the icon, another.
pub type WebEvents = Arc<dyn Fn(WebEvent) + Send + Sync>;

/// True on macOS 14 and later, where WebKit keeps named data stores. Before that every
/// space would share one, so streaming sites stay in Chromium.
#[must_use]
pub fn supported() -> bool {
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(NSOperatingSystemVersion {
        majorVersion: 14,
        minorVersion: 0,
        patchVersion: 0,
    })
}
