# What taking a picture costs

Spin-off of the instant-everything round, 2026-12-08. Branch `t3/instant-capture-cost`, stacked on `t3/instant-picture-cost`. One idea: taking a picture should be nearly free, as showing one now is ([picture-cost.md](picture-cost.md)).

The display was off all night, so no frame-timed number below is valid. First paint, CPU and memory hold.

## Result in short

- No code change is kept. Every variant tried lost pictures or saved nothing a person could notice.
- Taking a picture is nearly free already: about 4 ms of CPU in all, 3 to 4 ms in the browser and under 1 ms in the GPU process. The book takes some 12 a run on load, so about 50 ms in a 75 s run.
- So the rest of the +0.5 s the parent measured is not the capture. Most of it is session noise: a run's CPU drifted by 1.5 s over one session tonight.
- The +20 MB of GPU memory at the end did not come back tonight. The picture book on against off measured -0 MB GPU at the end (-1 to +9).

## How pictures are taken

Two paths, both through patch 0007's `Tandem.captureSurface`:

1. **On hide.** A tab leaving the screen is captured for its last frame. That ships on for everyone, so it costs the same with the picture book on or off. With the book on, the frame is also kept as a picture if the page is at its top.
2. **On load.** 300 ms after a page in a shown tab finishes loading, it is captured if it is at its top and has no picture taken in the last 60 s. Only the picture book does this. This is the capture the book adds.

Counted from the app's debug log, one instant-bench run (links and tabs) per arm, the same in all three rounds:

| | Load captures | Pictures kept | Pictures shown |
| --- | --- | --- | --- |
| book on, as today | 12 | 30 | 14 |
| no load capture | 0 | 20 | 9 to 10 |
| load capture only on an address's second load | 2 to 3 | 20 to 22 | 8 to 9 |

So the load capture is a third of the book's captures and gives a third of its pictures shown. The other two thirds come from the hide capture, which costs the book nothing.

## Run 1: four ways to capture, one session

`just instant-bench --rounds 3 --keep-logs --ab` with five arms in one bundle, a temporary switch picking the variant. 3 rounds, links and tabs, replay, load ahead on, display off, every run finished.

| Arm | CPU | browser CPU | GPU CPU | GPU memory at end | memory at end |
| --- | --- | --- | --- | --- | --- |
| B, book on, as today | +0.8 s (-0.1 to +1.6) | +0.7 s | +0.1 s | -0 MB (-1 to +9) | +5 MB (-64 to +10) |
| C, load capture at 640 px wide, not 1280 | +0.6 s (+0.1 to +1.7) | +0.3 s | +0.3 s | +2 MB (-1 to +11) | +4 MB (+3 to +5) |
| D, no load capture | +0.3 s (-0.1 to +2.2) | +0.3 s | -0.0 s | -6 MB (-7 to -2) | -2 MB (-8 to +4) |
| E, load capture only on the second load | +1.0 s (-0.4 to +1.3) | +0.7 s | +0.2 s | +11 MB (+10 to +16) | +7 MB (-55 to +21) |

Each against A, the book off, median over rounds (range). Live paints in every arm were within the run's noise.

- The ranges overlap in every arm. A run's CPU drifted by about 1.5 s over the session, from about 17.5 s in round 1 to 18.7 s in round 3, more than any arm's effect.
- D, with no load capture at all, still measured +0.3 s and its range reached +2.2 s. So the whole of the load capture is at most some 0.5 s a run, 12 captures, and the run cannot tell it from noise.
- E, the "capture only pages that come back" idea, lost as many pictures as D and saved nothing measurable. In the bench a page comes back on its second load, so the picture it needed was the one E skipped. A person's revisits look the same: the first revisit is the one that wants a picture.
- C made pictures a quarter of the pixels and saved nothing measurable either. It would also show a picture at half resolution, upscaled 4x on a Retina display.

## Run 2: each load capture taken ten times

To see one capture above the noise, two more arms took every load capture ten times in a row, each after the last finished: 117 extra captures a run, every one of them a success. Book on in all three arms, 3 rounds, one session, every run finished. The ranges were tight this time.

| Against book on, as today | CPU | browser CPU | GPU CPU | renderer CPU | GPU memory at end | memory at end |
| --- | --- | --- | --- | --- | --- | --- |
| each load capture ten times, 1280 px | +0.5 s (+0.4 to +0.6) | +0.5 s (+0.3 to +0.5) | +0.1 s (+0.1 to +0.2) | -0.1 s | +7 MB (+6 to +8) | +5 MB (+1 to +7) |
| each load capture ten times, 640 px | +0.2 s (+0.1 to +0.3) | +0.3 s (+0.0 to +0.3) | +0.1 s (+0.1 to +0.2) | -0.1 s | -4 MB (-7 to +13) | -6 MB (-72 to +13) |

Per capture:

| | CPU, all processes | Start to reply, wall time, p50 (p90) | JPEG |
| --- | --- | --- | --- |
| 1280x820 | about 4.3 ms | 15.8 ms (16.9) | 92 to 136 KB |
| 640x410 | about 1.7 ms | 8.3 ms (13.0) | 25 to 42 KB |

- The wall time is a display frame: `CopyFromSurface` waits for the next frame the page draws. It is not CPU and blocks nothing, since the capture runs on its own thread.
- Size matters, about 2.6 ms a capture between 1280 and 640 px. With 12 load captures a run that is some 30 ms of CPU in 75 s. Not worth a picture at half resolution, upscaled 4x on a Retina display.
- Ten captures in a burst left +7 MB of GPU memory at the end, likely Skia's scratch from the readbacks, kept until its idle purge. One capture at a time, as the book takes them, left none measurable in run 1.

## What the capture is made of

From the patch and the parent's profile:

- GPU: a scaled copy of the page's surface, 2560x1640 down to 1280x820, read back to the browser process. One draw and a 4 MB readback.
- Browser, a pool thread: a libjpeg-turbo encode of 1 MP at quality 70, then base64.
- Browser, a tandem thread: a JSON parse of about 160 KB, then the file write and index update on the picture book's file thread.
- Renderer: `frame_check`, a short script asking whether the page is at its top and holds a secret field.

## Not done, and why

- **Hardware JPEG or HEIC through VideoToolbox.** The encode runs in patch 0007, inside CEF, and a CEF rebuild did not fit the night. It is also not worth one: the whole capture, encode included, is about 4 ms of CPU. The parent measured HEIC as 5% smaller and three times slower to decode.
- **Handing the IOSurface to the browser instead of reading back.** The same: a patch to 0007. It would save the readback, not the scale, out of some 4 ms in all.
- **Releasing the GPU's scratch at once.** The +20 MB the parent saw did not reproduce in this session, so there was nothing to release.
- **`just mem-tabs 20 --fixtures-cacheable`.** No code changed, so it would measure the parent's build again. `--fixtures-cacheable` is not on this branch, and at 06:55 two other workers' runs were waiting on the lock.

## Losers, kept local

The variants sit behind a temporary `TANDEM_CAPTURE_TRY` switch on the local branch `t3/instant-capture-cost-try`, never pushed: `small`, `none`, `revisit`, `full10`, `small10`.

## For the human

- Nothing to decide from this branch. Taking pictures is not where the picture book's remaining cost is.
- If the book's CPU still matters, measure it in a quiet session with more rounds: tonight's book on against off ranged from -0.1 to +1.6 s within one session. The decodes ahead and the file thread are the next places to look, 142 and 59 ms a run in the parent's profile.
- With the display on, frame-timed numbers would also show whether a capture 300 ms after load ever delays a frame. Not measured.

## What would change this

The result holds under these conditions: `just instant-bench` links and tabs on one M4 Pro, 3 rounds in one session, about 12 load captures a run at 1280x820 JPEG quality 70 through patch 0007, and the display asleep, so first paints, CPU and memory count and frame times do not.

New data that would reopen it:

- **A display-on run showing that a capture 300 ms after load delays a frame.** That was not measured. If it does, move the capture later or to idle time.
- **Many more captures.** Scrollable pictures or a picture per route inside an app (backlog items 2 and 3) would take several captures per page. At about 4 ms each, the 640 px size or hardware encoding (VideoToolbox) would then be worth a CEF change.
- **Slower Macs.** On an M1 Air or an Intel Mac the 4 ms may be several times larger. Measure there before ruling it out.
- **Battery data.** A capture wakes the GPU for a draw and a 4 MB readback. If energy runs show the picture book costs battery, the capture is a candidate even at this CPU cost.
- **The +20 MB of GPU memory at the end coming back.** It did not reproduce tonight. If it does, release Skia's scratch right after the capture.
