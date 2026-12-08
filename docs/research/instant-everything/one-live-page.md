# One live page

Worker 3 of [the page is already here](../instant-everything-round.md), 2026-12-08. Branch `t3/instant-one-live-page`, on `t3/instant-picture-book`.

Goal: memory pays for the tab in front and one predicted next. A background tab becomes a picture on disk plus what Chromium needs to load it again, under 5 MB, and comes back with its picture at once and the live page loading under it.

## Answer

With `TANDEM_PICTURE_BOOK=1 TANDEM_ONE_LIVE_PAGE=1`, 20 tabs take 863 MB in place of 2269 MB, -62%, with 5 renderers in place of 23. An unloaded tab still costs about 4 MB. Both flags are off.

`just mem-tabs 20 --hold 75 --fixtures-cacheable`, 1 run each, release bundle, M4 Pro, 24 GB:

| | Total | Renderers | Browser | Renderer MB | GPU |
| --- | --- | --- | --- | --- | --- |
| tandem as it ships | 2269 MB | 23 | 420 | 1087 | 742 |
| `TANDEM_PICTURE_BOOK=1` | 2225 MB | 23 | 420 | 1060 | 728 |
| `TANDEM_ONE_LIVE_PAGE=1`, frames in memory | 1307 MB | 13 | 202 | 522 | 565 |
| both | 863 MB | 5 | 168 | 173 | 503 |
| every background tab unloaded at once | 634 MB | 2 | 114 | 46 | 458 |
| one tab, `just mem-tabs 1` | 554 MB | 3 | 62 | 149 | 292 |

Chrome on the same runs is not valid: the off-screen move failed and 21 of its pages said `visible` (3634 MB). On December 6, with 1 page visible, Chrome took 2826 MB at 20 tabs ([instant memory](../instant-memory.md)). Pages get 1280x820 in tandem and 1280x733 in Chrome.

Per background tab:

- Loaded: about 90 MB. (2269 - 554) / 19.
- Unloaded: about 4 MB. (634 - 554) / 19. Most of it is the GPU process (+166 MB) and the browser process (+52 MB) over the 1 tab run, which looks like memory kept from the peak while 20 pages loaded rather than anything each tab holds: a tab's model, its icon and its place are a few KB. With both flags its picture is on disk, so nothing per tab stays in memory beyond that. Not chased further tonight.

That is the 20x per-tab saving the round hoped for, less than 50x because of the 4 MB, which a fresh launch with the same tabs would not hold.

## What it does

`TANDEM_ONE_LIVE_PAGE=1` (`model::unload::IdleTabs::due_soon`). A hidden tab unloads after 30 s off screen, checked every 5 s, in place of 10 minutes. These wait for the usual 10 minutes:

- The tab left last, the likeliest next. Sidebar hover (ADR 0070) loads any other one ahead.
- Pinned tabs and Essentials, which people keep as apps and expect live.
- A tab playing sound, with a download, an agent's, the tab in picture in picture or the other half of a split, as before.
- A tab in a call: camera, microphone or screen in use. The 10 minute rule had no such check, though sound usually covered it.
- A page that holds input the human has not sent. The check that runs before a frame capture as the tab leaves the screen now also answers whether any field differs from its default, a file is chosen, or an editable element has focus (`frame_guard::CHECK_SCRIPT`). Main frame only.
- A tab with no picture to come back to: a private window, a `no-store` page, a page that did not answer the check. It would come back to the sheet.

With `TANDEM_PICTURE_BOOK=1` too, a tab's last frame goes to the picture book on disk under a key for that tab (`tab_key_of`), wherever the page was scrolled, in place of the 12 frames kept in memory. A tab coming back shows it first, then the book's picture of the page at its top. The picture goes when the tab closes or changes profile, with its site at a sign-out, and with the book's own rules otherwise.

## Unloaded return

`just instant-bench --phases tabs --sites 5 --rounds 3 --ab "TANDEM_LOAD_AHEAD=0" "TANDEM_LOAD_AHEAD=0 TANDEM_PICTURE_BOOK=1" "TANDEM_LOAD_AHEAD=0 TANDEM_PICTURE_BOOK=1 TANDEM_ONE_LIVE_PAGE=1"`. Load ahead is off in every arm, since the tab phase hangs on it tonight.

Unloaded return, live page, ms from the press, 12 returns an arm. Sidebar hover (ADR 0070) loads each one ahead.

| | p50 | p75 | p95 | Timed | Memory end | Peak |
| --- | --- | --- | --- | --- | --- | --- |
| as shipped | 22 | 34 | 49 | 8 | 477 MB | 781 MB |
| picture book | 18 | 32 | 47 | 7 | 478 MB | 778 MB |
| both | 17 | 22 | 40 | 8 | 476 MB | 778 MB |

The returns not timed in every arm, lobste.rs and one or two more, painted before the press, which the bench cannot time with the display off. The differences are within the range between rounds (C minus A, unloaded return p50 -4 ms, -13 to +10). Level, as expected: the flag changes how many tabs unload, not how a return goes. Results in `target/instantbench/1796695612.json`, not kept.

The display was off all night, so nothing tied to a frame ticks. The live page times hold. The picture's on-screen times need a run in the morning with the display on.

The bench unloads its tabs itself, so the flag does not change how a return goes. What it changes is how many tabs need one: every tab left more than 30 s.

## What it costs

- **Back and forward history.** An unloaded tab loads its URL again and loses its history, as the 10 minute rule already does. With 30 s, nearly every background tab is one. Keeping it needs Chromium's navigation entries kept past the browser's close and restored, which CEF has no call for. Chrome's tab discarding keeps them (`WebContents::Discard`). A CEF patch that exposes discarding on `CefBrowserHost` would keep history and the renderer-free saving. Not tried tonight: it needs the CEF API translator, not a small patch.
- **Page state.** Script state, a video's place and anything not in the URL or scroll position goes. Unsent form input is kept live, so the main loss is guarded.
- **Reloads.** Every return to a tab left more than 30 s is a reload: network, CPU and a site counting a view. `just mem-day` puts a number on it, below.
- **Pages that notify.** A mail or chat tab that is not pinned stops getting messages once unloaded. Pinned tabs and Essentials keep them.

## Day benchmark

`just mem-day --runs 1 --fixtures-cacheable`, seed 1, 30 times faster, so the 30 s rule is 1 s and the 10 minute rule 20 s of real time. 1 run each.

| | Mean | p95 | Idle unloads | Freed | Returns to an unloaded tab | Wait, median / p90 | Back steps missed |
| --- | --- | --- | --- | --- | --- | --- | --- |
| as shipped | 831 MB | 1363 MB | 32 | 1864 MB | 22, 3.7 an hour | 154 / 193 ms | 1 of 15 |
| both | 768 MB, -8% | 1283 MB | 37 | 2295 MB | 26, 4.3 an hour, +18% | 151 / 192 ms | 1 of 15 |

The day saves far less than 20 tabs at once: most of its tabs already unload under the 10 minute rule, and it keeps only a few open at any time. The price is 4 more reloads a day. One seed and one run, so a direction, not a number. Fixture waits are about 150 ms where real pages take seconds.

## The fixtures said `no-store`

The fixture server sent `Cache-Control: no-store` on every page. tandem keeps no picture of a `no-store` page (ADR 0061), so on `just mem-tabs` and `just mem-day` no last frame was ever kept. My first runs showed no saving for that reason: every tab had no picture and stayed live. It also means [instant memory](../instant-memory.md) was wrong to say last frame is fully exercised on `just mem-tabs`, and ADR 0061's memory cost was never measured there.

`tandem-membench --fixtures-cacheable` serves fixtures with `no-cache` instead, for every browser. The default stays `no-store`, so kept results still compare.

## Losers and dead ends

- `TANDEM_ONE_LIVE_PAGE` alone, frames in memory: 1307 MB, about 10 tabs unloaded. The 12 frame cap left 8 tabs with no picture, so they stayed live. Kept only as the path when the picture book is off.
- Measuring with the usual 30 s hold: nothing unloads in time, since each tab needs 30 to 35 s off screen.

## For the human

- Both flags off. Turning them on together is the 62% at 20 tabs, for a reload on every return to a tab left more than 30 s and lost back history.
- 30 s is a guess, the knee is not measured. `SOON_AFTER` in `model/unload.rs`.
- A tab's own picture is kept up to the book's 7 days, where a last frame in memory went after 30 minutes. It only ever shows in that tab, until it paints. Your call.
- A discard patch for history, above.
