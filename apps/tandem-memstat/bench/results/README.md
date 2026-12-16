# Kept memory results

Each file is the full output of one `just mem-bench` session: the machine, the pages, the schedule, every run and every sample. The website's performance section is drawn from the newest one. Older files stay, so anyone can see how the numbers moved.

How the benchmark works, and what it does to stay fair, is in [`docs/performance.md`](../../../../docs/performance.md#comparing-browsers).

## When to run it

- Before a release, and before the website's numbers change.
- After a CEF upgrade, or a change to tabs, caches or memory.
- When a new version of a compared browser ships, if the site will quote it.

Keep a run only if it used a release bundle, 3 runs per browser, on a quiet Mac, and the summary shows no failed runs.

## Keep a run

```sh
just bundle-shell --release
just mem-bench --browser tandem --browser chrome --idle 0
cp target/membench/<time>.json apps/tandem-memstat/bench/results/<date>-<browsers>.json
cd site && pnpm bench:import ../apps/tandem-memstat/bench/results/<date>-<browsers>.json
```

Then add a row below, with the command and anything that went wrong or differed. Commit the result, the row and `site/src/data/membench.json` together.

## Results

Physical footprint of the whole process tree, median of 3 runs, in GB of 1024 MB, as Activity Monitor and the website show it. Fixture pages from `fixtures/session.txt`, each tab 5 s in front, 60 s hold at each step.

| Date | File | Command | Machine | tandem 10 / 30 / 60 tabs | Chrome 10 / 30 / 60 tabs |
|---|---|---|---|---|---|
| 2026-12-01 | [2026-12-01-tandem-chrome.json](2026-12-01-tandem-chrome.json) | `--browser tandem --browser chrome --idle 0` | Mac16,8, M4 Pro, 24 GB, macOS 27.2.1 | 1.47 / 3.54 / 6.26 | 2.10 / 5.22 / 9.92 (not valid, see below) |

### 2026-12-01

- tandem built from branch `t3/site-memory-benchmark-visual`, CEF 156. Chrome 158.0.8127.88.
- Every run's range was within 1% of its median. tandem's worst run was below Chrome's best at every step.
- Pages got 1280 by 820 in tandem and 1280 by 733 in Chrome, whose toolbar takes more of the window. tandem's pages painted about 12% more area.
- Most of the gap is the GPU process: 1.2 GB in tandem against 4.0 GB in Chrome at 60 tabs. Renderers were 4.0 GB against 4.8 GB.
- **Chrome's numbers in this run are not valid, and the site no longer shows them.** Chrome's background tabs never went hidden. Launched in the background, Chrome's window opened behind the human's, and Chrome counted it as covered. In that state every tab opened after the first stays `visible` behind the front tab. So 59 background tabs kept painting. Each held its raster tiles, about 50 MB, and a display buffer queue of three page-sized buffers, about 43 MB, both on the GPU. tandem tells Chromium itself which tab is in front, so only that tab was visible.
- How it was found: Chromium memory-infra dumps over DevTools during a 60 tab run. In Chrome's GPU process, shared images grew to 5.8 GB of allocations with 63 clients, one per renderer, and `gpu/viz_buffer_queue` to 2.5 GB in 62 queues. Renderers' `cc/tile_memory` came to 2.8 GB. In tandem: 17 clients, no buffer queues, 219 MB of tiles, nearly all the front tab's. `document.visibilityState` was `visible` in 59 of Chrome's 60 tabs and in 1 of tandem's. A window list showed Chrome's window under the human's full-screen window.
- Nothing was counted in the wrong process. Every IOSurface was owned by each browser's GPU process, and the memory was really allocated. The video and map pages were not the cause.
- The fix: Chromium browsers now get `--disable-backgrounding-occluded-windows`, so a covered window counts as on screen, as tandem's does. Chrome then shows its front tab and hides the rest. Its GPU process at 60 tabs fell to 1.2 GB, level with tandem's.
- One clean run each after the fix, same schedule: tandem 1.49 / 3.56 / 6.31 GB, Chrome 1.25 / 2.95 / 5.26 GB. Chrome was 16 to 17% lower at every step. GPU 1.16 GB against 1.20 GB, renderers 4.00 GB against 3.09 GB, browser about 1.0 GB each. One run is not a kept result, so rerun with 3 runs before the site shows anything.
- No idle phase. Firefox was not installed, so it is not in this run.

## On GitHub's runner

Results from the `membench` workflow, on GitHub's free macOS runner: a virtual M1 with 3 cores, 7 GB and a 1024 by 768 screen. `--quick --off-screen`, 10 tabs, 90 s hold, tandem from the release zip. Totals sit about 40% below a real Mac's, so compare browsers within one run only. See "Memory on GitHub's runner" in [`docs/performance.md`](../../../../docs/performance.md#memory-on-githubs-runner). Import one with its run URL: `pnpm bench:import <file> <run URL>`.

Median at 10 tabs, in MB, with the range over runs.

| Date | File | Run | tandem | relief off | Chrome | Edge | Brave | Firefox | Zen | Ardia |
|---|---|---|---|---|---|---|---|---|---|---|
| 2026-12-16 | [2026-12-16-runner-six-browsers.json](2026-12-16-runner-six-browsers.json) | [49682514450](https://github.com/Benglennon123/tandem/actions/runs/49682514450) | 843 (822-861) | 957 (940-969) | 1094 (1074-1098) | 1024 (990-1032) | 981 (964-989) | 1848 (1814-1883), 2 runs | 2002 (1991-2012), 2 runs | | not run |
| 2026-12-16 | [runner 1](2026-12-16-github-runner-1.json), [runner 2](2026-12-16-github-runner-2.json) | [49686373975](https://github.com/Benglennon123/tandem/actions/runs/49686373975) | 878 (848-954) | 970 (951-988) | 1135 (1093-1166) | 1015 (975-1049) | 1034 (1024-1080) | 1870 (1758-1959) | 2008 (1900-2074) | 1232 (1159-1288) |

### 2026-12-16

- tandem 0.2.6, the release zip. Chrome 158.0.8127.108, Edge 158.0.4370.61, Brave 158.1.100.62, Firefox 161.0.1, Zen 1.25.1b. macOS 15.8.3, so tandem 0.2.6 launching here also checks the macOS 15 launch fix.
- tandem's worst run was below every other browser's best: Brave by about 100 MB, Firefox and Zen by about 1 GB.
- Firefox and Zen each lost run 2 ("exited early"), so they have 2 runs. Every other browser has 3.
- tandem's front relief frees caches after 10 s with no input, and the runner gives none. With it off, tandem measured 957 MB, still below Brave's best.
- Pages got 1024 by 681 in tandem, 1280 by 597 in Chrome, 1272 by 602 in Edge, 1280 by 605 in Brave, 1024 by 615 in Firefox and 1024 by 642 in Zen. Chromium browsers' pages are wider than the screen and shorter, about 9% more area than tandem's.
- The fixture ads are local. Brave's own blocking may block them, as tandem's lists did before they were turned off on fixtures. Its 981 MB was not checked against the same page without blocking.
- Memory stayed clean: 69% free at the end.
- The first attempt, run 49681617786, failed before measuring: the machine step's `grep` found no display line on this image. The workflow now goes on.

### 2026-12-16, with Ardia, two runners

- The same tandem 0.2.6 zip, 3 runs a browser on each of 2 runners, so 6 runs. Chrome 159.0.8154.108, Edge 158.0.4370.61, Brave 159.1.101.63, Firefox 161.0.1, Zen 1.26b, Ardia 0.2.51. The workflow now runs `brew update` first, so Chrome and Brave are a version newer than in the run above.
- tandem's worst run was below every other browser's best. With front relief off, tandem's worst run, 988 MB, was above Edge's best, 975 MB, so relief off and Edge overlap.
- Firefox lost run 2 on both runners, so it has 4 runs.
- Ardia's window is clamped to the screen and its sidebar takes part of it, so its pages were 825 by 629, about 25% less area than tandem's. Ardia blocks the fixture ad frames with its own uBlock.
- Arc is not here. It takes no new signups, so a fresh profile stops at its sign in.

