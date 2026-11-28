# Performance

What keeps tandem quick and light, and how to measure it. The bar is that the chrome answers in the frame you act in, and that tandem holds less memory than Chrome for the same tabs.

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

### Scrolling

Every scroll event passes through the browser process's main thread on its way to Chromium. `sendEvent:` times each one:

- `lag_us`: from the moment macOS stamped the event to the moment the app began to dispatch it. High lag means the main thread was busy.
- `dispatch_us`: how long dispatching took, Chromium's handler included.

One `what=scroll` line per gesture logs at debug with the count, mean and worst lag, worst dispatch and the number of slow events. A trackpad gesture closes when its momentum ends. A mouse wheel gesture closes on the next scroll after a 300 ms pause. Any single event over one 120 Hz frame (8.3 ms) logs at `info` as `slow scroll event`.

### Budgets

Timings in logs only show a slowdown to someone reading them. The perf tests in `crates/tandem-ui-mac/tests/perf/` fail `cargo test` when work the human waits on gets slower than its budget. They cover pure model code, so they need no window, network or CEF:

- History reads for the command bar over 100,000 seeded pages: frecency candidates and the history view search.
- Typing into the command bar and history rows arriving, over 200 open tabs and that history.
- The fuzzy matcher on more rows than the bar ever matches at once.
- Sidebar layout, the row diff and hit testing, with 200 tabs in 5 spaces.
- Session capture and compare after a render, and restore at launch, with 200 tabs.
- Fitting a site icon to its Essentials tile.

Each case runs once to warm up, then five times, and keeps the fastest run. Cases in the binary take turns, so one never times another. Budgets are four to ten times the debug build's numbers below, or a few milliseconds for cases that take microseconds, so a busy Mac or a CI runner does not fail them. A blown budget is a regression to look at, not noise to retry. The whole set takes 2 to 5 seconds.

History is seeded with `HistoryStore::seed_synthetic`, behind tandem-history's `fixtures` feature, which only dev builds turn on. It makes the rows in one SQL statement. Importing the same 100,000 pages one by one took 8 seconds.

`just perf` runs the set alone and prints each case's best time. To change a budget, run it a few times, take the worst best, and keep the budget several times above it. Record the new numbers here.

Measured in a debug build on an Apple silicon MacBook, November 2026, with the machine heavily loaded by other builds. Each number is the range of the best run over three runs of the set.

| Case | Measured | Budget |
| --- | --- | --- |
| History candidates, typed query | 14 to 15 ms | 150 ms |
| History candidates, empty query | 10 to 39 ms | 150 ms |
| History view search | 1.0 to 1.2 ms | 25 ms |
| Command bar, typing 11 keys | 55 to 131 ms | 600 ms |
| Command bar, history rows arrive | 5.2 ms | 40 ms |
| Fuzzy match, 5000 URLs | 16 to 18 ms | 150 ms |
| Sidebar layout, 200 tabs in 5 spaces | 0.05 ms | 5 ms |
| Sidebar row diff, 200 tabs in 5 spaces | 0.43 ms | 8 ms |
| Sidebar hit test, 1000 pointer moves | 0.38 to 0.44 ms | 8 ms |
| Session capture and compare, 200 tabs | 0.14 ms | 5 ms |
| Session restore, 200 tabs | 0.82 to 0.90 ms | 15 ms |
| Favicon fit, 32 px icon | 0.90 to 0.97 ms | 10 ms |
| Favicon fit, 64 px glyph tinted | 4.5 ms | 40 ms |
| Favicon fit, tile with 3 candidates | 6.4 ms | 50 ms |

A release build is many times faster. The budgets are for the debug build `just ci` runs.

The sidebar row diff test runs `layout_space` for every space and the same keyed diff the AppKit layer runs on its row views. The views themselves are not created, so the real `sidebar sync` also pays for AppKit. Its log line still covers that.

### Chromium switches

`TANDEM_CHROMIUM_SWITCHES` adds switches to the browser process without a rebuild. Helpers inherit them. Nothing sets it by default.

```sh
TANDEM_CHROMIUM_SWITCHES="--show-fps-counter" \
  RUST_LOG=info,tandem::perf=debug \
  target/bundle/tandem-shell.app/Contents/MacOS/tandem-shell
```

`--show-fps-counter` draws Chromium's frame rate meter over the page, which shows the refresh rate and dropped frames while you scroll.

To run a test build next to the human's tandem, give it its own `TANDEM_PROFILE`, `TANDEM_SOCKET` and `TANDEM_CEF_CACHE`. Without its own CEF cache, Chromium hands the launch to the running tandem and exits.

`--remote-debugging-port=<port> --remote-allow-origins=* --enable-gpu-benchmarking` lets a script scroll a page with `chrome.gpuBenchmarking.smoothScrollBy` over DevTools and time its frames, with no simulated input. It needs the window on an awake display: with the display asleep the page is hidden and gets no frames.

### Memory

tandem is a tree of processes: the browser process, which holds the chrome, the broker and the light engine, and Chromium's helpers below it. `tandem-memory` reads each one's physical footprint, the number Activity Monitor shows as Memory, and groups them by role. A megabyte is 1024 * 1024 bytes, as in Activity Monitor.

| Role | What it is |
| --- | --- |
| `browser` | The `tandem-shell` or `tandemd` process. |
| `renderer` | One Chromium renderer, roughly one per site in loaded tabs. |
| `gpu` | Chromium's GPU process. |
| `utility` | Network, storage, audio and other Chromium services, each named. |
| `plugin`, `other` | Plugin and notification helpers, the crash handler. |

Roles come from Chromium's `--type=` argument, since the GPU and utility processes share the plain `Helper` executable. Without it, the executable name decides.

`just mem` prints every running tandem. It only reads, so it is safe next to the human's tandem.

```sh
just mem                         # every running tandem, by role
just mem -p                      # every process, with its peak
just mem --watch 5               # one line every 5 seconds
just mem --app "Google Chrome" --with-tandem   # side by side
just mem --json > before.json    # for scripts and comparisons
```

`--app` takes the main executable's name: `Google Chrome`, `Arc`, `Brave Browser`. Firefox and Zen run one unnamed executable for every helper, so their helpers all show as `other`. Safari's pages run in WebKit services that launchd starts, not Safari, so its tree is incomplete.

The shell and `tandemd` also sample themselves once a minute. Each sample logs at debug as `what=memory` with `total_mb`, `browser_mb`, `renderer_mb`, `renderers`, `gpu_mb`, `utility_mb` and `other_mb`. Each time the total first passes another 256 MB, the line logs at info, so growth shows without the debug filter.

### Comparing browsers

`just mem-bench` measures tandem next to other browsers on the same pages. It opens visible windows, so the human runs it. Agents ask first.

```sh
just bundle-shell --release
just mem-bench                                        # tandem and Chrome, 3 runs each
just mem-bench --browser tandem --browser chrome --browser brave --runs 5
```

Each run:

1. Makes a fresh, empty profile in a temp dir. The browser starts with no history, extensions or sync, so every browser starts equal. tandem gets its own profile, CEF cache and socket, and never touches the human's tandem.
2. Starts the browser with one tab per page in `apps/tandem-memstat/bench/pages.txt`. Every tab loads, in every browser.
3. Puts each tab on screen for 2 seconds, one after another, as a person looking through them would. Chrome loads background tabs without painting them, so without this it would do less work than tandem. tandem opens its launch tabs one per `TANDEM_LAUNCH_TAB_GAP_MS`. A Chromium browser gets `--remote-debugging-port`, and the benchmark brings each tab to the front through DevTools. Firefox and Zen tabs are not visited yet.
4. Samples the tree every 5 seconds for 90 seconds from launch, visits included. The settled total is the median of the last three samples.
5. Quits the browser and waits for its helpers to exit, then rests 10 seconds.

Runs alternate between browsers, so a slow network or a busy Mac hits each alike. The table shows the median settled total over runs, the range, the median peak, renderers, each role, and the difference from the first browser. The full results, with the machine and the pages, go to `target/membench/<time>.json`. `caffeinate` keeps the display awake, since a hidden page is throttled.

Supported: tandem, Chrome, Brave, Edge, Vivaldi, Chromium, Firefox and Zen, or any Chromium browser by `.app` path. Not Safari, Orion or Arc: the first two run pages outside their own process tree, and Arc cannot start a second profile next to the one in use.

Keep in mind:

- Pages are live, so results drift as sites change. Compare runs from the same day, or rerun the baseline.
- Use a release bundle. A dev bundle's own code is larger and slower.
- The window size each browser picks affects GPU memory.
- DevTools adds a little to a Chromium browser's own process.
- Run it on a quiet Mac. Under memory pressure macOS compresses memory, which lowers every browser's numbers by different amounts.
- A fresh profile is a floor. Real profiles add extensions and history.

To compare a change to tandem, run the benchmark on each build with `--tandem-app` and the same pages. For a quick look at the tabs already open, `just mem --json` is enough. Peaks matter too: a process that once grew large often keeps that memory.

### Release builds

`just bundle-shell` builds the `dev` profile, so the chrome's Rust code runs unoptimized. `just bundle-shell --release` builds an optimized bundle. Chromium itself is the prebuilt CEF framework in both, so scrolling inside the page does not depend on the profile. Use a release bundle when timing the chrome.

## Findings

Audit of November 2026.

### Main thread

- History writes ran SQLite on the main thread: a transaction for every committed URL and an update for every title. They now go to `HistoryWriter`, one background thread. The file also uses `synchronous = NORMAL`, which is safe with WAL and skips an fsync per commit.
- Every title, favicon and loading report ran a full render: layout of every space, view sync, an animation group and the session capture. Pages send these many times while loading. They now take a cheap path that updates row text, the address and the toolbar, and queues the session save.
- Session saves already ran on a background thread with a debounce. Unchanged.
- Favicons were already decoded once per change. Unchanged.
- Small writes still on the main thread, rare and tiny: zoom levels and `settings.json` when the human changes a setting.
- Command bar history lookups are out of scope here. They are being reworked separately.
- The command bar's fuzzy matcher built its whole scoring table for every row, even rows that could never match, and lowercased each character through the Unicode tables. It now rejects a row that does not hold the pattern in one pass first, uses flat tables and folds ASCII directly. Scores are unchanged. In a debug build, typing 11 keys over 200 tabs and a 100,000 page history went from 640 to 740 ms to 55 to 131 ms, and matching 5000 URLs from 340 to 450 ms to 16 to 18 ms.

### Tab switching

- Switching already reused each tab's view. It never recreated a browser.
- Chromium was never told a tab went to the background. Its view left the window, but nothing called `was_hidden`, so throttling depended on Chromium noticing on its own. Now the hidden tab gets `was_hidden(true)` and the shown one `was_hidden(false)` and focus.
- The sidebar render was already a diff, not a rebuild. Switching updates fills and frames only.

### Motion

- Durations matched the tokens: peek and compact 240 ms, space switching 380 ms, rows 200 ms, fades 120 ms.
- Every animation eased out, including things that leave. The sidebar hiding, collapsing and the traffic lights sliding out now ease in. The curves are tokens in `brand.md`.
- Nothing waits before it moves. Peek starts on the pointer event. The command bar is on screen in the frame of the key press and fades in over 120 ms.

### Tab creation

- Browsers were created with `create_browser_sync`, so the first show of a tab, or of one unloaded after 30 minutes idle, waited for Chromium to make the browser inside the render.
- Now `EmbeddedBrowser::create_in` calls `browser_host_create_browser` and returns at once. The browser arrives in `on_after_created`, a few milliseconds later, outside the frame. Commands sent before then queue on the page and run on arrival, in order. See [ADR 0014](adr/0014-browsers-arrive-after-their-tab.md).
- Measured on a release bundle, `tab switch` for a tab shown for the first time, opened by a `target=_blank` link over DevTools, six tabs each:

| | Median | Range |
| --- | --- | --- |
| Before, sync create | 18.2 ms | 14.8 to 21.3 ms |
| After, async create | 6.1 ms | 4.2 to 8.0 ms |

- The first tab of a new window went from 29.8 ms to 5.8 ms.
- Before, four of the six switches and the first window were slow frames, over 16.7 ms. After, none were.

### Memory baseline

First readings with `just mem`, November 2026.

| Build | Total | Processes | Notes |
| --- | --- | --- | --- |
| Installed app, about an hour of use | 1088 MB | 11 | 5 renderers held 563 MB, the largest 318 MB. GPU 282 MB, after a peak of 1090 MB. Browser 138 MB. |
| Dev bundle, no pages loaded | 183 MB | 4 | Browser 118 MB, GPU 25 MB, network and storage 41 MB. |
| `tandemd`, idle | 4 MB | 1 | |

The GPU peak and the browser process's 118 MB with nothing loaded are the first things to look at.

### Idle tabs

- Background tabs held a renderer forever. Human tabs now unload after 30 minutes off screen. See [architecture](architecture.md#idle-tabs).

### Scrolling

Audit of November 2026, after reports that scrolling stuttered next to Zen on the same Mac.

- Visible tabs render windowed. Each page is a native child `NSView` with Chromium's own compositor layers, not off-screen rendering, so `windowless_frame_rate` and a software paint path do not apply.
- No tandem code runs per scroll frame. The app's `sendEvent:` only checks for Cmd+W. The input monitor for takeover and Ctrl+Tab skips scroll and pointer moves. The pointer tracking for peek does nothing outside compact mode, and nothing while the pointer is still. There are no timers besides the idle tab check once a minute. The `scroll` timing above now measures this directly.
- The cause: the page sat inside a layer that clipped its sublayers to a 14 pt rounded corner (`masksToBounds` with a `cornerRadius`). Core Animation cannot clip sublayers to a rounded shape in place. It draws the whole subtree to an off-screen buffer and masks it, every frame, for the full page at Retina size. It also keeps the window server from showing Chromium's surface directly. While scrolling, every frame is new, so this cost lands on every frame and shows up as dropped frames, worst at 120 Hz.
- The fix: the page is clipped to a plain rectangle, which the GPU does for free, and a ring in the backdrop's color rounds its corners from above. The ring is a layer border, so it has no backing store and covers only the corners. It lets every click and scroll through. See `model::layout::corners`.
- Not yet measured on screen. The off-screen pass happens in the window server, so tandem's own timing cannot see it. Compare with `--show-fps-counter` on the same page before and after, and record the numbers here.
- Chromium's own scrolling is untouched. Threaded scrolling, GPU compositing and smooth scrolling keep their defaults. The only switch tandem sets is `use-mock-keychain`. Smooth wheel scrolling follows the macOS setting, as in Chrome. Trackpad momentum comes from macOS.

### CEF

- GPU compositing is on. No switch disables it.
- No switch turns off background throttling. With `was_hidden` Chromium now throttles hidden tabs.
- Renderer processes use Chromium's default limit. Unchanged.
- Security settings are unchanged.
- A new page shows `sheet` until it paints, not Chromium's white. Each browser sets `background_color` from the appearance at creation, and popups inherit it from their opener. The page sheet view behind it uses the same token, so resizes and tab switches match. A page that sets no background of its own also draws on `sheet`. A tab keeps its creation color if the appearance changes later.
