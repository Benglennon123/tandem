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

Status: the predictor and replay are merged. It is not wired into the chrome yet. The command bar still runs ADR 0054's rule, and `just instant-bench` measures link clicks, not the bar.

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
