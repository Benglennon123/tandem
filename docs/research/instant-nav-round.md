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

- 2026-12-07, round 1: `TANDEM_TAB_AHEAD`. An unloaded tab loads again, hidden, once the pointer rests on its row for 120 ms. One at a time. One not opened unloads again 10 s after the pointer leaves. The bench now rests the pointer on the row 216 ms before the press, as for a link, in both browsers. `--ab TANDEM_TAB_AHEAD=0 TANDEM_TAB_AHEAD=1 --phases tabs --sites 5 --rounds 3`, live page of the unloaded return: p50 105 to 15 ms, p75 122 to 16 ms, p95 128 to 45 ms, under 50 ms 0% to 100%. The reload starts about 85 ms before the press, so MDN and lobste.rs painted before it. Memory end +7 MB, peak +29 MB. `just mem-tabs 20` with the flag: 2293 MB against 2324 MB off, level, Chrome 2899 MB. Kept, behind the flag, off. Turning it on is the human's call. On for everyone since 2026-12-07, with closed rows warming their site, in ADR 0070.
- 2026-12-07, checked, nothing to change: is a loaded tab's 2 ms return honest? A second animation frame after the tab turns visible, read 300 ms later, came 11 to 21 ms after the press in tandem and 8 to 17 ms in Chrome, at 4 tabs and at 10 (more than the 5 frames Chromium keeps saved). The page is on screen within a frame or two in both. Kept local, no PR.
- 2026-12-07, checked, nothing to change: an unloaded return with no hover. The document starts 26 to 32 ms after the press in tandem against 13 to 18 ms in Chrome (a new tab over DevTools). The browser is made a run loop turn after the press, so at most about 10 ms is there to win. The first byte is at once from the cache, or one round trip for HN and docs.rs, which revalidate. First paint then takes 50 to 80 ms in both browsers: a new renderer and layout. No change gets this under 50 ms without keeping the page, and the last frame already covers it in 11 to 34 ms.

#### Tab switch summary

| | Before | After, `TANDEM_TAB_AHEAD=1` |
| --- | --- | --- |
| Loaded tab return, p75 / p95 | 3 / 7 ms | 2 / 5 ms (unchanged path) |
| Unloaded return, on screen (last frame), p75 / p95 | 31 / 34 ms | 16 / 47 ms (live page) |
| Unloaded return, live page, p75 / p95 | 122 / 128 ms | 16 / 45 ms |
| Unloaded return, live page under 50 ms | 0% | 100% |
| `just mem-tabs 20` | 2324 MB | 2293 MB (Chrome 2899 MB) |

Shipped into this branch: `TANDEM_TAB_AHEAD`, off by default (PR #372), and the bench's rest on the row before an unloaded return, with a log of where each reload spends its time.

For the human:
- Turning `TANDEM_TAB_AHEAD` on by default. It reloads a tab the pointer rests on for 120 ms, so a pass that stops on a row without clicking reloads that page once, and it unloads again 10 s later. Watch for waste in the trials, as for hover prerender.
- It only helps the pointer. Keyboard switching onto an unloaded tab still shows the last frame, then the live page about 100 ms later.
- A faster live page with no warning needs either keeping more pages (memory) or a CEF patch to reload an unloaded tab as a history navigation, from the cache without revalidating, as Chromium does for back and forward. That would save one round trip on pages that revalidate. Not tried.

### Back and forward, 2026-12-07

Release bundle of `t3/instant-back-forward` on `nightly/instant-nav-20261207`, Chrome as installed. M4 Pro, 24 GB. Sites replayed with a 50 ms round trip unless marked live.

#### The bench

`just instant-bench --phases walk` adds the history walk (see [performance](../performance.md#instant-navigations)). In one tab it opens six sites and clicks a link on each, 12 entries, then steps back 11 times and forward 11 times. Every step the cache did not serve keeps Chromium's reasons, from `Page.backForwardCacheNotUsed`. tandem steps through its chrome, as its buttons do, through the instant driver's new `back` and `forward`. Chrome steps over DevTools. About 20 s a run.

#### Baseline

`just instant-bench --browser tandem --browser chrome --phases links,walk --rounds 2`. Results in `bench/baselines/instant/20261207-walk-baseline.json`.

| | Source | n | Under 50 ms | Under 100 ms | p50 | p95 | Served |
| --- | --- | --- | --- | --- | --- | --- | --- |
| tandem | back, one step | 12 | 100% | 100% | 4 ms | 6 ms | bfcache 12 |
| tandem | forward, one step | 12 | 100% | 100% | 4 ms | 10 ms | bfcache 12 |
| tandem | walk back | 22 | 45% | 77% | 50 ms | 142 ms | bfcache 4, cache 18 |
| tandem | walk forward | 22 | 45% | 91% | 57 ms | 136 ms | bfcache 4, cache 18 |
| chrome | back, one step | 12 | 100% | 100% | 3 ms | 9 ms | bfcache 12 |
| chrome | forward, one step | 12 | 100% | 100% | 7 ms | 9 ms | bfcache 12 |
| chrome | walk back | 22 | 64% | 100% | 9 ms | 96 ms | bfcache 12, cache 10 |
| chrome | walk forward | 22 | 64% | 100% | 6 ms | 93 ms | bfcache 12, cache 10 |

Walk hit rate: tandem 8 of 44 steps (18%), Chrome 24 of 44 (55%). tandem hits every back step to depth 2, Chrome to depth 6. Memory at the end: tandem 771 MB, Chrome 1155 MB.

One step back or forward, which is what people mostly do, is already instant in both, 100% under 50 ms. A hit takes 2 to 13 ms in both, through tandem's chrome or DevTools alike. The gap is only in deeper steps.

#### Why the cache missed

Every reason, tandem and Chrome, replayed and live:

| Run | tandem | Chrome |
| --- | --- | --- |
| 6 sites, 1 run | CacheLimit 17, SubframeIsNavigating 1 | CacheLimit 10 |
| 12 sites, 2 runs | CacheLimit 82, SubframeIsNavigating 2 | CacheLimit 68, SubframeIsNavigating 2 |
| 12 sites live, 1 run | CacheLimit 42 | CacheLimit 34 |
| 6 sites with the link phase, 2 runs | CacheLimit 34, SubframeIsNavigating 2 | CacheLimit 20 |

Ranked:

1. **CacheLimit, about 95% of tandem's misses.** tandem keeps two pages per tab (`BackForwardCacheSize:cache_size/2` in `switches.rs`, a memory decision from December 2026). Chrome keeps six. This is the only reason tandem owns.
2. **SubframeIsNavigating**, a few, in both browsers. A site's iframe was loading when the page was left. The site's.
3. **Loading**, once, in tandem. The page was left before it finished loading. The site's, and the bench's pace.

Not seen, on 12 sites replayed and live: tandem's injected scripts, the helper extension, the ad blocker, DevTools on the tab, unload handlers, `Cache-Control: no-store`. Chromium on this CEF stores no-store pages as Chrome does (`CacheControlNoStoreEnterBackForwardCache` is on in code, at `restore-unless-cookie-change`, and CEF's content client allows it), so there is no privacy gap either way.

A miss loads from the HTTP cache, 25 to 140 ms. tandem's misses are as fast as Chrome's or faster: on 12 sites, 74% of tandem's walk back steps were under 50 ms against Chrome's 52%, with fewer hits.

No white flash on a miss was seen in the numbers: every miss painted within 140 ms of the input, inside Chromium's paint holding, which keeps the old page on screen until the new one paints. The bench cannot see pixels, so this needs a human eye.

#### Round 1: a bigger back/forward cache. A win, a default change, so for the human

`--ab` over `TANDEM_CHROMIUM_SWITCHES=--enable-features=BackForwardCacheSize:cache_size/N`, 3 rounds, walk only. Results in `bench/baselines/instant/20261207-walk-cache-size.json`.

| Pages kept | Walk hit rate | Walk back under 50 ms | Walk forward under 50 ms | Walk p50 back / forward | End memory | Peak |
| --- | --- | --- | --- | --- | --- | --- |
| 2, today | 18% | 55% | 45% | 49 / 57 ms | 759 MB | 844 MB |
| 3 | 27% | 61% | 55% | 41 / 45 ms | 792 MB | 922 MB |
| 4 | 36% | 67% | 58% | 33 / 35 ms | 892 MB | 981 MB |
| 6, Chrome's | 55% | 70% | 76% | 7 / 13 ms | 1072 MB | 1187 MB |

Chrome on the same walk ended at 1201 MB, then 1155 MB. Each page kept costs 33 to 90 MB on this walk, about 80 MB on average. Six pages stays below Chrome here, since tandem saves elsewhere. `just mem-tabs` never navigates, so it does not move.

Chromium already shrinks the cache under memory pressure (`BFCachePerformanceManagerPolicy`, on by default in CEF too): the visible tab keeps 3 and hidden tabs 1 on a warning, none on critical. So a bigger cache costs memory only while the Mac has it to spare.

Not shipped. The round rules leave default changes to the human. Recommendation: 4 pages, or 6 to match Chrome. 4 makes depth 3 and 4 instant for about +130 MB on a deep walk, and costs nothing at one step. See "For the human" below.

#### Round 2: the human's path in tandem. No gain to take

With back and forward sent through tandem's chrome instead of DevTools, a hit took 2 to 13 ms, the same as Chrome's 2 to 14 ms and as tandem over DevTools. Nothing on tandem's side of the button to speed up. Kept as the walk's way to step in tandem, since it is the human's path.

Two rounds with no shippable gain, so the round stops here.

#### For the human

- **The cache size.** Raise `BackForwardCacheSize:cache_size/2` to 4, or 6 as Chrome does, in `crates/tandem-engine-cef/src/switches.rs`, and update the back/forward cache section of `docs/performance.md`. Numbers above. Try it first with `TANDEM_CHROMIUM_SWITCHES=--enable-features=BackForwardCacheSize:cache_size/4`.
- **Swiping back does not work in tandem.** Chromium's two-finger history swipe needs a `RenderWidgetHostViewMacDelegate`, which Chrome sets and CEF does not, so a swipe on a page does nothing. The round's goal names the swipe. A swipe back needs either a CEF patch that sets a delegate and hands unconsumed horizontal overscroll to the app, or the app reading scroll phases over the page, plus the motion and look from `docs/brand.md`. Only 1 back step was counted in 24 hours of the human's own memory history, which may be why.
- **White flash.** Check by eye: go back three pages on a site you used a while ago, in light and dark, and look for a flash between the old page and the new one.

#### Memory

`just mem-tabs 20 --browser chrome --browser tandem`, 1 run each: tandem 2300 MB, Chrome 2782 MB, -482 MB, -17%. The viewports differ (tandem 1280x820, Chrome 1280x733), so pages paint different areas. The walk never runs there, and nothing this round ships changes memory.

#### Summary

- One step back or forward: 100% under 50 ms in tandem and Chrome, before and after. p75 4 ms, p95 6 to 10 ms in tandem.
- The deep walk, back and forward pooled, before and after: hit rate 18%, p75 90 to 94 ms, p95 136 to 137 ms. Chrome: 55%, p75 63 ms, p95 95 ms. With 6 pages kept (not shipped): 55%, p75 52 ms, p95 114 ms, +313 MB on the walk, still 130 MB below Chrome there.
- Memory: 17% below Chrome at 20 tabs, unchanged.
- Shipped: the history walk in `just instant-bench` with Chromium's miss reasons, and `back` and `forward` in the instant driver. No change to what tandem does.
- Needs the human: the cache size (a default), swipe back (a CEF patch or new chrome input, and its motion), and a look for a white flash.
