//! The release benchmark: a run fixed in advance by `bench/release/protocol.toml`, in a
//! shuffled order, judged with intervals, so a published claim holds up when others
//! run it. See `bench/docs/release.md`.

pub mod analysis;
pub mod protocol;
pub mod report;
pub mod stats;

pub use protocol::Protocol;

use super::Cell;
use super::harness::Harness;

/// Where the committed protocol lives, below `bench/`.
pub const PROTOCOL: &str = "release/protocol.toml";

/// The run order: one block per repeat, each with every task on every harness once, in
/// an order shuffled from the seed. Shuffling spreads drift over time, such as a slow
/// hour or a warmer prompt cache, evenly over the harnesses. Blocks keep a stopped run
/// balanced: every finished block covers every pair.
pub fn order(protocol: &Protocol, harnesses: &[Harness], tasks: usize) -> Vec<Cell> {
    let mut rng = stats::Rng::new(protocol.seed);
    let mut cells = Vec::with_capacity(harnesses.len() * tasks * protocol.runs as usize);
    for attempt in 1..=protocol.runs {
        let mut block: Vec<Cell> = harnesses
            .iter()
            .flat_map(|&harness| {
                (0..tasks).map(move |task| Cell {
                    harness,
                    task,
                    attempt,
                })
            })
            .collect();
        stats::shuffle(&mut rng, &mut block);
        cells.extend(block);
    }
    cells
}

/// How a harness is named in a claim.
pub fn display_name(harness: &str) -> &str {
    match harness {
        "playwright" => "Playwright MCP",
        "chrome-devtools" => "Chrome DevTools MCP",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_block_covers_every_pair_once_in_a_fixed_order() {
        let p = analysis::tests::protocol();
        let h = [Harness::Tandem, Harness::Playwright];
        let cells = order(&p, &h, 5);
        assert_eq!(cells.len(), 30);
        for (i, block) in cells.chunks(10).enumerate() {
            assert!(block.iter().all(|c| c.attempt == i as u32 + 1));
            let mut pairs: Vec<_> = block.iter().map(|c| (c.harness.name(), c.task)).collect();
            pairs.sort_unstable();
            pairs.dedup();
            assert_eq!(pairs.len(), 10);
        }
        assert_eq!(cells, order(&p, &h, 5));
        let pairs = |b: &[Cell]| b.iter().map(|c| (c.harness, c.task)).collect::<Vec<_>>();
        assert_ne!(pairs(&cells[..10]), pairs(&cells[10..20]));
    }
}
