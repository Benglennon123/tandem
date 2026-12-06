# Instant tab switch and back/forward round

Overnight round, 2026-12-06 to 2026-12-07. Goal: switching tabs and going back or forward shows the page within 50 ms of intent at p75, 100 ms at p95, and memory stays below Chrome's.

The shared worker rules in `docs/research/instant-round.md` still hold: the measurement lock, quick tests only, background launches only, fair comparisons with Chrome.

## Branches

- Integration branch: `nightly/instant-nav-20261207`. Never main.
- Each worker opens draft PRs into the integration branch and merges only a measured win.
- A measured loss stays on a local branch, never pushed. Add a line for it to the findings below.

## Workers

- Tab switch: switching to a loaded, hidden tab, and to an unloaded tab. Show the page, not the last frame, as soon as it can.
- Back and forward: Chromium's back/forward cache hit rate in tandem against Chrome, the reasons it misses, and no white flash.

## Each round

1. Measure: `just instant-bench` for the case you work on, then `just mem-tabs 20`. Both under the lock.
2. Change one thing.
3. Measure again with the same commands. Keep it only if the share under 50 ms goes up and memory stays below Chrome's.
4. Write the numbers in the findings below.

## Stop rules

- Stop after about 6 rounds, or when two rounds in a row gain nothing.
- Anything that needs a CEF patch, a flag default change or a new setting is written up for the human, not shipped.
- No desktop controls, nothing that takes focus.

## Findings

Workers append here: date, change, before, after, memory, kept or not.
