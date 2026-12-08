# What a picture costs

Spin-off of the instant-everything round, 2026-12-08. Branch `t3/instant-picture-cost`, stacked on `t3/instant-picture-book`. One idea: showing a picture should be nearly free, so pictures never slow the live page.

## The evidence going in

- Picture book on: +17 MB at the end, most of it GPU (+14 MB), and +1.0 s CPU per 75 s run ([picture-book.md](picture-book.md)).
- Ghost history covering steps: the live page's first paint 6 to 11 ms later and +1.1 s CPU per walk. Tracking alone cost nothing ([ghost-history.md](ghost-history.md), on `t3/instant-ghost-history`).

The display was off all night, so no frame-timed number below is valid. First paint, CPU and memory hold.

## How it was measured

- `just instant-bench` now splits CPU time by process role (browser, GPU, renderer, utility), as it already did memory. It is in this branch.
- `sample` attached to the browser and GPU process of single background runs, 70 s at 1 ms. CEF's own symbols are stripped, so Chromium's threads show only as thread names. AppKit, Core Animation, ImageIO and tandem's code are named. On-CPU samples were summed by thread and by frame with a small script.
- Small Swift programs timed one show and one decode on the main thread, with the pictures the picture book took. One window sat on the sleeping display, ordered to the back, never active, for under 2 s, since Core Animation skips color matching for a window on no display.
- A/B arms in one bundle, with a switch for the old decode that was never committed.

## Where the time went

### Picture book, links and tabs phases, on against off

| Process | CPU, B minus A | Memory at end |
| --- | --- | --- |
| browser | +0.8 s (+0.7 to +1.0) | +1 MB |
| GPU | +0.4 s (+0.2 to +0.6) | +24 MB (+19 to +29) |
| renderer | +0.0 s | +37 MB (+6 to +68), more pages prerendered in B |

3 rounds, before any change here. Inside the browser, one 70 s profile:

| Where | On-CPU ms per run |
| --- | --- |
| `picture-book-decode`, the decode ahead | 142 |
| `picture-book-files`, writes and the index | 59 |
| main thread, drawing pictures: `CGContextDrawImage` and ImageIO | about 50 |
| main thread, the picture's `NSImageView` | under 20 |

The rest of the +0.8 s sits in Chromium's thread pool and IO thread, which are stripped. That is the capture: patch 0007 scales the page in the GPU, encodes the JPEG in a browser pool thread, and the reply goes back base64 over DevTools. The GPU's +0.4 s and +24 MB are the capture's scaling and readback too, since the picture itself never reaches the GPU process: an `NSImageView` in the browser process draws it, and the window server composites it.

### Ghost history, walk phase, ghosts on against off

Before any change: +1.1 s CPU (+1.1 to +1.4), of which the browser +0.9 s and the GPU +0.2 s. Live paint p50 +18 to +27 ms. One profile of each arm:

| Where | Ghosts off | Ghosts on |
| --- | --- | --- |
| `tandem-instant-driver` threads | 23 threads, about 1 ms | 1,923 threads, 231 ms |
| main thread, all | 589 ms | 758 ms |
| main thread, `CA::Render::copy_image` | 1 ms | 94 ms |
| `picture-book-decode` | 0 | 140 ms |

Two causes, one of them not tandem's:

1. **The bench's own frame wait.** The ghost branch makes a covered back or forward step wait for the frame that shows its cover. With the display asleep that frame never comes, so each covered step polled for the full 500 ms, every 2 ms on a new thread with a hop to the main thread. About 250 threads a step. A person never pays this. It also busied the main thread while the live page loaded, which is the likeliest cause of the paint delay.
2. **Core Animation matching colors on the main thread.** Pictures were decoded by drawing the JPEG into a DeviceRGB bitmap. When the veil first drew, Core Animation rendered that image again into the display's color space on the main thread (`copy_image`, then `create_image_by_rendering`: vImage lookup tables and matrix multiplies). About 5 ms per cover in the app.

## What changed

### Decode with ImageIO at once. Kept

`Picture::decode` asks ImageIO for the image with `kCGImageSourceShouldCacheImmediately`, not a `CGImage` drawn into a bitmap context. ImageIO's hardware JPEG decoder fills the image it returns.

Swift timing, 1280x820 pictures, M4 Pro, thread CPU, median of 30:

| Decode | ms |
| --- | --- |
| JPEG drawn into a DeviceRGB bitmap (before) | 4.2 |
| decoded image's pixels copied into a new image | 2.8 |
| ImageIO, cached at once (after) | 1.6 |

Showing it, main thread CPU from adding the view to the end of the commit, window on the sleeping display, median of 6, three runs:

| Image in the veil's `NSImageView` | ms |
| --- | --- |
| DeviceRGB bitmap (before) | 2.9 to 3.2 |
| bitmap in the screen's color space | 0.8 to 1.3 |
| ImageIO, cached at once (after) | 0.6 to 0.9 |

A bare `CALayer` with the image as its contents was no better than the `NSImageView`. With an ImageIO image it was worse, 2.3 to 5.5 ms. The `NSImageView` stays.

### Skip the instant driver's frame wait while the display sleeps. Kept

The driver checks `CGDisplayIsAsleep` and replies at once, without a frame, when the main display sleeps. The frame time was never valid then. With the display on nothing changes.

### Numbers after

Ghost walk, 3 rounds, both changes in every arm, `TANDEM_PICTURE_BOOK=1` in all:

| Arm, against book only | CPU | Browser CPU | Live p50 |
| --- | --- | --- | --- |
| ghosts, old decode | +0.4 s (+0.2 to +0.5) | +0.3 s | +8 ms (-6 to +8) |
| ghosts, new decode | +0.2 s (+0.1 to +0.2) | +0.2 s | +6 ms (-8 to +11) |
| ghosts, before the driver fix (earlier session) | +1.1 s (+1.1 to +1.4) | +0.9 s | +18 ms (+17 to +30) |

Memory moved within noise: end +0 to +4 MB, peak -16 to -22 MB.

Picture book, links and tabs, 3 rounds, new decode against old: browser CPU -0.2 s (-0.2 to +0.0), all else within noise. Live paints level, memory end -5 MB (-31 to +67).

Picture book on against off, with both changes, links and tabs, 3 rounds:

| | Before (same session's build, earlier) | After |
| --- | --- | --- |
| CPU | +1.3 s (+0.9 to +1.6) | +0.5 s (+0.2 to +0.8) |
| browser CPU | +0.8 s (+0.7 to +1.0) | +0.4 s (+0.2 to +0.5) |
| GPU CPU | +0.4 s (+0.2 to +0.6) | +0.1 s (+0.1 to +0.2) |
| GPU memory at end | +24 MB (+19 to +29) | +20 MB (-2 to +27) |
| memory at end | +63 MB (+27 to +100) | +22 MB (-3 to +107) |
| live paints | link again p50 +28 ms | link again p50 +14 ms (+8 to +15), the rest within noise |

The before and after runs were hours apart with other workers' runs between, so the CPU drop is partly session noise: the decode A/B alone measured -0.2 s browser CPU. The GPU memory did not move, as expected, since it comes from the capture.

So of the ghosts' +1.1 s, about 0.7 s was the bench polling a sleeping display and 0.2 s the decode and color match. What is left, about 0.2 s over 18 covers, is some 10 ms a cover, mostly the decode ahead and the veil's views. The live paint delay is now inside the noise.

## Not done, and why

- **The capture, the biggest part left.** Browser and GPU CPU, and the GPU's +24 MB, come from taking pictures, not from showing them. Ideas, unmeasured: capture at the size the picture shows and no larger; skip the capture when the last frame captured the same page at its top moments before; ask patch 0007 to hand the GPU's scaled frame to the browser as an IOSurface and encode it with the hardware encoder. The GPU memory may be Skia's scratch textures from the readback, kept until its idle purge. A profile with CEF's symbols would settle it.
- **A lazy picture.** A picture not decoded ahead, and every last frame, still go to `NSImage` as JPEG data and decode on the main thread when first drawn, about 2.5 ms. Decoding them with ImageIO on the spot would cost about 2.3 ms with the show. Too close to call, and last frames ship on for everyone, so they stay.
- **Releasing the picture at once.** The veil drops its view at the end of its fade. The memory figures show no picture left behind, so there was nothing to release earlier.

## For the human

- With the display on, `just instant-bench --phases walk --rounds 3 --ab "TANDEM_PICTURE_BOOK=1" "TANDEM_PICTURE_BOOK=1 TANDEM_GHOST_HISTORY=1"` after ghost history is rebased on this branch. The live paint difference should stay inside the noise.
- Colors: the JPEG carries no profile. Before, it was tagged DeviceRGB and Core Animation matched it to the display. Now ImageIO picks its color space. Not checked by eye. Glance at a picture with saturated colors as it swaps to its live page, in light and dark: a shift in color at the swap means the space is wrong.
