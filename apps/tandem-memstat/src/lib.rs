//! What tandem's benchmarks share: the browsers they know, starting one in the
//! background on a fresh profile and quitting it, opening its tabs, page lists,
//! the fixture pages and their server, the schedule, the Mac they run on, and a
//! small WebSocket client for talking to browsers.
//!
//! `tandem-membench` measures memory, `tandem-energybench` energy and
//! `tandem-respbench` responsiveness. See docs/performance.md.

pub mod browser;
pub mod fixtures;
pub mod host;
pub mod launch;
pub mod open;
pub mod pages;
pub mod schedule;
pub mod ws;
