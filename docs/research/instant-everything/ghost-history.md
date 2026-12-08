# Ghost history

Worker of the "page is already here" round, 2026-12-08. Deep back and forward. Branch `t3/instant-ghost-history`, stacked on `t3/instant-picture-book`.

Known before: one step back is always the back/forward cache and under 50 ms. tandem keeps 2 pages per tab, Chrome 6. `cache_size/6` took the walk's hit rate from 18% to 55% for +313 MB, which the human called too much.

## What was built

Everything is behind `TANDEM_GHOST_HISTORY`, off.

1. **Pictures for every history entry.** A back or forward step to an entry the back/forward cache presumably let go covers the tab with the entry's picture at once, at any depth, while Chromium loads it again from the HTTP cache underneath. The picture lifts when the page paints, as the picture book's does. A page left at its top shows its picture from the picture book, on disk. A page left scrolled comes back scrolled, so when a tab leaves the screen away from its top, the capture tandem takes then is kept for that entry in memory (at most 24, about 2.4 MB). `apps/tandem-shell/src/ghost_history.rs`, rules in `crates/tandem-ui-mac/src/model/ghost_history/`.
2. **Which steps need a picture.** The app follows Chromium's own rule for the cache: the last N pages a tab left, oldest out first, cut by a new page, emptied under memory pressure (`model/ghost_history/cached.rs`). A step the cache presumably holds gets no picture, since it is on screen in 2 to 13 ms anyway. If the guess is wrong, a cached page lifts the picture at once at commit (`veils::restored`). N is read from the switches the browser runs with, so `cache_size/3` or `/4` is followed too.
3. **The tab's history from Chromium.** `LiveBrowser::history` reads every entry and the current one through CEF's navigation entry visitor, so the app knows the target of a step before it starts.
4. **Back intent, the cheap part.** After each step, the picture of the entry one further the same way is decoded ahead off the main thread, one at a time, since people walking back often step again.
5. **Two-finger swipe.** CEF patch 0008 and the app side. See below.
6. **The bench.** The walk asks tandem's driver whether a picture covered each step. A covered step counts from the frame that showed the picture, keeps the live page's paint as `live_ms`, and the summary counts `ghosts`.

## Swipe back and forward

The earlier round said CEF sets no `RenderWidgetHostViewMacDelegate`. On CEF 158 that is no longer so: Alloy tabs get Chrome's `ChromeWebContentsViewDelegateViewsMac` through `ChromeWebContentsViewDelegateCef`, and with it Chrome's `ChromeRenderWidgetHostViewMacDelegate` and `HistorySwiper`. Its classes are in tandem's framework (`strings` finds `HistorySwiper` and `HistoryOverlayController`). So a swipe should already go back, with Chrome's arrow bubble, and navigate the WebContents behind tandem's back. Nothing here could check that: there is no way to make a trackpad swipe without desktop controls.

Patch `scripts/release/cef-patches/0008-history-swipe-to-the-app.patch`: with `--tandem-history-swipe`, a trackpad swipe draws nothing and navigates nowhere. The swiper posts `TandemHistorySwipe` notifications (`began`, `progress`, `navigate`, `ended`) with the page's view. A Magic Mouse swipe keeps Chromium's path. The engine adds the switch when `TANDEM_GHOST_HISTORY` is on.

App side: `apps/tandem-shell/src/history_swipe.rs` hears them (`tandem_ui_mac::mac::watch_history_swipes`), draws the target entry's picture in from the edge it comes from (back from the left), following the finger up to a third of the page when the swipe would go (`model/ghost_history/swipe.rs`, `mac/swipe_veil.rs`). When it goes, the tab steps through the chrome as the back button does, so the full picture covers it until the page paints. Let go early and the picture slides out over 120 ms. With Reduce Motion nothing slides.

CEF build: done overnight. `just build-cef-codecs --from gen` with all eight patches built, packaged and installed in 4 minutes, to a scratch install so the shared CEF stayed as it was. The framework holds `TandemHistorySwipe` and `tandem-history-swipe`. tandem was not bundled against it, and no swipe could be made, so the swipe is untested end to end. Shipping the patch is the human's call.

## Measurements

The Mac's display was off from 23:55 UTC, so no display link ticked all night. Every on-screen picture time is unmeasured: the bench counts `ghosts 0` though the app's log shows a ghost on every deep step but one. What holds is each step's first paint, from the probe, and memory. A morning run with the display on must time the pictures: `just instant-bench --phases walk --rounds 3 --ab "TANDEM_PICTURE_BOOK=1" "TANDEM_PICTURE_BOOK=1 TANDEM_GHOST_HISTORY=1"`.

M4 Pro, release bundle of this branch on `t3/instant-picture-book`, six sites replayed at a 50 ms round trip, 22 steps a run, 3 rounds, arms interleaved. Times are the live page's first paint, back and forward pooled, B minus A medians over rounds.

### Round 1: the memory curve of a bigger cache

`--ab` over `BackForwardCacheSize:cache_size/N`, with ghosts on for 3 and 4 (the cache size does not depend on them).

| Pages kept | Walk hit rate | Back hits to depth | End memory | Peak | vs today, end / peak |
| --- | --- | --- | --- | --- | --- |
| 2, today | 18% | 2 | 768 MB | 843 MB | |
| 3 | 27% | 3 | 805 MB | 899 MB | +35 / +56 MB |
| 4 | 36% | 4 | 913 MB | 987 MB | +145 / +145 MB |
| 6, Chrome's | 55% | 6 | 1086 MB | 1188 MB | +320 / +345 MB |

A second session gave cache 3 at +46 / +105 MB. Each page kept costs about 40 to 110 MB here, more as deeper pages are bigger sites. Live paint at 4: p50 -10 ms, under 50 ms +9 points. At 6: p50 -45 ms, +27 points, the only arm that moves the live page much.

### Round 2: purge a cached page's memory when it freezes. Lost

Chromium's `MemoryPurgeOnFreeze` (on by default only on Android) purges a renderer's memory once all its pages are frozen, as a page in the back/forward cache is. With cache 4: end +137 MB against +122 MB without it, peak +162 against +160. No saving: a page in the cache is already frozen and Chromium purges nothing more that we can see on this walk. No code, a switch only, so nothing to keep.

### Round 3: ghosts, first paint and CPU

| Arm | Live paint p50, B minus A | Under 50 ms | CPU | End memory |
| --- | --- | --- | --- | --- |
| Picture book only (A) | | | 5.9 s | 768 MB |
| Book and ghosts | +6 to +11 ms | -9 to -14 pts | +1.1 s | +19 to +28 MB |
| Ghosts without the book (no pictures, so no covers) | +1 ms | 0 | +0.0 s | -4 MB |

The bookkeeping costs nothing: reading the tab's history on each step and following the cache. The cost comes with covering. The first build also captured each page as the tab left it, for scrolled pages, and paid +1.5 s CPU for captures that nearly never finished before the next page committed. Those captures were taken out. What is left, +1.1 s over 18 covers and 6 to 11 ms on the live paint, is not explained tonight. Candidates: decoding the JPEG on the main thread when the veil first draws (the book's decode ahead only covers the next step), the fade as the veil lifts, and the instant driver's frame wait, which polls the main thread for up to 500 ms after each covered step while the display is off. A run with the display on separates the last.

Memory: ghosts hold at most 24 scrolled pictures, about 2.4 MB, and the book's pictures live on disk. End memory moved +19 to +28 MB in two sessions and -5 in a third, within noise of the decoded images the veils hold while shown.

### Back intent, the live page. Not built

Chromium has no way to load a history entry ahead while the current page stays: a history navigation commits into the tab, and the back/forward cache fills only with pages the tab leaves. A hidden browser loading the address would warm the HTTP cache, but a history step already reads it without going to the network, and the miss time (25 to 140 ms) is a new renderer and layout, which a hidden browser cannot hand over. So only the picture is done ahead: after each step, the next step's picture is decoded off the main thread. The back button's hover and a swipe's start would trigger the same decode once the pointer intent worker's predictor lands.

## Summary

- Deep back and forward, on screen: a picture within a frame at every depth the picture book covers, for no cache memory. Unmeasured tonight, the display was off.
- Live page: ghosts do not make it faster. They cost 6 to 11 ms on its paint and 1.1 s CPU per 22-step walk, cause still open.
- Memory: ghosts about +2.4 MB at most. Cache 3: +35 to +46 MB end, hit rate 18% to 27%. Cache 4: +145 MB, 36%. Cache 6: +320 MB, 55%.
- Swipe: patch 0008 builds. The app side is written, behind the flag, untested by hand.

## For the human

- **Look, display on.** Run the morning A/B above. Then with `TANDEM_PICTURE_BOOK=1 TANDEM_GHOST_HISTORY=1`, open six sites and a link on each in one tab, then go back eleven times with Cmd-[. From depth 3 on, the page should show at once, then turn live without a jump. Check in light and dark.
- **Swipe today, without the patch.** On a build without these flags, two-finger swipe right on a page. If Chrome's round arrow appears and the page goes back, CEF's own swiper already works and the earlier round's note was wrong. If nothing happens, something in tandem stops it, and patch 0008 alone will not help.
- **Swipe with the patch.** Bundle against `scripts/release/cef-patches/0008-history-swipe-to-the-app.patch`, turn ghosts on, and swipe back: the previous page's picture should slide in from the left under the fingers, and let go early it slides back out. The motion is not checked against `docs/brand.md` by eye.
- **Cache size.** If ghosts hold up by eye, 3 pages is the cheap step: +35 to +46 MB for depth 3 live at once. 4 costs +145 MB. Defaults are yours.
- **The cover's cost.** 6 to 11 ms on the live paint and about 60 ms of CPU per covered step, cause open. Worth a profile before the flag goes on.
