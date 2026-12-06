# Instant round experiments

What each worker tried in the feels-instant round, with numbers, kept or not. Short entries: what, numbers, why.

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
