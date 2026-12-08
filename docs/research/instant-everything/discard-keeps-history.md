# Discard keeps history

Spin-off of [one live page](one-live-page.md) in [the page is already here](../instant-everything-round.md), 2026-12-08. Branch `t3/instant-discard-keeps-history`, on `t3/instant-one-live-page`.

Goal: an unloaded tab keeps its back and forward history and comes back as cheaply as it can, as Chrome's tab discarding keeps the NavigationController entries.

## Answer

With `TANDEM_DISCARD_KEEPS_HISTORY=1` and CEF patch 0009, an unloaded tab keeps its history and comes back faster, for the same memory.

- Back after an unloaded return works every time: 12 of 12, p50 47 ms. Without the flag it never does: 0 of 12, the tab has no history.
- Unloaded return, p50 76 to 54 ms, p95 229 to 113 ms.
- 20 tabs: 922 MB against 951 MB, level within one run's noise.
- The day: 2 more back steps a day go back at all. 30 s still saves the most memory, and 120 s saves nearly as much.

The flag is off. It needs a CEF built with patch 0009, which the shared CEF is not yet. Shipping the patch is the human's call.

## What it does

CEF has no call to discard a page. Patch `0009-discard-keeps-history.patch` adds two to CEF's DevTools controller, answered in the browser process without a DevTools session, as `Tandem.captureSurface` is:

- `Tandem.discard` calls `WebContents::Discard` on a hidden page. The main frame commits an empty document, its renderer ends once nothing else uses it, and the WebContents and its navigation entries stay. It refuses a visible page and a navigation about to commit. It needs Chromium's `WebContentsDiscard` feature, which tandem turns on only with the flag.
- `Tandem.restore` calls `NavigationController::LoadIfNecessary`, which loads the current entry again with its cached state, scroll and form fields included. Chromium does this itself when a discarded page is shown. Calling it earlier lets the hover on a tab's row load it ahead (ADR 0070).

In tandem (`embed/discard.rs`, `chrome/set_aside.rs`): when a tab unloads, its browser's view leaves the window and the browser is kept, out of every window, and `Tandem.discard` goes out. When the tab is shown or loaded ahead, the same view goes into the new parent and `Tandem.restore` goes out. If Chromium refuses, or the CEF lacks the patch, the browser closes as before. A tab that moves profile, a private window's tab and a closed tab always close it.

## Unloaded return and back after return

`just instant-bench --phases tabs --sites 5 --rounds 3 --back-after-return --ab "$BOTH" "$BOTH TANDEM_DISCARD_KEEPS_HISTORY=1"`, with `BOTH="TANDEM_LOAD_AHEAD=0 TANDEM_PICTURE_BOOK=1 TANDEM_ONE_LIVE_PAGE=1"`, release bundle on the patched CEF, M4 Pro, display off. Load ahead is off in both arms, as in the parent's runs.

`--back-after-return` is new: each tab follows its site's link while hidden, so it has a page to go back to, then after the unloaded return the bench presses back. It is off by default, so unloaded return stays comparable with older runs. With it, the tab returns to the link's page, not the start page.

Live page first paint, ms from the press, 12 an arm:

| | Unloaded return p50 | Under 100 ms | p95 | Back after return | Memory end | Peak |
| --- | --- | --- | --- | --- | --- | --- |
| one live page and picture book | 76 | 58% | 229 | 0 of 12 | 478 MB | 937 MB |
| with discard keeps history | 54 | 75% | 113 | 12 of 12, p50 47, p95 56 | 490 MB | 1028 MB |

B minus A over 3 rounds: unloaded return p50 -26 ms (-27 to -19), mean -55 ms. Under 50 ms +25 points on returns, +50 points on back after return. Typed, revisit and tab return are level. CPU -1.3 s a run.

Why it is faster: the page loads from its own entry with its cached state, and every return in B was loaded ahead on the hover (`ahead 12`), where A had 5. The renderer still has to start, so it is a reload, not a live tab.

The peak is +91 MB (67 to 97). The bench takes its peak while tabs open, before any unload, so this is not the kept browsers. Not chased tonight. Picture times are invalid with the display off.

### Loser: discard without restore

The first build had only `Tandem.discard`, and Chromium loaded the page again only when shown. The hover's load ahead then did nothing for a kept tab, since a hidden discarded page does not load, and a load ahead of the URL would have added a history entry. Unloaded return was slower: p50 146 ms against 73, 1 round. `Tandem.restore` fixed it.

## Memory

`just mem-tabs 20 --hold 75 --fixtures-cacheable`, 1 run each:

| | Total | Renderers | Browser | Renderer MB | GPU |
| --- | --- | --- | --- | --- | --- |
| tandem as it ships | 2310 MB | 23 | 418 | 1141 | 727 |
| picture book and one live page | 951 MB | 5 | 144 | 223 | 567 |
| with discard keeps history | 922 MB | 5 | 212 | 173 | 519 |

A kept browser costs about 4 to 5 MB in the browser process: +69 MB for about 15 unloaded tabs. Renderer and GPU memory fell by about as much, so the total is level within one run. The target of under 5 MB per unloaded tab still holds, just.

## Is 30 s right

`just mem-day --runs 1 --fixtures-cacheable`, seed 1, 30 times faster. `TANDEM_BENCH_SOON_AFTER_SECS` is new and sets the one live page threshold for a run.

| | Mean | p95 | Returns to an unloaded tab | Wait, median / p90 | Back steps | Missed by the cache |
| --- | --- | --- | --- | --- | --- | --- |
| as shipped | 816 MB | 1271 MB | 22 | 155 / 189 ms | 15 | 1 |
| both flags, 30 s | 743 MB | 1213 MB | 26 | 149 / 250 ms | 15 | 1 |
| with discard, 30 s | 764 MB | 1158 MB | 26 | 153 / 185 ms | 17 | 3 |
| with discard, 120 s | 777 MB | 1202 MB | 26 | 160 / 189 ms | 17 | 3 |
| with discard, 600 s | 844 MB | 1371 MB | 22 | 155 / 191 ms | 17 | 3 |

- With the discard, 2 more back steps happen: they used to do nothing in a tab that had lost its history. Both go back with a reload, about 150 ms, since discarding flushes the back/forward cache. So the "missed" count rises by 2, and nothing the human could have had is lost.
- Against the threshold: 30 s saves 52 MB on the mean, 120 s 40 MB, and 600 s saves nothing. That is the 10 minute rule. 30 s and 120 s cost the same 4 extra reloads in this day.
- Kept browsers cost about 21 MB on the mean at 30 s, against closing them, and the p95 was lower.

Answer: 30 s is not too eager on this day. 120 s keeps three quarters of the saving and gives a person reading another tab for a minute or two time to come back to a live page. The day replays too few short returns to tell 30 s from 120 s on reloads. One seed and one run, so a direction, not a number. I'd try 60 to 120 s with the human's own use before choosing. That is the human's call. `SOON_AFTER` in `model/unload.rs` is unchanged.

## Caveats

- The patched CEF was built from the shared tree on the image, which also had 0008 (ghost history) and the passwords patches applied. Neither touches unloading. It was installed in a scratch folder, never the shared CEF, and 0009 was reversed in the tree afterwards.
- A kept browser keeps its page's DevTools target, so a tool that counts tabs by target sees it. The instant bench now looks for the same target after a return.
- A tab that plays audio or holds a call never unloads, as before. The page's unload handlers run as the empty document commits, as in Chrome.
- Not tried: one renderer for a site's background tabs, and restoring a kept tab after a relaunch. Chromium's session restore would need its entries written to disk.

## For the human

- `TANDEM_DISCARD_KEEPS_HISTORY` off. Turning it on needs CEF rebuilt with 0009 into the shared install.
- With it, an unloaded tab goes back and keeps its scroll and form state, at no memory cost and with faster returns.
- Threshold: 30 s holds up. 120 s is the safer feel for nearly the same memory. Your call.
