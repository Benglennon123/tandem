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

### Tab switch

Baseline, 2026-12-07. `just instant-bench --browser tandem --browser chrome --phases tabs --sites 5 --rounds 3`, release bundle from the nightly branch. 12 returns each.

| | Source | p50 | p95 | Under 50 ms |
| --- | --- | --- | --- | --- |
| tandem | tab return (loaded, hidden) | 2 ms | 7 ms | 100% |
| tandem | unloaded return, last frame on screen | 24 ms | 34 ms | 100% |
| tandem | unloaded return, live page | 105 ms | 136 ms | 0% |
| chrome | tab return | 4 ms | 8 ms | 100% |
| chrome | unloaded return (new tab, from cache) | 91 ms | 120 ms | 0% |

`just mem-tabs 20 --browser tandem --browser chrome`: tandem 2285 MB, Chrome 2899 MB (+27%).

Where the time goes. A loaded hidden tab is a frame or two in both browsers. An unloaded tab is the wait: the live page needs a new browser and renderer (the document starts about 20 ms after the press), one round trip for HN and docs.rs, which revalidate, then layout to first paint (another 45 to 50 ms). The last frame hides it, but the page under it is not live for about 100 ms.

- 2026-12-07, round 1: `TANDEM_TAB_AHEAD`. An unloaded tab loads again, hidden, once the pointer rests on its row for 120 ms. One at a time. One not opened unloads again 10 s after the pointer leaves. The bench now rests the pointer on the row 216 ms before the press, as for a link, in both browsers. `--ab TANDEM_TAB_AHEAD=0 TANDEM_TAB_AHEAD=1 --phases tabs --sites 5 --rounds 3`, live page of the unloaded return: p50 105 to 15 ms, p75 122 to 16 ms, p95 128 to 45 ms, under 50 ms 0% to 100%. The reload starts about 85 ms before the press, so MDN and lobste.rs painted before it. Memory end +7 MB, peak +29 MB. `just mem-tabs 20` with the flag: 2293 MB against 2324 MB off, level, Chrome 2899 MB. Kept, behind the flag, off. Turning it on is the human's call.
