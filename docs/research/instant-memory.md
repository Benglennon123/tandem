# Memory against Chrome at many tabs, December 6 2026

Worker 2 of the feels-instant round. The question: tandem was said to use about 17% more memory than Chrome, renderers about 0.9 GB larger at 60 tabs. Where does it go, and how do we cut it?

## Answer

The gap is gone. It closed on December 1 with [ADR 0042](../adr/0042-link-the-cef-framework-at-launch.md), which links the CEF framework at launch. The 17% came from the run before that fix. On today's build tandem uses 13 to 22% less than Chrome, and less in every role at 30 and 60 tabs.

Whole process tree, physical footprint, MB. `just mem-tabs`, session fixtures one by one, every window off screen, one page `visible` in each browser at the end. CEF 158.0.6 against Chrome 158.0.8127.108. M4 Pro, 24 GB.

| Tabs | Run | tandem | Chrome | tandem vs Chrome |
| --- | --- | --- | --- | --- |
| 20 | 2 runs each, 1 s a tab, 40 s hold | 2278 (2249 to 2306) | 2620 (2612 to 2627) | -342, -13% |
| 20 | 1 run each, `just mem-tabs 20` | 2448 | 2802 | -354, -13% |
| 30 | 1 run each, 2 s a tab, 45 s hold | 2988 | 3789 | -801, -21% |
| 60 | 1 run each, 2 s a tab, 45 s hold, tandem first | 5349 | 6881 | -1532, -22% |
| 60 | 1 run each, `just mem-tabs 60`, Chrome first | 5593 | 7113 | -1520, -21% |

By role at 60 tabs, the two runs:

| Role | tandem | Chrome | Difference |
| --- | --- | --- | --- |
| Browser | 1022, 1035 | 1893, 1947 | about -890 |
| Renderers | 3136, 3199 (63 to 64) | 3664, 3707 (65) | about -520 |
| GPU | 1150, 1134 | 1305, 1192 | -60 to -155 |
| Utility | 31 | 38 | -7 |

So the round has headroom: about 350 MB at 20 tabs and 1.5 GB at 60 before tandem reaches Chrome. With one tab and 12 sites, `just instant-bench` has tandem 300 MB below Chrome too ([baseline](instant-baseline.md)).

## How it was measured

`just mem-quick` could not run Chrome without taking focus: it opened tabs with `/json/activate`, which brings Chrome in front. `tandem-membench --off-screen` now does what the energy benchmark does. tandem gets `TANDEM_BENCH_OFF_SCREEN=1`, Chrome `--window-position=-32000,-32000` and a move over DevTools, and tabs open with `PUT /json/new` alone. Both keep the occluded window switch. Each run prints how many fixture pages said they were `visible` at the end. It was 1 in every run, in both browsers.

`just mem-tabs N` wraps it for the speed workers. See [Comparing browsers](../performance.md#a-quick-check-at-many-tabs).

## Where tandem's memory went when it was larger

Memory-infra dumps over DevTools (`Tracing` with `disabled-by-default-memory-infra`, `Tracing.requestMemoryDump`) at 10 tabs counted the same allocators in both browsers. tandem's were a little smaller: Blink GC 132 against 164 MB, malloc 208 against 228 MB, V8 143 against 148 MB. Yet each small tandem renderer took 10 to 13 MB more than Chrome's. An empty renderer took 25.5 MB against 12.2 MB.

`vmmap -summary` found the rest: 12.5 MB of dirty `__DATA_CONST` in each tandem process and 0 in Chrome's. That is the problem ADR 0042 fixed. My first bundle had come out without the fix, see below.

## The fix can silently fall off a bundle

The app and helper link the framework at launch only if `apps/tandem-shell/build.rs` finds it under `CEF_PATH` when the build script runs. If it does not, the build prints a cargo warning and the binaries go back to `dlopen`, 12.5 MB more in every process, about 750 MB at 60 tabs. Nothing else notices.

It happened tonight. Another session moved the Apple decoders CEF build from `~/.local/share/cef-apple-decoders` to `~/.local/share/cef-codecs` while I built with `CEF_PATH` pointing at the first. cef-dll-sys downloaded the official build into the empty folder in the same build, after `build.rs` had already looked. A release can hit the same race on the first build after a CEF bump, since `release-macos.sh` builds against `~/.local/share/cef`, which cef-dll-sys fills during the build.

Fixed in two places:

- `build.rs` reruns once `CEF_PATH` changes, or on every build while it does not exist, when it found no framework.
- The bundle script builds again when the helper does not link the framework, and refuses to bundle if it still does not.

Checked with an empty `CEF_PATH`: the first build linked nothing and downloaded CEF, the second linked the framework, and the third was a no-op.

## Dead ends

- Chrome's field trials. A fresh Chrome profile runs on the default seed: `chrome://version/?show-variations-cmd` lists only UKM sampling. So the bench Chrome runs Chromium's default features, as CEF does, and there is no memory feature to borrow from it. An everyday Chrome with a downloaded seed may differ.
- The DevTools port Chrome gets in the benchmarks. tandem with `--remote-debugging-port` and a memory trace running held 53 MB more in its browser process at 30 tabs. It does not explain Chrome's browser process, which at 30 tabs held about 380 MB more `malloc` than tandem's, outside blob storage. Both hold the same 289 MB of fixture blobs.
- More Chromium switches. The table in [memory findings](../performance.md#memory-findings) covers the usual ones, measured in November and December. Feature names in this CEF build are hard to read from its strings, and a misspelled one is ignored without a word. Not tried tonight.

## Keep in mind

- One or two runs per point. Each 60 tab run's difference was 1.5 GB, against a 250 MB swing between runs of the same browser, so the sign is not in doubt. The exact size is.
- Fixture pages, not live sites. Pages get 1280x820 in tandem and 1280x733 in Chrome, so tandem's pages paint about 12% more area.
- tandem's ad blocking is off on fixtures, as in every memory benchmark.
- A 1 or 2 s dwell is faster than mem-bench's 5 s. Confirm before quoting on the website, with `just mem-bench` and 3 runs.

## After the round, with link ahead and last frame on

Measured again on main at 25fe1407, after link ahead (ADR 0062) and last frame (ADR 0061) shipped on for everyone. `just mem-tabs 20,60 --browser chrome --browser tandem --runs 2`, every window off screen, one page `visible` in each browser at the end. Same Mac, CEF 158.0.6 against Chrome 158.0.8127.108.

| Tabs | tandem | Chrome | tandem vs Chrome |
| --- | --- | --- | --- |
| 20 | 2345 (2319 to 2372) | 2826 (2824 to 2827) | -480, -17% |
| 60 | 5536 (5527 to 5546) | 7113 (7043 to 7183) | -1577, -22% |
| Peak | 6161 | 7849 | -1688 |

By role at 60 tabs: browser 1006 against 1893, renderers 3180 against 3726, GPU 1193 against 1190, utility 31 against 38.

What it says:

- The speed work kept tandem well below Chrome. Last frame's ADR run read 2456 and 5825 MB. This one reads lower, within the 100 MB the headline total moves between sessions.
- Last frame is fully exercised here: each tab hides as the next opens, so its capture runs. Corrected on 2026-12-08: it was not. The fixture server sends `no-store`, so no frame was ever kept. See [one live page](instant-everything/one-live-page.md).
- Link ahead is not. The benchmark opens tabs over DevTools and never points at a link, so nothing is prefetched. Its cost is at most one document per visible page, measured on `just instant-bench`.
- Pages get 1280x820 in tandem and 1280x733 in Chrome, so tandem paints about 12% more area.
