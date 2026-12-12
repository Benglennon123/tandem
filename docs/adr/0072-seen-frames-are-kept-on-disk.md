# 0072. Seen frames are kept on disk

- Status: proposed
- Date: 2026-12-08

Supersedes the memory-only rule of [0061](0061-last-frame-on-for-everyone.md) for seen frames. Last frames keep 0061's rules. Measured in `docs/research/instant-everything/picture-book.md`.

## Context

Seen frames (`TANDEM_SEEN_FRAMES`) showed a page opened again as it looked on an earlier visit, until the live page painted. A revisit went from about 100 ms to about 25 ms on screen. They lived in memory: 24 frames at most, 30 minutes at most. So they helped only the last few pages, and never after a quit.

The instant-everything round wants every page tandem has shown to come back at once, at any depth of history, in a tab unloaded hours ago, and after a relaunch. Memory pays for the page in front. Everything else should be a picture, and pictures belong on disk. The human agreed on 2026-12-08 that seen frames may be kept on disk.

## Decision

Seen frames become the picture book, behind `TANDEM_PICTURE_BOOK`, off by default. `TANDEM_SEEN_FRAMES` and its memory store go. One store, one way.

### What is kept

- The capture is the one 0061 describes, through CEF patch 0007. A page in a shown human tab is captured 300 ms after it finishes loading, at its top, and as its tab leaves the screen at its top.
- The same refusals: never a private window, never a tab an agent drives, never a `no-store` page, never a page with a password or one-time code field in use.
- One picture per profile and address, the URL without its fragment. A page captured in the last 60 s is not captured again.

### Where it lives

- `pictures/` in the profile folder: one JPEG per picture, about 100 KB, named by a number, and `index.json`. The crate is `tandem-picture-book`.
- JPEG, as the capture already encodes it on Chromium's thread pool. No second encode. See the findings for HEIC.
- Pictures are written as a cache, through `tandem_durable::replace_cached`: never torn, but a power cut may lose the newest. The index goes through `tandem_durable::write`. Opening the book deletes pictures the index does not name.
- The app keeps only the index in memory, a few hundred bytes a picture. File work and decoding run on two threads of their own.

### How long it stays

- 200 MB in all. The least recently shown go first.
- A week at most. An older picture would differ too much from the live page.
- Gone when history is cleared: the whole folder is deleted. Gone for its site at a sign-out address, as in 0061.
- Memory pressure drops only the pictures decoded ahead. Those on disk cost no memory.

### When it shows

- A tab opens an address afresh, by a link, the command bar or a bookmark: the picture covers the page being left until the new page paints.
- A tab's page loads again, as an unloaded tab returning or a restored tab after a relaunch, with no last frame: the picture covers the sheet. Not when the page was left scrolled down, since it would jump.
- Only in a page view of the same width, at least as tall, and in the same appearance.
- Other features ask for a picture with `picture_book::picture_for` and decode one ahead with `picture_book::prefetch`, for history steps and unloaded tabs.

### Decoded ahead

- An intent decodes the picture on the decode thread: the command bar's top match and a link under the pointer. At most 3 wait decoded, about 4 MB each, for 10 s.
- A picture decoded ahead shows with no decode on the main thread. One that was not is read from disk at once, about 100 KB, and decodes as it is first drawn, as last frames do.

### The stale picture

0061's rules hold. The picture lifts when the live page first paints, over `fast`. It dims after 1.5 s and gives way after 6 s. A press, a scroll or a key gives way at once. Reduce Motion drops the fades.

## Consequences

- A revisit shows at once for any of some 2,000 pages, across relaunches, not the last 24 for 30 minutes.
- Up to 200 MB of disk in the profile. Time Machine backs it up with the rest of the profile.
- Pictures of pages stay on disk for up to a week, where before they never left memory. The capture's refusals keep the riskiest pages out. Clearing history deletes them all. Disk encryption is FileVault's.
- A picture can show a signed-in page after a sign-out the sign-out words do not catch. It shows only until the live page paints, at most 6 s.
- The capture still costs a little GPU memory per page load, measured in 0061's update.
