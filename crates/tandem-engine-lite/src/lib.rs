//! The light engine: tandem's own headless browser engine for agent workers.
//!
//! It does what an agent needs and nothing more. No layout, no paint, no compositor.
//! That keeps each worker cheap, so dozens can run at once.
//!
//! Pipeline for one page load:
//!
//! ```text
//! net (fetch, cookies from tandem-session)
//!   -> parse (html5ever into the lean DOM)
//!   -> js (V8 runs page scripts against the DOM)
//!   -> a11y (DOM to accessibility tree)
//! ```
//!
//! Status: fetch, parsing, the DOM and the accessibility tree are real. V8 sits behind
//! the `v8` feature and runs page scripts against the DOM. Without it, scripts are
//! skipped. Pages that need more than this return `Unsupported`, so the broker can
//! escalate to CEF.

pub mod a11y;
pub mod dom;
pub mod engine;
pub mod error;
#[cfg(feature = "v8")]
pub mod js;
pub mod net;
pub mod parse;

pub use engine::{LiteEngine, LitePage};
pub use error::LiteError;
