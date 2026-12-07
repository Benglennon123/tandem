//! Site icons for tiles and rows the human has not visited yet.
//!
//! An Essential or an imported bookmark has a URL but no page, so no engine has
//! reported its favicon. This crate finds one without loading the page: it reads
//! the site's HTML head for `<link rel="icon">` and `apple-touch-icon`, then falls
//! back to `/favicon.ico`. Icons are cached in `<profile>/favicons/`, one entry per
//! origin, and refreshed now and then rather than on every launch. The favicon a
//! page showed in an Essential or pinned tab is kept there too, so its tile
//! keeps that icon across relaunches.
//!
//! - [`parse`]: icon links in HTML and their ranking. Pure.
//! - [`image`]: checks that bytes are an image the chrome can draw. Pure.
//! - [`pixels`]: decodes icons to RGBA and encodes redrawn ones. Pure.
//! - [`legibility`]: how well an icon reads on its tile. Pure.
//! - [`fix`]: tints, plates or drops an icon that does not read. Pure.
//! - [`variants`]: picks a site's icon for light and dark tiles. Pure.
//! - [`cache`]: origin keys, freshness and the on-disk store.
//! - [`fetch`]: one site's icon over HTTP, with timeouts and size limits.
//! - [`service`]: background threads that serve the cache and fetch politely.
//! - `queue`: the fetch queue, with sites in view first.

pub mod cache;
pub mod fetch;
pub mod fix;
#[cfg(test)]
mod fixtures;
pub mod image;
pub mod legibility;
pub mod parse;
pub mod pixels;
mod queue;
pub mod service;
pub mod variants;

pub use cache::{DiskCache, origin_key};
pub use legibility::Backdrop;
pub use service::{Arrived, Deliver, IconService};
pub use variants::{SiteIcon, Tiles};

/// Errors from the favicon cache and service.
#[derive(Debug, thiserror::Error)]
pub enum FaviconsError {
    /// Reading or writing the cache failed.
    #[error("favicon cache: {0}")]
    Io(#[from] std::io::Error),
    /// A cache entry could not be encoded.
    #[error("favicon cache entry: {0}")]
    Json(#[from] serde_json::Error),
    /// The HTTP client could not be built.
    #[error("favicon client: {0}")]
    Client(#[from] reqwest::Error),
}
