# Performance

What keeps tandem quick, and how to measure it. The bar is that the chrome answers in the frame you act in.

## Measuring

Run the app with `RUST_LOG=info,tandem::perf=debug`. Each of these logs `elapsed_us`:

| `what` | Covers |
| --- | --- |
| `tab switch` | A render that changes the shown tab: swapping page views, rows, toolbar and frames |
| `render` | Any other full render pass |
| `sidebar sync` | Creating, removing and updating sidebar rows inside a render |
| `refresh` | The cheap update for a title, favicon or loading change |
| `command bar open` | From the key press to the bar on screen |

Anything over one 60 Hz frame (16.7 ms) logs at `info` as `slow frame`, so it shows without the debug filter.

## Findings

Audit of November 2026.

### Main thread

- History writes ran SQLite on the main thread: a transaction for every committed URL and an update for every title. They now go to `HistoryWriter`, one background thread. The file also uses `synchronous = NORMAL`, which is safe with WAL and skips an fsync per commit.
- Every title, favicon and loading report ran a full render: layout of every space, view sync, an animation group and the session capture. Pages send these many times while loading. They now take a cheap path that updates row text, the address and the toolbar, and queues the session save.
- Session saves already ran on a background thread with a debounce. Unchanged.
- Favicons were already decoded once per change. Unchanged.
- Small writes still on the main thread, rare and tiny: zoom levels and `settings.json` when the human changes a setting.
- Command bar history lookups are out of scope here. They are being reworked separately.

### Tab switching

- Switching already reused each tab's view. It never recreated a browser.
- Chromium was never told a tab went to the background. Its view left the window, but nothing called `was_hidden`, so throttling depended on Chromium noticing on its own. Now the hidden tab gets `was_hidden(true)` and the shown one `was_hidden(false)` and focus.
- The sidebar render was already a diff, not a rebuild. Switching updates fills and frames only.

### Motion

- Durations matched the tokens: peek and compact 240 ms, space switching 380 ms, rows 200 ms, fades 120 ms.
- Every animation eased out, including things that leave. The sidebar hiding, collapsing and the traffic lights sliding out now ease in. The curves are tokens in `brand.md`.
- Nothing waits before it moves. Peek starts on the pointer event. The command bar is on screen in the frame of the key press and fades in over 120 ms.

### Idle tabs

- Background tabs held a renderer forever. Human tabs now unload after 30 minutes off screen. See [architecture](architecture.md#idle-tabs).

### CEF

- GPU compositing is on. No switch disables it.
- No switch turns off background throttling. With `was_hidden` Chromium now throttles hidden tabs.
- Renderer processes use Chromium's default limit. Unchanged.
- Security settings are unchanged.

## Not yet

- Browsers are created with `create_browser_sync`, so the first show of a tab, or of an unloaded one, blocks for the creation. An async create would need the page map to accept a browser that arrives later.
- The background color of a new page is Chromium's white until the page paints. A paper background would remove the flash, and needs a token for it.
