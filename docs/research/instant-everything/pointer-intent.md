# Pointer intent

Overnight round, 2026-12-08. Worker: pointer intent, branch `t3/instant-pointer-intent`.

## Result

Pointer intent lost, and it is not kept. On the instant bench every clicked link that can be prerendered already is prerendered by the click, through hover prerender (ADR 0064). What is left, about 35 ms at the median, is activation and first paint, and an earlier start cannot shorten it. Intent helped only the slow tail on a slow network, and there it wasted more prefetches than hover does today. The code stays on the local branch `t3/instant-pointer-intent-code`, never pushed, as the round's rules say.

Warm connections at launch and on wake were not built. The history predictor (`TANDEM_PREDICT_AHEAD`, PR #341) was not retried. No CEF patch was needed. The reasons are below.

## What was built

All of it is on the local branch `t3/instant-pointer-intent-code`, three commits on the nightly branch at 78c14ea8.

- **The model**, in `crates/tandem-engine-cef/src/link_ahead/intent.rs`, plain data with tests. A pointer moving to a target follows close to a minimum jerk profile. Past the peak speed, the ratio of the speed now to the peak gives how far along the move is: at time share `u` the speed is `16 u² (1 - u)²` of the peak and the distance done is `10 u³ - 15 u⁴ + 6 u⁵`. From the distance travelled, the model guesses the distance left and the end point, along the pointer's current direction. Speed is measured over the last 40 ms and assigned to that stretch's middle, which removes the lag a plain average has. On a 600 ms sweep the guess is within 3 px from 190 ms before the pointer arrives. On curved paths like the bench's, it is within 12 px once 85% along.
- **`Pick`** turns guesses into steps. The same link guessed on consecutive moves, far enough along, is prefetched, and further along it is prerendered.
- **In the page.** The pointer is only seen in the renderer: the bench's DevTools input never reaches AppKit, so the model has to run in `ahead.js`, which mirrors the Rust line for line. The Rust fills in the constants. The page's link rects cost nothing: the script hit tests the guessed point with `document.elementFromPoint`, only on moves past the peak speed, and applies link ahead's `safe` rules. A step goes through link ahead's own `ahead` and `deepen`, so every existing rule holds: same origin, the pinned tab check, one page at a time, nothing on pages that route their own links (ADR 0071). A link to another site only gets a `<link rel=preconnect>`, at most four per page.
- **The flag** `TANDEM_POINTER_INTENT`, off. `1` prefetches, then prerenders, and warms other sites. `prerender` only prerenders. It reaches the renderer in the browser's extra info.

No CEF patch was needed. Patch 0005 prerenders whatever speculation rule the script adds, whatever triggered it.

## Numbers

`just instant-bench --pointer human --phases links --sites 12 --rounds 3`, release bundle, 36 link clicks per arm, interleaved in one session. A is today: hover prefetch and hover prerender after 120 ms.

### Round 1: steady for 2 moves, prerender at 80% along, 50 ms round trip

| Arm | Under 50 ms | Under 100 ms | p50 | p95 | Wasted prefetches per click | Prerenders started, shown | Memory end | Memory peak |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| A, off | 81% | 89% | 35 ms | 110 ms | 0.61 | 58, 32 | 652 MB | 883 MB |
| B, `1` | 64% | 83% | 40 ms | 190 ms | 0.75 | 60, 32 | 642 MB | 866 MB |
| C, `prerender` | 81% | 92% | 40 ms | 101 ms | 0.72 | 61, 32 | 662 MB | 860 MB |

B minus A, link clicks: p50 +7 ms (-4 to +7), under 50 ms -17 points (-25 to -8). The prefetch step makes it worse: the prefetch and then the prerender of the same link race each other, and MDN and go.dev each had one click near 200 ms. C minus A: p50 +9 ms (-10 to +11), under 50 ms +0 points (-8 to +8), memory end +10 MB, peak -22 MB. Level.

Every link click in every arm was served `ahead` except 4 per arm: lobste.rs in every round, and the first site of round 1, Wikipedia, whose click landed on `chrome-error://`. Clicks served `ahead` took 14 to 78 ms in all arms alike.

### Round 2: the same, at a 150 ms round trip (`--rtt-ms 150`)

To test where intent should help: a page that needs more time than the pointer's rest gives.

| Arm | Under 50 ms | Under 100 ms | p50 | p95 | Wasted prefetches per click | Prerenders started, shown | Memory end | Memory peak |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| A, off | 56% | 75% | 42 ms | 220 ms | 0.86 | 57, 32 | 650 MB | 880 MB |
| B, `prerender` | 58% | 89% | 42 ms | 213 ms | 0.97 | 61, 32 | 657 MB | 846 MB |

B minus A, link clicks: mean -13 ms (-16 to -6), faster in every round, p50 -2 ms (-4 to +7), under 50 ms +0 points (-8 to +17). Memory end -7 MB, peak -13 MB, both noise. The slow clicks got faster: MDN 109 to 42 ms, go.dev 196 to 57 ms, Wikipedia 130 to 31 ms. Under 50 ms did not move, and waste rose by 0.11 prefetches per click, above hover prerender. By the round's rules, not kept.

### Round 3: stricter, at 150 ms

To cut the waste: steady for 3 moves, prerender at 85% along, and no step when the guess is more than 150 px ahead of the pointer.

| Arm | Under 50 ms | Under 100 ms | p50 | p95 | Wasted prefetches per click | Memory end | Memory peak |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A, off | 67% | 81% | 39 ms | 217 ms | 0.86 | 653 MB | 886 MB |
| B, `prerender` | 67% | 83% | 40 ms | 206 ms | 1.11 | 642 MB | 856 MB |

B minus A, link clicks: mean -3 ms (-8 to -0), under 50 ms +0 points. Most of round 2's gain went, and the waste did not fall. A's own under 50 ms moved from 56% to 67% between sessions, so waste and share differences this small are within the bench's spread.

### Round 4: round 3's model at 50 ms

| Arm | Under 50 ms | Under 100 ms | p50 | p95 | Wasted prefetches per click | Memory end | Memory peak |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A, off | 81% | 89% | 39 ms | 114 ms | 0.61 | 659 MB | 872 MB |
| B, `prerender` | 72% | 89% | 44 ms | 114 ms | 0.67 | 641 MB | 861 MB |

B minus A, link clicks: p50 +5 ms (+1 to +5), slower in every round, under 50 ms -8 points (-17 to +0). Two rounds in a row gained nothing, so the round stopped here.

## Why it lost

- **Hover prerender already has the time.** The bench's human pointer rests 50 to 250 ms on the link and holds the button 70 to 140 ms. Prerender starts after 120 ms of rest or on the press, so every page that can be prerendered is ready by the click at a 50 ms round trip. Starting 190 ms earlier gains nothing once the page is ready.
- **What is left is activation.** Clicks served from a prerender take 20 to 60 ms from the button going up to the probe's first paint. That is the activation, a frame and the paint, the same in every arm. Getting links under 50 ms more often now means making activation cheaper, not loading earlier.
- **Earlier helps only slow pages,** where a prerender needs more than the rest gives. At 150 ms round trips the tail got faster, but under 50 ms did not move.
- **The bench pointer flatters the model.** Its paths are minimum jerk curves, the profile the model assumes. Real hands are noisier, so a real person would see more wrong guesses than these numbers. That makes the loss firmer, not softer.

## Losses that are not intent's

- **lobste.rs never loads ahead.** Every click in every arm and round was served from the HTTP cache at about 105 ms, or 215 ms at 150 ms round trips. That is 8 points of under 50 ms on the bench. Its page has its own speculation rule, `prefetch` for `/*` at `moderate`, and the policy `default-src 'none'; script-src 'self' 'inline-speculation-rules'`. Link ahead's rule should be allowed by that policy. Not debugged tonight. It is worth a look in a background run with `just prerender-check`'s probe.
- **The first click of a session's first site** landed on `chrome-error://chromewebdata/` in all three arms in round 1. It looks like the bench, not the browser.
- **The tab phase failed on the nightly branch** with a driver socket timeout. It was fixed in #406, and the typed visits below were measured after it.

## Getting to a site

- **Spare renderer.** On. Chromium keeps a spare renderer in tandem, about 12 MB, seen in the memory breakdowns of [performance](../../performance.md) (the 60 tab and renderer sections). Turning it off with `--disable-features=SpareRendererForSitePerProcess` saved nothing measurable in `just mem-quick`. Nothing to change.
- **Warm connections at launch and on wake.** Not built. With history, the command bar already warms the top match's connection 80 ms after it holds still while the human types, and loads a page visited twice or more ahead (ADR 0054). That is why `typed again` is 25 ms at the median. A never-visited site gets only a host lookup, by ADR 0054's choice, and launch warming would not change that, since it warms only visited sites. So for typed visits launch warming wins nothing. It could help only visits made without typing, such as an Essential or a link from another app, and only while Chromium keeps the idle connection, about the first few minutes after launch. Every launch and wake would send a few `HEAD` requests to the human's top sites. The bench cannot show it, since its typed visits go through the bar. If it returns, measure it on Essentials, not typing.
- **Typed visits, measured after the tab phase fix (#406).** `just instant-bench --phases tabs --rounds 2`, once on a fresh profile and once with `--seed-history` holding five visits to each bench site, 8 navigations per row. The display was off, so frame waits missed and these are first paints. Compare the two runs with each other only.

  | History | Typed, p50 | Typed, served | Typed revisit, p50 | Typed again, p50 |
  | --- | --- | --- | --- | --- |
  | None | 460 ms | cold 8 | 112 ms | 72 ms |
  | Seeded | 322 ms | ahead 4, missed 4 | 107 ms | 82 ms |

  With history, typing alone already loaded half the first typed visits ahead, and the rest were missed frame waits, not cold connections. A launch warm-up has no cold typed visit left to win. Tab return read 1010 ms in the seeded run, against 3 ms without history. That looks like the display-off frame wait, not the history, but was not checked.
- **The history predictor** (`TANDEM_PREDICT_AHEAD`, PR #341, branch `t3/instant-predictor-wired`). Not retried. The brief allowed it only if pointer intent or warm connections gave it something new to win. Neither did. Its hook for a link under the pointer, `predict_confidence`, would rank guesses that do not change the result.

## Where the next gain is

- Cheaper activation of a prerendered page, the 20 to 60 ms after the click. That is the floor every link click now sits on.
- Why lobste.rs never loads ahead.
- If intent returns, as a bigger hover budget on slow networks only, where it helped: start the prerender at the guess only when this page's own document took longer than about 150 ms to its first byte, as hover prefetch does with `slow()`.

## What would change this

The result holds under these conditions: `just instant-bench` on 12 recorded sites, a scripted pointer that rests 50 to 250 ms on a link, round trips of 50 and 150 ms, an M4 Pro, hover prerender (ADR 0064) on, and the display asleep, so first paints count and frame times do not.

New data that would reopen it:

- **Real pointer traces that rest less than about 120 ms on a link before the click.** Then hover prerender is not ready by the click, and starting earlier would pay. The bench pointer always rested long enough.
- **Slow networks being common for real people.** At 150 ms round trips intent made the slow clicks faster (MDN 109 to 42 ms, go.dev 196 to 57 ms). It did not raise the share under 50 ms. Telemetry showing many first bytes over about 150 ms would justify intent gated to slow pages only.
- **Activation getting much cheaper.** Patch 0010 (early paint) cuts the 20 to 60 ms after the click. If activation falls far enough, load time becomes the floor again, and loading earlier matters.
- **Hover prerender getting a longer delay or turning off,** for example to save data or memory. Intent would then be the trigger that gets pages ready.
- **A lower cost for a wrong guess.** Intent wasted 0.1 to 0.25 more prefetches per click than hover. If wasted loads stop mattering, the tail gain at slow round trips could be worth it.

The code to retry it is on the local branch `t3/instant-pointer-intent-code`.
