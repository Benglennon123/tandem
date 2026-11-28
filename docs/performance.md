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

### Launch

The shell times its own launch. Every time is from process start, as the kernel records it, so the time before `main` and loading the Chromium framework count too. Each phase logs once at debug with `elapsed_us`:

| `what` | From process start to |
| --- | --- |
| `launch cef` | Chromium's browser context being ready. The first window is built just after this. |
| `launch window` | The first window being at least partly on screen, as the window server reports it. |
| `launch first commit` | The active tab's first page committing. |
| `launch first failure` | The active tab's first load failing, so Chromium shows its error page instead. Logs in place of `launch first commit`. |
| `launch mcp` | The MCP socket being bound, so agents can connect. |

Chromium paints its pages in its own process, and a windowed page reports no paint. So the page phase is the commit: the first moment the new page replaces the blank one. It is an early bound on first paint.

`launch restore` is not from process start. It is how long rebuilding the saved session took: reading the session file, rebuilding spaces and tabs in the model, and building the first window with its sidebar. It carries `tabs`, Essentials and pinned tabs included, and `spaces`. A fresh profile has no session and logs no `launch restore`.

When the launch is done, one `what=launch` line logs at info as `launch done`, so it shows without the debug filter. It has every phase above as `cef_us`, `window_us`, `first_commit_us`, `mcp_us` and `restore_us`, plus `first_page_failed`, `tabs`, `spaces` and `slow`. With `first_page_failed=true`, `first_commit_us` is when the load failed. Its `elapsed_us` is the latest phase. The same summary goes out as the `app_launched` telemetry event, in milliseconds, while usage telemetry is on. See [telemetry](telemetry.md). Done means Chromium is ready, the window is on screen, the active tab has committed, and the MCP server is listening or has failed. With no tab open, as on a fresh profile, it does not wait for a page.

The budget is 1 s to the first window. Over it, `launch window` also logs at info as `slow launch`, with `budget_us`.

Keep in mind:

- A window that opens behind other windows, or on a sleeping display, is not on screen. `launch window` and the summary wait until it shows.
- The first launch of a new bundle can spend seconds before `main` while macOS checks it. One measured run spent 3.3 s there and the next 0.3 s. Never report that run.
- The first launch after a build, or after a reboot, reads Chromium from disk. Launch again for a warm number, and say which one you report.
- Use a release bundle. See [release builds](#release-builds).

#### Launch test

`just launch-test` measures launches and checks that each one worked, while the human keeps working. Build first with `just bundle-shell --release`. It:

1. Makes a temp profile, socket and CEF cache, so it never touches the human's tandem.
2. Seeds a session: one launch with 30 tabs, quit once the launch is done.
3. Launches 5 more times. Each run must log every phase in `launch done`, restore all 30 tabs, commit its first page, leave another app in front, list tools over MCP on its socket, and quit cleanly. Any miss fails the test and keeps the logs.
4. Prints each phase per run and the median, in ms.

Pages are `data:` URLs, so runs need no network. `--web` loads `example.com` pages instead. `--tabs`, `--runs`, `--app` and `--keep` do what they say.

It launches through Launch Services without activating, as `open -g` does, with `TANDEM_LAUNCH_BACKGROUND=1` so tandem does not activate itself either. Started from a shell instead, macOS activates the app as its window shows. The first window still comes to the front, so the window server reports it on screen and Chromium treats its page as visible, but the app does not activate. Each run checks with `lsappinfo` that another app stayed in front. The keyboard stays in the app the human is using. A window that opened behind others would never count as on screen, and Chromium slows covered pages, so that would measure a different launch. Each window shows for about 2 seconds. Clicking inside it while it is up gives it focus, and skews that run.

Every run ends with SIGTERM, which quits the way Cmd+Q does. Killing the app instead leaves a crash behind, and the next launch then pays for AppKit's crash recovery.

### Scrolling

Every scroll event passes through the browser process's main thread on its way to Chromium. `sendEvent:` times each one:

- `lag_us`: from the moment macOS stamped the event to the moment the app began to dispatch it. High lag means the main thread was busy.
- `dispatch_us`: how long dispatching took, Chromium's handler included.

One `what=scroll` line per gesture logs at debug with the count, mean and worst lag, worst dispatch and the number of slow events. A trackpad gesture closes when its momentum ends. A mouse wheel gesture closes on the next scroll after a 300 ms pause. Any single event over one 120 Hz frame (8.3 ms) logs at `info` as `slow scroll event`.

### Hung pages

A visible page whose renderer does not answer a ping within 8 seconds logs at warn as `what=hang` with `waited_ms`, and the tab offers to reload it. When it answers again, one `what=hang` line logs at info. Lines from Chromium's own hang monitor carry `source=chromium`. See [architecture](architecture.md#page-prompt-flow).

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

### Live counts

A closed tab must let go of its page view, and the view must let go of its Chromium browser. Commit a75ae61 fixed a case where neither happened. Three cheap atomic counts catch the next one.

| Count | Where | Counts |
| --- | --- | --- |
| Page views | `model::pages::live_page_views` | Every page view a window holds, the Glance's included. It rises when a tab first shows and falls when it closes, unloads or its window closes. A tab moved to another window keeps its view, so the count stays the same. |
| Embedded browsers | `tandem_engine_cef::live::browsers().embedded` | Chromium browsers inside a tab or a Glance, from `on_after_created` to `on_before_close`. |
| Popups | `tandem_engine_cef::live::browsers().popups` | Script popups, such as a sign-in. Each has its own window. |

Every change logs at debug under `tandem::perf`. `what=page views` has `window`, the view count of that window, and `live`, the count for all windows. `what=cef browsers` has `embedded` and `popups`. A window that closes logs `window closed` with the views it released.

Once a minute the shell logs `what=live`, at debug, with:

- `open`: open tabs in every window, plus any open Glance.
- `views`: page views held.
- `embedded` and `popups`: live Chromium browsers.

`views` should never be above `open`, and `embedded` should never be above `views`. An unloaded tab has no view, so both can be lower. Two checks warn, so a leak shows without the debug filter:

- After every close, a window warns `page views outlive their tabs` if it holds a view for a tab that is gone. It then releases the stray view.
- The minute check warns `browsers outlive their tabs` when `embedded` stays above `views` for two checks in a row. Browsers close a moment after their view goes, so one reading above is normal.

To read them while dogfooding:

```sh
RUST_LOG=info,tandem::perf=debug \
  target/bundle/tandem-shell.app/Contents/MacOS/tandem-shell 2>&1 \
  | grep -E 'what="?(page views|cef browsers|live)'
```

Close every tab in a window and wait a second. `live` on the last `page views` line should be 0 and `embedded` on the last `cef browsers` line should be 0. With no window open, the next `what=live` line shows every count at 0.

The bookkeeping is in `model::pages::PageViews`, so tests open and close 50 tabs with no AppKit or CEF: plain, pinned, split, a Glance, and tabs in a window that closes.

### Memory per tab and idle unloading

When idle tabs unload, the shell samples the process tree twice: as they unload, and 5 seconds later, once their renderers have had time to exit. Both log at debug as `what=memory unload`:

| Field | Meaning |
| --- | --- |
| `phase` | `unloading` for the first sample, `settled` for the second |
| `tabs` | Tabs that unloaded in this check |
| `total_mb`, `renderer_mb`, `renderers` | The tree at that moment |
| `freed_mb` | On `settled`: the total before minus after. Negative if it grew. |
| `per_tab_mb` | On `settled`: `freed_mb` divided by `tabs` |

Keep in mind:

- A renderer exits only when no other tab of the same site uses it. Unloading one of two tabs from the same site may free little.
- Chromium and macOS keep some freed memory for reuse, so the browser and GPU numbers drop less than the renderers.
- If `renderers` does not fall after an unload, the browser did not close. Check that `embedded` fell on the `cef browsers` lines.

Record what you see in the findings below.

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
- Not yet measured: how much an unload frees. `what=memory unload` now logs it. See [memory per tab](#memory-per-tab-and-idle-unloading).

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
