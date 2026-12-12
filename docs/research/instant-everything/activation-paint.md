# Activation paint

Overnight round, 2026-12-08. Spin-off from [pointer intent](pointer-intent.md). Branch `t3/instant-activation-paint`.

## Result

Painting a prerendered page before the click wins, and was kept behind `TANDEM_PRERENDER_EARLY_PAINT`, off. It is on by default since 2026-12-12. Link clicks under 50 ms went from 69% to 83%, and the prerendered clicks among them from 78% to 94%, with the slowest prerendered click at 56 ms instead of 143 ms. Memory at peak was 16 MB lower and at the end 2 MB lower, within noise. It needs CEF patch `0010-paint-prerendered-pages-early.patch`. Without it, or with the flag off, nothing changes.

Of the 20 to 60 ms from the click to a prerendered page's paint, almost none is input or activation: the browser has activated the page about 3 ms after the button goes up. The rest is the new page's first frame, which a hidden page never drew: about 4 ms waiting for a frame, 3 to 25 ms of first style, layout and paint, and about 12 ms of raster, draw and swap. The patch moves the style, layout and paint before the click.

lobste.rs never loading ahead is the bench's fault, not tandem's: the human pointer clicks a story the recording does not have. The recorder is fixed. The shared recording needs making again after the round.

## Where the time goes

Pointer intent found that every prerenderable link is ready by the click, and that what is left is 20 to 60 ms from the button going up to the new page's paint. This round split that time with a Chromium trace of each click on the bench's real sites (`just instant-bench --trace <dir>`, read by `scripts/dev/activation-breakdown.py`).

What the bench measures first. For a prerendered page, the probe reports the later of its first contentful paint and its `activationStart`. `activationStart` is the navigation start the old page's renderer stamps just before it asks the browser to navigate, so it is about 1 ms after the click. A prerendered page is hidden, gets no frames and never paints before it is shown. So the bench's number for these clicks is the first paint after activation.

Ten prerendered clicks, one per site, ms after the browser received the button's release:

| Site | Click event | Navigation | Activated | Renderer activates | First main frame starts | It runs | Swap | First paint |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| bbc.co.uk | 3.6 | 7.0 | 9.0 | 11.3 | 14.7 | 4.6 | 28.2 | 28.6 |
| developer.mozilla.org | 0.2 | 1.1 | 2.8 | 4.0 | 9.9 | 5.0 | 20.7 | 23.9 |
| doc.rust-lang.org | 0.3 | 0.7 | 2.7 | 4.0 | 7.7 | 6.1 | 24.9 | 28.6 |
| docs.python.org | 0.6 | 1.6 | 7.4 | 10.9 | 22.0 | 7.6 | 39.9 | 42.3 |
| docs.rs | 0.6 | 1.6 | 5.4 | 6.8 | 12.5 | 9.2 | 34.2 | 37.6 |
| go.dev | 0.3 | 0.6 | 2.5 | 4.0 | 7.4 | 18.0 | 32.7 | 34.4 |
| kubernetes.io | 0.3 | 1.5 | 3.6 | 5.2 | 8.7 | 3.9 | 22.2 | 24.5 |
| news.ycombinator.com | 0.2 | 0.7 | 2.4 | 3.9 | 8.0 | 24.8 | 39.7 | 45.9 |
| postgresql.org | 0.2 | 0.6 | 3.5 | 4.9 | 8.7 | 3.0 | 23.5 | 25.8 |
| sqlite.org | 0.3 | 0.8 | 3.4 | 5.0 | 8.9 | 2.6 | 21.5 | 27.2 |
| Median | 0.3 | 0.9 | 3.4 | 5.0 | 8.8 | 5.6 | 26.6 | 28.6 |

In parts, at the median:

- **Input to the browser and the click:** under 1 ms. The old page's renderer is idle at the click: in every trace its main thread was only receiving the input.
- **Activation in the browser:** about 2.5 ms, from the navigation request to the prerendered page committed into the tab.
- **Activation reaching the new renderer:** about 1.5 ms.
- **Waiting for a frame:** about 4 ms, from the renderer's activation to its first `BeginMainFrame`, which waits for the next display link tick.
- **The first main frame:** 5.6 ms, 3 to 25 ms. Style, layout, pre-paint and paint, all for the first time, since a hidden page never ran them. Hacker News's item page, 25 ms, and go.dev, 18 ms, are the tail.
- **Raster, draw and swap:** about 12 ms. GPU raster tasks run one after another under the raster context's lock, so Chromium's 4 raster threads do not help. On docs.python.org, six tiles took 2.3, 5.1, 1.1, 0.4, 0.4 and 0.3 ms. A prerendered page has its own new renderer, so its glyphs and images reach the GPU for the first time too.
- **Swap to the first paint timestamp:** about 2 ms.
- **tandem's own work** is not in the number. A prerendered page activates inside the tab's browser, so tandem swaps no view. The address bar follows CEF's address callback, after the page is shown.

The display was off tonight. The traces still show the display link ticking (`CVDisplayLinkCallback`) and frames swapped, so first paint is still measured, as pointer intent found. The 4 ms frame wait may differ with the display on.

## What was tried

Measured on the synthetic pages of a local trace script first, 3 clicks each, then on the bench.

- **Renderer backgrounding.** A prerender has its own renderer process with no visible widget, so Chromium gives it `kBestEffort` priority, which on macOS is `TASK_BACKGROUND_APPLICATION` with App Nap-style timer latency. `--disable-renderer-backgrounding` changed nothing measurable: the renderer's main thread was not the wait.
- **Compositor warm-up**, Chromium's `Prerender2WarmUpCompositorForImmediate` and `ForNonImmediate`. It only creates the hidden page's frame sink early. Nothing measurable.
- **More raster threads.** Not tried: Chromium already gives this Mac 4, and GPU raster serialises on the context lock.
- **Paint before the click.** Chromium's `Prerender2EarlyDocumentLifecycleUpdate` runs a prerendered page's lifecycle to pre-paint and paints into its persistent paint data at DOMContentLoaded, so the first frame after activation repaints only what changed. Speculation rules never ask for it: `PrerendererImpl` passes `should_prepare_paint_tree=false`. CEF patch 0010 asks for it when the feature is on, and `TANDEM_PRERENDER_EARLY_PAINT=1` turns the feature on. On the synthetic heavy page, 3000 paragraphs, the first main frame after the click went from 18 to 7.5 ms and first paint from 47 to 34 ms.

## Numbers

`just instant-bench --pointer human --phases links --sites 12 --rounds 3 --ab "" "TANDEM_PRERENDER_EARLY_PAINT=1"`, release bundle on the scratch CEF with patch 0010, 36 link clicks per arm, interleaved in one session. The display was off.

| Arm | Under 50 ms | Under 100 ms | p50 | p95 | Served | Memory end | Memory peak |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A, off | 69% | 86% | 37 ms | 122 ms | ahead 32, cache 4 | 649 MB | 894 MB |
| B, `1` | 83% | 89% | 36 ms | 113 ms | ahead 32, cache 4 | 647 MB | 873 MB |

B minus A, link clicks, median over the 3 rounds (range): p50 -0 ms (-10 to +3), mean -4 ms (-20 to +1), under 50 ms +8 points (+0 to +33). Memory end -2 MB (-9 to +18), peak -16 MB (-26 to -11). CPU +0.2 s (-0.3 to +1.7). Back, forward and the second click did not get worse. The second click got 8 ms faster at the median, but it is served by prefetch, not prerender, so that is likely noise.

The 4 clicks served from the cache in each arm are lobste.rs's 3 and one Wikipedia click that missed.

Only the 32 clicks served by a prerender, per arm:

| Arm | Under 50 ms | p50 | p75 | Slowest |
| --- | --- | --- | --- | --- |
| A, off | 78% | 36 ms | 47 ms | 143 ms |
| B, `1` | 94% | 36 ms | 42 ms | 56 ms |

Per site, ms, one per round:

| Site | A, off | B, `1` |
| --- | --- | --- |
| news.ycombinator.com | 88, 59, 44 | 36, 42, 38 |
| go.dev | 45, 41, 64 | 53, 23, 46 |
| kubernetes.io | 25, 30, 122 | 22, 23, 21 |
| doc.rust-lang.org | 28, 39, 143 | 27, 45, 22 |
| docs.rs | 51, 29, 29 | 46, 36, 27 |
| bbc.co.uk | 36, 43, 52 | 36, 43, 40 |
| developer.mozilla.org | 27, 47, 31 | 20, 56, 42 |
| docs.python.org | 28, 27, 28 | 36, 40, 26 |
| en.wikipedia.org | 28, 38 | 22, 33 |
| postgresql.org | 35, 31, 20 | 40, 42, 23 |
| sqlite.org | 37, 37, 23 | 34, 33, 21 |

The median does not move: pages with a cheap first frame were already near the floor that raster and the frame wait set. The tail does: Hacker News's item page, whose first frame took 25 ms in the trace, is the clearest gain. A's 143 and 122 ms clicks were single slow rounds, so the slowest click's gain is less certain than the share under 50 ms.

Round 1 was the only round. The bench lock was held by other workers for over an hour before it ran, and a second idea needs another CEF patch. Wasted prerenders are unchanged, 28 per arm, but each now also lays out and paints at DOMContentLoaded. That is CPU the human never sees used. CPU rose 0.2 s per run, within the range.

## lobste.rs never loads ahead

It is the bench's fault, not tandem's. The bench recorded lobste.rs by clicking the first visible story link, `zr7ndo`, near the top of the page. The human pointer skips links in the top and bottom 12% of the view, so it clicks a later story, `xeds0u`, which the recording does not have. The replay answers 404: the prefetch fails with `PrefetchFailedNon2XX`, the prerender with `PrerenderFailedDuringPrefetch`, and the click lands on `chrome-error://chromewebdata/`. The bench counted that as served from the HTTP cache.

The bench now logs why each page loaded ahead failed, from Chromium's `Preload` events, and its recording also opens the page the human pointer would click. The shared recording was not made again tonight, since other workers were measuring against it. Run `just instant-bench --record` once the round is over, and lobste.rs's clicks will be served ahead like the rest.

## CEF build

Patch 0010 was built into `/Volumes/cef-build/install-activation`, from the shared tree on the APFS image, then taken back out of the tree. That tree also had the other workers' patches 0008 (both), 0009 and 0005 applied, and 0007 did not reverse-check cleanly, so the scratch CEF carries their changes too. Both arms of every A/B ran that same CEF, so they differ only in the flag. Shipping the patch, and building it into the shared CEF, is the human's call.

## Where the next gain is

- **Raster at activation,** about 12 ms, now the biggest part. GPU raster of the first viewport runs tile after tile, in a renderer whose glyphs and images the GPU has never seen. Rastering the top of the viewport while prerendering would remove most of it, for GPU memory per prerendered page, about 20 MB for a full Retina window. That would be a larger CEF patch: Chromium has no switch for it.
- **The frame wait,** about 4 ms at 60 Hz, between the renderer's activation and its first main frame. Worth measuring again with the display on.
- **Paint at the load event too.** The dry run happens once, at DOMContentLoaded. A page whose scripts change it after that still repaints those parts after the click. A second dry run at the load event would be a few more lines in the same patch.
- **lobste.rs.** Make the recording again with `just instant-bench --record` after the round, then measure: about 8 points of the link score.
