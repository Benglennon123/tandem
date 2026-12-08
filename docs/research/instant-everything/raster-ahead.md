# Raster ahead

Overnight round, 2026-12-08. Spin-off from [activation paint](activation-paint.md). Branch `t3/instant-raster-ahead`.

## Result

The patch does what it set out to do. Traces show the swap after the click about 12 ms sooner, but the bench cannot yet time it, and it costs memory. It stays behind `TANDEM_PRERENDER_RASTER_AHEAD`, off, and by the round's keep rule it is not a keeper yet.

- **It rasters ahead.** In a traced run, 9 of the 10 prerendered pages rastered every tile of their first viewport before the click, 5 to 39 tiles each, and drew and swapped it on their own hidden compositor. With early paint alone none did: 5 to 18 tiles each, all after the click.
- **The bench reads it wrong.** The page now paints before the click, so the bench's probe takes the first frame after it turns visible, at the start of that frame, before its draw and swap. Early paint alone is read at its first contentful paint, after the swap. So the 5 ms p50 below is not comparable with 32 ms, and the 23 clicks it calls "live" were prerendered.
- **It costs memory.** Peak +48 MB (+41 to +78) over early paint alone, CPU +1.5 s per run. Memory at the end, with no prerender alive, +7 MB. Every prerender now holds a compositor, a display and its tiles, wasted ones too.

## The idea

With early paint (patch 0010) a prerendered page has laid out and painted before the click. What is left after the click is about 4 ms waiting for a frame, a cheap main frame, and about 12 ms of raster, draw and swap, since GPU raster does one tile at a time and the hidden page never rastered anything. This round tries to raster the first viewport before the click, so the click only draws.

A hidden prerender cannot raster, for two reasons, both found in Chromium's source:

- **The renderer's compositor is invisible.** `cc::SchedulerStateMachine` sends no main frame, makes no pending tree and asks for no BeginFrames while `visible_` is false. The tile manager gets no memory while invisible either, so tiles cannot be kept on a hidden compositor. `Prerender2WarmUpCompositor` only lets the scheduler create its frame sink early.
- **The browser gives the hidden page no display.** On the Mac, `BrowserCompositorMac` holds a `ui::Compositor` only while its widget is visible. A hidden prerender's frame sink has no parent, so viz sends it no BeginFrames, even if the renderer asks.

## The patch

`0011-raster-prerendered-pages-ahead.patch`, on top of 0010. Two features, off by default:

- `TandemRasterAheadCompositor`, browser side. `RenderWidgetHostViewMac` builds a prerendered page's `BrowserCompositorMac` as if its widget were visible, so it gets its own compositor, its frame sink a parent and BeginFrames.
- `TandemRasterAheadVisible`, renderer side. Right after the dry run paint at DOMContentLoaded, the main frame's widget makes its compositor visible. It then commits, rasters its visible tiles and keeps them. The page stays hidden to scripts: `document.visibilityState` is `hidden` until activation.

`TANDEM_PRERENDER_RASTER_AHEAD=1` turns both on, and early paint with them.

The scratch CEF is `/Volumes/cef-build/install-raster`, built with `--from gen` from the shared tree with 0010 and 0011 applied, about 5 minutes. Both patches were taken back out of the tree after. The tree still had the other workers' patches, so both arms run their changes too.

## Numbers

`just instant-bench --pointer human --phases links --sites 12 --rounds 3 --keep-logs --ab "TANDEM_PRERENDER_EARLY_PAINT=1" "TANDEM_PRERENDER_EARLY_PAINT=1 TANDEM_PRERENDER_RASTER_AHEAD=1"`, release bundle on the scratch CEF, 36 link clicks per arm, interleaved in one session. The display was off. An `--out` after `--ab` was read as two more arms, C and D, both with every flag off, so the run also has a baseline.

| Arm | Under 50 ms | Under 100 ms | p50 | p95 | Served | Memory end | Memory peak | CPU |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| A, early paint | 86% | 92% | 32 ms | 109 ms | ahead 32, cache 4 | 647 MB | 881 MB | 12.9 s |
| B, raster ahead | 81% | 89% | 5 ms, not comparable | 114 ms | ahead 9, "live" 23, cache 4 | 654 MB | 931 MB | 14.0 s |
| C, off | 78% | 89% | 41 ms | 113 ms | ahead 32, cache 4 | 680 MB | 861 MB | 13.2 s |
| D, off | 83% | 89% | 42 ms | 113 ms | ahead 32, cache 4 | 636 MB | 872 MB | 13.2 s |

B minus A, median over the 3 rounds (range): memory end +7 MB (-9 to +23), peak +48 MB (+41 to +78), CPU +1.5 s (+0.3 to +2.5). GPU process at the end +3 MB (-10 to +17), renderers +2 MB (+0 to +3). Back, forward and the second click did not change. The bench samples only the whole tree's peak, so the GPU memory a live prerender holds is in the +48 MB peak, not split out.

Under 50 ms fell 5 points in B, though B's clicks are read earlier in their frame, which flatters B. The clicks over 50 ms are the same kind in every arm: a page whose first frame after the click is slow, like go.dev, which in the trace did not raster ahead at all.

Early paint against flags off, A against C and D, is 86% against 78% and 83% under 50 ms, p50 32 against 41 and 42 ms, in line with [activation paint](activation-paint.md).

### Traced run

`--trace`, 12 sites, 1 round, both arms. Tiles rastered by the prerendered page's renderer, before and after the click, and its first contentful paint, ms after activation:

| Site | A, raster before | A, after | A, first paint | B, raster before | B, first paint |
| --- | --- | --- | --- | --- | --- |
| bbc.co.uk | 0 | 5 | 21 | 21 | -300 |
| developer.mozilla.org | 0 | 18 | 17 | 19 | -13 |
| doc.rust-lang.org | 0 | 9 | 37 | 23 | -140 |
| docs.python.org | 0 | 6 | 27 | 6 | -278 |
| docs.rs | 0 | 10 | 36 | 10 | -252 |
| go.dev | 0 | 6 | 43 | 0 | 57 |
| kubernetes.io | 0 | 10 | 23 | 39 | -158 |
| news.ycombinator.com | 0 | 5 | 84 | 5 | -1296 |
| postgresql.org | 0 | 5 | 28 | 5 | -125 |
| sqlite.org | 0 | 5 | 24 | 5 | -14 |

In A, from the breakdown script: activation 4.5 ms, first main frame 16.6 ms, swap 31.6 ms, first paint 34 ms after the button went up, at the median. In B the first main frame after the click ran 0.9 ms at the median instead of 4.5 ms, since nothing had changed since the dry run.

The bench stops a click's trace once the probe reads the page as shown, which in B is the start of the first frame, 8 ms after activation, before its swap. So that trace does not hold B's swap after the click. `--trace` now keeps tracing 300 ms longer. A second traced run with it, 1 round, ms after the button went up, swap being the display's first draw and swap after the new page's first main frame:

| Site | A, swap | B, swap |
| --- | --- | --- |
| bbc.co.uk | 26.3 | 153.7 |
| developer.mozilla.org | 16.4 | 13.8 |
| doc.rust-lang.org | 21.2 | 13.9 |
| docs.python.org | 35.0 | none in 300 ms |
| docs.rs | 39.2 | 26.6 |
| go.dev | 43.9 | 52.9 |
| kubernetes.io | 20.3 | 14.2 |
| news.ycombinator.com | 32.4 | none in 300 ms |
| postgresql.org | 27.3 | 14.6 |
| sqlite.org | 25.7 | none in 300 ms |
| Median | 26.8 | 14.6, of the 7 with one |

Where B swapped, the swap came about 12 ms sooner on five of seven sites, the raster time this round set out to remove: 14 ms after the button goes up instead of 16 to 39. go.dev did not raster ahead and was no faster. bbc.co.uk's 154 ms is one click, not yet explained. On three sites B drew no new frame at all after the click: the activated view seems to show the frame its hidden compositor already drew. Whether that frame is on screen at once needs the display on. This is one round, read from traces, which cost time, so it is a direction, not a result.

## What it costs

- **Memory.** A prerendered page now holds a `ui::Compositor`, its viz display and output surface, and its rastered tiles, from DOMContentLoaded until it is shown or dropped. Peak +48 MB at the median over the bench. A full Retina viewport of tiles is about 20 MB, and the display's buffers more. tandem keeps at most one prerender at a time, but the bench made 57 over its three runs per arm, 25 of them never opened, and each wasted one also rastered and drew.
- **CPU and energy.** +1.5 s per run. A prerendered page with animations now makes frames while hidden, until the click or until it is dropped. Its timers and visibility still say hidden, so most pages stop on their own, but CSS animations and video do not.
- **Nothing for the human to see yet.** The display was off, so whether the first frame after the click is on screen sooner than with early paint alone is not measured. The page's own compositor already holds the drawn frame, so at activation the view may show it with no new swap at all. That needs the display on.

## Where next

- **Make the bench read it.** The A/B again, with the bench reading a page that painted before the click at the swap of its first frame after it, not the start of that frame. Chromium's trace has it. The probe cannot see it from script.
- **Measure with the display on.** If the activated view shows the hidden compositor's frame at once, the click needs no frame at all, and the 4 ms frame wait goes too.
- **Hold less.** Keep the compositor visible only until the first viewport is rastered, then drop the display but keep the tiles, or raster only for the prerender started on press, not the one started on hover. Either cuts the +48 MB peak, most of which is prerenders the human never opens.
- **go.dev.** Its prerender did not raster ahead. Its DOMContentLoaded likely came after the click, so the dry run never ran. A second hook at the load event, as activation paint suggests, would cover it.
