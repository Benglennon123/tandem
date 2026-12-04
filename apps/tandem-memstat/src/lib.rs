//! What the memory and energy benchmarks share: the browsers they know, starting
//! one in the background on a fresh profile and quitting it, opening its tabs,
//! the fixture pages and their server, the schedule, and the Mac they run on.
//!
//! `tandem-membench` measures memory and `tandem-energybench` energy, under the
//! same rules. See docs/performance.md.

pub mod browser;
pub mod fixtures;
pub mod host;
pub mod launch;
pub mod open;
pub mod schedule;
