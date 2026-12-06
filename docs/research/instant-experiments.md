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

Verdict: not merged, since the bench shows no gain and the shared rules ask for one. The branch `t3/instant-predictor-wired` stays pushed, PR #341. `--seed-history` for the bench is merged. The replay's case stands: as many hits as 0054 with a third fewer loads ahead. Turning it on is the human's call. On that branch, the hook for other loads ahead, such as `TANDEM_LINK_AHEAD`'s links, is `State::predict_confidence(None, url)` in `mac/controller/predict.rs`.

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

`TANDEM_LAST_FRAME=1`, default off. PR #343, not merged: memory went up a little.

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
