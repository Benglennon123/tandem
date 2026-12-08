# Chrome at 20 tabs

Spin-off of [the page is already here](../instant-everything-round.md), 2026-12-08. Branch `t3/instant-chrome-mem-tabs`, on the nightly branch.

Goal: a valid Chrome number for `just mem-tabs 20`, so the morning can set tandem's one live page result against Chrome honestly. Earlier tonight Chrome's runs failed the bench's check: 21 pages said `visible` where 1 should.

## Answer

Chrome is valid again: 1 page visible in every run. The bench opened tabs exactly 1 s apart, and with the display asleep Chrome needs a little more than that to hide the tab it leaves. Tabs now open 1.5 s apart off screen, in every browser.

At 20 tabs, both flags take 862 MB to Chrome's 2286 MB, 62% less. tandem as it ships is level with Chrome, 1% less. That is not the 17% of December 6, see below.

`just mem-tabs 20 --fixtures-cacheable --hold 75 --runs 2`, release bundle of `origin/t3/instant-one-live-page` (47309f2e), M4 Pro, 24 GB, display asleep, 2026-12-08 06:20 UTC. Median of 2 runs, then the range.

| | Total at 20 tabs | Range | Peak | Renderers | Browser | Renderer MB | GPU | vs Chrome |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Chrome 158 | 2286 MB | 2282 to 2290 | 3473 MB | 24 | 431 | 1099 | 725 | |
| tandem as it ships | 2255 MB | 2252 to 2257 | 3354 MB | 24 | 419 | 1089 | 726 | -1% |
| `TANDEM_ONE_LIVE_PAGE=1` | 1307 MB | 1301 to 1313 | 3438 MB | 14 | 202 | 536 | 550 | -43% |
| both flags | 861 MB | 861 to 861 | 3404 MB | 4 | 170 | 172 | 503 | -62% |

tandem as it ships beats Chrome's best run with its worst by 25 MB, too little for a claim. Peaks are all within 4% of each other: the flags lower memory once tabs unload, not while 20 pages load.

In the flag rows tandem's worst run beats Chrome's best by far, the website's rule for a claim. Results in `target/membench/quick/1796710766.json` of the build worktree, not kept.

### Against December 6

On December 6 Chrome took 2826 MB at 20 tabs and tandem 17% less ([instant memory](../instant-memory.md)). Tonight Chrome takes 2286 MB and tandem 1% less. The runs differ in three ways, all applied to both browsers:

- `--hold 75`, not 30. Renderers shrink between 30 s and 75 s ([the quick loop](../../performance.md#the-quick-loop)). Tonight Chrome fell from 2363 MB to 2288 MB between the 60 s sample and the mark in its second run, tandem rose a little.
- `--fixtures-cacheable`.
- The display was asleep, and tabs open 1.5 s apart.

So the 17% at 30 s and the 1% at 75 s are both true of their setups, and tandem's lead as it ships is smaller once pages settle. I did not run the 30 s hold tonight to separate the causes.

### The invalid runs

The first full run tonight, before the fix, had 21 pages visible in Chrome: 3706 MB, with a GPU process of 1664 MB in place of 725 MB. Do not use it.

## The cause

With the display asleep, Chrome hides the tab it leaves only about 1 s after the new tab comes to the front. If another tab opens before then, the tab before is never hidden. The likely reason, not checked in Chromium's code: on a tab switch Chrome keeps the old tab visible until the new one shows a frame, with a timeout, and with the display off no frame reaches the screen, so it waits out the timeout. It stays `visible`, keeps painting and holds its tiles on the GPU until the run ends.

`just mem-tabs` opened a tab every 1000 ms, right at that edge. Every tab after the first stayed visible.

How it was found, display off all night, fixture pages, 5 tabs, counted with `document.visibilityState` in each tab over DevTools:

| Opener | Visible at the end |
| --- | --- |
| membench as it was, 1000 ms between tabs | 4 of 5, every run (more than 10) |
| Python, 1000 ms apart on a fixed clock | 4, 4 |
| Python, 900 ms | 4, 4 |
| Python, 1100 ms | 1, 1 |
| Python, 1500 ms | 1, 1 |
| Python, 1000 ms after each answer (about 1030 ms apart) | 1, 1 |
| Python, `Target.createTarget` in place of `PUT /json/new`, 1000 ms | 4, 4 |
| membench, 1500 ms (this fix), session fixtures, 8 tabs | 1, 1 |

Ruled out on the way, each with the old 1000 ms dwell: the window move to -32000 (macOS keeps 40 px on screen, at -1240), `--window-position`, the `caffeinate -d` the bench holds, the fixture server, the launch's `--stdout`, the bytes of the request and how long Chrome takes to answer it (about 30 ms). An extra 3 s before the second tab did not help either: what matters is the gap between each tab and the next. The many apparent differences between my first Python probe and membench were all this: the probe slept 1 s after each answer, so its tabs were 1.03 s apart.

On December 6 the same 1000 ms passed with 1 page visible, so with the display on a frame arrives well inside the timeout. I could not check that tonight. The energy benchmark opens tabs 2 s apart, so it is clear of this.

## The fix

`--quick --off-screen` now opens a tab every 1500 ms in every browser, tandem included, in place of 1000 ms (`OFF_SCREEN_DWELL_MS` in `membench/args.rs`). `--dwell` still overrides it. The check that 1 page is visible stays as it was. The run takes about 10 s more a browser at 20 tabs.

Fairness:

- Every browser gets the same 1.5 s, through the same schedule. tandem gets it as `TANDEM_LAUNCH_TAB_GAP_MS`.
- Each tab paints for half a second more before the next opens. On fixture pages that scroll or type while in front, that is a little more work for every browser alike.
- Results from before this change used 1 s. Compare across the change with care. Measured at 75 s after the last tab, the extra 10 s of opening should matter little.

## Memory Saver

Off. A fresh Chrome 158 profile reports `performance_tuning.high_efficiency_mode.state` 0 through `chrome.settingsPrivate` on `chrome://settings/performance`, the default for a new profile. Chrome offers it to people in a prompt, so some real profiles have it on.

Should a fair comparison include it on? Not on this bench, as far as I can tell without measuring it. Memory Saver discards a tab once it has been inactive for a while or under memory pressure. The profile shows `time_before_discard_in_minutes` 120 and the balanced setting (`aggressiveness` 1). How long the balanced and maximum settings wait in Chrome 158 I did not check. Here the oldest tab is about 2 minutes old on a 24 GB Mac with no pressure, so it very likely discards nothing and the numbers would match. It matters for `just mem-bench`'s idle points at 15 and 45 minutes, and for the day benchmark. There, tandem unloads tabs after 10 minutes, or 30 s with `TANDEM_ONE_LIVE_PAGE`, by default, while Chrome by default does not. Reporting Chrome both ways there would be fairer. Not measured tonight: membench has no way to set a Chrome preference yet, and the bench would need a pre-seeded `Local State` or a policy file.

## Caveats

- The display was off. Frames never reached a screen in any browser, so the GPU numbers are those of a Mac with its display asleep.
- Pages get 1280x820 in tandem and 1280x733 in Chrome, its toolbar being taller. Chrome paints 11% less area.
- `--fixtures-cacheable` serves fixtures with `no-cache` in place of `no-store`, for every browser. tandem keeps no picture of a `no-store` page, so without it the one live page flags save nothing. Chrome does not care either way.
- `--hold 75`, as the one live page worker used: with the default 30 s nothing unloads in time.
- 2 runs each, in one session, from `origin/t3/instant-one-live-page` built as a release bundle. "as shipped" is that build with both flags off.
- Chrome is version 158.0.8127.108, as installed.
