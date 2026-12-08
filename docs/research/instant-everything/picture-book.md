# The picture book

Worker 1 of the instant-everything round, 2026-12-08. Branch `t3/instant-picture-book`. ADR [0072](../../adr/0072-seen-frames-are-kept-on-disk.md).

## What it is

`TANDEM_PICTURE_BOOK=1`, off by default. It replaces `TANDEM_SEEN_FRAMES` and its memory store.

- Every page shown in a human tab keeps a picture of its top on disk, in `pictures/` in the profile. One JPEG per profile and address, about 100 to 135 KB, and `index.json`.
- 200 MB at most, least recently shown first out. A week at most. Cleared with history. Never for a private window, an agent's tab, a `no-store` page or a page with a secret field in use, as before.
- Only the index stays in memory. Writes, deletes and index saves run on a file thread. Decoding ahead runs on a thread of its own, so it never waits behind an index save.
- It shows on a fresh navigation (link, command bar, bookmark), and on a new browser with no last frame (an unloaded tab returning, a restored tab, a typed address in a new tab). Not on a page left scrolled down.
- Intents decode the picture ahead: the command bar's top match and the link under the pointer. Three at most wait decoded, for 10 s.
- For the stacked workers: `crate::picture_book::picture_for(profile, url, view)`, `prefetch(profile, url, view)` and `view_of(tab)`.

## Numbers

### On the main thread

From the app's debug log, a 3-site instant bench run, release bundle:

| Show | Main thread time |
| --- | --- |
| decoded ahead, after a hover | 13 to 65 µs |
| read from disk on the spot, decoded when drawn | 0.42 to 0.65 ms, plus the draw's decode |

Every revisit in the run put a picture up: link again and typed revisit alike.

### On screen: not measured tonight

The instant bench times a picture by the display frame that showed it, through a `CADisplayLink`. The Mac's display was off from 23:55 UTC (`pmset -g log`), so no display link ticked. Every picture was counted as a live page. So the revisit on-screen p50 and p75 are not known yet. The display was not woken while the human slept.

Run this with the display on:

```sh
just bundle-shell --release
just instant-bench --rounds 3 --ab "TANDEM_LOAD_AHEAD=0 TANDEM_PICTURE_BOOK=0" "TANDEM_LOAD_AHEAD=0 TANDEM_PICTURE_BOOK=1"
```

The memory-only seen frames measured on 2026-12-07 give the expected shape: link again p50 54 to 25 ms, typed revisit p50 99 to 44 ms, both 100% under 50 ms. The picture book shows from the same veil, after a lookup of microseconds.

### Live pages and memory, instant bench

`just instant-bench --rounds 3 --ab "TANDEM_LOAD_AHEAD=0 TANDEM_PICTURE_BOOK=0" "TANDEM_LOAD_AHEAD=0 TANDEM_PICTURE_BOOK=1"`, 6 sites, replay, release bundle, display off. Load ahead is off in both arms, see the bench notes below. Every run finished.

| | A, off | B, on | B minus A, median over rounds (range) |
| --- | --- | --- | --- |
| link click p50 | 42 ms | 34 ms | -9 ms (-13 to +0) |
| link again p50, live | 75 ms | 108 ms | +14 ms (+12 to +41) |
| typed revisit p50, live | 87 ms | 120 ms | +30 ms (+8 to +36) |
| typed again p50 | 107 ms | 115 ms | -4 ms (-20 to +28) |
| back, forward, tab return | | | within noise |
| memory end | 889 MB | 818 MB | -67 MB (-87 to -60) |
| memory peak | 889 MB | 841 MB | -52 MB (-60 to -39) |

- With the display off the "live" column for link again and typed revisit is the page's first paint, not the picture.
- The live paint looks 14 to 30 ms later with a picture up. Part may be the picture's draw, part the display being off. Check with the display on before reading anything into it.
- The memory drop is in renderers (-75 MB). It did not hold with load ahead on, below. In A three link-again clicks were prerendered on hover, in B none. A likely cause: the picture catches the pointer, so a hover over the picture is not a hover over a link. Not followed up.

### Live pages and memory, load ahead on

After the instant driver's frame wait fix (#406), the same bench with shipping defaults: `just instant-bench --rounds 3 --ab "TANDEM_PICTURE_BOOK=0" "TANDEM_PICTURE_BOOK=1"`, display off, every run finished.

| | B minus A, median over rounds (range) |
| --- | --- |
| link click p50 | +0 ms (-2 to +4) |
| link again p50, live | -0 ms (-4 to +25) |
| typed revisit p50, live | +4 ms (-4 to +22) |
| typed again p50 | -1 ms (-74 to +29) |
| back, forward, tab return, unloaded return | within noise |
| memory end | +17 MB (+11 to +94) |
| memory peak | +17 MB (+11 to +90) |
| GPU, renderers, browser at the end | +14, +6, +3 MB |
| CPU | +1.0 s (+0.0 to +2.8) |

- Live paints are level. The +14 to +30 ms of the run above was noise or load ahead being off, and so was its -67 MB.
- The cost is about 17 MB, most of it GPU, as the capture cost in 0061's update. The JPEGs held in memory before are gone, the decoded pictures waiting to show replace them.
- CPU +1 s over a 75 s run: the capture on each page load, the disk write and the decodes ahead.

### Memory at 20 tabs

`just mem-tabs 20 --browser tandem --browser chrome --variant book= --variant-env book=TANDEM_PICTURE_BOOK=1 --runs 2`, interleaved, display off.

| | 20 tabs | peak | range |
| --- | --- | --- | --- |
| tandem, picture book off | 2319 MB | 3042 MB | 2284 to 2355 |
| tandem, picture book on | 2282 MB | 3081 MB | 2272 to 2292 |
| Chrome 158 | 3977 MB | 4585 MB | 3972 to 3982 |

- The picture book is level with off: -37 MB, inside the off runs' range. Peak +40 MB, from the decoded pictures and the capture's GPU scratch.
- Chrome's runs said 21 pages were `visible` at the end, where it must be 1. With the display off Chrome treated its pages differently, so its number does not compare. tandem's runs said 1.
- Page viewports: tandem 1280x820, Chrome 1280x733.

### Disk

A picture is 94 to 140 KB, median 120 KB, at 1280x820. The index is about 180 bytes a picture. At the 200 MB cap that is some 1,700 pages. A 6-site bench run left 5 pictures, 568 KB.

### JPEG or HEIC

Five captured pictures, 1280x820, ImageIO on this Mac, HEIC at quality 0.6:

| | JPEG | HEIC |
| --- | --- | --- |
| size, median | 120 KB | 114 KB |
| decode, median | 5.7 ms | 16.4 ms |
| extra encode per capture | none | 23 ms |

HEIC saves 5% of disk and triples the decode, plus a second encode on every capture. JPEG stays, as the capture already makes it.

## Bench notes for the round

- With the display off, no frame-timed result is valid: seen and last frame covers and chrome frames. First paint probes still work.
- `--ab` takes every argument after it, so `--rounds 3` there becomes two more arms. Put `--rounds` first. `just` drops an empty `""` arm.
- The tab phase failed in every arm, flag on or off, when Return opened a page the command bar loaded ahead (os error 35). The driver waited for a frame that never came with the display off. Fixed on the nightly branch in #406, which caps the wait at 500 ms.

## Rounds

1. The store, the API and every intent path. Kept: memory level at 20 tabs.
2. A new browser never showed its picture: its view is 1024x768 until the chrome lays it out, so nothing fit. It now takes the size of a tab the window shows. Kept, not measured on screen.

Stopped after two rounds: without a lit display, further rounds could not be judged on the round's measure, the share on screen under 50 ms.

## Next

- The on-screen run above, with the display on.
- Save the index at quit. Today up to 5 s of changes are lost, and their pictures are swept on the next launch.
- Open the index before the first restored tab asks, so a relaunch shows pictures at once.
- Let the pointer reach links through a picture without passing the press, if the prerender loss above is real.
