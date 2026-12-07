# Instant round experiments

Findings from the feels-instant round, 2026-12-06. One entry per experiment, winners and losers alike.

## Predicting what to load ahead, tuned in a replay

What: `tandem_ui_mac::model::predict`, a pure predictor with a budget, and `just predict-replay`, which replays a history file through it. Three predictors:

- **command bar (0054)**: ADR 0054's rule, the baseline. Load the top typed match when it has 2 or more visits and frecency of 100 or more.
- **frecency share**: each typed match's share of the frecency of all typed matches, plus a few visits' worth set aside for a page never seen. Most visits go to new pages, so a match seen once is far from sure.
- **blend**: the share mixed with what the human opened after the current page before, and optionally the time of day. With nothing typed it predicts the usual next page from the current one.

Data: the human's everyday history, 4149 human visits, read-only. Only counts and rates leave the replay. The typed replay types each visited page's address one character at a time, loads what the predictor picks after each, and counts a hit when the page is loaded at the last character. History does not say which visits came from the bar, so read the rates as a comparison. 92% of these visits went to a page never seen before, mostly in the imported months, so no predictor from history can hit those. Coverage below is hits per visit to a page seen before.

Method: settings tuned on visits 75% to 87.5% of the way through the history, then checked on the last 12.5%, which they never saw. All repeat visits fall in the last quarter, the months of tandem's own use. One page at a time, 60 MB a page, the ADR 0054 peak.

Typed, 3 characters, on the held-out last 12.5% (519 visits):

| Predictor | Hits | Coverage | Loads | Wasted | Precision | Hits per GB |
| --- | --- | --- | --- | --- | --- | --- |
| command bar (0054) | 106 | 36.6% | 443 | 337 | 23.9% | 4.1 |
| frecency share, new=10, conf 0.1 | 75 | 25.9% | 250 | 175 | 30.0% | 5.1 |
| blend, new=10, next=0.5, conf 0.1 | 108 | 37.2% | 306 | 198 | 35.3% | 6.0 |

Over the whole history the same blend has 117 hits against 114, with 324 loads against 508: 3.8 to 6.2 hits per GB.

On a page, nothing typed: the blend at confidence 0.7 loaded 12 pages on the held-out part and all 12 were opened, 4% of the repeat visits. At 0.3 it hits 9% with 61% precision. The baseline does nothing here.

Picked: **blend**, with novelty 10 visits, next weight 0.5, no time of day, 1 page, confidence 0.1 typed (`Budget::TYPED`) and 0.7 on a page (`Budget::IDLE`). It hits as often as ADR 0054's rule while loading about a third fewer pages, so about a third less memory and fewer requests to sites. The best hits per GB with at least the baseline's hits.

Notes:

- Setting aside visits for a page never seen is what makes confidence usable. Without it, a page seen once that alone matches the typed text gets confidence 1.
- What came next after the current page matters: the share alone loses 30% of the hits.
- Time of day did not help consistently. It found a few more hits but loaded more. Left off.
- Two pages at once never paid: a few more hits for twice the loads.
- One decision takes 0.24 ms in a debug build over 40,000 visits, and about 5 µs on average in release in the replay.
- Not measured: whether the hover worker's link load-ahead gains from the predictor. Neither the predictor nor the replay has a link under the pointer to learn from. The blend trusts it at 0.6, more when history agrees.

Status: merged in #339.

### Wired into the command bar, behind `TANDEM_PREDICT_AHEAD=1`, not merged

What: with the flag on, the blend's confidence decides whether the command bar loads its top match ahead, in place of ADR 0054's visits and frecency rule. The other gates of 0054 stay: a new tab, two characters typed that start the address, no action words. Off, 0054's rule decides, as before. One model serves every window. A worker builds it from the human's last 10,000 visits at launch, each new human visit joins it, and clearing history clears it and builds it again. Until it is ready, 0054's rule decides.

Memory: the model for the 4149 visit history (3822 pages) holds 2.9 MB of heap, counted by an allocator in `just predict-replay`, and builds in 3 to 4 ms. About 750 bytes a page, so at most about 7.5 MB at launch with the 10,000 visit cap. Each new page in a session adds about 750 bytes.

Bench: `just instant-bench --phases tabs --ab "TANDEM_PREDICT_AHEAD=0" "TANDEM_PREDICT_AHEAD=1" --rounds 3 --seed-history <history>`, each profile seeded with a copy of the same history, 4 tab sites, 12 navigations per source per arm.

| | typed p50 | typed again p50 | typed again served | memory end | memory peak |
| --- | --- | --- | --- | --- | --- |
| A, 0054 rule | 461 ms | 26 ms | ahead 12 of 12 | 469 MB | 732 MB |
| B, predictor | 445 ms | 26 ms | ahead 12 of 12 | 478 MB | 735 MB |

B minus A: typed again +0 ms at p50 (-5 to +4), memory end +6 MB (+5 to +10), peak +2 MB (-0 to +3). Typed loads nothing ahead in either arm, since the bench's sites are not in the seeded history.

Why level: both rules load the same pages on the bench. A site typed for the third time has 2 visits, so 0054 loads it, and its share, 200 against 1000 set aside for new pages, clears the blend's 0.1 too. The predictor's gain is the pages it does not load, the wasted loads the replay counts, and the bench has no wasted loads to save. The bench shows it costs nothing in speed. Memory is about 6 MB more at the end, the model plus the history read the allocator kept.

Verdict: not merged, since the bench shows no gain and the shared rules ask for one. The branch `t3/instant-predictor-wired` lives only in the main checkout. Closed PR #341 keeps its commits. `--seed-history` for the bench is merged. The replay's case stands: as many hits as 0054 with a third fewer loads ahead. Turning it on is the human's call. On that branch, the hook for other loads ahead, such as `TANDEM_LINK_AHEAD`'s links, is `State::predict_confidence(None, url)` in `mac/controller/predict.rs`.

## Links loaded ahead on hover and press

What: `TANDEM_LINK_AHEAD`, off by default. The human's tabs get a small script, `crates/tandem-engine-cef/src/link_ahead/ahead.js`, in each main frame before the page's scripts. After an 80 ms hover on a link, or when the button goes down on it, it asks Chromium to prefetch the link with one speculation rule. `1` does both, `press` only the press. It keeps to safe links: same origin, `http` or `https`, no `target` other than `_self`, no `download`, no address with an action word or one-time key (`tandem_core::acting`, shared with ADR 0054), no press with a modifier key. One page at a time: a newer link replaces the rule, and a hidden page drops it. Never in a private window.

Numbers: `just instant-bench --ab "" "TANDEM_LINK_AHEAD=1" --rounds 3 --sites 12`, twice, interleaved. Link clicks:

| | Under 50 ms | p50 | p95 | Memory end | Memory peak |
| --- | --- | --- | --- | --- | --- |
| off | 8% | 115 ms | 238 ms | 685 MB | 825 MB |
| `1` | 33% | 98 ms | 242 ms | 678 MB | 824 MB |

B minus A per round: p50 -12 ms (-18 to -10), mean -41 ms (-44 to -37), under 50 ms +25 points, in both sessions. Memory end -2 MB and +8 MB, peak +8 MB and -5 MB: within noise. Back and forward did not change. Chrome on the baseline: 6% under 50 ms, 141 ms at the median, 981 MB at the end.

With a 150 ms round trip (`--rtt-ms 150`), as on a slower network: p50 241 ms to 114 ms, under 50 ms 0% to 33%, memory end +4 MB, peak +23 MB. There hover matters: press only was 48 ms slower at the median, since 100 ms of press no longer covers the fetch. At 50 ms press only and hover were level.

Cost: a prefetch makes no renderer. It holds one document, 17 KB to 1 MB on these sites, while the page is visible. At many tabs that is at most one document per visible page, since a hidden page drops its rule. Pages loaded ahead but not opened: 0 of 27 per session, but the benchmark's pointer never rests on another link, so this says nothing of real reading. A hover of 80 ms will waste more in real use. A wasted prefetch is a GET with the page's cookies and `Sec-Purpose: prefetch`. No script runs, so analytics does not count it, unlike ADR 0054's hidden page.

Findings:

- **Chromium's prerendering is off in tandem.** Every prerender fails with `PreloadingDisabled`: Alloy browsers' delegate does not support it. It needs a Chromium patch. Chrome under DevTools refuses it too, with `PrerenderingDisabledByDevTools`, so the benchmark could not measure it there either. Prefetch works in both.
- **Prefetch fixes the fetch, not the render.** A prefetched document arrives 3 to 6 ms after the click. What is left is render blocking CSS not in the cache (Wikipedia 60 ms, Kubernetes 65 ms) and layout of large pages (the 970 KB news.ycombinator.com item page paints about 100 ms after it is parsed). Only prerendering would take those under 50 ms, so p95 did not move.
- **3 of 12 sites refuse the rule.** MDN, go.dev and postgresql.org have a Content-Security-Policy without `unsafe-inline`, which also blocks an inline speculation rule added from the renderer. Nothing loads ahead there.
- **Hover warming of the connection, alone, is not built.** Every link the benchmark clicks is same origin and its connection is already open, so it would show nothing here. Cross-origin links would need it, through `tandem_engine_cef::preconnect` as in ADR 0054, and a site to measure it on.
- **A hidden page handed over on click (ADR 0054 style) is not built for links.** Swapping the tab's browser for the hidden one would lose the tab's back history and its back/forward cache, which make back and forward 12 ms today. Chromium's prerendering keeps both, so it is the way to go once patched.
- A speculation rule with `eagerness: moderate` on every same-origin link, tried first through the benchmark, did about as well. The script was picked instead for its own rules: the action words, one page at a time, and dropping in hidden pages.

Status: merged into the nightly branch, off by default. Turn on with `TANDEM_LINK_AHEAD=1`.

## Show an unloaded tab's last frame at once, 2026-12-06

`TANDEM_LAST_FRAME=1`, default off. PR #343, merged into the nightly branch by the round's orchestrator: memory went up a little, but tandem stays well below Chrome and the flag is off. Making it free is the follow-up below.

When a tab leaves the screen, tandem captures its page as a JPEG at one pixel per CSS pixel, about 100 KB, through in-process DevTools, then tells Chromium the page is hidden. If the tab is unloaded and the human comes back, the veil over the new browser shows that frame instead of the page sheet. It lifts when the new page first paints, from a note `timing.js` now sends at first contentful paint, or when loading ends. The page never shows the sheet or a light canvas in between.

`just instant-bench --ab "" "TANDEM_LAST_FRAME=1" --phases tabs --sites 5 --rounds 3`:

| | A, off | B, on | B minus A, median over rounds (range) |
| --- | --- | --- | --- |
| unloaded return p50 | 101 ms | 16 ms | -74 ms (-81 to -62) |
| unloaded return under 50 ms | 0% | 100% | +100 pts in every round |
| live page's first paint, p50 | 101 ms | 111 ms | the page behind the frame |
| tab return p50 | 2 ms | 4 ms | +2 ms (+1 to +2) |
| memory end | 465 MB | 476 MB | +10 MB (-11 to +12) |
| memory peak | 723 MB | 749 MB | +25 MB (+6 to +39) |

Chrome's unloaded return in the same bench is about 101 ms, so B is the only one of the two under 50 ms.

At 60 tabs, `just mem-tabs 60 --variant b= --variant-env b=TANDEM_LAST_FRAME=1`, three runs each over two sessions: off 5534 to 5659 MB, median 5560; on 5577 to 5723 MB, median 5653. About +93 MB (+1.7%), with overlapping ranges. The browser process is level (1058 against 1060 MB), so the kept JPEGs are not the cost. The rest moves in renderers and the GPU, which a capture's readback may grow. tandem stays about 20% below Chrome at 60 tabs either way.

Why not merged: the shared rules ask for memory at or below the baseline, and both benchmarks put it a little above. Next steps that could make it free:

- Capture only tabs likely to unload: a tab hidden for some minutes, rather than at every switch. A hidden page has no frame to read, so this needs the page shown off screen for a moment first.
- Find what grows in the GPU process after a readback, and whether it is freed.

To see it, a human should check: return to a tab unloaded after a while (or set `TANDEM_BENCH_UNLOAD_AFTER_SECS=5`) in light and dark mode. The frame should appear at once, at the right scroll position, with no flash of the sheet before the live page fades in.

### Making the last frame free, 2026-12-06

PR #346, not merged: the fix does not work yet.

`just mem-tabs 60`, 3 runs each, A and B interleaved. Medians per role, at the end:

| | Renderers | GPU | Browser |
| --- | --- | --- | --- |
| off | 3103 MB | 1156 MB | 1056 MB |
| on, capture at every hide | 3224 MB | 1246 MB | 1071 MB |
| off, second session | 3094 MB | 1183 MB | 1058 MB |
| DevTools attached, no screenshot | 3086 MB | 1158 MB | 1061 MB |

- The screenshot is the cost, not the DevTools session. The GPU process gains about 90 MB in all 3 runs. Renderers vary more, from 20 to 150 MB.
- A capture with no clip, so Chromium does not draw the page again at another scale, then shrunk to CSS pixels with the `image` crate on the capture thread: the same +90 MB in the GPU process. The readback itself leaves the memory.
- The headline total of `mem-tabs` comes from a different moment than the per-role figures and moves 100 MB between runs. Compare roles.
- Capture just before unload instead, so what the readback leaves goes with the page: it fails. `tab_views.release` drops the last owner of a hidden tab's NSView, and CEF closes the browser about 5 ms later, before the capture runs. To finish it, the model has to keep the view until the capture ends. A view with no window may not draw a frame, so test that first.
- Agent screenshots in `agent/capture.rs` use the same clip and scale, so each one makes the page draw again. Worth a memory check of its own.
- Not followed up: the ad blocker's hiding lookup, `blocking::hide`, takes 0.2 to 0.55 ms on the UI thread at each main frame commit. That is too small to explain the 6 ms back and forward gap with Chrome, which this round did not look into.

### On for everyone, 2026-12-06

Shipped with its flag removed, ADR 0062. It now refuses `no-store` pages and pages with a password or one-time code in use, keeps the 12 newest frames for 30 minutes at most, and dims, then drops, a picture whose page is late.

- `just instant-bench --phases tabs --sites 5 --rounds 3`: unloaded return p50 98 ms on main, 16 ms with frames, 106 ms in Chrome. Every return in the run showed its frame.
- `just mem-tabs 20,60 --runs 2`, main, this change and Chrome interleaved: 2390, 2456 and 2818 MB at 20 tabs; 5668, 5825 and 7092 MB at 60. +3% over main, all of it in renderers. The GPU process was level this time, where #346 saw +90 MB. tandem stays 13% and 18% below Chrome.
- Not tried again: capturing at unload (#346's view lifetime problem) and shrinking on the capture thread (same cost in #346).

## Links loaded ahead on sites whose policy refuses the rule

What: a fallback in `TANDEM_LINK_AHEAD`'s script. MDN, go.dev and postgresql.org have a Content-Security-Policy without `unsafe-inline`, so they refuse the inline speculation rule and got nothing ahead. When the policy refuses tandem's rule, the page fires `securitypolicyviolation` on it. The script then switches that page to a `<link rel=prefetch>` for the current link and every later one. All three policies allow `'self'`, and the script only loads same-origin links, so the policy lets the fetch through. The rest of the script's rules stay: one link at a time, chosen by tandem, dropped when the page hides.

Routes looked at and not taken:

- **The `Speculation-Rules` response header**, pointing at a rules file tandem serves. CEF cannot add a header to a response. `OnResourceResponse` sees it read-only, and a response filter changes only the body. Serving the document through tandem's own resource handler would put tandem in the path of every page load. Not worth it for this.
- **An isolated world.** CEF gives no isolated world to an Alloy browser's renderer, short of DevTools, which the human's tabs do not use and which turns prerendering off where it works.
- **A browser-side prefetch call.** Chromium has embedder prefetch in `content`, but CEF does not expose it. That needs a patch.

Numbers: `just instant-bench --ab "" "TANDEM_LINK_AHEAD=1" --rounds 3 --phases links --site mozilla --site go.dev --site postgresql`, twice. `--site` can now be repeated. Link clicks, 9 per variant:

| | p50 | p95 | Memory end | Memory peak |
| --- | --- | --- | --- | --- |
| off | 166 to 175 ms | 237 to 249 ms | 545 to 549 MB | 641 to 659 MB |
| `1` | 103 to 110 ms | 178 to 182 ms | 547 to 548 MB | 653 MB |

B minus A per round: p50 -62 ms (-64 to -58) and -65 ms (-68 to -61), mean -37 and -44 ms. Memory end -2 MB and +1 MB, peak -6 MB and +11 MB, within noise. Back and forward did not change. None of these three got a click under 50 ms. Before this change `1` did nothing on these sites, so off stands for the old behaviour.

Per site, median of 3:

| | off | `1` | Served with `1` |
| --- | --- | --- | --- |
| MDN | 166 ms | 103 ms | HTTP cache |
| go.dev | 229 ms | 181 ms | warm |
| postgresql.org | 85 ms | 89 ms | warm |

Findings:

- **The fallback helps only where the document may be cached.** The replay's log, now at trace level, shows every prefetch reaching the server with `Sec-Purpose: prefetch`. MDN's document has `max-age=3600` and the click reads it from the cache. go.dev's and postgresql.org's documents have no `Cache-Control`, `ETag` or `Last-Modified`. Chromium fetches them again on the click, so the prefetch is wasted. go.dev still saves one round trip: its link goes through a 301, and the redirect is cached. Only a speculation-rules prefetch, which keeps the document outside the HTTP cache, would help those two.
- **Each such page sends the site one policy report**, for the first refused rule. Before, every hover sent one. The report carries the rule's first 40 characters on sites that ask for samples (MDN does), which shows a same-origin address the human pointed at.
- A wasted fallback prefetch costs what a speculation-rules prefetch costs: one GET of the document with the page's cookies. It is kept in the HTTP cache, not in memory.

Status: merged into the nightly branch, behind `TANDEM_LINK_AHEAD`, off by default.

## Links loaded ahead with a person's pointer, and the trigger tuned

What: `just instant-bench --pointer human`, a pointer that takes a person's way to the link, and two new `TANDEM_LINK_AHEAD` values, `hover:N` and `intent:N`, then `auto`. The straight pointer goes right to the link, so the first runs saw no waste. The human pointer, in `instantbench/pointer.rs`, is seeded and the same in every browser of a round. It starts where it was left, sometimes scrolls first with the wheel, moves along a curve in the time Fitts's law gives, stops on another link on the way on 4 clicks in 10 (150 ms to 1 s), overshoots on 3 in 10, rests 50 to 250 ms on the link and holds the button 70 to 140 ms. The replay now counts every request from the start of each click to the end of its back and forward, and the prefetches among them by `Sec-Purpose: prefetch`. A prefetch of anything but the clicked link, or a second one of it, is wasted. `docs/performance.md` has the details.

Variants:

- `hover:N`: the hover delay, 80 ms for `1`.
- `intent:N`: the hover wait starts again on each move faster than 0.3 px per ms on the link, so only rest counts.
- `press`: only the button going down.
- `auto:N`, `auto` for 80 ms: always on press, and on an N ms hover only when this page's own document took 100 ms or more to its first byte, longer than a person holds the button. A document from the cache or loaded ahead says nothing of the network, so Chromium's estimate (`navigator.connection.rtt`) stands in, above 100 ms only, since it starts at 100 ms before it has seen enough.

The hover also changed for every value: moving between parts of one link keeps its wait going, where before each part started it again.

Sweep, `just instant-bench --phases links --sites 12 --rounds 3 --pointer human --ab ...`, all variants interleaved in one session, 36 link clicks each. Wasted and requests are per click.

| 50 ms round trip | Under 50 ms | p50 | p95 | Mean, B minus off | Prefetches | Wasted | Requests |
| --- | --- | --- | --- | --- | --- | --- | --- |
| off | 0% | 114 ms | 234 ms | | 0.14 | 0.06 | 18.5 |
| `press` | 25% | 107 ms | 198 ms | -50 ms | 1.14 | 0.14 | 18.9 |
| `hover:50` | 25% | 106 ms | 182 ms | -50 ms | 2.22 | 1.22 | 19.7 |
| `1` (80 ms) | 25% | 106 ms | 186 ms | -47 ms | 1.83 | 0.83 | 19.2 |
| `hover:120` | 25% | 106 ms | 179 ms | -51 ms | 1.67 | 0.67 | 18.9 |
| `hover:200` | 25% | 109 ms | 182 ms | -48 ms | 1.53 | 0.53 | 18.9 |
| `intent:50` | 28% | 107 ms | 185 ms | -48 ms | 1.83 | 0.83 | 19.1 |
| `intent:80` | 25% | 105 ms | 186 ms | -51 ms | 1.72 | 0.72 | 19.2 |

With `--rtt-ms 150`, a slower network, in a second session:

| 150 ms round trip | Under 50 ms | p50 | p95 | Mean, B minus off | Wasted |
| --- | --- | --- | --- | --- | --- |
| off | 0% | 242 ms | 541 ms | | 0.06 |
| `press` | 0% | 203 ms | 442 ms | -87 ms | 0.14 |
| `1` (80 ms) | 25% | 150 ms | 386 ms | -129 ms | 0.86 |
| `hover:200` | 22% | 203 ms | 398 ms | -114 ms | 0.53 |
| `intent:80` | 25% | 151 ms | 385 ms | -129 ms | 0.75 |

Then `auto` against them, at both round trips, one session each:

| | Under 50 ms, 50 ms rtt | Mean vs off | Wasted | Under 50 ms, 150 ms rtt | Mean vs off | Wasted |
| --- | --- | --- | --- | --- | --- | --- |
| off | 0% | | 0.06 | 0% | | 0.06 |
| `press` | 25% | -50 ms | 0.14 | 0% | -87 ms | 0.14 |
| `1` | 25% | -49 ms | 0.83 | 25% | -131 ms | 0.81 |
| `auto` | 25% | -50 ms | 0.14 | 25% | -133 ms | 0.86 |

Memory end and peak moved within plus or minus 13 MB of off for every variant, within noise.

Findings:

- **With a person's pointer, hover at 80 ms wastes 0.8 prefetches a click.** That is 0.77 above off, where the pages' own prefetch hints cost 0.06. Nearly all of it is the pointer stopping on another link on the way. A pass over a link at speed is too short for any delay tried. The cost to the site is about 0.7 more requests a click out of 19, mostly to pages it then serves for nothing.
- **On a 50 ms round trip, press alone is as fast as any hover.** A press starts the fetch 70 to 140 ms before the click, which covers one round trip. What is left after that is render-blocking CSS and layout, which no fetch ahead removes. A hover's earlier start buys nothing there and costs 0.7 wasted prefetches a click.
- **On a 150 ms round trip, the hover is what reaches 50 ms.** A press no longer covers the fetch: 0% under 50 ms against 25% with a hover, and 40 to 50 ms slower at the median.
- **`intent` cut little waste.** The waste is from rests on other links, which look like intent. A longer delay, 200 ms, cut waste a third but lost a fifth of the gain on the slow network.
- **`auto` takes each case's winner.** Press waste where the network is fast, hover speed where it is slow, read from the page's own document.
- `navigator.connection.rtt` read 100 ms on both round trips at first, Chromium's starting value, so on its own it cannot tell them apart. The document's own time to first byte can: 58 against 158 ms.

Rerun with another seed (`--seed 11`), `1` against `auto`, one session per round trip:

| | Under 50 ms, 50 ms rtt | Mean vs off | Wasted | Under 50 ms, 150 ms rtt | Mean vs off | Wasted |
| --- | --- | --- | --- | --- | --- | --- |
| off | 0% | | 0.03 | 0% | | 0.03 |
| `1` | 25% | -56 ms | 1.03 | 25% | -130 ms | 0.97 |
| `auto` | 25% | -53 ms | 0.11 | 22% | -126 ms | 0.97 |

Chrome, with the same pointer and seeds, 50 ms round trip, 2 rounds, 24 link clicks: 4% under 50 ms, p50 122 ms, p95 224 ms, 0.04 wasted prefetches a click (the pages' own hints), memory end 840 MB, peak 1128 MB. tandem off in the same session: 0%, 119 ms, 245 ms, 0.04, 587 MB, 832 MB. So tandem with `auto` is at 25% under 50 ms against Chrome's 4%, for 0.07 more wasted prefetches a click on a fast network.

Not tried: `auto` with the `intent` rule, which cut the slow network's waste by about a tenth in the sweep. Cross-origin links warmed on hover: not built, since the replay serves only the recorded sites' own pages.

Status: merged into the nightly branch, off by default. The setting to use is `TANDEM_LINK_AHEAD=auto`. The other values stay for tuning.

Later: `auto` shipped on for everyone, with stronger safety rules, and the flag and its other values were removed. See [ADR 0062](../adr/0062-link-ahead-for-everyone.md).

## Seen frames: a page opened again shows as it looked, 2026-12-06

`TANDEM_SEEN_FRAMES=1`, default off. The last frame (ADR 0061) belongs to a tab. A seen frame belongs to an address: the top of a page, captured 300 ms after it finishes loading in a shown human tab, and when its tab leaves the screen at the top. When a tab later opens that address afresh, by a link, the command bar or a bookmark, the frame covers the tab until the new page paints. History steps, reloads, form posts and redirects are never covered. The rules are in `tandem_ui_mac::model::seen_frame`: the same privacy rules as last frames, memory only, 24 frames at most, 30 minutes at most, one profile, and only in a view of the same width, height and appearance.

The instant bench gained two sources for it, in both browsers: `link again`, the same link clicked again after a second on its page and going back, and `typed revisit`, the second typed visit, before load ahead takes over. `--keep-logs` keeps every run's log.

`just instant-bench --rounds 3 --sites 6 --tab-sites 4 --ab "TANDEM_SEEN_FRAMES=0" "TANDEM_SEEN_FRAMES=1"`, release bundle, 6 runs, none failed:

| | A, off | B, on | B minus A, median over rounds (range) |
| --- | --- | --- | --- |
| link again p50 | 55 ms | 24 ms | -30 ms (-30 to -24) |
| link again p95 | 154 ms | 32 ms | |
| link again under 50 ms | 39% | 100% | +67 pts (+50 to +67) |
| typed revisit p50 | 115 ms | 45 ms | -67 ms (-70 to -42) |
| typed revisit under 50 ms | 0% | 92% | +100 pts (+75 to +100) |
| first visits, back, forward, tab returns | | | within noise |
| memory end | 752 MB | 832 MB | +80 MB (+58 to +89) |

- Every revisit in B showed its seen frame. A first visit, back, forward and the load ahead path are unchanged.
- The first try matched the frame's width to the view's and never showed one: the page's viewport leaves out the 15 pt scroll bar. Frames now keep the view's size at capture.
- The cost is memory, about +11% here. ADR 0061 traced the same cost to the capture's readback. Seen frames add one readback per page load in a shown tab.

Next: read the cost by process role, and capture on load only addresses the human has visited before, so first visits cost nothing. Then `just mem-tabs` against Chrome, the bar ADR 0061 set.

Found on the way: two crashes in the hang watch, in runs with the flag on and off. Its tick read the view of a browser that had started closing, before CEF reported the close. A browser now leaves the hang watch when it is asked to close or its view is removed.

## Seen frame swap: lifting later did not match better, 2026-12-06

The experiment branch was kept local. The idea: first paint is often only a header or text before web fonts, so lifting a seen frame then might read as the page going backwards. The branch tried lifting it later and fading longer when the live page differs from the picture.

What the branch built:

- `timing.js` also notes each largest contentful paint candidate, a few at most.
- Three lift rules behind `TANDEM_SEEN_FRAME_LIFT`: `paint`, the shipped rule. `content`, once the largest contentful paint is quiet for 100 ms, or at load end, capped at 400 ms after first paint. `match`, at first paint if the page already looks like the picture, else as `content`.
- A glimpse: a 64 px wide DevTools capture of the live page, compared with the picture on a 32 cell wide brightness grid. A lift with more than 15% of cells off by more than 8% faded over `base`, else over `fast`.
- The instant bench recorded, for each seen frame navigation, when the picture lifted and how different the page looked then.

`just instant-bench --rounds 3 --sites 6 --tab-sites 4 --ab "TANDEM_SEEN_FRAMES=1 TANDEM_SEEN_FRAME_LIFT=paint" "… content" "… match"`, replay, release bundle, 30 seen frame navigations per arm, none failed:

| | paint | content | match |
| --- | --- | --- | --- |
| lift from input, p50 | 71 ms | 120 ms | 129 ms |
| lift from input, p95 | 239 ms | 170 ms | 170 ms |
| cells differing at the lift, p50 / p90 | 10% / 21% | 10% / 20% | 10% / 20% |
| lift minus paint's, per round | | +50 ms (+42 to +57) | +54 ms (+49 to +59) |

Live sites, 2 rounds, `paint` against `content`: +45 ms (+43 to +47) to the lift, cells differing p50 10% in both, p90 20% against 41%.

- The difference at the lift is a fixed number per site, the same in every rule and round: Wikipedia 4%, Hacker News 0 to 1%, BBC 21 to 26%. It is content that changed between visits, not a page half drawn. On these sites the first paint already looks as complete as the page gets.
- The glimpse costs 20 to 45 ms before a lift can start, so `match` lifted no sooner than `content`. Any rule that compares before it lifts pays this.
- The first frame shown, memory and every other source were within noise.

So the shipped rule stays: lift at first paint over `fast`. Worth trying only with a site whose first paint is clearly partial, such as text waiting on a web font, and then with a signal the page sends, not a capture.

Shipped from it: the pointer over a frame is the plain arrow, so the hand of the link just clicked does not stay over a picture that cannot be clicked.

## Links prerendered on hover, 2026-12-06

What: `TANDEM_LINK_PRERENDER`, a `Test` flag, off by default, on a CEF built with the prerender patch, then `cef-patches-experimental/prerender-behind-a-switch.patch`. Follows [should tandem patch CEF to prerender link clicks](prerender-decision.md), which measured prerender on press and asked for two things: the missed clicks explained, and prerender from the hover.

- **Tiered hover.** Link ahead's script keeps prefetch as it is: on press, and on an 80 ms hover where the network is slow. It now also prerenders once the pointer has rested on a link for 120 ms (`1`), or N ms (`hover:N`), and on press (`press` does only that). One link at a time per page, as before: a newer link replaces the rule, and a hidden page drops it. A prerendered link the pointer leaves for 400 ms drops back to a prefetch, which frees its renderer. An overshoot that comes back keeps it. The safety rules are the same: same origin, no action words or one-time keys, no modifier keys, never in a private window or a tab an agent holds.
- **Pages whose policy refuses the rule.** MDN, go.dev and postgresql.org refuse an inline speculation rule. The script now hands those links to the browser process instead. The renderer gives the script a native function, taken before the page's scripts run, which sends a `cef-speculation` message with the link. The patched CEF reads it in `CefFrameHostImpl::SendMessage` and sets that frame's speculation candidates itself, through Chromium's `PreloadingDecider`. It takes only a same-origin `http` or `https` link of the tab's active main frame, and only with the switch. Its candidates replace the page's own, which matters only on a page with a strict policy and rules of its own. Without the flag those pages keep the `<link rel=prefetch>` fallback.
- **In-process DevTools was not used.** Chromium refuses to prerender in a page with a DevTools session that has no tab target, which is how CEF attaches. Speculation rules sent that way would turn prerendering off on the page they were meant for.
- The patch grows from 3 files to 4, about 60 lines more, all behind `--enable-cef-prerender`. The rebuild took 2 min build, 1 min distrib.

### The missed clicks were the benchmark

The prerender decision saw 4 of 36 clicks never show. Logging the tab's targets on a miss showed the tab on the clicked page every time, in the primary main frame. The benchmark had lost it: the page it followed detached before the prerendered page took its place, and it then followed the prerender, or kept a session the browser no longer knew. A call sent to the old page just before it detached never got a reply and waited 30 s.

The benchmark now attaches the tab target again and follows its shown page when that happens, and a call to a page that gave way is sent again to the new one. Attaching the page on its own is not enough: Chromium then turns prerendering off for the rest of the run. In the two sessions below, 0 of 288 link clicks were missed, and 0 of 576 back and forward. The browser showed the right page in every case.

The benchmark also now counts prerenders apart (started, shown, wasted), counts only a prerender's document as a page loaded ahead, not its subresources, and reports the CPU time of the process tree.

### Numbers

`just instant-bench --phases links --sites 12 --rounds 3 --pointer human --ab "" "TANDEM_LINK_PRERENDER=press" "TANDEM_LINK_PRERENDER=hover:60" "TANDEM_LINK_PRERENDER=1" "TANDEM_LINK_PRERENDER=hover:200"`, interleaved, 36 link clicks each, 50 ms round trip:

| | Under 50 ms | Under 100 ms | p50 | p95 | Memory end | Memory peak | CPU per run | Missed |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Link ahead today | 22% | 47% | 102 ms | 186 ms | 599 MB | 837 MB | 9.4 s | 0 |
| `press` | 44% | 75% | 76 ms | 145 ms | 612 MB | 857 MB | 9.0 s | 0 |
| `hover:60` | 69% | 94% | 41 ms | 110 ms | 630 MB | 880 MB | 9.3 s | 0 |
| `1` (120 ms) | 78% | 89% | 41 ms | 110 ms | 611 MB | 874 MB | 9.6 s | 0 |
| `hover:200` | 67% | 86% | 31 ms | 114 ms | 613 MB | 878 MB | 9.5 s | 0 |

B minus A per round, link clicks:

| | p50 | Mean | Under 50 ms | Memory end | Memory peak | CPU |
| --- | --- | --- | --- | --- | --- | --- |
| `press` | -26 ms (-56 to -21) | -26 ms | +25 pts (+17 to +25) | +21 MB | +22 MB | -0.4 s |
| `hover:60` | -53 ms (-63 to -52) | -46 ms | +50 pts (+33 to +58) | +24 MB | +43 MB | -0.1 s |
| `1` | -60 ms (-64 to -57) | -52 ms | +58 pts (+42 to +67) | +20 MB | +34 MB | +0.2 s |
| `hover:200` | -67 ms (-72 to -63) | -48 ms | +50 pts (+33 to +50) | +21 MB | +41 MB | +0.3 s |

Back and forward did not change.

Prerenders over the 36 clicks of each variant:

| | Started | Shown | Wasted | Wasted per click | Wasted prefetches per click |
| --- | --- | --- | --- | --- | --- |
| `press` | 36 | 32 | 4 | 0.11 | 0.22 |
| `hover:60` | 70 | 32 | 38 | 1.06 | 1.03 |
| `1` | 56 | 32 | 24 | 0.67 | 0.64 |
| `hover:200` | 52 | 32 | 20 | 0.56 | 0.53 |

4 of the 36 clicks are served from the HTTP cache in every variant, with nothing to load ahead.

With a 150 ms round trip (`--rtt-ms 150`), one session, `""`, `press` and `1`:

| | Under 50 ms | Under 100 ms | p50 | p95 | Memory end | Memory peak |
| --- | --- | --- | --- | --- | --- | --- |
| Link ahead today | 25% | 39% | 151 ms | 369 ms | 591 MB | 828 MB |
| `press` | 50% | 64% | 48 ms | 257 ms | 622 MB | 845 MB |
| `1` | 67% | 83% | 41 ms | 198 ms | 625 MB | 875 MB |

`1` minus today: p50 -100 ms (-119 to -96), under 50 ms +50 pts (+17 to +58), memory end +33 MB, peak +46 MB, CPU +0.1 s (-0.9 to +1.2). 0 of 108 link clicks missed.

Chrome, same pointer and sites, 2 rounds against tandem as it ships: Chrome 0% under 50 ms, p50 136 ms, p95 228 ms, memory end 877 MB, peak 1217 MB, CPU 13.4 s a run. tandem as it ships in the same session: 8%, 103 ms, 191 ms, 593 MB, 840 MB, 9.2 s. So with `1`, tandem is at 78% under 50 ms and about 610 MB at the end, against Chrome's 0% and 877 MB.

At 60 tabs, `just mem-tabs 60 --browser tandem --browser chrome --variant b= --variant-env b=TANDEM_LINK_PRERENDER=1`, one run each, by process role:

| | 60 tabs | Peak | Browser | Renderers | GPU | Utility |
| --- | --- | --- | --- | --- | --- | --- |
| tandem, off | 5742 MB | 6689 MB | 1034 MB | 3438 MB | 1131 MB | 31 MB |
| tandem, `1` | 5534 MB | 6561 MB | 1035 MB | 3284 MB | 1095 MB | 31 MB |
| Chrome | 7279 MB | 8385 MB | 1937 MB | 3730 MB | 1178 MB | 38 MB |

The 208 MB between off and on is noise: the benchmark opens pages and never rests the pointer on a link, so nothing is prerendered. The browser process, where the flag's switch and script could cost anything, is level. Chrome's viewport was 1280x733 against tandem's 1280x820, so its pages painted a little less. With prerendering, at most one page per visible tab is held, so at many tabs the cost stays one renderer, about 35 MB. tandem stays 21% below Chrome.

Findings:

- **The hover is what prerender needed.** On press, a prerender has the 70 to 140 ms the button is held. After a 120 ms rest it has the rest of the rest plus the press. Under 50 ms went from 44% on press to 78%, and p95 fell to about 110 ms, where prefetch had left it at 186 ms.
- **120 ms is the best threshold measured.** 60 ms wastes half again as many prerenders (1.06 a click against 0.67) for no more clicks under 50 ms. 200 ms misses links the pointer rests on only briefly, and under 50 ms falls back to 67%.
- **Two thirds of a wasted prerender per click, at little CPU cost here.** Nearly all of the waste is the human pointer stopping on another link on its way, for 150 ms to 1 s, which looks like a rest. The process tree's CPU time moved within the noise of the runs (+0.2 s a run of 12 clicks, range -0.2 to +2.0). It leaves out renderers that exited, so a cancelled prerender's last work is not counted. Each wasted prerender is a page's scripts run for a page never shown, which an analytics script that ignores `document.prerendering` would count.
- **Memory is about +20 MB at the end and +35 MB at peak**, one prerendered page per visible tab. tandem stays about 270 MB below Chrome at the end.
- **The policy route works.** MDN, go.dev and postgresql.org went from 101 ms at the median, none under 50 ms, to 27 ms, all under 50 ms, in a first 3-site check.

Not done: predicting the link from the pointer's path, to start before the hover settles. With 78% under 50 ms, what is left is mostly the heaviest pages and links the pointer rests on for under 120 ms.

Status: shipped on for everyone in the same PR, with `1`'s 120 ms hover, as [ADR 0064](../adr/0064-prerender-links-on-hover.md). The flag and its other values are gone. The patch is now `cef-patches/0005-prerender-links-on-hover.patch`. Before shipping it gained three safety rules: only browsers tandem marks may prerender, so never an agent's tab or a private window; a prerendered page's navigations never reach tandem's handlers, and it opens no popup; and the script asks the browser process before each prerender, which refuses a link a pinned tab would open in a new tab. `just prerender-check` checks them in a background run. A rerun after them, 3 rounds: 75% under 50 ms, 97% under 100 ms, p50 33 ms, p95 98 ms, no missed clicks.
### Seen frames at almost no memory, 2026-12-07

The +80 MB was not the frames and not the readback. It was the DevTools session around each capture. `instant-bench` now prints the end memory by process role, which showed it: renderers +64 MB, GPU +13 MB, browser +5 MB.

Each step was taken out in turn, flag on against off, 3 rounds each:

| Variant | Renderers | GPU |
| --- | --- | --- |
| capture as shipped | +64 MB | +13 MB |
| no capture on load | +0 MB | +8 MB |
| capture on load, no screenshot | +41 MB | +2 MB |
| screenshot without its clip | +41 MB | +16 MB |
| observer only, then the release messages | +42 MB | -6 MB |
| observer only, no release messages | +1 MB | +2 MB |
| a layout call, no release messages | +0 MB | -10 MB |
| full capture, no release messages | +23 MB | +15 MB |

- About 40 MB came from `devtools::release`, run after every capture. It sends the domain disables an agent's hand-back needs to a page that never had them on. Something in that list keeps renderer memory for good, in every renderer the capture touched. A seen frame captures every page load, so that was every renderer.
- The rest came from the screenshot's clip. `Page.captureScreenshot` with a clip emulates another viewport and resizes the page's view, so the page lays out and draws twice more.
- CEF attaches its DevTools client on the first message and keeps it until the browser closes. A patch that detached it again did not help on its own: the memory was already spent.

What changed:

- Patch 0007 answers `Tandem.captureSurface` in CEF's DevTools controller, with no session. It copies the page's surface as Chrome does for its tab thumbnails, scaled in the GPU to at most 1600 pixels wide and one pixel per CSS pixel, and encodes the JPEG on the thread pool. It raises the page's capturer count while it copies, as DevTools does. Without that, a view that has just left the window draws no frame, and every capture as a tab hides timed out.
- The checks before a capture, at the top and no secret field in use, run in the page's main frame over a process message (`frame_check.rs`), not `Runtime.evaluate`.
- A capture adds the message observer for the reply, in the browser process only, and removes it. It sends no release messages.

`just instant-bench --rounds 3 --sites 6 --tab-sites 4 --ab "TANDEM_SEEN_FRAMES=0" "TANDEM_SEEN_FRAMES=1"`, release bundle, 6 runs, none failed:

| | A, off | B, on | B minus A, median over rounds (range) |
| --- | --- | --- | --- |
| link again p50 | 54 ms | 25 ms | -28 ms (-29 to -21) |
| link again under 50 ms | 44% | 100% | +67 pts (+33 to +67) |
| typed revisit p50 | 99 ms | 44 ms | -38 ms (-60 to -28) |
| typed revisit under 50 ms | 0% | 100% | +100 pts |
| unloaded return p50 | 18 ms | 28 ms | +10 ms (-1 to +10), 100% under 50 ms in both |
| memory end | 762 MB | 765 MB | +8 MB (+1 to +21) |
| renderers, GPU, browser | | | -0, +5, +1 MB |

Before, the same bench gave +80 MB (+58 to +89). The cost is 10 times smaller, not the 100 times aimed for. What is left is about 2 MB of kept JPEGs in the browser process and a few MB in the GPU process. This bench measures as the last page opens, before the GPU's scratch textures are purged after 5 s idle.

`just mem-tabs 20,60 --browser tandem --browser chrome --variant seen= --variant-env seen=TANDEM_SEEN_FRAMES=1 --runs 2`, interleaved, which holds 30 s before it measures:

| | 20 tabs | 60 tabs |
| --- | --- | --- |
| tandem, seen frames off | 2343 MB | 5563 MB |
| tandem, seen frames on | 2325 MB | 5532 MB |
| Chrome 158 | 2773 MB | 6936 MB |

Seen frames on is level with off, within the runs' ranges. tandem is 16% below Chrome at 20 tabs and 20% below at 60. Chrome's page viewport is 1280x733 against tandem's 1280x820. Last frames ride on the same capture, so their cost went too: ADR 0061 measured them at +66 MB at 20 tabs and +157 MB at 60 over no frames. This run is another session, so it is not compared number for number.

- A CEF built without patch 0007 keeps no frames at all and logs a warning once. Rebuild CEF with `just build-cef-codecs --from gen` before this ships.
- Not followed up: which of the release messages keeps the memory. Agents' tabs are given back through the same list.

