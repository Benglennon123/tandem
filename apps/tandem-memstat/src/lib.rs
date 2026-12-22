//! What tandem's benchmarks share: the browsers they know, starting one in the
//! background on a fresh profile and quitting it, opening its tabs, driving a page
//! over DevTools, page lists,
//! the fixture pages with their pictures and server, the schedule, the Mac they run on, and a
//! small WebSocket client for talking to browsers.
//!
//! `tandem-membench` measures memory, `tandem-energybench` energy,
//! `tandem-respbench` responsiveness, `tandem-instantbench` how instant navigations
//! feel and `tandem-webbench` the standard browser speed benchmarks. See
//! docs/performance.md.

pub mod browser;
pub mod cdp;
pub mod fixtures;
pub mod host;
pub mod launch;
pub mod open;
pub mod pages;
pub mod pictures;
pub mod schedule;
pub mod ws;
