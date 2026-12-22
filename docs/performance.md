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

Finer steps log at debug too, each with its own length as `elapsed_us`. `launch main` is the exception: it is from process start to `main`, so it holds everything before tandem's code runs.

| `what` | Covers |
| --- | --- |
| `launch main` | From process start to `main`: the kernel and macOS checking and loading the executable. |
| `cef load framework` | Loading the Chromium framework. |
| `chromium key lookup` | Looking Chromium's key up, on a thread of its own. Only in a build with the real key. |
| `chromium may start` | What the main thread waits for that lookup, and for the human if the key is out of reach. |
| `cef app init` | Creating `NSApplication`, which connects to the window server. |
| `cef execute process` | Chromium deciding this is the browser process. |
| `cef initialize to ready` | Chromium starting, up to its ready hook. |
| `cef ready hook` | The app's ready hook: the `startup` steps below. The first window is built here. |
| `cef initialize after ready` | The rest of Chromium's `initialize`. |
| `cef loop first task` | From `initialize` returning to the message loop running its first task. |
| `startup <step>` | One step of the ready hook: `cookies`, `agents`, `memory logger`, `prompts`, `passkeys`, `session read`, `session model`, `history`, `window`, `session store`, `first draw`, `menu` and `settings`. Each also carries `at_us`, when it ended from process start. |
| `window views`, `window build`, `window show` | Building a window's views, the whole window with its first render, and ordering it front. |
| `sidebar rows`, `mount tab` | Inside `sidebar sync`: creating rows, and showing the active tab's page view. |

`launch restore` is not from process start. It is how long rebuilding the saved session took: reading the session file, rebuilding spaces and tabs in the model, and building the first window with its sidebar. It carries `tabs`, Essentials and pinned tabs included, and `spaces`. A fresh profile has no session and logs no `launch restore`.

When the launch is done, one `what=launch` line logs at info as `launch done`, so it shows without the debug filter. It has every phase above as `cef_us`, `window_us`, `first_commit_us`, `mcp_us` and `restore_us`, plus `first_page_failed`, `tabs`, `spaces` and `slow`. With `first_page_failed=true`, `first_commit_us` is when the load failed. Its `elapsed_us` is the latest phase. The same summary goes out as the `app_launched` telemetry event, in milliseconds, while usage telemetry is on. See [telemetry](telemetry.md). Done means Chromium is ready, the window is on screen, the active tab has committed, and the MCP server is listening or has failed. With no tab open, as on a fresh profile, it does not wait for a page.

The budget is 1 s to the first window. Over it, `launch window` also logs at info as `slow launch`, with `budget_us`.

Keep in mind:

- A window that opens behind other windows, or on a sleeping display, is not on screen. `launch window` and the summary wait until it shows.
- The first launch of a new bundle spends about 2 s before `main` while macOS checks it. See [launch findings](#launch-findings). Never report that run.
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

A tab a DevTools client opens, with `/json/new` or `Target.createTarget`, shows in a Chrome-style window of its own. CEF would hold the quit open until that window closed, so tandem gives such tabs a client of its own (`tandem-engine-cef/src/stray.rs`) and closes them with every other tab. `just quit-check` checks that SIGTERM still quits within 2 s with one open.

#### Launch check

`just publish` checks the release launches before anyone gets it. With the files on the draft release, it starts the `launch-check` and `release-smoke` workflows on the tag and waits, about 10 minutes. The workflow runs the launch test with 3 tabs and 2 runs on GitHub's `macos-15` and `macos-latest` runners, and fails on any tandem crash report. Only when every runner passes does the appcast go up and the release go out. A failure leaves it a draft, with the logs and crash reports in the run's artifacts. The `release-smoke` workflow runs beside it, with the release checks and the smoke items a machine can do. See "On the runner" in [smoke-test.md](smoke-test.md).

It exists because the releases up to 0.2.5 crashed on launch on macOS 15 and older, through the system SQLite, and nobody saw it for 10 days. The app dies before telemetry sends anything. GitHub has no runner older than macOS 15, since it retired macOS 14's in December 2026, so 11 to 14 go unchecked. Start it by hand from the Actions tab with any tag, published or draft. Its times come from a VM with no real display, so read only pass or fail.

### Input

Every click, key, scroll and trackpad gesture passes through the browser process's main thread on its way to Chromium or the chrome. `sendEvent:` times each one:

- `lag_us`: from the moment macOS stamped the event to the moment the app began to dispatch it. High lag means the main thread was busy.
- `dispatch_us`: how long dispatching took, Chromium's or the chrome's handler included.

Clicks, keys and gestures log one `what=input` line each at debug, with `kind`. Scrolls log one `what=scroll` line per gesture at debug with the count, mean and worst lag, worst dispatch and the number of slow events. A trackpad gesture closes when its momentum ends. A mouse wheel gesture closes on the next scroll after a 300 ms pause. Any single event over one 120 Hz frame (8.3 ms) logs at `info` as `slow input event`, with `kind`. Pointer moves and drags are not timed. Every timed event also goes to the responsiveness recorder. See [responsiveness](#responsiveness).

### Page loads

Every load in every tab, the human's and the agents', logs one `what=page load` line at debug when it ends:

- `commit_us`: from the load starting to the new page committing in the main frame. That is the first moment the new page can show, so it says whether a page felt instant. None for a load that failed, or one that stayed in the same document.
- `elapsed_us`: from the load starting to the load ending, subresources included.
- `browser`: the CEF browser ID, to match it with other lines.

The clock starts when Chromium reports the tab loading, before any request goes out. A redirect keeps the first clock. The pure logic is `load_timing`, tested without CEF.

#### Where load time went

The same `page_timing/timing.js` that measures [page responsiveness](#page-responsiveness) sends one load report per document, after its load event, or when it first hides if that comes first. It reads the page's own Navigation Timing and paint timing and splits the wait into phases:

| Phase | From, to |
| --- | --- |
| `start` | The navigation starting to the fetch: the old page unloading, redirects and the browser's own work |
| `dns`, `connect` | Looking up the host, and connecting with TLS. 0 on a reused connection |
| `server` | The request going out to the first byte back |
| `download` | The first byte to the last |
| `render` | The first byte to the first contentful paint: parsing, scripts, style and layout |
| `first_paint`, `largest_paint` | The start to the first and the largest contentful paint, as far as the load event |
| `loaded` | The start to the end of the load event |

Each report says how the page came to load, `navigate`, `reload`, `back_forward` or `prerender`, and whether the response came from the HTTP cache. A prerendered page counts its paints from when it was shown, since the human did not wait for the rest. A page that started loading in a background tab sends nothing, since nobody waited on it. Agents' tabs are not measured. The renderer sends the report with the registrable domain, never the URL, and `tandem_responsiveness::load` keeps it by site. `just responsiveness` prints each phase's median, 90th percentile and largest, and the sites slowest to first paint with their server and render time. The `load_phases` telemetry event sends the phases across every site, never one site's.

#### Pages served

Each page the human waited on counts once, by how it was served. The names match the [instant benchmark](#instant-navigations)'s where they mean the same.

| Source | The page | The wait |
| --- | --- | --- |
| `ahead_commandbar` | Loaded ahead in a hidden tab for the command bar's top match, then opened with Return | Showing to commit, 0 if it had committed |
| `ahead_hover` | An unloaded sidebar tab loaded again while the pointer rested on its row, then opened | Showing to commit, 0 if it had committed |
| `prerender` | Prerendered by link ahead on hover or press, then shown | Activation to first paint |
| `prefetch` | Its document prefetched by link ahead's speculation rule | Start to first paint |
| `bfcache` | Restored from the back/forward cache | Asking to commit |
| `frame` | Covered by the tab's last frame or the page's picture while it loaded | Not timed: the cover shows with the change |
| `http_cache` | Its document came from the HTTP cache | Start to first paint |
| `warm` | Fetched over a connection already open, or opened ahead, with no lookup or handshake | Start to first paint |
| `cold` | Fetched over a new connection | Start to first paint |

Three places know the source, and `tandem_responsiveness::served` joins them per tab. The chrome tells the shell when it loads a page ahead in a hidden tab. That page sends no load report, since it started hidden, so it counts when its tab comes on screen. The shell knows when a frame covers a tab and when a back or forward step came from the cache. Every other page counts from its own load report, the one in [where load time went](#where-load-time-went), which says whether it was prerendered or prefetched and whether its response came from the cache or a connection needed opening. A page loaded ahead counts once, never again from its report. A covered page counts as a frame, unless it was prerendered. Private windows and agents' pages are left out.

Each page logs `what=page served` at debug under `tandem::perf`, with `served` and `wait_ms`. The counts go to the [kept results](#kept-results), and `just responsiveness` prints them with each source's share and its median and 90th percentile wait. The `pages_served` telemetry event sends the same. See [telemetry](telemetry.md).

### Responsiveness

How quickly tandem answers the human, measured all the time in everyday use, and the same way every time in a benchmark. The bar: input never waits a 120 Hz frame, the chrome shows an action within 50 ms, pages answer within 200 ms, and the main thread never stalls a quarter of a second. The code is `crates/tandem-responsiveness`. It takes numbers from five places:

| What | Measured by | From, to |
| --- | --- | --- |
| Input lag | `sendEvent:`, see [input](#input) | macOS's event timestamp to dispatch, and dispatch itself, per click, key, scroll and gesture |
| Chrome actions | `mac::frame_watch` and `model::frame_timing` | The input's timestamp to the frame that shows the result |
| Main thread hangs | `tandem_responsiveness::hang` | A ping to the main thread taking over 100 ms |
| Page responsiveness | `page_timing` in the engine | Chromium's Event Timing and long animation frames, per page view |
| Page loads | `page_timing` in the engine | Navigation Timing and paint timing, per document, see [where load time went](#where-load-time-went) |

#### Chrome actions to frame

The timed actions are `tab_switch`, `command_bar_open` (Cmd+T, Cmd+L and history), `new_tab` (picking a result that opens a tab), `close_tab`, `split_toggle` and `sidebar_toggle`. A tab switch is timed whatever caused it, from the input that led to the render that changed the front tab. One input times one action, so a close that shows another tab counts as a close.

The start is the input's own timestamp, which the engine makes the current input while it dispatches the event. The end is the first frame after the change. Each window keeps a display link, paused unless an action waits. The chrome changes its views in the event's handler, Core Animation commits them as the run loop goes idle, and the link's next callback targets the frame that shows them. That target time is the end. It is accurate to one refresh. It is the first frame of the change, not the end of its animation. An action with no frame within a second, as in a hidden window, counts as missed. Actions with no input, such as an agent's, are not timed. The display link is new in macOS 14, so older systems time no actions.

Each logs `what=action` at debug with `action` and `to_frame_us`, and over 50 ms `slow action` at info.

#### Main thread hangs

A thread, `tandem-hang-watch`, posts an empty task to the main thread every 50 ms, through Chromium's UI task queue, and waits for it to run before posting the next. A free main thread runs it within a millisecond. One that takes over 100 ms is a hang, and its length is how long the ping waited. Once a ping is past 100 ms, the watcher notes what the main thread is doing, so a hang names its cause, not what ran after. Every `Timed` span in the chrome, such as `tab switch` or `render`, names it, and so does each input event while it dispatches, such as `input key`. Anything unnamed is `other`.

At the same moment the watcher notes whether tandem was in front, and takes one stack sample of the main thread. tandem's app delegate keeps the first up to date as the app becomes active or not and its windows show or hide: `front` is the active app with a window on screen, `behind` a window on screen behind another app, and `hidden` no window on screen, as when minimized, covered, or the display is asleep. Only a hang in front is one the human felt.

The sample, in `tandem_responsiveness::sampler`, suspends the main thread for microseconds, reads its registers, walks its frame pointers and resumes it, with no allocation or lock while it is stopped. Frames are named after it runs again, by image and offset, with the symbol where there is one. tandem keeps its Rust symbols. The CEF framework has none, so its frames keep their offset, which `atos` can name against a symbols build. `stack::place` then says where the main thread was:

- `waiting`: idle in its run loop. The main thread was free, but the ping, a Chromium task, waited, so Chromium's task queue was held up or throttled, as App Nap does to a hidden app.
- `tandem`, `chromium`, `appkit` or `system`: busy, in the innermost frame past run loop, lock and runtime plumbing.
- `unsampled`: the hang ended before the watcher looked.
- `stalled`: no sample, though the hang outlasted two of the watcher's looks. The watcher thread was held up too, so the whole app stopped, by App Nap, memory pressure or the system, not by its main thread's own work.

Its culprit is the innermost function of tandem's own crates, or else the deciding frame. A hang logs `main thread hang` with `ms`, `during`, `shown`, `place` and `culprit`, at info, and at warn over 250 ms. A hang over 250 ms keeps its whole stack. `just responsiveness` counts hangs in front and by place, lists the felt hangs by culprit, and prints the longest felt hang's stack. The watcher starts with the message loop, so launch is not counted. It costs 20 wake ups a second and a few microseconds each, and one sample per hang.

#### Page responsiveness

The human's tabs run `page_timing/timing.js` in every main frame before the page's own scripts. It watches Event Timing with a 16 ms threshold and long animation frames, and counts every interaction with `performance.interactionCount`, so interactions under 16 ms, which Chromium does not report, still count, as fast. When the page hides or goes away, it sends what it saw, and starts over, so each visible stretch of a page is one view. The renderer sends it with the page's registrable domain, such as `github.com`, never the URL. A view's INP is its slowest interaction, ignoring one in 50, as Chrome's web-vitals library does. A site's INP is the 75th percentile of its views, as Chrome's field data reports it. Agents' tabs are not measured.

#### Kept results

Every input, action, hang, page view and page load goes to one recorder. With each resource sample, five minutes after launch and every 15 minutes after, and on quit, the shell appends what it holds to a file per UTC day in the profile's `responsiveness` folder, `~/.local/share/tandem/responsiveness/` for the everyday app, and starts over. A line holds counts and histograms, sites as registrable domains, and the 50 longest hangs with their stacks over 250 ms. Never a URL, path, title or typed text. Files older than 30 days are deleted. Histograms keep about 3% precision, so a day of use is a few kilobytes, more on a day of long hangs.

```sh
just responsiveness                 # the last 24 hours
just responsiveness --since 168     # the last week
just responsiveness --dir "$TANDEM_DEV_DIR/profile/responsiveness"   # a dev build's
just responsiveness --json          # the summary as JSON
```

The report gives the headline, the share of interactions under 50 ms, where interactions are chrome actions and page interactions. Then median, 95th percentile and worst input lag and dispatch per kind, the same for each action to frame, hang count, hangs per hour, how many were felt in front, where they sat and what was running, felt hangs by culprit with the longest one's stack, page load phases and the sites slowest to first paint, how pages were served, and INP by site. It ends with every target missed. The same totals go out as the `responsiveness_sampled`, `load_phases` and `pages_served` telemetry events while usage telemetry is on. See [telemetry](telemetry.md).

#### The benchmark

`just responsiveness-bench` measures it the same way every run, while the human keeps working. Build first with `just bundle-shell --release`. Each run:

1. Launches tandem in the background on a temp profile, socket and CEF cache, as `just launch-test` does: `open -g`, `TANDEM_LAUNCH_BACKGROUND=1`, with DevTools on a free port.
2. Opens the six fixture pages of `apps/tandem-memstat/bench/fixtures/pages.txt`, then the ten live pages of `apps/tandem-memstat/bench/pages.txt`, one every 7 seconds, each in front.
3. On each page, once loaded, adds tandem's page timing script over DevTools, waits a second, scrolls with six mouse wheel events and presses six scrolling keys, then reads what the script saw. No page is clicked, so none navigates.
4. Runs the scripted session inside the app: each round switches tabs three times, opens and closes the command bar, opens a page in a new tab and closes it, hides and shows the sidebar, and opens and closes a split. Three rounds by default, one step every 500 ms. Each step is stamped as it is sent and runs inside that stamp, through the same path as the human's shortcut or command bar pick, so it is timed to its frame the same way. Nothing is simulated outside the app. `TANDEM_RESPONSIVENESS_SESSION` turns it on, see `model::scripted_session`.
5. Quits with SIGTERM, then reads the profile's `responsiveness` folder for the chrome's own timings and hangs.

It writes every run to `target/respbench/<time>.json` and prints the median and range over runs. `--runs`, `--rounds`, `--gap-ms`, `--no-live` and `--out` do what they say. A run shows its window for about two minutes, never taking focus. Clicking inside it while it runs skews that run.

Comparing with Chrome is fair by construction. `--browser tandem --browser chrome` runs both in turn, on the same pages in the same order at the same pace, the same window size, and the same DevTools input, measured by the same script, read the same way. Chrome is started on a fresh profile in the background with `--disable-backgrounding-occluded-windows`, as the memory benchmark does, since tandem's window is in front. tandem runs its own copy of the script as well, so it carries a little more work, never less. Chrome has no equivalent of the chrome session or tandem's hang watcher, so only pages compare. Chrome's windows show too, so the human runs it.

#### Budgets

| Target | Budget | First baseline |
| --- | --- | --- |
| Input lag, p95 per kind | 8.3 ms | Not in the benchmark, which sends no macOS events. Read it with `just responsiveness` after real use. |
| Chrome action to frame, p95 per action | 50 ms | 20 to 45 ms. The command bar is closest, at 36 to 45 ms. |
| Page INP, p75 per site | 200 ms | 16 to 40 ms by median. The worst single run was github.com at 144 ms. |
| Longest main thread hang | 250 ms | None over 100 ms in any run. |

`just responsiveness` and the benchmark list every miss. A miss is a regression to look at. Never raise a budget to make it pass.

The pure parts are unit tested: percentiles and merging in `histogram`, INP in `inp`, the roll up in `tally` and `report`, hang detection in `hang`, frame matching in `model::frame_timing` and the session plan in `model::scripted_session`. The model work behind each action has its own perf budget in `crates/tandem-ui-mac/tests/perf/actions.rs`, in the [budgets](#budgets) table.

#### First baseline

Release bundle, M4 Pro MacBook Pro (Mac16,8), macOS 27.2.1, December 2026, three runs of the default benchmark, 16 pages and 3 rounds each. The results are in `bench/baselines/responsiveness/20261204-tandem.json`. Median over runs, with the smallest and largest run:

| Action | p50 to frame | p95 to frame |
| --- | --- | --- |
| `tab_switch` | 18.7 ms (16.0 to 19.2) | 23.4 ms (21.8 to 25.6) |
| `command_bar_open` | 27.4 ms (24.8 to 31.5) | 44.8 ms (36.0 to 45.4) |
| `new_tab` | 33.3 ms (30.0 to 36.4) | 39.9 ms (36.2 to 44.0) |
| `close_tab` | 24.3 ms (22.8 to 26.9) | 26.8 ms (24.0 to 27.8) |
| `split_toggle` | 15.5 ms (14.0 to 15.7) | 19.8 ms (19.5 to 21.6) |
| `sidebar_toggle` | 12.4 ms (9.6 to 13.7) | 20.0 ms (19.8 to 21.1) |

- 99.1% of interactions finished under 50 ms (99.1 to 100).
- No main thread hang over 100 ms in any run.
- Page INP, per site, was 16 to 24 ms on most pages. The fixture app page was 40 ms (32 to 96), and github.com 24 ms (24 to 144). Across sites, the 75th percentile was 24 ms in every run.
- A tab switch is one or two frames at 120 Hz. Every action fits the 50 ms target. The command bar's p95 is the nearest to it, so watch it first.
- reddit.com and stackoverflow.com show a check page to a browser driven over DevTools and take no input, so they report no interactions. google.com/maps lands on Google's consent page, which shows as `consent.google.com`.
- With the debug model numbers below, the model work in each action is under 1.3 ms. Almost all of an action's time is AppKit, Core Animation and the frame.


### Scrolling smoothness

`just scroll-bench` measures how smoothly tandem scrolls next to other browsers, on a 120 Hz ProMotion display or any other. Chromium, Firefox and Zen are all supported. Safari, Orion and Arc are not, for the reasons in [comparing browsers](#comparing-browsers).

```sh
just bundle-shell --release
just scroll-bench                                                  # tandem alone, 3 runs
just scroll-bench --browser tandem --browser chrome --browser zen  # the human runs this
just scroll-bench --browser tandem --browser chrome --browser zen --front
```

Each run starts one browser on a fresh profile, as the memory benchmark does, with its window on screen in the background. It opens the four pages of `apps/tandem-memstat/bench/fixtures/scroll.txt` one by one, each in front for 14 s: an article, a feed with ads in cross-site frames, a photo grid and a discussion. Each page loads `scrollprobe.js` with `?probe=scroll`. Once the page is visible and has settled for 2 s, the probe times every `requestAnimationFrame` three ways:

1. Idle, 1 s with nothing moving. This gives the rate the browser draws at.
2. Script, 3 s of the page scrolling itself by time, 1200 px a second, one step a frame. A frame the main thread misses is a frame the page stands still.
3. Smooth, the browser's own smooth scroll, down 3000 px and back up, as `scrollTo` with `behavior: 'smooth'`. Chromium and Firefox both run it off the main thread, the way they run a trackpad scroll.

The probe sends each frame to the fixture server at `/__scroll`. No browser is driven over DevTools or WebDriver while it measures. Its only remote control opens the next tab.

What the eye sees is the gap from one new scroll position to the next. Each measure comes from those gaps:

| Measure | Meaning |
| --- | --- |
| Draws at | The browser's own rate when idle, from the median frame |
| New frames/s | New positions shown a second |
| Missed | The display's refreshes that showed no new position. A browser drawing at 60 Hz on a 120 Hz display misses half |
| Hitches/s | Gaps longer than 1.5 of the browser's own frames, a second: stutter beyond its own rate |
| p99 gap, worst gap | The slowest gaps, in ms |

The display's rate is the fastest rate any browser drew at, or `--display-hz`. The summary prints the median and range over runs, then each page's missed refreshes. Every frame goes to `target/scrollbench/<time>.json`.

Keep in mind:

- Low Power Mode holds a ProMotion display at 60 Hz. The benchmark warns when it is on.
- The probe sees the frames the page's main thread sees. It cannot see frames the window server drops after the browser, such as the rounded corner mask in [scrolling](#scrolling). Check that with Quartz Debug's frame meter or a 240 fps camera.
- A real trackpad scroll comes as input, not as a `scrollTo`. The smooth phase uses each browser's own scrolling code off the main thread. It does not use each browser's input path.
- A window covered by another app's window may draw less often in some browsers. Run on a quiet screen, or pass `--front`, which takes the screen.
- Firefox and Zen round timestamps to 1 ms by default. A gap counts as a miss only past 1.5 frames, so the rounding does not count as a miss.

#### Blank tiles

A fast scroll can outrun raster. Then part of a frame shows no page, only the background, until its tiles are drawn. Chromium calls this checkerboarding. Memory savings make it more likely: fewer tiles kept ahead of the scroll, decoded images thrown away, a smaller GPU budget. `--blank-tiles` counts it, so a memory change can show it costs no feel.

```sh
just scroll-bench --blank-tiles --pages apps/tandem-memstat/bench/fixtures/tiles.txt  # the guard, about 2 min a run
just scroll-bench --blank-tiles                                                       # the four probe pages too
```

After each page's probe finishes, or 8 s after a page without the probe opens, the benchmark attaches over DevTools. It waits for the page to load and scrolls it to the top. Then it sends wheel gestures with `Input.synthesizeScrollGesture`: two at 3000 px a second and two at 8000, each down 15000 px or to the end of the page. Each gesture runs inside its own trace of the `benchmark` category. Chromium's compositor reports every run of wheel scroll frames as a `FrameSequenceTrackerV3` event, with the frames the display expected and how many were checkerboarded. The benchmark adds up the `WheelScroll` reports. Each page stays in front 35 s longer to make room. The probe never runs with DevTools attached, so its numbers are the same as without the flag.

The summary prints checkerboarded over expected frames for each page and run, and the median share. The JSON also keeps, for each page, frames that waited on raster (`need_raster`, such as an image still decoding), frames that waited on the main thread to record (`need_record`) and dropped frames.

`tiles.txt` holds two pages without the probe:

- `gallery.html`, 120 different 1000 by 666 pictures down about 25000 px. It sets `window.building` until every picture has loaded, and the benchmark waits for that.
- The live English Wikipedia article on the United States, long and full of images. It changes over time, so compare its counts within one night only.

Keep in mind:

- tandem gets a `--remote-debugging-port` only with the flag. Chrome and other Chromium browsers work the same way. Firefox and Zen get no count.
- Chromium reports a sequence only once it has 100 expected frames, and holds a shorter one to merge into the next. The four fixture pages are short, so their 8000 px a second gestures are often held and their counts are low. Use `tiles.txt` as the guard.
- Tracing costs some frames of its own, the same in every run. Compare counts with the flag on both sides, never with a trace taken some other way.
- It works with the window behind the human's, as the rest of the benchmark does.

Baseline, December 14 2026, `tiles.txt`, 3 runs of tandem alone, release bundle of `main`, M4 Pro MacBook Pro at 120 Hz, window in the background. Each page had about 1650 expected frames a run, from 4 reports. Every blank frame waited on raster, none on the main thread.

| Page | Checkerboarded frames per run | Median |
| --- | --- | --- |
| gallery | 1, 3, 0 | 0.06% |
| Wikipedia | 5, 4, 4 | 0.24% |

So 0 to 5 blank frames in about 1650 is noise. A change that brings a page past about 10 is worth a second look. The four probe pages showed 0 in one run.

### Pages from the command bar

Every page Return opens from the command bar logs one `what=command open` line at debug, under `tandem::perf`:

- `commit_us`: from Return to the page committing. 0 when a page loaded ahead had committed already.
- `loaded_us`: from Return to the page loading.
- `ahead`: the page was loaded ahead.

`scripts/dev/ahead-test.sh` times these on live sites with each `TANDEM_LOAD_AHEAD` mode, in background runs, with nobody at the Mac. It types into the bar through the typing probe, `TANDEM_TYPE_SCRIPT`, which drives the bar's model and simulates no key. Build first with `just bundle-shell --release`. Each run shows its window in front, without focus, for about a minute.

```sh
scripts/dev/ahead-test.sh                                            # 8 sites, 2 rounds, every mode
scripts/dev/ahead-test.sh --script scripts/dev/ahead-session.txt --modes "off on"   # wasted loads
```

#### Predicting what to load ahead

`tandem_ui_mac::model::predict` decides which pages are worth loading ahead, from history alone. `just predict-replay <history.sqlite>` replays a history file through its predictors in seconds, with no browser, and prints hit rate, wasted loads and memory for each. It opens the file read-only and prints only counts and rates, never a URL. `--from 0.75 --to 0.875` counts only that part of the visits, to tune on one part and check on a later part. The findings are in [the instant experiments](research/instant-experiments.md). It also prints the model's heap for that history, counted by an allocator.

`just instant-bench --seed-history <history.sqlite>` starts each tandem run's fresh profile with a copy of that history, so the predictor and the command bar's rule have something to go on. The copy stays in the run's temp profile, and only its visit count is logged.

### Instant navigations

`just instant-bench` measures how instant navigations feel, in tandem and Chrome, in about 15 seconds a run on the default six sites, 25 on all twelve. The bar is a page on screen within 50 ms of the human's intent. Build first with `just bundle-shell --release`. Agents may run it: windows show for the run but never take focus. The code is `apps/tandem-memstat/src/bin/instantbench`.

Each run launches the browser in the background on a fresh profile, as `just responsiveness-bench` does, with DevTools on a free port, and visits the sites of `apps/tandem-memstat/bench/instant-sites.txt` in one tab. On each it:

1. Opens the start page and waits for it to load. This is not timed.
2. Clicks a link as a person does: the pointer moves to it in six steps 16 ms apart, hovers 120 ms, presses, and lets go 100 ms later. The time counts from the button going up. Hover and press based loading ahead get a fair chance in every browser. With `--pointer human` the pointer takes a person's way instead, below.
3. Goes back, then forward, as the buttons do, through the tab's history.

A probe in every document, `probe.js`, notes the new document's first contentful paint, or for a page restored from the back/forward cache the first animation frame callback after `pageshow`, stamped when it runs. A page loaded ahead counts from its activation. The probe reads the page's clock, and the benchmark converts it to its own from a reading taken with each result. Each navigation is a typed record: its source (`link`, `back`, `forward`), the time, and how it was served (`ahead`, `bfcache`, `prefetch` for a document fetched ahead, `cache`, `warm` for a reused or preopened connection, `cold`). The whole process tree's memory is sampled every 250 ms for the peak and read once at the end, through `tandem-memory`, the same way for both browsers.

Sites are replayed by default, so runs repeat and need no network. `--record` visits the live sites once in Chrome and keeps every response in `~/Library/Caches/tandem-instant-bench/archive`, shared by every checkout. The replay is each browser's HTTP proxy. It answers TLS itself with a key both browsers trust by its hash, as Chromium's Web Page Replay does. Each request waits a fixed round trip, 50 ms by default (`--rtt-ms`), and each new connection two more for the handshakes. `--live` loads the live sites instead, for checking now and then.

```sh
just instant-bench                                   # tandem, 6 sites, one run
just instant-bench --browser tandem --browser chrome --rounds 3 --sites 12
just instant-bench --ab "FLAG=0" "FLAG=1" --rounds 3   # B minus A per round
just instant-bench --site mozilla --site go.dev      # only these sites
just instant-bench --record                          # record the sites again
just instant-bench --pointer human --ab "" "FLAG=1" "FLAG=2"  # B and C minus A
```

`--pointer human` is for loading ahead on hover. The straight pointer goes right to the link, so it never hovers another one, and nothing is wasted. A person's pointer sweeps across links on its way. The human pointer, in `pointer.rs`, starts where it was left. Sometimes it scrolls first with the wheel, if the link is out of view, and three times in ten when it is in view. It moves along a gentle curve, slow, fast, then slow, in the time Fitts's law gives a link that size, about 0.5 to 1 s. Four clicks in ten stop on another link on the way, for 150 ms to 1 s. Three in ten overshoot and come back. It rests 50 to 250 ms on the link, then holds the button 70 to 140 ms. The path is seeded (`--seed`, plus one each round), so every browser in a round gets the same one.

The benchmark follows the tab's pages through its tab target, as Puppeteer does, since Chromium refuses to prerender in a page with its own DevTools session. When the page it follows detaches before a prerendered page takes its place, it attaches the tab again and follows the shown page. Before, it lost the page, and the click counted as missed though the tab showed it. The replay counts what each click costs the site: every request from the start of the pointer's way to the end of back and forward, and of those the prefetches, by their `Sec-Purpose: prefetch` header. A prerendered page's own subresources say `prefetch;prerender` too, and only its document counts. A prefetch of anything but the clicked link, or a second one of it, is wasted. It prints these per click. A prefetch that Chromium cancels before it is sent costs the site nothing and is not counted.

`--phases tabs,links` picks the phases, both by default. The tab phase runs first, on the sites after the first, `--tab-sites 4` at most. Each opens in a new tab, typed (`typed`). Each tab then comes to the front again (`tab return`). Each is unloaded and returned to (`unloaded return`). Before that press the pointer rests on the row for 216 ms, the way and rest a link click gets. Both browsers wait it, and tandem hears the hover, so it loads the tab ahead. A tab that loaded again under the resting pointer counts from its live page, served `ahead`. `--no-row-hover` presses the row cold, as a keyboard switch comes: nothing loads ahead, and a return covered with its last frame counts from that frame, served `frame`, with the live page's time kept beside it. The log line `unloaded return phases` gives each reload's start, request, first byte and first paint, from the press. The tabs close, and each address is typed twice more, the third time as `typed again`, once tandem's command bar may load it ahead. tandem is worked through its instant driver, `TANDEM_INSTANT_DRIVER`, a socket into its chrome, since DevTools cannot reach it. Chrome is driven over DevTools, the closest it allows. [The baseline](research/instant-baseline.md#where-tandem-and-chrome-take-different-paths) says where the two paths differ.

`--phases walk` runs the history walk, which the default phases leave out. In one tab it opens each site's start page and clicks its link, without timing them, then goes back one step at a time to the first page (`walk back`) and forward again to the last (`walk forward`). Each step is timed as back and forward are. One step, as the link phase takes, rarely misses the back/forward cache. Deeper steps show where a small cache runs out. A step the cache did not serve keeps Chromium's reasons, from the DevTools event `Page.backForwardCacheNotUsed`, which every Chromium browser sends. The summary gives each browser's hit rate, back steps by depth, and the reasons counted. Six sites make 22 steps, about 20 s a run. A step tandem covers with the entry's picture (`TANDEM_GHOST_HISTORY`) counts from the chrome's frame that showed it, keeps the live page's paint as `live_ms`, and is counted under `ghosts`. `--ab` takes `TANDEM_CHROMIUM_SWITCHES=...` too, added to the switches each run sets, such as `--enable-features=BackForwardCacheSize:cache_size/4`.

`--phases app --live` times clicks that stay in their document, as on YouTube and GitHub, which the other phases leave out since no new document paints. The sites and the links clicked in turn are in `apps/tandem-memstat/bench/instant-app-sites.txt`. Each site opens untimed and gets 2.5 s to boot. Then each link is clicked as the link phase clicks. The probe notes, from the button going up: `address`, when the page pushed its new address; `first change`, the first frame that added or removed nodes; `settled`, the last such frame before 600 ms with none, the headline number; the click's own Event Timing duration, which Chromium reports only from 16 ms; and the blocking time of long animation frames until settled. Pages loaded ahead are counted per click. It needs `--live`, since a recording cannot answer an app's API calls, so compare browsers in one session with several rounds. Both browsers get the same consent cookie for YouTube. The code is `app.rs`.

```sh
just instant-bench --phases app --live --browser tandem --browser chrome --rounds 3
```

A tab covered with its last frame counts from the chrome's frame that showed it, served `frame`, and keeps the live page's first paint as `live_ms`.

It prints, per browser and source, the share under 50 ms and 100 ms, the median, the 95th percentile and how pages were served, then memory at the end and at peak and the CPU time of the whole process tree, then the pages each browser loaded ahead and how many were not opened, from Chromium's own `Preload` reports. Prerenders are counted apart: started, from those reports, and shown, from the link clicks served `ahead`. The rest were wasted. The CPU time leaves out processes that exited before the end, such as a cancelled prerender's renderer. It writes every run to `target/instantbench/<time>.json`. `--ab` runs tandem with each set of variables in turn, in a rotating order each round, and prints B minus A per round: median, mean and share under 50 ms, with the range over rounds. Give it up to eight sets, labelled A to H, and each is compared with A. Compare variants this way, in one session, never against a number from earlier.

The recipe holds `~/Library/Caches/tandem-instant-bench.lock` while it measures, so only one browser measurement runs on the Mac at a time.

Fairness: same sites, same order, same pace, same DevTools input and the same probe in both browsers. Both get `--disable-renderer-backgrounding` and `--disable-background-timer-throttling`, and the occluded window switch the other benchmarks give. Chrome's window shows on screen like tandem's, since an off screen window may draw differently. tandem keeps its ad blocking on, as it ships. Each record says whether the page was `visible` when read. Sites with bot checks or consent overlays over their links, and sites whose links change pages without a new document, are left out, since no first paint follows.

#### Opening web apps

`just instant-bench --open` measures how long web apps take to open, and where that wait goes. It is the yardstick for keeping frequent apps resident or frozen, and for a bigger back/forward cache. It takes the instant benchmark's background launch, measurement lock, `--browser`, `--rounds`, `--ab`, `--live` and `--site`. A run of the 20 pages takes about 3.5 minutes, hidden, so agents may run it. The code is `open/` in `apps/tandem-memstat/src/bin/instantbench`.

The pages are in `apps/tandem-memstat/bench/open-sites.txt`: public pages of apps people open every day, heavy and light, opened signed out. Each gets three visits in one tab, from a blank page:

- `cold`: the first visit, with nothing of the site in the profile.
- `back`: back to it in its live tab. The back/forward cache serves it when it can. This is the baseline for keeping apps resident.
- `return`: the address opened again, in a fresh renderer with only the disk caches warm. A typed navigation never comes from the back/forward cache.

Each visit is timed from the input to the largest contentful paint, the headline, and to settled: the load ending or the last long task, whichever came last, once the page has had 2 seconds with no long task. A restore from the back/forward cache counts to its first frame. A redirect in the page, such as airbnb.com to airbnb.co.uk, follows to the final document but counts from the first navigation. The probe is `open/probe.js`. A back visit the cache missed keeps Chromium's reasons.

```sh
just instant-bench --open                                        # tandem, 20 pages
just instant-bench --open --browser tandem --browser chrome --rounds 3 --trace
just instant-bench --open --ab "" "FLAG=1" --rounds 3            # B minus A per round
just instant-bench --open --record                               # record the pages again
```

##### The replay keeps the server's time

Most of an app's return wait is servers, so a replay that waits a fixed round trip for every request would erase it. `--open --record` visits each page twice in Chrome, its HTTP cache off, and keeps every response a page, frame or worker fetched, service workers too. For each it keeps the time to first byte, the round trip and the server's time together, the pieces a streamed body arrived in and when, and each host's handshake. A document's body is read as it streams in, since Chromium keeps none for a document a script navigated away from, as YouTube's does when it reloads itself. A response whose body is gone, such as a speculative prefetch's, is not kept, so it never replaces the page's own. POST bodies are keyed by a hash, so different GraphQL queries to one address get their own answers. The recording lives in `~/Library/Caches/tandem-instant-bench/open-archive`, apart from the link phase's.

The replay then answers each request after its recorded time to first byte, and sends its body in the recorded pieces at the recorded times. It speaks HTTP/2, as the live sites do, so requests are not queued six to a host. It answers CORS preflights itself, after one round trip, allowing what was asked. Before each site's cold visit it closes every connection, so that visit opens its own. The back and return visits keep them, as they do on the live sites. Requests count as misses only when a page sent them, by their `Sec-Fetch-Mode` header, since the browser's own services, such as Chrome's update checks, go through the replay too.

How closely the replay matches the live sites, checked on December 13 2026 with Chrome, 2 rounds of each, on the 18 pages that loaded in both. The median page's largest paint, replayed over live:

| Visit | Live, median page | Replay, median page | Per page ratio, median | Within 25% of live |
| --- | --- | --- | --- | --- |
| cold | 1,715 ms | 1,453 ms | 0.92 | 9 of 18 |
| back | 43 ms | 10 ms | 0.92 | 12 of 18 |
| return | 658 ms | 460 ms | 0.99 | 10 of 18 |

Live is noisy: its own two rounds put only 8 of 18 cold visits within 25% of each other, and 14 of 18 returns. The replay agrees with live about as well as live agrees with itself, and with itself far better: 17 of 18 cold and return visits within 25% round to round, the median page moving 1%. Pages that still differ most: Amazon cold (0.18x), YouTube and Stack Overflow cold (about 0.5x), and the back visits of Stack Overflow, Twitch and Excalidraw, which the live back/forward cache missed and the replayed one kept. About 7% of page requests are not in the recording, mostly analytics and tokens made fresh each load.

Two timings are kept per request, since the recording visits each page twice. A cold visit gets the first visit's, as a new visitor with no cookies is answered, often far slower: GitHub's document took 873 ms to its first byte live on a first visit and 18 ms on a return. Back and return visits get the second visit's.

##### Where the wait went

`--trace` adds a traced pass after the rounds, one run per browser labelled `traced`. Each cold and return visit is traced, and its wait from the first navigation to the largest paint is split so that every millisecond lands in one part:

- The main thread's busy time, by its innermost known event: `boot JS` running, `compile` (parsing, compiling and reading the code cache, from `disabled-by-default-v8.compile`), `style`, `layout and paint`, `GC`, and the `rest`.
- Its idle time, by what the page was waiting for. Until the document's last byte that is the document, in four phases from Navigation Timing, since its request starts in the browser process before the renderer exists: `redirect` (with the browser's own start), `connect`, `server` and `body`. After it, a `data call` (fetch or XHR) in flight, then a `script`, then `other network`, and with nothing in flight, the `rest`.

Requests come from the trace's own resource events, since Resource Timing stops at 250 entries. Tracing inflates the CPU parts, so traced runs are not headline numbers. The trace pass also checks that each return visit loaded in a fresh renderer. The results file holds the parts as data, and the output prints only hosts, never an address.

##### Fairness

The same pages, order, pace and probe in both browsers, with the switches the instant benchmark gives, including the occluded window one, without which a hidden window gets no paint timing. Both get the same consent cookies for YouTube and Google. tandem keeps its ad blocking on, as it ships, so news sites full of ads are left out of the list, and no page was chosen because tandem was tuned on it. The pages are signed out, so this undercounts the server wait of a real app, whose signed-in pages run more data calls before they show anything. A recording also cannot answer a request it never saw, such as one with a fresh token in its path, and the output says how many requests missed.

##### First baseline

[`bench/baselines/instant/20261213-open-baseline.json`](../bench/baselines/instant/20261213-open-baseline.json), December 13 2026: tandem from main as a release bundle and Chrome 158, 3 rounds each in rotating order, then one traced run each, replayed, on an M4 Pro with 24 GB. A run of the 20 pages took about 200 s. Every visit painted. The largest paint, in ms from the input, median over the 60 visits of each kind:

| Visit | tandem p50 | Chrome p50 | tandem p95 | Chrome p95 | Settled, tandem | Settled, Chrome |
| --- | --- | --- | --- | --- | --- | --- |
| cold | 1,066 | 1,050 | 3,388 | 3,909 | 1,244 | 1,634 |
| back | 16 | 11 | 951 | 2,181 | 17 | 11 |
| return | 441 | 465 | 2,685 | 2,418 | 397 | 384 |

The two browsers open apps alike, within a few percent at the median: both fetch the same bytes and run the same JS. The back visit is the gap that matters. When the back/forward cache keeps the page, it is on screen in 10 to 20 ms, against about 450 ms on a return. tandem's cache served 42 of 60 back visits and Chrome's 39. The rest missed in both browsers on the same pages: both YouTube pages, Airbnb, Discord, Figma and WhatsApp, and in Chrome Amazon too. Chromium's reasons are mostly `Cache-Control: no-store` documents and cookies changed under them, then a back step kept in one browsing instance. Those back visits load again and cost about what a return does, which is why their back column is far above 20 ms. tandem's own back visits, with the cache hit, take a few ms more than Chrome's.

Where the wait went, from the traced runs. Share of all 20 visits' time to the largest paint:

| Part | Cold, tandem | Cold, Chrome | Return, tandem | Return, Chrome |
| --- | --- | --- | --- | --- |
| document: redirect, connect | 10% | 9% | 3% | 3% |
| document: server | 21% | 20% | 24% | 24% |
| document: body | 12% | 12% | 17% | 18% |
| data calls | 13% | 18% | 21% | 22% |
| scripts | 21% | 20% | 3% | 2% |
| boot JS | 8% | 7% | 13% | 11% |
| compile | 6% | 6% | 5% | 5% |
| style, layout and paint, GC | 4% | 4% | 7% | 7% |
| rest | 4% | 4% | 7% | 7% |

On a return, scripts come from the disk cache and the wait is servers: the document's server time, the document arriving in pieces as the server renders it, and the data calls after it, about 60% together. The main thread is about 25%, and boot JS is most of it. This agrees with the exploration of the same week. Booting the app again is the part that keeping it resident removes, and the servers are the part only a live page avoids, so the back visit is the yardstick. 19 of 20 traced return visits loaded in a fresh renderer in each browser. Figma's reused its cold visit's renderer in both, so its return is slightly flattered.

Per page, the median largest paint in ms:

| Page | Cold, tandem | Cold, Chrome | Back, tandem | Back, Chrome | Return, tandem | Return, Chrome |
| --- | --- | --- | --- | --- | --- | --- |
| youtube.com (home and a video) | 1,916 | 1,700 | 1,699 | 1,496 | 1,743 | 1,528 |
| github.com (repository and issues) | 917 | 936 | 15 | 9 | 164 | 145 |
| reddit.com | 1,830 | 1,820 | 12 | 6 | 97 | 94 |
| open.spotify.com | 1,366 | 1,356 | 17 | 13 | 2,393 | 2,418 |
| figma.com | 1,072 | 1,246 | 890 | 826 | 762 | 814 |
| notion.com | 986 | 1,038 | 14 | 10 | 205 | 192 |
| linear.app | 2,509 | 2,492 | 10 | 9 | 2,244 | 2,219 |
| google.com (Maps) | 397 | 377 | 13 | 10 | 323 | 314 |
| airbnb.com | 3,930 | 3,898 | 800 | 772 | 1,256 | 1,222 |
| amazon.com | 307 | 284 | 12 | 74 | 433 | 420 |
| stackoverflow.com | 1,753 | 1,832 | 13 | 11 | 452 | 564 |
| discord.com | 1,617 | 1,581 | 945 | 936 | 808 | 783 |
| app.slack.com | 820 | 803 | 13 | 8 | 507 | 511 |
| web.whatsapp.com | 619 | 621 | 297 | 296 | 280 | 282 |
| bsky.app | 3,380 | 4,950 | 20 | 13 | 3,089 | 3,087 |
| en.wikipedia.org | 261 | 258 | 16 | 6 | 125 | 109 |
| twitch.tv | 1,966 | 1,947 | 13 | 10 | 337 | 314 |
| excalidraw.com | 391 | 390 | 15 | 8 | 293 | 268 |

Two pages share a host in the summary, so YouTube and GitHub rows are medians over both pages. About 7% of page requests were not in the recording.

### Agent calls

Each DevTools call an agent's page makes logs `devtools call answered` at debug under `tandem_engine_cef::embed::devtools`, with `method` and `elapsed_us` from sending the call to its reply. To see where an agent's time goes:

```sh
RUST_LOG="info,tandem_engine_cef::embed::devtools=debug,tandem::perf=debug" \
  scripts/check/agent-check.py --keep 'js:...'
```

Replies are parsed on a thread of their own, `tandem-devtools`, in the order they came, never on the UI thread. A reply over 1 MB logs `what=devtools parse` under `tandem::perf` with `bytes` and `elapsed_us`.

### Budgets

Timings in logs only show a slowdown to someone reading them. The perf tests in `crates/tandem-ui-mac/tests/perf/` fail `cargo test` when work the human waits on gets slower than its budget. They cover pure model code, so they need no window, network or CEF:

- History reads for the command bar over 100,000 seeded pages: frecency candidates and the history view search.
- Typing into the command bar and history rows arriving, over 200 open tabs and that history.
- The fuzzy matcher on more rows than the bar ever matches at once.
- Sidebar layout, the row diff and hit testing, with 200 tabs in 5 spaces.
- Session capture and compare after a render, and restore at launch, with 200 tabs.
- Fitting a site icon to its Essentials tile.
- The model work in each chrome action the responsiveness benchmark times. See [responsiveness](#responsiveness).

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
| Action, 20 tab switches over 200 tabs | 0.07 ms | 5 ms |
| Action, command bar open over 200 tabs | 0.85 to 1.3 ms | 8 ms |
| Action, new tab then close it | 0.02 ms | 5 ms |
| Action, split on and off | 0.01 to 0.03 ms | 5 ms |
| Action, sidebar off and on with layout | under 0.01 ms | 2 ms |
| Load-ahead prediction, typed, 40,000 visits | 0.24 ms | 1 ms |
| Load-ahead prediction, typed, three times the matches | 0.80 ms | 3 ms |
| Load-ahead prediction, on a page | under 0.01 ms | 1 ms |

A release build is many times faster. The budgets are for the debug build `just ci` runs.

The model tests stop where AppKit starts. `just launch-test` checks the rest on a release bundle. Medians of 5 warm runs, November 2026, with other builds loading the Mac:

| Session | `window` | `first page` | `restore` |
| --- | --- | --- | --- |
| 30 tabs | 310 ms | 343 ms | 90 ms |
| 200 tabs | 434 ms | 518 ms | 177 ms |

Both are under the 1 s window budget. Restoring the 200 tab model takes under 1 ms in the perf test, so almost all of `restore` is building the window and its sidebar rows. Look there first if restores get slow.

#### Slow quits on a busy disk

A quit can spend seconds in `CefShutdown`, after `cef message loop ended`, when tandem quits a few seconds after it launched and the disk is busy. The launch test does exactly that. Measured on November 28 2026, with a release bundle on CEF 156.0.31:

| Conditions | Launches | `CefShutdown` |
| --- | --- | --- |
| Other builds, load average 20 to 40 | 15 | 41 to 99 ms |
| Two cold `cargo build`s, quit about 3 s after launch | 48 | 0.04 to 9.8 s, and the watchdog ended 7 |
| Two cold `cargo build`s, quit 30 s after launch | 5 | 0.5 to 1.5 s |

Why it happens:

- Chromium runs `BEST_EFFORT` tasks on `ThreadPoolBackgroundWorker` threads at background QoS. macOS throttles their disk I/O behind everyone else's.
- Each launch opens about 18 SQLite databases in the CEF profile, such as the heavy ad opt-outs, DIPS, the network action predictor, top sites and the segmentation platform. Several run on those threads. On macOS each journal open also reads the database's Time Machine exclusion (`sql/vfs_wrapper.cc`, through `CSBackupIsItemExcluded`, which calls `getxattr`).
- `CefShutdown` waits for every task already running and for every `BLOCK_SHUTDOWN` task. Chromium raises a background worker to normal priority at shutdown only between tasks, or when a task starts a new blocking call. A task already in a system call stays throttled.
- `sample` during slow shutdowns shows the main thread waiting on the thread pool, and one `ThreadPoolBackgroundWorker` in `getxattr`, `fsync`, `fcntl`, `unlinkat` or `fstatat` for seconds. Every helper process had already exited, and tandem's own threads were idle. So nothing tandem holds is the wait.
- A probe that writes 4 KiB and syncs it shows the throttle. Under the same builds, `fsync` and `F_FULLFSYNC` took at most 13 ms at normal priority, but up to 547 ms at background priority (`taskpolicy -b`), and the loop ran a third as often.
- 30 s after launch that startup work is done, so a quit under the same load stays near 1 s. A human quitting a session they used is unlikely to see this. A quit right after a launch on a busy Mac sees it, and so does the launch test.

Where `Teardown watchdog expired; recording dump and terminating.` comes from:

- Chromium's `chrome/browser/shutdown_watchdog_mac.cc`, at 156.0.8078.100. `BrowserProcessImpl::StartTearDown` starts it when `CefShutdown` begins, and `~ChromeBrowserMainParts` stops it.
- In a release build it waits 10 s, or 60 s in debug and sanitizer builds. Then it calls `DumpWithoutCrashing` and `_exit(RESULT_CODE_HUNG)`. It stays off with `--test-type` or a debugger attached.
- Chromium's SIGTERM watchdog never runs in tandem, because tandem takes SIGTERM back from Chromium.
- Chromium's main branch has since raised the teardown limit to 30 s and dropped the dump, because slow teardowns sent false crash reports.
- When it fires, tandem loses nothing. The quit hooks write the session and history, and `runtime::before_shutdown` hooks run the final session flush and `telemetry::shutdown` after the message loop ends and before `CefShutdown`. Before that change, those two ran after `CefShutdown`, so a watchdog exit skipped them and `app_quit` was never recorded.

What tandem logs: `final session flush done` and `telemetry sent for quit` before `CefShutdown`, then `cef still shutting down` at warn 2, 5 and 8 s into it, with `shutdown_ms` and `elapsed_ms`. `cef shut down` carries `shutdown_ms`. The launch test says when the watchdog ended a run.

Still unknown:

- Which databases hold shutdown the longest. The CEF framework ships without symbols, its symbol archive is 2.1 GB, and `fs_usage` needs root. Turning off two of them side by side under the same load, `PersistentHistograms` and the heavy ad opt-out store, made no measurable difference. So no one feature causes it.
- In the first failing launch test, run 1 never logged `cef message loop ended` within 15 s of `every browser closed`, and its 1 s quit deadline never logged either. Its UI thread did not run for at least 14 s. That did not happen again in about 70 launches under load.

There is no small fix inside tandem for the wait itself, because it is Chromium's own work. To look again, run `sample <pid> 5` on the browser process while it is still shutting down.

The sidebar row diff test runs `layout_space` for every space and the same keyed diff the AppKit layer runs on its row views. The views themselves are not created, so the real `sidebar sync` also pays for AppKit. Its log line still covers that.

### Hung pages

A visible page whose renderer does not answer a ping within 8 seconds logs at warn as `what=hang` with `waited_ms`, and the tab offers to reload it. When it answers again, one `what=hang` line logs at info. Lines from Chromium's own hang monitor carry `source=chromium`. See [architecture](architecture/pages.md#request-flow).

### Chromium switches

`TANDEM_CHROMIUM_SWITCHES` adds switches to the browser process without a rebuild. Helpers inherit them. Nothing sets it by default. tandem itself always turns off `MacAppCodeSignClone` (see [launch findings](#launch-findings)) and the in-page permission elements, which crash CEF's prompts (see `crates/tandem-engine-cef/src/switches.rs`), and turns on `BackForwardCacheSize:cache_size/2` (see [the back/forward cache](#the-backforward-cache)). A `--disable-features` or `--enable-features` given here is added to tandem's list, not put in its place. A feature of the same name replaces tandem's, so `--enable-features=BackForwardCacheSize:cache_size/6` restores Chromium's default, and a feature turned off is no longer turned on.

```sh
TANDEM_CHROMIUM_SWITCHES="--show-fps-counter" \
  RUST_LOG=info,tandem::perf=debug \
  target/bundle/tandem-shell.app/Contents/MacOS/tandem-shell
```

`--show-fps-counter` draws Chromium's frame rate meter over the page, which shows the refresh rate and dropped frames while you scroll.

To run a test build next to the human's tandem, give it its own `TANDEM_PROFILE`, `TANDEM_SOCKET` and `TANDEM_CEF_CACHE`. Without its own CEF cache, Chromium hands the launch to the running tandem and exits.

`--remote-debugging-port=<port> --remote-allow-origins=* --enable-gpu-benchmarking` lets a script scroll a page with `chrome.gpuBenchmarking.smoothScrollBy` over DevTools and time its frames, with no simulated input. It needs the window on an awake display: with the display asleep the page is hidden and gets no frames.

### Memory

tandem is a tree of processes: the browser process, which holds the chrome and the broker, and Chromium's helpers below it. `tandem-memory` reads each one's physical footprint, the number Activity Monitor shows as Memory, and groups them by role. A megabyte is 1024 * 1024 bytes, as in Activity Monitor.

| Role | What it is |
| --- | --- |
| `browser` | The `tandem-shell` process. |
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

The shell also samples itself once a minute. Each sample logs at debug as `what=memory` with `total_mb`, `browser_mb`, `renderer_mb`, `renderers`, `gpu_mb`, `utility_mb` and `other_mb`. Each time the total first passes another 256 MB, the line logs at info, so growth shows without the debug filter.

### Memory history

Each minute's sample is also kept, so memory can be read through days of real use, not only during a benchmark. The shell appends one line of JSON per sample to a file per UTC day in the profile's `memory` folder, `~/.local/share/tandem/memory/` for the everyday app. Files older than 30 days are deleted. A line is about 1.5 KB, so a day of use is about 2 MB. A sample holds the total, each role's footprint and process count, the open and loaded tab counts, and the twelve largest processes with their peaks. A renderer among them also holds its sites: the registrable domain of each tab page it runs, such as `github.com`, and of sites it runs only in frames inside other sites' pages, such as an ad. Never a URL, path or title. Pages off the web show as their kind: `file`, `extension` or `chrome`.

Chromium's renderer command line names no site, and neither CEF nor DevTools maps a renderer's process ID to its pages. So when a frame finishes loading, the browser sends it a `tandem.pid?` process message, and the renderer answers from its own process with its process ID (`renderer_pid`, `embed::process_sites`). `tandem_engine_cef::renderer_sites` keeps the answers by browser and frame, and forgets a browser's frames when its main frame starts a new document, its renderer ends or it closes. The sampler reads them from its own thread.

```sh
just mem-history                 # the last 24 hours
just mem-history --since 168     # the last week
just mem-history --dir "$TANDEM_DEV_DIR/profile/memory"   # a dev build's history
just mem-history --json          # the samples themselves
```

The summary shows, for each app:

- Median, 95th percentile and maximum of the total and each role, with the median process count.
- Open and loaded tabs, and renderer memory per loaded tab.
- Each role against the [memory floor](research/memory-floor.md), over minutes with one page loaded under normal pressure: the floor, the quiet lowest tenth, the typical median and the gap.
- Medians over time, in up to 24 rows.
- Each session, by root process: when it started, how long it ran, its first, last and highest total, and its growth in MB per hour. Steady growth over hours with steady tabs points to a leak.
- The largest processes seen, by peak, with the sites each last hosted. A process that once grew large often keeps that memory, so a high peak next to a lower now is worth a look.
- The largest renderers by site: the median and highest footprint of each site's renderer over the samples where it was among the largest. A renderer that hosts two sites counts under both together. `frames youtube.com` is a renderer that runs only frames.

`just mem -p` also names the sites of the processes in the newest sample from the last 150 s of the same tandem, so it works for a tandem that keeps history in the folder it reads. Pass `--dir` for a dev build's. `just mem-quick` and `just mem-bench` set `TANDEM_MEMORY_SAMPLE_SECS` to their sample interval, read back tandem's last sample before the profile is deleted, and print each run's largest renderers with their sites. They go to the results JSON as `sites`.

To keep the same history for another browser, or for a tandem build from before history, record while watching:

```sh
just mem --watch 60 --app "Google Chrome" --with-tandem --record /tmp/mem
just mem-history --dir /tmp/mem
```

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

### What savings cost

People do not feel megabytes. They feel a tab loading again when they come back to it, a wait after going back, and the Mac slowing down. tandem counts all three, so memory and responsiveness can be weighed with numbers. `tandem_memory::feel` holds the logic, with tests.

- A return is the human selecting a tab that unloaded. `feel::Returns` follows the tab from leaving the screen, through its unload, to the new page committing and finishing its load. Each logs at debug as `what=tab return` with `reason` (`idle`, `pressure` or `away`), `away_s`, the time off screen, `unloaded_s`, `commit_ms` and `done_ms`, both counted from the selection.
- A step is a back or forward navigation. A page restored from the back/forward cache makes no request, so the engine tells the two apart by whether `on_before_browse` saw a back or forward request (`tandem_engine_cef::history_step`). Each logs at debug as `what=history step` with `cached`, `commit_ms` and `done_ms`, counted from asking. Steps a page takes itself, such as `history.back()`, count only when they miss.
- A switch is selecting a tab shown before. Opening a tab is not one.
- An unload's saving is the memory of the renderers that exited in the 5 seconds after it. The total moves with everything else the browser does meanwhile, so it is not used. GPU memory the tab held is left out, so the saving reads low.
- Each minute's sample also reads the whole Mac (`tandem_memory::system`): the kernel's pressure level, never the pretend one, the share of memory it counts as free, swap in use, memory compressed, and pages swapped in and out. Swapping out is when a Mac slows down.

Returns, steps and unloads go to the memory history as lines of their own, tagged `kind`, in the same day files as the samples. The sample carries the switch count since launch and the Mac's reading. Private windows are left out. `just mem-history` ends each app's summary with what the savings cost:

- For each reason, idle, pressure and away: tabs unloaded, the memory that freed, returns, unloads nobody came back to in the span, and the median commit and load wait on a return, with the 90th percentile and the median time away.
- Reloads per hour tandem ran, and per active hour, an hour with at least one tab switch.
- The share of tab switches that came back to an unloaded tab.
- Back and forward steps, the share the cache missed and the wait on those.
- The Mac: the share of minutes under warning and critical pressure, the least free memory, swap in use and swapped out, memory compressed, and tandem's median total while the Mac was under pressure.

Unloads nobody came back to are savings that cost nothing. The `tab_reloads` event sends the same totals, see [telemetry](telemetry.md).

### The day benchmark

`just mem-day` replays a day of browsing in tandem and its variants, and puts memory next to what it cost. It launches in the background, never takes focus, and with `TANDEM_BENCH_BEHIND=1` keeps each run's window behind the human's windows for its 12 minutes, so agents may run it without asking.

```sh
just bundle-shell --release
just mem-day                                          # tandem alone, 2 runs, about 25 min
just mem-day --variant unload20= --variant-env unload20=TANDEM_BENCH_UNLOAD_AFTER_SECS=1200
just mem-day --variant bf4="--enable-features=BackForwardCacheSize:cache_size/4"
just mem-day --day-squeeze 60 --variant late= --variant-env late=TANDEM_BENCH_PRESSURE_AFTER_SECS=300
```

- The day is a script written from a seed (`membench/day/script.rs`), so every variant gets the same one. Eight tabs open in the first hour, more through the day up to 25, from the session fixtures. Most switches go back to the last few tabs and some to tabs left hours ago, one over the rank of how recently each was shown. A tab reads one to three pages on and often goes back one to four. Old tabs close now and then, and breaks run from five minutes to an hour.
- `TANDEM_BENCH_DAY` names the script and `chrome::bench_day` runs it inside tandem, switching tabs as clicking a row does. `TANDEM_BENCH_TIME_SCALE` speeds the day up, 30 times by default: script waits, the unload time, the wait under pressure and the unload check all divide by it.
- A `return` step brings the page in front back as if the human came back to the window. The human in the script is at the browser, so the front page stays loaded unless `TANDEM_BENCH_AWAY_AFTER_SECS`, in day time, is set.
- `TANDEM_BENCH_UNLOAD_AFTER_SECS`, `TANDEM_BENCH_PRESSURE_AFTER_SECS` and `TANDEM_BENCH_PRESSURE_MIN_MB` tune unloading for a variant, in day time. `--day-squeeze MIN` pretends warning pressure for that long from the middle of the day.
- The table shows the mean and 95th percentile of the total over the day, unloads, the memory they freed, returns per run and per day hour, the wait on each, back steps and how many the cache missed. Results go to `target/membench/day/`.

Keep in mind:

- Fixtures load from a local server in about 100 ms. Real pages take seconds, so read the waits as a floor and the counts as the result. The history from real use has the real waits.
- Chromium's own timers do not speed up. The back/forward cache keeps a page for ten minutes of real time, which is five hours of a day at 30 times. It rarely matters with two pages kept per tab.
- One seed is one day. Try two or three before trusting a difference in returns.

### Comparing browsers

`just mem-bench` measures tandem next to other browsers under the same load, the way a person uses a browser through a day. It opens visible windows, so the human runs it. Agents ask first.

```sh
just bundle-shell --release
just mem-bench                                        # tandem and Chrome, 3 runs each, about 5.5 hours
just mem-bench --browser tandem --browser chrome --browser firefox
just mem-bench --browser tandem --browser chrome --browser ardia --browser helium   # about 11 hours
just mem-bench --idle 0                               # the three steps only, about 1 hour
```

#### The session

Each run follows the same schedule in every browser:

1. Starts the browser on a fresh, empty profile in a temp dir, with no history, extensions or sync, in a 1280 by 820 point window. tandem gets `TANDEM_BENCH_WINDOW`, since on a fresh profile it fills the screen. Chromium browsers get `--window-size` and `--disable-backgrounding-occluded-windows` ([below](#fairness)), Firefox and Zen a `xulstore.json`. Ardia ignores `--user-data-dir` and `--window-size`, so it gets `--data-dir` and `--no-onboarding`, and its window is set to 1280 by 820 through its `windows.setFrame` once it answers. tandem gets its own profile, CEF cache and socket, and never touches the human's tandem. Browsers start through Launch Services without activating, as `open -g` does. tandem also gets `TANDEM_LAUNCH_BACKGROUND=1` and `TANDEM_TELEMETRY=off`.
2. Opens tabs one at a time, each in front for 5 seconds, as a person opens them. At 10, 30 and 60 tabs it holds for 60 seconds, then measures. tandem paces its own launch tabs with `TANDEM_LAUNCH_TAB_GAP_MS`, a list of waits. A Chromium browser gets each tab through the DevTools HTTP endpoints (`PUT /json/new`, then `/json/activate`), which attach no debugger to the page. Firefox and Zen get each tab through WebDriver BiDi on `--remote-debugging-port`, with `remote.prefs.recommended` off so they keep the prefs they ship with. Each tab is made in the background, then brought to the front without waiting for the answer: they answer that only once their window has focus, which a window opened in the background never gets. Firefox's terms of use modal is skipped with `termsofuse.bypassNotification`, as a person accepts it once. While it is open, no other tab can come to the front. Ardia gets every tab, the first too, through its own `ardia tabs open --activate`, which shows the tab in its window without activating the app. Ardia draws its own window and tabs, and a tab made over DevTools or given at launch lands in Little Ardia, a small floating window, not the main one. After the first tab opens, the blank New Tab Ardia starts with is closed.
3. Leaves the browser alone and measures at 15 and 45 minutes. Each browser keeps its default settings, so what it does with tabs nobody looks at, such as tandem unloading tabs off screen for 10 minutes or a browser discarding tabs, counts. Both points fall after tandem's 10 minute rule, so by then tandem holds only its front tab and tabs playing sound. Runs kept from before December 3 2026 used the 30 minute rule.
4. Samples the whole process tree every 5 seconds. A measurement is the median of the last three samples up to its mark.
5. Quits the browser and waits for its helpers to exit, then rests 10 seconds.

Runs alternate between browsers, and each round starts with the next browser, so none always runs first or last. A busy Mac hits each alike. The table shows the median at each mark, the median peak, renderers and each role at the end. Below it, each browser next to the first at each mark, then the range over runs. The full results, with the machine, the pages, the schedule and every sample, go to `target/membench/<time>.json`. `caffeinate` keeps the display awake, since a hidden page is throttled.

#### The pages

The 60 tabs are fixture pages in `apps/tandem-memstat/bench/fixtures/`, listed in `session.txt`. The first 10 are a light day: a mail tab, a chat tab, a document, a video playing, a feed, a web app and articles. The first 30 are a usual day, and all 60 a heavy one, mostly articles, threads, documents, feeds and photos, with two WebGL maps. Every tab is a site of its own, such as `wiki7.localhost`, with its own `?seed=`, so no two tabs hold the same content and each gets its own renderer, as real sites do.

Pages use themselves while on screen, and stop when hidden. Most scroll down a little at a time. The mail page opens one message after another, the document types, and the chat reads back up its channel. Some keep working in the background, as real ones do: mail syncs every 5 seconds, chat gets a message every 2 seconds, the web app polls and the video keeps playing.

Fixtures load the same bytes every run and need no network, accounts or ad networks, so results from different days compare. They are not real sites. Check a claim on live sites too, with the ten in `bench/pages.txt`:

```sh
just mem-bench --pages apps/tandem-memstat/bench/pages.txt --steps 10 --idle 0
```

Supported: tandem, Chrome, Brave, Edge, Vivaldi, Chromium, Helium, Ardia, Firefox and Zen, or any Chromium browser by `.app` path. Ardia needs its `ardia` command, which its Command Line setting installs. The benchmark looks on `PATH`, then in `~/.local/bin` and `~/Library/Application Support/Ardia/CLI/current/bin`. Ardia lets its own signed command in without asking, and asks the human about any other program, so the benchmark runs that command. Ardia runs only in `just mem-bench`, `just mem-quick` and `just mem-tabs`. Not Safari, Orion or Arc: the first two run pages outside their own process tree. Arc no longer takes new signups, so a fresh profile stops at its sign in, and it opens no tab over DevTools, even with its own `--onboarding-force-complete`. It also keeps its data in its own folder whatever `--user-data-dir` says, so no run of it starts fresh. Measuring it would take a real Arc account, and a person new to Arc could not get that browser. Checked on GitHub's runner in December 2026.

#### Fairness

The benchmark must not favour tandem. Every choice applies to all browsers alike, and anything that still differs is said next to the numbers.

- Every browser is launched in the background, so it can run beside the human's work. A person browses with the browser in front, though, and tandem frees its caches once it has been in the background for a minute or two ([below](#freeing-caches-in-the-background)). So the benchmark sets `TANDEM_BENCH_FRONT_SECS` and tandem acts as in front until the idle phase starts. No other browser does anything like it when inactive.
- The idle points, 15 and 45 minutes, both fall after tandem's 10 minute unload. Kept runs from before December 3 2026 had a 30 minute unload, between the two points.
- Fixture pages report their viewport to the fixture server. Each browser's own toolbars and sidebar take part of the same window, so pages get different areas, and a smaller page paints less. The table lists each viewport and warns when they differ by more than 5%. The website says so too.
- 46 of the 60 tabs are the six kinds of page tandem's memory work was tuned on in the quick loop. The mail, docs, chat and video pages were added later and never tuned on. Confirm a claim on live sites before making it.
- tandem's ad blocking is off on fixture pages. Its lists block the fixture ad and tracker frames on `ads.localhost` and `tracker.localhost`, which Chrome does not: two renderers and about 40 MB at 30 s (see [the request path](#the-request-path-december-2026)). Kept runs from before December 5 2026 had it on.
- The ads in the fixtures are local, and Brave's own blocking may block them as tandem's did. Check Brave on the same page before comparing. Real ad blocking's advantage does not show here, and the website says so when Brave is in the results.
- Ardia and Helium ship uBlock Origin on by default. It blocks the fixture frames on `ads.localhost` and `tracker.localhost`, as tandem's lists did: checked in December 2026, the four frames on a feed page load an error page and are collapsed, where Chrome loads them. tandem's blocking saved about 40 MB at 30 s. The error pages still take frames of their own, so Ardia and Helium may save less. It is the same caveat as Brave. Their uBlock also runs an extension page of its own, which counts in their renderers, as it does for a person.
- Ardia opens to fit the screen and Helium to 1280 by 820. Ardia's sidebar takes part of the window, so its pages are 1081 by 761 points, about 12% less area than Chrome's 1280 by 733. Helium's are 1272 by 750, about the same as Chrome's. The table warns about this, and the website must say so next to Ardia's numbers.
- Ardia gets no `--disable-backgrounding-occluded-windows`. It hides a tab behind the front one by covering it, so with the switch every tab stays visible and keeps painting. Without it, only its front tab is visible, even when its window is covered or hidden. Checked with `document.visibilityState` in every tab in December 2026.
- Ardia's first tab opens once its `ardia` command answers, about a second after launch, where other browsers load it at launch. Its later tabs keep the same schedule.
- Ardia freezes tabs left in the background, Chromium's `InfiniteTabsFreezing`, on by default. It counts, as tandem's unloading does.
- Remote control adds a little to a Chromium browser's or Firefox's own process. tandem has none. Ardia's control socket is always on, so it gets no DevTools port.
- The website claims a gap only when tandem's worst run beats Chrome's best at that step. Otherwise its headline makes no claim.
- A browser started in the background opens its window behind the human's. Chromium counts a covered window as hidden, and Chrome then gets tab visibility wrong: every tab opened after the first stays `visible` behind the front tab, keeps painting, and holds its tiles and a display buffer queue on the GPU. That added about 3 GB to Chrome's GPU process at 60 tabs in the first kept run. So Chromium browsers get `--disable-backgrounding-occluded-windows`. A covered window then counts as on screen, the front tab is visible and the rest hidden, as a person sees with the browser in front. tandem tells Chromium itself which tab is in front, but Chromium still hides tandem's front tab when its window is covered, as the energy benchmark's visibility reports showed in December 2026. Since then tandem gets the same switch through `TANDEM_CHROMIUM_SWITCHES`, ahead of a variant's own. Firefox and Zen need no switch: checked with every tab's `document.visibilityState` and `requestAnimationFrame` over BiDi, a fully covered window keeps its front tab visible and painting, and hides the rest. To check a browser, read `document.visibilityState` in each tab while a run holds.

Keep in mind:

- Use a release bundle. A dev bundle's own code is larger and slower.
- Run it on a quiet Mac. Under memory pressure macOS compresses memory, which lowers every browser's numbers by different amounts.
- A fresh profile is a floor. Real profiles add extensions and history.
- Firefox through BiDi is new. Watch the first run of it to check that every tab opens.
- With `--off-screen`, as `just mem-tabs` runs, Ardia launches hidden, as `open -g -j` does, since it keeps its window on a display. Its front tab stays visible and painting while hidden.

To put the results on the website, run `pnpm bench:import` in `site/`. It copies the newest session's medians at each mark, and each browser's viewport, into `site/src/data/membench.json`, and the home page's performance section draws them: memory against tabs open, one line per browser, then the totals at each idle point. With no such file, the section does not render. Use 3 runs per browser on a quiet Mac. Keep the full results file in `apps/tandem-memstat/bench/results/` with a row in its README, and import from there, so the numbers on the site can be checked against the run that made them.

The same data draws a share card for posts: `site/scripts/social/render-memory.sh out.png` screenshots `memory-card.html` with headless Chrome, 1200 by 630. It claims a gap in its headline only when tandem's worst run beats Chrome's best at the most tabs measured, as the site does, and its footnote gives the runs, machine, date and any viewport difference.

To compare a change to tandem, use the quick loop below. For a quick look at the tabs already open, `just mem --json` is enough. Peaks matter too: a process that once grew large often keeps that memory.

### Memory on GitHub's runner

The `membench` workflow runs the comparison on GitHub's free macOS runner, so it costs nothing and anyone can open the run, its logs and its JSON. Start it from the Actions tab. It takes a tandem release, by default the latest, installs the browsers asked for, and runs `tandem-membench --quick --off-screen` with a 90 s hold at 10 tabs, 3 runs a browser taking turns. It also runs tandem with front relief off, as `relief-off`. Results go to the run's artifacts, one JSON a runner.

The runner is not a Mac on a desk, so read its numbers this way:

- It is an M1 VM with 3 cores, 7 GB of memory, a virtual GPU and a 1x screen of 1024 by 768. Totals come out about 40% below a real Mac's for every browser, mostly the GPU and the browser process. Compare browsers within one run, never with a number from a Mac.
- 7 GB holds about 20 tabs before memory pressure. Keep `steps` at 20 or less.
- Windows are 1024 by 768 at most, so pages get about 1024 by 681 in tandem and 1004 by 577 in Chrome. The summary warns about it. tandem paints more, so it counts against tandem.
- Keep a run in `apps/tandem-memstat/bench/results/` with a README row. The site imports it with the run URL, `pnpm bench:import <file> <run URL>`, and then says it came from the runner and links the run.
- The image installs browsers with Homebrew, so each would wait on Gatekeeper's first-open prompt. The workflow clears the quarantine flag first, as a person clicks Open once.
- The image's Homebrew index lags, so the workflow runs `brew update` before installing. Without it, Chrome was a version behind and Ardia was 0.2.50, which ignores `--no-onboarding` and stops at its welcome. The summary prints each version.
- Ardia is driven through its official Command Line plugin, which the workflow installs from `ardia-browser/plugins` where Ardia's own installer puts it. A copy anywhere else is refused. The benchmark writes `{"cliControl":true}` into each fresh Ardia data folder, the "Let programs control Ardia" setting a person turns on to use the command. Without it Ardia opens no control socket.
- Ardia's window is clamped to the runner's screen and its sidebar takes part of it, so its pages are about 825 by 627, far smaller than the others'. Say so next to its numbers.
- Memory is still falling at a 30 s hold, by 200 to 250 MB in a few seconds, and when it falls differs by a few seconds between browsers. A mark that lands in the fall reads high for one browser and not the other, so the workflow holds 90 s.
- tandem's front relief frees caches after 10 s with no input, load or switch. The runner has no input, so it always fires by the mark. It is tandem's default, so it counts, but say so next to the numbers and show `relief-off` beside it. On a Mac in use the human's own typing resets it, so a local run depends on what the human did.
- On the runner, Chrome used about 25% more than tandem at 10 tabs, where a Mac in use showed 22% at a 30 s hold and 54% at 90 s. The runner shows less of tandem's lead than a Mac, never more.

### The quick loop

`just mem-quick` is for trying an idea: a Chromium switch, or a change to tandem. It runs tandem next to variants of itself on local fixture pages, in about 3 minutes. It launches in the background and keeps each window up for about 40 seconds, so agents may run it without asking.

```sh
just bundle-shell --release
just mem-quick --variant lean="--disable-features=SpareRendererForSitePerProcess"
just mem-quick --variant a="--switch-a" --variant b="--switch-b" --runs 3
just mem-quick --browser tandem --browser /tmp/before/tandem-shell.app   # two builds
just mem-quick --variant squeeze= --variant-env squeeze=TANDEM_MEMORY_PRESSURE=warn   # a TANDEM_ variable
```

It is the same benchmark as `just mem-bench`, with `--quick`:

- Pages are the fixtures in `apps/tandem-memstat/bench/fixtures/`, listed in its `pages.txt`. The benchmark serves the folder on a free local port. Each page has a site of its own, such as `news.localhost`, so each gets its own renderer, as real sites do. Every page builds its content from a fixed seed, so runs load the same bytes and need no network.
- The pages cover the kinds of memory a browser holds: a long article (DOM and layout), a web app (JavaScript heap and timers), a news feed with ads in cross-site frames (more renderers), a photo grid (decoded images), a WebGL map (GPU) and a plain discussion page (the light end).
- A variant is a name and the switches it adds, as `TANDEM_CHROMIUM_SWITCHES`. The plain `tandem` run is the baseline, and variants run after it. Without a variant, the switches are never passed on, so a variable left in your shell does not leak into the numbers.
- A tandem bundle given by path, such as a build of `main`, runs under its file name, so two builds compare side by side.
- Tabs open one by one, 1 second each, and it measures once, 30 seconds after the last, with no idle phase. Defaults are 2 runs, a sample every 3 seconds and 3 seconds of rest. Each flag of `just mem-bench` still works.
- Below the table, each variant next to the baseline in megabytes and percent, then its switches.
- Results go to `target/membench/quick/`, out of the way of the website's import.
- tandem acts as in front until the idle phase, and the quick loop has none. To measure freeing caches in the background, pass `--idle 3`.
- Since December 1 2026 fixture pages scroll or type while on screen, and the quick loop opens tabs one by one. Quick results from before then do not compare with later ones.

Keep in mind:

- Pages are on screen for 1 second each, then sit behind the next. That is less painting than real use, so GPU numbers read low. Confirm a win with `just mem-bench` on live sites before you claim it.
- The news fixture's ad and tracker frames, `ads.localhost` and `tracker.localhost`, match EasyList. Since December 5 2026 the benchmark turns tandem's blocking off on fixture pages, for fairness (`tandem_settings` in `apps/tandem-memstat/src/browser.rs`). So they run in two renderers of about 18 MB each, which a person with blocking on never has. See Fairness under [comparing browsers](#comparing-browsers). Other fixtures have nothing to block.
- A difference smaller than the range between runs is noise. Add runs before you trust it.
- Change a fixture page in its own commit. Results from different fixtures do not compare.
- At the default 30 s hold, the app page's renderer is still shrinking. It reads 200 to 290 MB at 30 s and about 120 MB by 75 s, so renderers total about 750 MB at 30 s and 455 MB at 75 s. For a change that may touch renderers or the V8 heap, pass `--hold 75` or more, or the app page's swing hides it.
- A variant can only pass switches. To try code, build it, copy the old bundle aside with `cp -cR`, and compare the two with `--browser`.

### The everyday run

`just mem-everyday` measures tandem as it mostly runs for a person: one page in front and tandem in the background. The quick loop's six tabs are heavy on the GPU and on blobs, and mislead about that. About 11 minutes a run, in the background, so agents may run it.

```sh
TANDEM_BUNDLE_ID=com.tandem-browser.tandem.dev.bench just bundle-shell --release
just mem-everyday --runs 3
just mem-everyday --runs 1 --idle 3 --variant b="--switch-b"     # a shorter look
```

- One tab walks through the 14 sites of `fixtures/everyday.txt`, 10 s each, so the browser process has grown. Then a page like a pull request, `code.html`, opens in a tab of its own and the walked tab closes.
- 30 s later tandem counts as in the background. It measures then, and 3 and 8 minutes later, past the first and the second background relief.
- Pictures are served over HTTP, not made as blobs. See [what a relief frees](#what-a-relief-frees-december-21-2026).
- The table shows each role at each point, and the last one next to the medians of one person's history, December 16 to 21 2026. Under each run it prints what each relief gave back.
- Build with a `TANDEM_BUNDLE_ID` of its own, as above. A plain dev bundle shares the everyday app's, so when tandem is the default browser macOS may hand a link the human clicks to the hidden test window. That happened once on December 21 2026.
- Results go to `target/membench/everyday/`.

First results, December 22 2026, release dev bundle, CEF 158.0.7, 3 runs, median MB with the range:

| | Total | Browser | Renderers | GPU | Utility |
| --- | --- | --- | --- | --- | --- |
| In front, after the walk | 297 (296 to 305) | 90 | 136 | 51 | 20 |
| Away 3 min | 265 (264 to 265) | 90 | 103 | 51 | 20 |
| Away 8 min | 265 (263 to 265) | 90 | 103 | 51 | 20 |
| History, median | 531 | 168 | 166 | 103 | 61 |

It repeats to within 2 MB once away, so it can show small changes to the fixed cost. It is still half the size of real use. Where it differs, and the likely reasons:

- Browser, 78 MB lower. The walk takes it from about 64 to 90 MB. A walk through 30 real sites took it to 141 MB, and it goes on growing for a day. See [the memory floor](research/memory-floor.md#the-bisect-december-21-2026). Local pages have no TLS, cookies or large caches.
- Renderers, 63 MB lower. The front page holds 91 MB against 147 MB for a code host in the history. Real use also keeps other tabs live and leftover renderers.
- GPU, 52 MB lower. The window is 1280 by 820 and transparent, and the front page is still.
- Utility, 41 MB lower. The network service holds 14 MB against about 32 MB on real sites, and no page starts audio or video capture, about 20 MB.

So use it to compare builds and switches on one quiet page. For the size of real use, read `just mem-history`.

### A quick check at many tabs

`just mem-tabs N` checks a change's memory at many tabs, in about a minute a browser. It opens the first N session fixtures one by one, 1.5 s each, waits 30 s, and measures the whole process tree by role. It is `tandem-membench --quick --off-screen`: every window stays off screen and no browser is activated, so agents may run it with Chrome too. It holds the measurement lock.

```sh
just bundle-shell --release
just mem-tabs 20                                            # tandem alone
just mem-tabs 20 --browser chrome --browser tandem          # against Chrome
just mem-tabs 30 --variant b= --variant-env b=FLAG=1   # a TANDEM_ flag, against tandem without it
just mem-tabs 60 --browser chrome --browser tandem --runs 2
```

- `--off-screen` puts tandem off screen with `TANDEM_BENCH_OFF_SCREEN=1`, and Chrome with `--window-position` and a move over DevTools, as the energy benchmark does. Tabs open with `PUT /json/new` alone. Each run prints how many fixture pages said they were `visible` at the end. It must be 1.
- Fixtures are served `Cache-Control: no-store`, and tandem keeps no picture of a `no-store` page. To measure pictures or unloading behind them, pass `--fixtures-cacheable`, which serves `no-cache` to every browser. `just mem-day` takes it too.
- Off screen, each tab is in front for 1.5 s, not 1 s, in every browser. With the display asleep, Chrome hides the tab it leaves only about 1 s later, and a tab that opens before then leaves the last one visible for good. At 1 s every tab stayed visible. See [Chrome at 20 tabs](research/instant-everything/chrome-mem-tabs.md).
- A later flag replaces an earlier one, so `--runs 2` or `--hold 60` override the recipe's. `--steps` adds to the list, so pass the tab count as N instead.
- 20 tabs takes about 61 s a browser, 60 tabs about 120 s.
- On December 6 2026, with link ahead and last frame on, tandem used 17% less than Chrome at 20 tabs and 22% less at 60. See [instant memory](research/instant-memory.md).
- On December 13 2026, 2 runs each, tandem used 3% less than Chrome at 20 tabs (2612 against 2705 MB) and 24% less at 60 (5378 against 7059 MB). At 60 tabs tandem's worst run beat Chrome's best. At 20 tabs tandem's runs ranged from 2181 to 3042 MB, so that step makes no claim. Pages in tandem got a larger viewport (1280 by 820 against 1280 by 733), so they painted more. The full `just mem-bench` with Zen is still to run, overnight.

### Energy

On a laptop, battery and heat matter more than memory. `tandem-energy` reads, for each process in a browser's tree, what macOS counts for it: the energy its threads spent on the CPU (`ri_energy_nj`), its CPU time, its interrupt wakeups and the wakeups that took the whole chip out of idle. It reads them with `proc_pid_rusage` and `RUSAGE_INFO_V6`, which needs no root and no `powermetrics`. Roles come from `tandem-memory`, as for memory. Counters only grow, so a rate is the growth between two readings over the time between them. A window adds up each pair of readings, so a helper that exits keeps what it used up to the last reading.

Keep in mind:

- It counts CPU energy only. GPU work, the display, and the window server's compositing are in no process's count. CPU time and wakeups still show when the GPU process or a page keeps busy.
- A milliwatt for a minute is 0.06 J. CPU % is a share of one core, so four busy cores read 400%.
- Wakeups are what keep a Mac from its deepest idle. A browser doing nothing should wake rarely.
- Apple silicon only. Intel Macs report no energy in nanojoules.

`just energy-now` only reads, so it is safe next to the human's tandem:

```sh
just energy-now                       # every running tandem for 30 s, by role
just energy-now 120 --processes 12    # longer, with the 12 busiest processes
just energy-now 30 --app "Google Chrome"
```

#### The energy benchmark

`just energy` compares tandem with other browsers in five scenarios. It launches every browser in the background with its window off screen, so agents may run it. Keep it to a quiet Mac on power.

```sh
just bundle-shell --release
just energy                                      # tandem and Chrome, all five, 3 runs, about 2.5 hours
just energy --scenario idle --scenario background --runs 2 --minutes 1
just energy --browser tandem --browser /tmp/before/tandem-shell.app   # two builds
just energy --news https://www.theguardian.com/international          # a live news page
```

| Scenario | What happens |
| --- | --- |
| `idle` | 20 tabs from `fixtures/energy-tabs.txt` open one by one, 2 s each. The last, a still article, stays in front. Mail and chat keep syncing in the background, as they do. No video. |
| `background` | The same 20 tabs, then the window is minimized to the Dock. |
| `video` | One tab playing the fixture's 720p clip, muted. |
| `scroll` | A long article scrolling without pause, 600 px a second, by time, so 60 and 120 Hz scroll alike. |
| `news` | A news page with animated ads in cross-site frames, left alone. |

Each run starts the browser on a fresh profile in a temp dir, in a 1280 by 820 point window, opens the pages, waits 60 s (`--settle`), then reads the tree every 5 s for 3 minutes (`--minutes`), and quits it. Runs alternate between browsers, and each round starts with the next one. The table shows, per scenario and browser, the median and range over runs of the whole tree, each role, and each browser next to the first. Results go to `target/energybench/<time>.json` with the machine, whether it ran on battery, each run's busiest processes, and what each front page reported of itself.

#### Fairness

The memory benchmark's rules hold here, and a few more:

- Fixture pages report when they show or hide, at `/__visible`. Each run keeps the front page's states and how many pages were visible at the end, read before the browser quits, since tandem hides its windows as it quits. The table prints both. In the shown scenarios every browser's front page must read `visible`, and in `background` every one `hidden`. A browser whose page is hidden paints nothing, which would favour it.
- No window ever comes in front of the human's. Chrome starts through Launch Services without activating, at `--window-position=-32000,-32000`. It clamps that back on screen, so the benchmark moves it off screen again over DevTools with `Browser.setWindowBounds`. Tabs open with `PUT /json/new` alone: `/json/activate` would bring Chrome in front. tandem gets `TANDEM_BENCH_OFF_SCREEN=1`, which puts its window at the same place without raising it.
- Chromium counts an off screen window as covered and stops painting it. In the shown scenarios every Chromium browser, tandem included, gets the same three switches: `--disable-backgrounding-occluded-windows`, `--disable-renderer-backgrounding` and `--disable-background-timer-throttling`. The front tab then paints as on screen. The cost: hidden tabs' timers are not throttled either, in every browser alike, so `idle` reads higher than a person's 20 tabs would.
- `background` minimizes the window. A window far off screen hides no page when minimized, so it first comes on screen behind every other app's windows, then goes to the Dock. Each browser runs as a person's would. Chrome keeps `--disable-backgrounding-occluded-windows`: without it, every tab opened into a window Chrome counts as covered stays visible, all 20 paint, and Chrome drew 1.2 W. It still hides a minimized page. tandem runs without it, as it ships: it hides a minimized page only through Chromium's occlusion tracking, which the switch turns off. Each run counts the pages still visible at the end, which must be 1 in a shown window and 0 in a minimized one.
- tandem minimizes itself with `TANDEM_BENCH_MINIMIZE_SECS`. Chromium browsers are minimized over DevTools at the same point, from the browser's own session, which attaches to no page. Both end in the same AppKit call. Firefox and Zen cannot be moved or minimized from outside, so they skip `background`.
- tandem's ad blocking is off on fixture pages, in this benchmark and the memory one. Its lists block the fixture ads on `ads.localhost` and `tracker.localhost`, which no other browser does by default, so tandem loaded two frames fewer. On a live page with `--news`, blocking is on, as it ships, and the result must say so. Every host that reported is kept per run, so a blocked frame shows.
- tandem counts as in front for the whole run in the shown scenarios (`TANDEM_BENCH_FRONT_SECS`), so it never frees caches as if the person had left. In `background` it counts as away from the minimize on, as it would.
- tandem samples its memory once a minute, as it ships. The memory benchmark's faster sampling would add wakeups only tandem has. Telemetry is off, as in the memory benchmark. A fresh Chrome profile sends no usage statistics either.
- The scrolling page reports its frame rate every 10 s. Browsers that draw at different rates do different work, so the table prints each run's rate.
- Pages build their content from a seed and need no network, so runs compare across days. They are not real sites. Confirm a claim on live pages.

Not measured fairly:

- Safari runs pages in WebKit processes that launchd starts, outside Safari's own tree, shared with every other app that shows web content. Its numbers would leave out most of its work, so `--browser safari` is refused. It also cannot start on a fresh profile next to the one in use.
- Arc and Orion, for the reasons in [comparing browsers](#comparing-browsers).

Keep in mind:

- Run on power, on a quiet Mac. Other apps, another agent's build or a browser test in another worktree take the same CPU and raise every number. The results file records whether it ran on battery.
- A difference smaller than the range between runs is noise.

### Web benchmarks

`just web-bench` runs the standard browser speed benchmarks from browserbench.org in tandem and in Chrome: Speedometer 3.1 (web app responsiveness), JetStream 2.2 (JavaScript and WebAssembly) and MotionMark 1.3 (graphics). tandem and Chrome share an engine, so their scores should match. A gap points at something tandem adds: CEF, the ad blocker, its Chromium switches and disabled features (`crates/tandem-engine-cef/src/switches.rs`), or its CEF build (`scripts/release/build-cef-codecs.sh`, official with ThinLTO and PGO). It is a regression check, and the only source for a claim that tandem is as fast as Chrome.

The benchmarks need a visible, focused window. Chromium throttles a hidden or covered page, and MotionMark measures frames on screen. So each run brings its browser in front and takes focus, and the human runs it, like `just mem-bench`. Leave the Mac alone while it runs: a click elsewhere takes focus and spoils that run.

```sh
just bundle-shell --release
just web-bench                         # all three, 3 runs each, about 1 hour 45 minutes
just web-bench --bench speedometer     # one benchmark, about 15 minutes
just web-bench --no-unblocked          # skip tandem with blocking off, about 1 hour 10 minutes
just web-bench --check                 # agents: hidden and shortened, numbers not valid
```

Each run:

1. Starts one browser on a fresh profile in a temp dir, in a 1280 by 820 point window, with the benchmark as its first tab. tandem runs twice: `tandem`, with blocking on as it ships, and `tandem-unblocked`, with it off in the profile's settings. Chrome runs with no extensions.
2. Waits for the page to be ready (JetStream fetches its files, MotionMark finds the display's frame rate), then 5 s more, then starts it as its start button does.
3. Checks every 5 s whether it has finished, and that the page is still visible and focused.
4. Reads the score the page computes, and the text it shows, then quits the browser with SIGTERM.

Runs take turns between the three browsers, and each benchmark of each run starts with the next one. The report gives, per benchmark and browser, the median of the valid runs, the lowest and highest, the spread ((max - min) / median) and the gap to Chrome. Results go to `bench/baselines/web/<date>.json` with every run, and a short markdown report beside it. Commit both.

#### Fairness

- Both browsers are driven the same way: the benchmark is the first tab, the one a person sees, and the same scripts start and read it over DevTools (`--remote-debugging-port`). tandem is not driven over MCP. An agent tab draws off screen, and an agent's script on a site waits for the human to allow it, so the run would differ from Chrome's.
- Both get the same Chromium switches: the DevTools port and `--disable-backgrounding-occluded-windows`, so a notification passing over the window does not hide the page. tandem gets them through `TANDEM_CHROMIUM_SWITCHES`, after its own.
- The same window size: `TANDEM_BENCH_WINDOW` for tandem, `--window-size` for Chrome. Each run keeps the page's `innerWidth`, `innerHeight` and `devicePixelRatio`, since each browser's toolbars take part of the window. MotionMark's frame rate is kept too: both must find the same one.
- tandem's telemetry is off and it counts as in front for the whole run (`TANDEM_BENCH_FRONT_SECS`). A fresh Chrome profile sends no usage statistics.
- A run whose page was hidden or unfocused at any check is left out of the median, and the report warns.
- Chrome must run the same Chromium major as tandem. The run stops if they differ, unless `--any-version`.
- It refuses to start while a Chromium build runs (`pgrep -f autoninja`), stops if one starts, and warns when the Mac was busy or on battery before the run.
- The benchmarks load from browserbench.org. The network does not count in their scores, but a page that fails to load fails its run.

Keep in mind:

- Run on power, on a quiet Mac, with other apps closed.
- A gap smaller than the spread is noise. Add runs with `--runs 5` before you trust it.
- `--check` is for agents: hidden launches (`open -g -j`), tandem and Chrome only, one Speedometer iteration, one JetStream test, one 5 s MotionMark test, one run, a 3 minute limit per benchmark (a run that hits it records where it was stuck), results in `target/webbench/`. Any bundle will do, so build the quicker debug one with `just bundle-shell`. It takes about 10 minutes. Hidden, both browsers also get `--disable-renderer-backgrounding` and `--disable-background-timer-throttling`, or the pages would stall. It shows the automation works. Its numbers are not valid.

### Release builds

`just bundle-shell` builds the `dev` profile, so the chrome's Rust code runs unoptimized. `just bundle-shell --release` builds an optimized bundle. Chromium itself is the prebuilt CEF framework in both, so scrolling inside the page does not depend on the profile. Use a release bundle when timing the chrome.

## Findings

Audit of November 2026.

### Loading ahead

Measured December 2026 with `scripts/dev/ahead-test.sh` on a release bundle, CEF 156, home broadband. Each site was visited twice first, so it was in history and the HTTP cache. 8 live sites, 3 rounds, modes alternating, 24 opens per mode. The bar's top match was the completed host, typed at 130 ms a key with 400 ms before Return.

| Mode | Commit, median | Commit, p90 | Loaded, median | Peak memory, median |
| --- | --- | --- | --- | --- |
| Off | 184 ms | 633 ms | 311 ms | 1037 MB |
| `lookup`: host looked up | 143 ms | 483 ms | 287 ms | 1054 MB |
| `warm`: looked up and connected | 73 ms | 556 ms | 220 ms | 1052 MB |
| `1`: loaded ahead | 0 ms | 0 ms | 0 ms | 1095 MB |

- All 24 opens used the page loaded ahead. In all but one it had committed and loaded before Return. Its load started once the top match held still for 250 ms, often while the last letters were still typed.
- Warming alone takes most of the network setup out: the `HEAD` with cookies does leave a socket the navigation reuses.
- The realistic session, `scripts/dev/ahead-session.txt`, mixes sites, searches, a pause on a match before typing on and two changes of mind, 2 runs. 22 pages loaded ahead and 16 were opened, so 6 were wasted, each from a pause or a dismissal. 16 of 18 site opens were served ahead. Memory sampled each second averaged 356 MB with it off and 436 MB on, renderers 82 MB and 95 MB. Peaks were too noisy to compare: two runs with it off read 738 and 1010 MB.
- With the guard rails, the same 8 sites were all still served ahead: none refused a request with `Sec-Purpose`. A local page that called `alert()` only when loaded ahead was refused and dropped, and Return loaded it fresh with no dialog.
- At rest it costs nothing. `just mem-quick` with `TANDEM_LOAD_AHEAD=1` read 1152 MB for 6 tabs against 1219 to 1285 MB for the baseline, within its noise, since nothing is typed.

Searches the engine suggested load ahead too. On 8 live Google searches, 2 runs, 15 of 16 opens used the page loaded ahead: commit fell from 76 to 181 ms to 0 ms, while loaded stayed within noise, since Google's later requests run after Return. About one page per search loaded at a word end and was dropped at the next key.

### Launch findings

Measured November 2026 on a release bundle, an isolated profile, 30 restored tabs in one space. Times are from process start, warm runs only. Pages end on Chromium's error page because DNS fails in the agent sandbox, so `first page` is `launch first failure`. Launched straight from the executable, not through Launch Services. The after runs still had a symbol warm-up thread that was then removed, since it did not help (see below).

| | Before | After |
| --- | --- | --- |
| Runs | 9 | 8 |
| `launch main` | 10 to 14 ms, or 404 to 485 ms in every other run | 8 to 14 ms |
| `launch cef` | 120 to 134 ms, or 517 to 603 ms | 110 to 131 ms |
| `launch window` | 296 to 316 ms, or 706 to 798 ms | 250 to 287 ms, median 267 ms |
| `first page` | 329 to 349 ms, or 737 to 833 ms | 320 to 339 ms |
| `launch restore` | 97 to 107 ms | 90 to 95 ms |
| First render, `tab switch` | 18.5 to 20.8 ms | 12.4 to 14.2 ms |
| `sidebar rows` | 16.8 to 19.0 ms | 10.4 to 12.4 ms |
| `cef loop first task` | 81 to 86 ms | 39 to 56 ms |

Where a warm launch goes now, in medians: 11 ms before `main`, 15 ms to load the framework, 50 ms for `NSApplication`, 48 ms for Chromium to start, 118 ms in the ready hook, then about 20 ms until the window server shows the window. In the ready hook, `window views` is 53 ms, the first render 13 ms, the first draw 19 ms, and everything else under 10 ms.

#### The first run of a new bundle

- The first launch of a new build spent 1851 to 1915 ms before `main` in three of four measured new builds. The fourth reused an earlier evaluation and spent 16 ms. It never comes back for the same build.
- The system log shows why. On the first exec of new code, `syspolicyd` runs a Gatekeeper policy scan of the bundle, 370 ms. The ad-hoc signature matches no allowed policy, so it then runs "an XProtect scan b/c not exempt", a malware and dylib scan of the whole bundle, 1.5 s. The exec waits for both. The result is cached for that build.
- It is not dyld. A copy of the 80 MB executable run straight away spent 17 ms before `main`.
- A signed and notarized install is still scanned the first time new code runs, once per update. Telemetry from December 2026 shows it: the first launch after each update put the window at 2.3 to 3.8 s from process start, against 0.33 to 0.47 s on the launches after. On the 0.2.0 update the system log had 1.9 s between the exec and tandem's first line.
- The scan covers the whole bundle, whichever of its executables runs first. Its result is kept per file: on a freshly signed copy of 0.2.0, the first exec spent 1660 ms before `main` and the second 16 ms. After the bundle was renamed into another folder it was still 16 ms. A plain copy paid again, 2492 ms. Running the plain helper first, 1.5 s, left `main` at 28 ms in that test, but at 590 to 690 ms on copies of 0.2.5 in later runs.
- Sparkle 2 installs by moving and swapping the staged bundle, never by copying it (`SUPlainInstaller`). It removes quarantine only where it is set, and tandem's downloads carry none. So once an update is extracted, tandem runs the staged bundle's main executable once with `--warm-up`, which exits before `main` does anything (`updater/warm.rs`). The scan happens then, in the background. A relaunch into the update, from tandem's restart or Sparkle's own window, waits for it through Sparkle's `shouldPostponeRelaunch` hook, up to 10 s.
- Warm the main executable, not a helper. Up to 0.2.5 tandem ran the plain helper, and only once the update was staged for quit. In December 2026 every release launch was the first of a new version, and all spent 1.8 to 2.2 s to `launch cef`. The system log for the relaunch into 0.2.5 had 1.7 s between the exec and tandem's first line. Measured on copies of the 0.2.5 bundle, see [the first launch after an update](#the-first-launch-after-an-update).
- Anything that changes a file's metadata clears its result. Renaming the bundle or touching its folder kept it. Adding and removing an extended attribute on every file brought the helper back to 1.5 s.

#### The first launch after an update

Measured December 15 2026 on fresh copies of the signed 0.2.5 bundle, as `just launch-test` launches them: `open -g`, a temp profile, 6 tabs. Each run was a new copy's first launch, warmed or not just before. Three rounds, the modes interleaved, 15 s apart, with other builds on the Mac (load average 5.5 to 8.7). Medians, with the range:

| Warmed with | Before `main` | `launch cef` | `launch window` | First page |
| --- | --- | --- | --- | --- |
| Nothing | 2979 ms (2968 to 3249) | 3147 ms | 3520 ms | 3691 ms |
| The plain helper, as up to 0.2.5 | 572 ms (569 to 592) | 715 ms | 1150 ms | 1232 ms |
| The main executable, `--warm-up` | 48 ms (44 to 52) | 199 ms | 560 ms | 741 ms |

The last row matches a warm launch of the same build, which put the window at 550 to 620 ms. The warm-up itself took 2.9 to 3.2 s, in the background while the old version still runs.

#### Warm launches alternated between 310 ms and 730 ms

- The time before `main` alternated between about 11 ms and 420 ms. It was macOS checking the executable again, after a cache miss in `syspolicyd`.
- Chromium's `MacAppCodeSignClone` caused the miss. At each launch it hard links the main executable into `$TMPDIR/../X/com.tandem.shell.code_sign_clone/`, and removes the link on a clean quit. One run left the executable with 11 links. Any change to the link count changes the file's metadata, and the next exec pays the check. Reproduced without a window: adding or removing one hard link made the next exec take 428 to 434 ms before `main`, every time.
- The clone exists so an update that swaps the bundle while the browser runs cannot break it. Sparkle installs only after tandem quits, so the clone is now off. Off, the link count stayed put and every warm run spent about 11 ms before `main`.

#### CEF start-up

- `cef load framework` is 11 to 17 ms, `cef execute process` under 1 ms.
- `cef app init` is about 50 ms, of which a Time Profiler trace saw 10 ms on the CPU. The rest is waiting on the window server and Launch Services. It must run on the main thread before anything else touches AppKit.
- `cef initialize to ready` is about 48 ms of Chromium's own start-up.
- None of these could move. What could was the time after them.

#### Before the first frame

- AppKit's window restoration ran in `finishLaunching`, before the first frame, every launch. tandem's windows have no restoration class, so it rebuilt nothing. After a run that did not quit cleanly it showed a modal "reopen windows?" alert, which held the launch until answered. It is now off.
- With restoration gone, Chromium's first tasks ran before the run loop's first idle pass, which is when AppKit draws. The window showed later: 318 to 370 ms. The ready hook now draws the window and flushes it to the window server before the run loop starts (`BrowserChrome::draw_now`, `startup first draw`, about 19 ms). That brought it to 250 to 287 ms.
- The menu bar is installed after that draw.
- Every other startup step is small: cookies, agents, the memory logger, prompts, passkeys, the session file, history and settings are each under 2 ms. Imports, the session writer and the history writer already run on threads of their own. Nothing was worth deferring.

#### The first window and its rows

- `window views` is about 53 ms. A Time Profiler trace puts most of it in AppKit's one-time setup for the first window: the title bar's theme frame, the window server window, the toolbar. Placing the first window on its saved frame lays out every view, about 13 ms of CPU, and the first display lays them out again.
- Each tab row looked up its SF Symbols and fonts, and a row asks for three symbols. Both are now cached by name, size and weight (`style::symbol`, `style::font_with`). `sidebar rows` for 30 tabs went from about 17 ms to about 11 ms.
- Loading the symbol catalog on a background thread did not help. In a bare process the first symbol costs 47 ms, but in tandem something earlier in launch has already loaded the catalog.

#### Next

- Each tab row builds about 14 views, and 9 of them stay hidden until hover, loading, sound or an agent: the spinner, the close button, the status, the pulse dot, the speaker and the pinned marker. Building them on first use would shrink `sidebar rows` and both layout passes.
- Place the first window before its rows exist, so the frame change lays out an empty window.

### Main thread

- History writes ran SQLite on the main thread: a transaction for every committed URL and an update for every title. They now go to `HistoryWriter`, one background thread. The file also uses `synchronous = NORMAL`, which is safe with WAL and skips an fsync per commit.
- Every title, favicon and loading report ran a full render: layout of every space, view sync, an animation group and the session capture. Pages send these many times while loading. They now take a cheap path that updates row text, the address and the toolbar, and queues the session save.
- Session saves already ran on a background thread with a debounce. Unchanged.
- Favicons were already decoded once per change. Unchanged.
- Small writes still on the main thread, rare and tiny: zoom levels and `settings.json` when the human changes a setting.
- Command bar history lookups are out of scope here. They are being reworked separately.
- The command bar's fuzzy matcher built its whole scoring table for every row, even rows that could never match, and lowercased each character through the Unicode tables. It now rejects a row that does not hold the pattern in one pass first, uses flat tables and folds ASCII directly. Scores are unchanged. In a debug build, typing 11 keys over 200 tabs and a 100,000 page history went from 640 to 740 ms to 55 to 131 ms, and matching 5000 URLs from 340 to 450 ms to 16 to 18 ms.
- Chromium made the main thread wait on the GPU process each time a page's compositor went, at a tab switch, a close and a split. With a busy WebGL page a tab switch took up to 246 ms. CEF patch `0023` takes the wait away: 0 hangs over 100 ms against 6 in three runs each. See [Ardia's Chromium patches](research/ardia-patches.md).

### Clicks inside apps

Measured 2026-12-08 with `--phases app --live`, release bundles, 3 rounds each, home broadband. GitHub: 5 clicks on rust-lang/rust (Issues, Pull requests, Code, two folders). YouTube: a video from a channel, then three related videos. tandem before routed-link pages stopped loading ahead, then after, then Chrome in the same session as after.

| | Settled p50 | Settled p95 | Address p50 | First change p50 | Click response p50 | Blocking per click |
| --- | --- | --- | --- | --- | --- | --- |
| tandem before | 584 ms | 1803 ms | 34 ms | 51 ms | 24 ms | 3 ms |
| tandem after | 578 ms | 1376 ms | 25 ms | 42 ms | 24 ms | 4 ms |
| Chrome | 566 ms | 686 ms | 22 ms | 36 ms | 24 ms | 5 ms |

- At the median, tandem matches Chrome on these clicks, inside the page. The page's own work, the network and the site's code set the time, not the browser.
- The p95 gap is tandem's first clicks on GitHub in a run, with the address changing after 0.8 to 1.2 s: cold fetches of GitHub's code for that view. One live round per browser is noisy there. Run more rounds before reading the tail.
- Before that change, each GitHub click prefetched the link's document, which the click never used. After, only the first click of the session does. No prerender started on either site in the bench, before or after, so the prerender cost it avoids is not shown here.
- The probe runs in the page. It cannot see time spent before the input reaches the page or after the frame leaves it: tandem's window, its event routing and its compositing. That is the next place to measure if clicks still feel slower than Chrome.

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
- Now `EmbeddedBrowser::create_in` calls `browser_host_create_browser` and returns at once. The browser arrives in `on_after_created`, a few milliseconds later, outside the frame. Commands sent before then queue on the page and run on arrival, in order.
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

The GPU peak and the browser process's 118 MB with nothing loaded are the first things to look at.

### Memory findings

Measured with `just mem-quick` on the six fixture pages, November 2026, CEF 156 on a 24 GB Apple silicon Mac. Every row is 3 runs against a baseline in the same batch, at the default 30 s settle unless it says otherwise. Baselines read 1536 to 1545 MB in total: browser 192 MB, renderers 750 MB, GPU 570 MB, utility 44 MB.

| Change | Total | What moved | Verdict |
| --- | --- | --- | --- |
| Free caches once tandem has been in the background for two minute checks, then every five | -124 MB (-10%), 150 s settle | Browser 224 to 135 MB, GPU 544 to 519 MB | On. See below. |
| `--disable-features=SkiaGraphite` | -99 MB, peak -420 MB | GPU 568 to 275 MB, but every renderer grew 20 to 90 MB | Off. Memory moves into renderers, likely as raster on the CPU instead of the GPU. Chrome ships Graphite for speed. |
| `--js-flags=--max-semi-space-size=4` | -157 MB | All in the app page's renderer, 285 to 120 MB, and only while that tab is hidden | Off. A node run of an allocation heavy loop took 880 to 1340 ms instead of 450 to 530 ms. 8 and 16 MB fall in between. |
| `--js-flags=--optimize-for-size` | -136 MB | The app page's renderer | Off. It trades V8 speed for size everywhere. |
| `--enable-low-end-device-mode` | -202 MB | Renderers, one fewer process | Off. Taken apart in December 2026: nothing in it is a free win. See [low-end mode, part by part](#low-end-mode-part-by-part). |
| `--force-gpu-mem-discardable-limit-mb=64` | -8 MB | Nothing | Noise. |
| `--gpu-rasterization-msaa-sample-count=0` | -14 MB | Nothing | Noise. |
| `--num-raster-threads=1` | -4 MB | Nothing | Noise. |
| `--disable-features=UseDMSAAForTiles` | -7 MB | Nothing | Noise. |
| `--enable-features=ReclaimPrepaintTilesWhenIdle,ReclaimOldPrepaintTiles` | -10 MB | Nothing | Noise. |
| `--enable-features=MemoryPurgeInBackground` | -4 MB | Nothing | Noise. |
| `GrCacheLimitsFeature` with both Graphite image provider limits at 16 MB | -39 MB | Renderers, from the app page's swing. GPU unchanged | Noise. |
| `--disable-features=SpareRendererForSitePerProcess` | 0 MB | Nothing | Noise, measured earlier. |
| `--disable-component-update`, December 21 2026, background run with one data: page, 1 run | -27 to -29 MB | Browser 95 to 68 MB on the everyday Chromium folder, 93 to 64 MB fresh. Nearly all of it is the parsed CRLSet | Off. It stops certificate revocation and Widevine updates. Backport `CRLSetCompactSerials` instead. See [the memory floor](research/memory-floor.md#the-bisect-december-21-2026). |

What the numbers show:

- The browser process grows with the fixtures' pictures. With the app page alone it holds 72 MB, with the photos page alone 141 MB, with all six 192 MB. These are not decoded images, as this list said until December 21 2026. They are the PNG bytes of pictures the fixtures make with `toBlob`, which the browser process holds as blobs, in PartitionAlloc (`vmmap` App-Specific Tag 14). See [what a relief frees](#what-a-relief-frees-december-21-2026).
- A moderate memory pressure notification, sent by hand over DevTools, cut the browser process from 192 to 100 MB in every run, renderers by about 70 MB and the GPU by about 25 MB. A critical one freed less, and never the browser's share.
- The GPU process holds about 540 MB, nearly all for the photos and map pages. No GPU switch that costs nothing moved it.
- Chromium feature names in the framework's strings start with `k`, as in `kSkiaGraphite`. The name to pass drops the `k`. A misspelled feature is ignored without a word, so a variant that changes nothing may be a typo.

#### Against WebKit

Does Chromium cost tandem its memory? `just mem-webkit` loads the `just mem-quick` fixture pages in a bare WebKit host, `apps/tandem-memstat/bench/webkit/`, on the schedule of `just mem-quick --off-screen`. Each page gets its own `WKWebView`, the newest in front, in a 1280 by 820 window off screen. The host adds up its own footprint and that of the `com.apple.WebKit` processes that start with it. It has no chrome, no blocking and no extensions, so it flatters WebKit a little.

Measured on December 21 2026, 3 runs each, one after the other, main at 0f8c5592:

| | WebKit | tandem | Difference |
| --- | --- | --- | --- |
| At 6 tabs | 856 MB (836 to 874) | 1130 MB (1111 to 1193) | -24% |
| Last sample | 870 MB | 1006 MB | -13% |
| Peak | 940 MB | 1691 MB | -44% |

| Role | WebKit | tandem |
| --- | --- | --- |
| Pages | 690 MB, 6 processes | 338 MB, 9 renderers |
| GPU | 133 MB | 639 MB |
| Host, network and other services | 33 MB | 95 MB |

- WebKit is lighter, but not by half. Memory alone does not justify a change of engine, since the agent tools, site compatibility and extensions rest on Chromium.
- tandem's pages are half the size of WebKit's. The gap is the GPU process, about 500 MB more, mostly for the photos and map pages. WebKit keeps far less for the same pages.
- The fixed base is about 60 MB smaller in WebKit.
- tandem's mark falls as the hidden app page's renderer shrinks, which is why its last sample sits closer to WebKit's. See "Low-end mode, part by part".

So the GPU process is the lever worth chasing in Chromium, not the fixed cost.

#### The framework's fixups in every process

Until December 2026 every tandem process held about 12.5 MB that the same process in Chrome did not. A renderer on `about:blank` took 28.1 MB in tandem and 14.0 MB in Chrome. Memory-infra dumps of the same pages counted the same allocators in both, within 1.5 MB, so the extra sat outside Chromium's own accounting.

`vmmap` found it: the CEF framework's `__DATA_CONST`, 12.4 MB dirty in each tandem process and 0 in Chrome's. These are pointers fixed up for the address the framework loads at. macOS can apply them in the kernel as each page comes in, which keeps the pages clean and shared, but dyld only does it while loading a process. tandem opened the framework with `dlopen` from `main`, so dyld applied the fixups itself. Chrome's browser and its renderer helpers link the framework at launch. The app and helper now do too.

To check it in a running tandem, `vmmap <pid> | grep '__DATA_CONST.*Chromium Embedded'` should show 0K dirty. The bundle script refuses a helper that does not link the framework, after one more build, since `build.rs` misses a framework cef-dll-sys downloads in the same build.

Measured on December 1 2026:

| | Before | After |
| --- | --- | --- |
| `about:blank` renderer | 28.1 MB | 15.3 MB (Chrome 14.0 MB) |
| `just mem-quick`, 2 runs, `--hold 75` | 1200 MB (1197 to 1203) | 1050 MB (1037 to 1063) |
| Renderers, 8 | 455 MB | 354 MB |
| Utility | 44 MB | 17 MB |

With `just mem-bench --runs 1 --idle 0`. Before is the run in PR #193, with its median renderer from another run that day. Chrome is from the same batch as each tandem run:

| | tandem before | Chrome | tandem after | Chrome |
| --- | --- | --- | --- | --- |
| 10 tabs | 1521 MB | 1285 MB | 1254 MB, 1227 MB | 1262 MB |
| 30 tabs | 3650 MB | 3022 MB | 3089 MB, 3099 MB | 3044 MB |
| 60 tabs | 6462 MB | 5386 MB | 7672 MB, 5428 MB | 6137 MB |
| Median renderer at 60 | 49 MB | 37 MB | 43 MB, 35 MB | 34 MB |

The first after run at 60 tabs had two renderers at 420 MB and the GPU process at 2.6 GB. The second, tandem alone, had neither: largest renderer 113 MB, GPU 1.2 GB. One run each is not enough to claim a gap at 60 tabs. Run the 3-run suite before the website says anything. tandem's pages are taller, 1280x820 against Chrome's 1280x733. See [the 60 tab outliers](#the-60-tab-outliers) for what the two renderers were.

#### The 60 tab outliers

Checked on December 1 2026 with DevTools probes during 60 tab runs, and dumps of both browsers.

- The 420 MB renderers are the `app` fixture's tabs. Each one peaks at about 400 MB as it opens, in tandem and in Chrome, then falls to about 105 MB once hidden. With two tabs open it fell 18 s after the tab was hidden. With 60 open it can take more than a minute, so the 60 tab mark sometimes catches the newest app tab, app3 or app4, before it falls. A later run caught app4 at 472 MB. Chrome's app tabs had fallen in both its runs, but they peak just as high. It is not a leak.
- Tab visibility is right. At every probe exactly one of 60 tabs was `visible`.
- The 2.6 GB GPU process did not come back in two more runs. In the run that had it, renderers matched the other runs, so the extra 1.4 GB sat in the GPU process alone. It grew while tabs 35 to 50 opened. Membench samples now keep `browser`, `gpu` and `largest_renderer`, so the next one shows when it grew.

Memory-infra dumps of the six quick pages, 85 s after the last tab opened, count the same allocators in both browsers:

| | tandem | Chrome 158 |
| --- | --- | --- |
| GPU process `gpu` | 697 MB | 795 MB |
| Browser process `malloc` | 245 MB | 281 MB |
| `site_storage/blob_storage` | 86 MB | 86 MB |
| Tiles kept by each hidden tab | 20 to 48 MB | 18 to 45 MB |

The blobs are the fixtures' own pictures, made with `toBlob`. Both browsers keep the tiles of a recently hidden tab for a while.

#### Low-end mode, part by part

Measured on December 21 2026, CEF 158, with `just mem-quick`, 3 runs each against a baseline in the same batch. To give one helper type the mode alone, a local branch passed the switch through CEF's `on_before_child_process_launch` for the types in a test flag. Chromium copies the browser's own switch to every renderer and the GPU process, so browser-only low-end needs a CEF patch.

The switch does two things. `base::SysInfo::IsLowEndDevice()` turns true, and `AmountOfTotalPhysicalMemory()` reports 512 MB, with available memory near 0. Much of what changes follows the second, not the first.

| Part | Process | What it trades | Alone |
| --- | --- | --- | --- |
| V8 `--optimize-for-size` | Renderer | Script speed. -136 MB alone, rejected above | `--js-flags` |
| V8 heap sized for a 512 MB device, small semi-space and old space | Renderer | Script speed, and heavy apps may run out of heap | `--js-flags` |
| Fewer saved frames, from 512 MB | Browser | Hidden tabs redraw on return | `--tandem-saved-frames` |
| No spare renderer, likely from available memory near 0 | Browser | The next new page starts its process cold | Needs a CEF patch |
| Decoded image budget 32 MB, staging buffers 8 MB, paint cache 256 KB, canvas fonts 5 | Renderer | Decodes and uploads again | Needs a CEF patch |
| RGBA4444 tiles, from 512 MB | Renderer | Banding | `--enable-rgba-4444-textures` |
| Tile memory capped at 128 MB, from 512 MB | Renderer | Blank tiles on big windows | `--force-gpu-mem-available-mb` |
| Discardable limit 64 MB | Browser | Images purged sooner. -1 MB alone, above | `--tandem-discardable-limit-mb` |
| Skia Ganesh cache 48 MB, smaller program cache | GPU | Ganesh only. tandem runs Graphite | |
| localStorage keys only, session storage purge, no SlopBucket, no NoStatePrefetch or history clusters | Storage, network, browser | Small | |
| `PartialLowEndMode*` features, thread cache multiplier | All | Android and ChromeOS only | |

At the 6 tab mark, 36 s after the last tab opened, and at the last sample, 4 s later:

| Variant | Mark | Last sample | GPU, last |
| --- | --- | --- | --- |
| Baseline | 1366 MB | 999 MB | 570 MB |
| Full low-end mode | 1169 MB, -197 | 958 MB, -41 | 535 MB |
| Renderers only, without `--optimize-for-size` | 1190 MB, -176 | 984 MB, -15 | 565 MB |
| Same, V8 heap set back to 16 MB semi-space and 4 GB old space | 1195 MB, -171 | 991 MB, -8 | 566 MB |
| Same, and `--disable-rgba-4444-textures` | 1207 MB, -159 | 996 MB, -3 | 569 MB |
| GPU process only, other batch | -7 MB | -3 MB | 570 MB |
| Utility only, other batch | -14 MB | -9 MB | 569 MB |
| `--force-gpu-mem-available-mb=128`, other batch | +6 MB | +5 MB | |
| `--enable-rgba-4444-textures`, other batch | +2 MB | +5 MB | |

- Most of the -202 MB is timing. The hidden app page's renderer grows to about 270 MB and falls to about 100 MB 28 to 36 s after the last tab opened, so the mark lands on a cliff. With V8's heap sized for 512 MB it falls at about 9 s and stays. That is the small semi-space trade already rejected above, with a heap cap on top. With V8's heap set back, the growth came back in all three runs, but it fell at 22 to 31 s, before the mark, which is why that row still reads low at the mark.
- What lasts is 41 MB, and only with the whole mode. 35 MB of it is the GPU process. That is fewer saved frames: Chromium keeps `min(5, 2 + RAM / 256 MB)` frames, scaled by free memory. `--tandem-saved-frames` already gives that trade, -102 MB at 1. The rest is one renderer fewer, likely the spare. The renderer parts that do not touch V8 add up to under 10 MB.
- RGBA4444 tiles and the tile cap move nothing on these pages, alone or together. So no visual check was needed.
- Pages likely see the 512 MB too, through `navigator.deviceMemory`, so sites may serve lite pages and tandem would look less like Chrome. Not checked.

Verdict: no part is a new win of 20 MB or more without a speed cost. The lasting share is saved frames, which has its own switch. A follow-up, if ever: a CEF patch to keep the spare renderer off, measured against tab open time.

#### Tab lifecycle and process model, December 2026

Each with `just mem-quick`, against a baseline in the same batch.

| Change | Pages | Total | Verdict |
| --- | --- | --- | --- |
| Freeze every hidden tab with `Page.setWebLifecycleState`, 95 s after the last tab | Six quick pages | 976 to 970 MB | Off. Chromium's purge on freeze frees nothing more than hiding already did. |
| `--process-per-site` | 10 tabs on two sites, `--hold 75`, 2 runs | 999 MB (980 to 1020) to 767 MB (764 to 771), -23% | Not on. Needs a decision, see below. |
| `--enable-features=ProcessPerSiteUpToMainFrameThreshold`, default and threshold 5 | Same | -11 MB, 10 renderers in each | Noise. CEF does not opt in, even with `ProcessPerSiteSkipDevtoolsUsers` off. |
| CEF 158.0.6, official build against official 156.0.31 | Six quick pages, 2 runs | 1234 MB (1194 to 1274) to 1204 MB (1198 to 1211) | Noise. The first tries were blocked: every helper failed to launch, `error_code=1003`. CEF puts its own `--disable-features` on the command line before tandem adds switches, and tandem replaced the list. Since CEF 158 it holds `AperitifHelpers`, so Chromium looked for `Helper (Aperitif)` apps the bundle does not have. tandem now merges into CEF's list. |

`--process-per-site` puts every tab of one site in one renderer: 2 renderers instead of 10, renderers 522 to 329 MB. Different sites stay apart, so site isolation holds. Chrome uses it only for its own pages. The fixture sessions give every tab its own site, so the benchmark does not reward it. It pays off when a person keeps many tabs of one site. What it costs:

- A crashed page, or one the hung page sheet ends, takes every tab of its site with it.
- Tabs of a site share one main thread. A busy hidden tab, or an agent's tab on the same site, can delay input in the tab the human is using.

Freeing more of hidden tabs needs them unloaded: their renderers hold their own DOM, script heap and layout. Since December 2026 human tabs unload after 10 minutes off screen, not 30. A renderer for a mail, video or chat tab holds 150 to 290 MB, so each unload frees about that. The cost is that an unload loses form fields and back history, and the tab loads again when the human opens it. Since December 2026 it keeps the scroll position, see [idle tabs](#idle-tabs).

#### Freeing caches in the background

Once the app has been inactive at two of the minute checks in a row, so one to two minutes away, the shell sends one moderate memory pressure notification through any page's DevTools (`tandem_engine_cef::pressure`, `chrome::relief`). Chromium sends it on to every process. It is what macOS does when memory runs low, done while nobody is looking. It sends again every five checks while the app stays away. The saving below is the fixtures' blobs, and real use does not show it: see [what a relief frees](#what-a-relief-frees-december-21-2026).

Measured against the build before it, with a 150 s settle so the notification falls inside the run: 1137 MB against 1261 MB, ranges 1117 to 1158 MB and 1255 to 1271 MB.

Not yet done:

- `just mem-bench` measures it in its idle phase, where tandem is in the background and frees caches about two minutes in. The saving holds only while tandem is in the background, so say so wherever the number is shown.
- Hidden tabs keep their decoded images. Freeing them would need a renderer level purge that Chromium does not expose.

#### Freeing caches in front

`TANDEM_FRONT_RELIEF_SECS=N`, 10 by default since December 14 2026 and 0 for off, sends the same notification while tandem is in front (`chrome::relief::front`). It fires once there has been no input for N seconds, read with `CGEventSourceSecondsSinceLastEventType`, and no page load or tab switch either. It fires once per quiet stretch, and again every 5 minutes while the stretch lasts.

Measured on December 14 2026 with `just mem-quick --off-screen`, 3 runs alternating, on CEF 158.0.7 with patch 0017:

| Change | Total | What moved | Verdict |
| --- | --- | --- | --- |
| `TANDEM_FRONT_RELIEF_SECS=10` | -77 MB (-7%): 1076 MB (1069 to 1091) against 1153 MB (1150 to 1238) | Browser 167 to 77 MB, GPU 595 to 574 MB. Renderers flat | Win. On by default since December 14 2026. |
| `--tandem-discardable-limit-mb=64` (patch 0017) | -1 MB: 1152 MB (1151 to 1183) | Nothing. Browser still 167 MB | Noise. |

- The discardable limit moved nothing because the browser's 90 MB was never discardable memory. It was the fixtures' blobs. 32 and 128 MB were not measured after 64 MB moved nothing.
- Blank tiles: a fast scroll of the English Wikipedia United States article over DevTools, right after a relief, checkerboarded 157 and 91 frames against 141 to 151 for the baseline. No added blank tiles.
- `just responsiveness-bench`, 3 pairs alternating: tab switch p50 12 to 19 ms against 20 to 21 ms, no hangs. `just instant-bench --phases tabs`, 3 rounds: tab return +0 ms, unloaded return +1 ms. `just scroll-bench`: 0.8% missed refreshes for both. None of these three gives a 10 s quiet stretch, so they show the timer costs nothing, not a switch right after a purge.
- The win holds only for pages that hold blobs. See [what a relief frees](#what-a-relief-frees-december-21-2026).

#### What a relief frees, December 21 2026

On macOS a relief frees one thing that shows: blobs. The fixtures make blobs, real pages mostly do not, so the bench's 90 MB never showed up in real use.

In the everyday memory history of December 16 to 21 2026, 1,697 reliefs ran. 1,657 left the browser process at the same whole megabyte, and none freed 5 MB of it.

What Chromium 158.0.8127.89 does with a moderate notification on macOS, from its source:

- `BlobMemoryController` writes every blob it holds in memory to disk, once they come to 5 MB. At `critical` it does nothing, which is why critical freed less. It listens each time, so later reliefs work too.
- `DiscardableSharedMemoryManager`, which holds decoded images, only trims to half of its 512 MB limit. It is also skipped when the same level comes twice, since `StatefulMemoryPressure` is on. Nothing here comes near 256 MB.
- Pressure is not forwarded to renderers. The GPU process and the network service do get it.
- `SuppressMemoryListeners` masks some listeners, but not the blob controller. Blobs and discardable memory now hear of pressure through the memory coordinator, whose own listener is not masked. The mask is not the cause.

The check, one tab with the photos fixture, 60 pictures, one run each. "Served" loads the same number of pictures over HTTP, with `?served=1`, instead of making them with `toBlob`:

| Build | Pictures | Browser before | Browser after | Written to `blob_storage` |
| --- | --- | --- | --- | --- |
| Release dev bundle | Blobs | 138 MB | 62 MB | 73 MB |
| The same, a second photos tab, second relief | Blobs | 146 MB | 70 MB | 74 MB more |
| The same | Served | 61 MB | 61 MB | 0 |
| The same, `SuppressMemoryListeners` off | Blobs | 141 MB | 65 MB | 73 MB |
| Signed 0.2.7, the background relief | Blobs | 137 MB | 61 MB | 73 MB |

So the notification arrives in both builds, and what it frees equals what lands on disk. No other role moved.

On the six quick pages, 3 runs each, the browser process held 168 MB with blob pictures and no relief. With served pictures it held 72 to 80 MB, relief or not, and four front reliefs freed 0 to 2 MB.

`--disable-features=SuppressMemoryListeners` wins nothing, so it stays off `DISABLED_FEATURES`. December 22 2026, 3 runs each, alternating on the quick loop, MB:

| Run | Variant | Total | Browser | Renderers | GPU | Utility |
| --- | --- | --- | --- | --- | --- | --- |
| `just mem-quick --idle 3` | As shipped | 897 (891 to 902) | 99 | 324 | 451 | 20 |
| | Listeners not suppressed | 875 (875 to 880) | 98 | 309 | 450 | 20 |
| `just mem-everyday`, away 8 min | As shipped | 265 (263 to 265) | 90 | 103 | 51 | 20 |
| | Listeners not suppressed | 264 (263 to 268) | 92 | 102 | 51 | 20 |

- The 22 MB on the quick loop is all in renderers, which on macOS never hear the notification, so it can't come from the switch. The app page's renderer swings by more than that between runs.
- On the quick loop the background relief took the browser from 161 to 189 MB down to 72 to 99 MB in both variants.
- On the everyday run all 12 background reliefs changed the browser by 0 to 1 MB, as in the history.
- The switch won nothing, so its cost to tab switching and scrolling was not measured.

Recommendation: remove both reliefs. They run every five minutes while tandem is away and free nothing people have. What removing them costs is on the fixtures only, where tandem would read about 90 MB higher. That number was never a saving for people, so comparisons with other browsers are fairer without it. The human decides.

#### Hidden tab relief, December 21 2026

A full garbage collection in each tab hidden for 10 or 30 s, sent through the tab's DevTools, saved nothing: renderers -5 MB, browser +28 MB for the sessions, total +23 to +28 MB on `just mem-quick --off-screen --hold 75`, 3 runs. Loss, not shipped. On macOS a moderate pressure notification never reaches a renderer, since Chromium forwards it only on Android, CastOS and Fuchsia, so neither front nor background relief frees a renderer's own caches. A per-renderer signal needs a CEF patch. See [hidden tab relief](research/hidden-tab-relief.md).

#### The back/forward cache

Chromium keeps up to six pages per tab in its back/forward cache for ten minutes, so going back is instant. A cached page is frozen, but it keeps its renderer, its script heap and the tiles of its last frame on the GPU. Since December 2026 tandem keeps two pages per tab (`BackForwardCacheSize:cache_size/2`, in `switches::ENABLED_FEATURES`). Going back once or twice stays instant. Going back three or more pages loads the page again, from the HTTP cache where it can.

The quick loop opens each page in its own tab and never navigates, so it cannot see this. Measured instead with one tab that loads the article fixture, then goes to the app, feed, photos, map and forum fixtures 10 s apart, each on its own site, measured 45 s after the last. A background launch with `--remote-debugging-port`, driven by `Page.navigate`, 3 runs each, alternating:

| | Total | Renderers | GPU |
| --- | --- | --- | --- |
| Six pages kept, Chromium's default | 1163 MB (1151 to 1185) | 7, 305 MB | 636 MB |
| Two pages kept | 884 MB (882 to 885) | 4, 108 MB | 573 MB |

That is -279 MB, -24%. The release bundle with the limit built in read 890 MB on the same walk. On `just mem-quick --hold 75`, it read 975 MB against 967 MB for the build before it, ranges 965 to 985 and 963 to 971: noise, as the quick loop never navigates. One page kept read 744 MB, but then going back twice reloads. The map fixture's WebGL makes the GPU share large, so expect less on most real pages. Two tabs that each visit three sites keep two cached pages each, so the limit is per tab. Checked by marking each page's `window` and going back: with two kept, the first two steps back found the mark, the third did not.

Also measured, and not shipped:

| Change | What it did | Verdict |
| --- | --- | --- |
| `BackForwardCacheTimeToLiveControl:time_to_live_seconds/N`, 20 to 120 s | Frees every cached page N seconds after it is left: 1163 to about 260 MB on the walk above | Off. Going back after reading a page for a few minutes, such as to a feed, would load it again and lose its place. |
| `--disable-features=BackForwardCache` | Same as a short lifetime, at once | Off, for the same reason. |

#### Hidden tabs, the GPU and the media process, December 2026

Read from memory-infra dumps (`Tracing.requestMemoryDump` over DevTools) of the six quick pages in a background launch.

- The GPU process held 437 MB 85 s after the last tab. `iosurface` was 245 MB: one shared image client per renderer, plus 48 MB for the display. The front tab held its tiles, and each of the five hidden tabs still held its last frame, 20 to 53 MB each, which makes switching back to it instant. `gpu/angle/metal` reported 410 MB, but it counts the same surfaces again, and fell with them.
- Chromium keeps a hidden tab's last frame for minutes. A moderate pressure notification freed one hidden tab's frame, 20 MB, not all five. Only the oldest one had gone 5 minutes in. `ScalableFrameEviction`, `EvictionUnlocksResources` and `HideDelegatedFrameHostMac`, turned on or off, changed nothing, within 10 MB. No switch or CEF call frees one tab's frame, so freeing them while tandem is in front would cost instant tab switches anyway. Not pursued. Hidden tabs unload after 10 minutes, which frees their frame with them.
- Since December 14 2026, CEF patch 0017 adds `--tandem-saved-frames=N` and `--tandem-frame-cull-secs=N`, which set how many tabs keep their last frame and how soon a hidden one lets it go. It also adds `--tandem-discardable-limit-mb=N` for the browser's discardable memory. Without them nothing changes. Measured on `just mem-quick --off-screen`, 6 tabs, 3 runs each against a baseline in the same batch, CEF 158:

| Switch | Total | What moved | Feel | Verdict |
| --- | --- | --- | --- | --- |
| `--tandem-saved-frames=1` | -102 MB (-9%): 1050 MB, 1045 to 1058, against 1151, 1143 to 1251 | GPU 594 to 491 MB | Tab return 2 ms p50, 5 ms p95, against 3 and 88 ms, 3 rounds. Blank flash not measured, see below | Behind the switch. The human decides. |
| `--tandem-saved-frames=2` | -57 MB (-5%): 1095 MB, 1094 to 1114 | GPU 594 to 532 MB | Not measured apart | Behind the switch. |
| `--tandem-saved-frames=3` | +13 MB | Nothing | | Noise. |
| `--tandem-frame-cull-secs=30`, 75 s settle | -94 MB (-9%): 904 MB, 900 to 913, against 998, 973 to 1007 | GPU 471 to 372 MB | Not measured apart | Behind the switch. The human decides. |
| `--tandem-frame-cull-secs=60`, 75 s settle | -13 MB | Nothing | | Noise at this settle. The oldest hidden tab was only about 80 s away. |

- The saving is well short of the 363 MB of IOSurface the GPU process held. Most of it is not hidden tabs' frames on these pages.
- `TANDEM_ONE_LIVE_PAGE` already unloads quiet hidden tabs after 120 s. So in real use the switches matter mostly in the first two minutes and for the tab left last. `mem-quick` holds 30 s, so it reads high.
- The instant benchmark's `tab return` times the page's first animation frame after it turns visible. That frame runs at once whether or not the GPU kept the tab's last frame, so it cannot show a blank. A probe of the page view's layers from the browser process cannot see it either: Chromium draws the page in the GPU process and the browser shows it through a `CALayerHost`. Whether a switch to a tab with no saved frame flashes blank needs a human eye or a capture of the window.
- `TANDEM_LIVE_TAB_FRAME`, off by default, covers a loaded tab brought back with the picture taken as it hid, until the page tells the browser it drew a frame after turning visible. It worked in the instant benchmark: the cover lifted after about 130 ms. It hides a blank if there is one, but it also shows a picture over a live page that would have shown at once.

- The GPU process peaks while pages load and raster, then falls: 620 MB at 60 s, 438 MB at 180 s, in the same run. The human's live session read 544 MB after a 1057 MB peak. A peak is not resident memory.
- The 60 MB media process is Chromium's Widevine CDM. It starts only when a page creates `MediaKeys`, and exits within 5 s once no page holds them. A page left in the back/forward cache still holds them, and with it the CDM, for up to ten minutes. In a live session, a tab such as Spotify that sets up DRM on load keeps it alive while it is open. Chrome does the same. Nothing to change in tandem beyond the cache limit above.
- Extra renderers beyond one per tab are cross-site frames, the spare renderer (about 13 MB) and pages in the back/forward cache. With the helper extension off, no renderer ran with `--extension-process`.

#### What the rest of the GPU process holds, December 2026

Measured on December 14 2026 on a release bundle against CEF with patch 0017, `--tandem-saved-frames=1`, so no hidden tab keeps its last frame. Memory-infra dumps 40 s after launch, with tabs 1 s apart in the background, one run each: the six quick pages, then each page alone. `just mem-quick` read the GPU process at 489 MB on this setup (range 1048 to 1069 MB in total), against 591 MB without the switch.

| Owner | MB | How we know |
| --- | --- | --- |
| The front tab's tiles | 67 | Its shared image client, 12 tiles of 5.6 MB. The same 67 MB for the article and forum pages alone, 62 for photos, 34 for news, 99 for the app. |
| The hidden map page's WebGL drawing buffers | 88 | Its client: four 22 MB buffers, kept while hidden. With the map page in front, the front client read 132 MB. |
| The map page's Metal resources in ANGLE | about 280 | `gpu/angle/metal` read 356 MB for the map page alone, 77 MB for the forum page alone. `ioaccelerator` 75 against 15. The page uploads 64 MB of textures. |
| ANGLE and Metal for any page | about 75 | `gpu/angle/metal` and `ioaccelerator` for a light page alone. |
| Window buffers | 66, not resident off screen | `gpu/viz_buffer_queue`: three 22 MB buffers. Resident IOSurface for one page matched its tiles alone, so off screen windows never touch them. On screen they count. |
| Malloc, Dawn, Skia, shared memory | about 60 | 26, 8, 5 and 20 MB. |

- So nearly half the GPU process on the fixtures is the one WebGL page, and almost all of it stays while the page is hidden. The textures belong to the page, so only losing the WebGL context or unloading the tab frees them. Hidden tabs unload after 10 minutes.
- The photos page holds no more than a text page in the GPU process. Its decoded images do not show in the GPU process. Skia and Dawn caches are under 15 MB together.
- `gpu/angle/metal` counts IOSurfaces that ANGLE wraps as well, so it overlaps `iosurface`. Read it as differences between runs, not a share of the total.

| Switch, on top of `--tandem-saved-frames=1` | Total | Range | Verdict |
| --- | --- | --- | --- |
| None (baseline) | 1062 MB | 1048 to 1069 | |
| `--enable-features=GraphiteVizMemoryAssistant` | -2 MB | 1051 to 1061 | Noise. |
| `--disable-accelerated-2d-canvas` | -19 MB, GPU -20, renderers +15 | 1042 to 1057 | Noise, and canvas moves to the CPU. Peak fell 186 MB. |
| `--enable-features=ANGLEPurgeableBufferPool` | 0 MB, GPU 494 against 494 | 1048 to 1073 | Noise. One dump showed the hidden map page's buffers 88 to 66 MB, but the 3 runs did not. |
| `--enable-features=ClearCanvasResourcesInBackground` | +5 MB | 1040 to 1081 | Noise. GPU 497 against 494. |
| `--enable-features=VizBufferQueueDiscardOnVisibilityChange` | 0 MB | 1037 to 1068 | Noise here, since off screen window buffers are not resident anyway. It may matter on screen when the window hides. Not measured. |
| `--enable-features=ReclaimPrepaintTilesWhenIdle` | -10 MB, GPU unchanged | 1043 to 1049 | Noise. |

The last four ran in a second batch with its own baseline, 1041 to 1055 MB. No switch freed GPU memory without a cost, so no feel check ran.

A hidden WebGL page keeps all its drawing buffers. A CEF patch could drop them while the page is hidden: in `third_party/blink/renderer/platform/graphics/gpu/drawing_buffer.cc`, have `DrawingBuffer::SetIsInHiddenPage(true)` also free the back buffer and the recycled color buffers, behind a switch, and allocate again on the first draw after show. That is up to 66 of the 88 MB per hidden WebGL tab here. The cost is one allocation on the first frame after a tab switch. Not built.

#### Renderers by site, December 2026

With the sites each renderer hosts, measured on December 4 2026 on a release bundle, `--hold 75`.

The six quick fixtures, 2 runs, 944 MB in total (935 to 954): browser 185 MB, renderers 294 MB, GPU 448 MB.

| Site | Now | Peak |
| --- | --- | --- |
| `app.localhost`, web app | 101 to 106 MB | 216 to 280 MB |
| `wiki.localhost`, long article | 70 to 72 MB | 128 to 130 MB |
| `forum.localhost`, `news.localhost` | 30 to 32 MB | 36 to 99 MB |
| `photos.localhost` | 25 to 28 MB | 333 to 353 MB |
| `maps.localhost`, WebGL | 19 to 20 MB | 91 to 95 MB |

The ten live pages in `bench/pages.txt` with `just mem-quick --pages`, 3 runs, 1109 to 1241 MB in total: renderers 820 to 884 MB across 12 or 13 processes, GPU 147 to 213 MB, browser 93 to 135 MB.

| Site | Now | Peak |
| --- | --- | --- |
| `youtube.com`, a video page | 154 to 192 MB | 266 to 269 MB |
| `theverge.com` | 103 to 131 MB | 168 to 224 MB |
| `github.com` | 78 to 95 MB | 94 to 117 MB |
| `bbc.co.uk`, from `bbc.com/news` | 91 to 92 MB | 138 to 142 MB |
| `reddit.com` | 77 to 82 MB | 104 to 117 MB |
| `stackoverflow.com` | 70 to 74 MB | 100 to 106 MB |
| `google.com`, Maps | 53 to 67 MB | 111 to 130 MB |
| `wikipedia.org` | 56 MB | 78 MB |
| `mozilla.org` | 43 MB | 54 MB |
| Frames only, `google.com` | 34 MB | 82 MB |

The first two runs kept five processes and eight, so the last three rows come from the third run alone.

What it shows:

- On live pages renderers are three quarters of the total, and two sites hold a third of them: a video page and an ad heavy news site. On the fixtures, the GPU process is the largest single process, from the photos and map pages.
- Peaks are far above what a renderer holds a minute later. `photos.localhost` peaks at 350 MB while it decodes and falls to 27 MB once hidden. A peak in `just mem-history` says what a site cost at its worst, not what it holds.
- Cross-site frames cost whole renderers. A renderer that only runs Google frames held 34 MB and peaked at 82 MB, even with built-in blocking on. Two more small renderers, 15 and 20 MB, were left out of the twelve kept processes, likely frames or `news.ycombinator.com`, and one is the 12 MB spare.
- The human's everyday tandem, read on December 4 2026, ran a build from before history. It held 1674 MB: renderers 1252 MB across 9, one renderer at 297 MB that had peaked at 1704 MB, and the GPU at 156 MB after a 1057 MB peak. Which site that renderer was is unknown until a build with sites runs. Then `just mem-history` names it.

Ideas to try, in order of what they might save:

1. Unload by size. Done for memory pressure, see [idle tabs](#idle-tabs). A budget for tandem's own total, with no pressure, is not done.
2. Find the 1.7 GB renderer. Run a build with sites for a day and read `just mem-history`. If one site's renderer grows through a session, it is a leak in that page or in tandem's injected scripts, such as tailors or the helper scripts, and worth a DevTools heap snapshot. Waits on a day of real use.
3. Block more third-party frames. Checked, nothing to block. See below.
4. Pause hidden video. Checked, nothing to pause. See below.
5. Space out loads. Checked, already done for restore. See below.

Checked on December 4 2026 with the ten live pages in a background launch on a fresh profile, built-in blocking on, read over DevTools 45 s after the last tab:

- Three cross-site frames ran in renderers of their own, and none was an ad. Two were reCAPTCHA (`google.com/recaptcha`), on `theverge.com` and on Reddit's bot check. The third was YouTube's passive sign-in check on `accounts.google.com`. Both reCAPTCHA frames share the one `google.com` frame renderer, the 34 MB one above. Blocking them would break forms and sign-in, so they stay. Built-in blocking already stops the ad frames.
- The YouTube tab's video was paused at 0 s while hidden, as Chromium does not autoplay a hidden tab. Its renderer's 150 to 190 MB is the page itself: 93 MB of JavaScript heap with no video playing. A hidden tab that plays sound never unloads by design, and the page holds its heap whether the video plays or not. So pausing hidden video would free little. Not checked: a muted video left playing in a hidden tab. What frees a big page is unloading it, which [idea 1](#idle-tabs) does sooner under pressure.
- JavaScript heap by page: YouTube 93 MB, The Verge 33 MB with 5400 nodes, GitHub 19 MB, Reddit 18 MB, Stack Overflow 14 MB, BBC 8 MB, Wikipedia 6 MB, the rest under 5 MB. Renderers hold 2 to 4 times their heap, in DOM, layout, images and code.
- On launch only the active tab loads, and other tabs load when first shown, so restored tabs never stack their peaks. Only URLs given at launch open at once, which people rarely do. Not worth pacing.
- Three sites ran service workers: Reddit, YouTube and The Verge, whose worker is named `ad-block-service-worker.js`. They run in the site's own renderer.

#### Utilities and fixed per-process cost, December 2026

Measured on December 14 2026, release bundle, background launches on fresh profiles. The quick loop runs two utilities, network (11 to 12 MB) and storage (6 MB), 21 MB in all. The human's everyday app ran 55 MB in four: network 29, storage 8, audio 8 and video capture 11.

- Audio and video capture start the first time any page calls `navigator.mediaDevices.enumerateDevices()`. Google pages do this. In the everyday app both started 17 s after a `google.com` renderer.
- Neither exits again, even after the page closes. Chromium's `MediaDevicesManager` starts device monitoring on the first enumeration, and on macOS that holds an audio device listener and a devices changed observer on the video capture service. Monitoring stops only at shutdown, so the video capture service's 5 s idle exit never fires. Chrome does the same.
- A page that only plays audio, through `AudioContext`, starts the audio service alone, and it stays too. The audio service has no idle exit at all.

One page that enumerates devices, then closes, 2 runs each. Browser plus utilities, 15 s after the close:

| Variant | Browser + utilities | Utilities | Verdict |
| --- | --- | --- | --- |
| As shipped | 127 MB | network, storage, audio 10, video capture 12 | |
| `--disable-features=AudioServiceOutOfProcess` | 120 to 121 MB, -7 MB | no audio process | Off. Saves one process only once a page touches audio, and an audio driver crash or hang then takes the browser with it. |
| `--enable-features=RunVideoCaptureServiceInBrowserProcess` | | | Off. The shell exited as soon as the page enumerated devices, in both runs. |

Chromium already has half of a fix, off by default: `ReleaseVideoSourceProviderIfNotInUse` drops the connection to the video capture service a while after the last `devicechange` listener goes and nothing captures, and the service exits 5 s later. `TANDEM_RELEASE_VIDEO_CAPTURE` turns it on with a 10 s wait, on by default since December 14 2026 (`video_capture_release.rs`). One run each:

| Case | As shipped | Flag on |
| --- | --- | --- |
| A page that listens for `devicechange` closes | Video capture stays | It exits 10 to 16 s later. Browser plus utilities 127 to 110 MB, -15 to -18 MB |
| Enumerate again after it exited | | It starts again and lists the same devices |
| A `devicechange` page held open | Stays | Stays, so device changes still reach the page |
| A page that only enumerates, then closes | Stays | Stays. Chromium starts the timer only when a listener or a capture goes |
| `just mem-quick`, 3 runs | 1156 MB (1141 to 1184) | 1153 MB (1145 to 1154), noise. No fixture uses media devices |

The cost: the next enumeration after an exit relaunches the process. No page in the probe waited visibly for it.

CEF patch 0018 adds `--tandem-release-video-after-enumeration`: an enumeration starts the same timer, so a page that only enumerates releases video capture as well. `TANDEM_RELEASE_VIDEO_AFTER_ENUMERATION` passes it, on by default since December 15 2026. Measured December 15 2026 on a background instance, a localhost page that enumerates, leaves after 3 s, and enumerates again from the next page 35 s later. 2 runs each:

| Time | Flag off | Flag on |
| --- | --- | --- |
| 8 s | video capture 12 MB | video capture 12 MB |
| 30 s | video capture 12 MB | gone, -12 MB |
| 42 s, after the second enumeration | video capture 12 MB | back, 12 MB, the same 9 devices listed |
| 75 s | video capture 11 MB | gone again |

An `AudioContext` played as before with the flag on, and again after video capture had exited. No camera capture was tried, since it asks macOS for access on the human's screen. Chromium starts the timer only when nothing captures and no page listens for `devicechange`, so neither changes.

The audio service, about 10 MB, still stays. Tried in the same patch and dropped: a mojo idle handler on the browser's audio service connection, as video capture has, with the service's ML model pipe left out of the idle count. Both services then exited and came back. But with idle tracking on, even with a timeout of 100,000 s, no `AudioContext` ever started: `resume()` never settled. Something in the stream path does not work with idle tracking. Finding it needs a build that logs.

Also checked:

| Change | Total, `just mem-quick`, 3 runs | Verdict |
| --- | --- | --- |
| `--disable-stack-profiler` | 1148 MB (1134 to 1179) against 1141 MB (1137 to 1152) | Noise. Chromium treats a CEF build as a local build, so its stack sampling profiler runs in the browser, GPU and network processes. It costs nothing measurable. |

- The two frames-only renderers on the quick loop, `ads.localhost` and `tracker.localhost`, 18 MB each, are the benchmark's own doing. It turns tandem's blocking off on fixture pages for fairness, see [the quick loop](#the-quick-loop). On the ten live pages with blocking on, the only cross-site frames left in renderers of their own were reCAPTCHA (2) and its challenge frame, and `accounts.google.com`, as on December 4. Nothing more to block.
- Renderer sharing was not measured again. Patch 0011's capped sharing is the safe middle ground, and since quiet background tabs unload after 120 s it saves about 2% over a day. See `docs/research/instant-everything/safe-renderer-sharing.md`. `--renderer-process-limit` cannot put two sites in one process under site isolation, so on six tabs of six sites it saves nothing.

#### Overnight memory round, December 14 2026

Every lever from one night, on the six quick fixtures unless it says otherwise. Each sits behind a switch or flag, off by default. The rows in the sections above have the detail.

| Lever | Saved | Feel | Verdict |
| --- | --- | --- | --- |
| `--tandem-saved-frames=1`, CEF patch 0017 | -102 MB, 1050 (1045 to 1058) against 1151 (1143 to 1251). All GPU | Tab return p50 2 ms against 3 ms. A blank flash on switch cannot be measured by a bench | Win, needs a human look at switching |
| `--tandem-saved-frames=2` | -57 MB | Not measured apart | Behind the switch |
| `--tandem-frame-cull-secs=30`, 75 s hold | -94 MB | Not measured apart | Behind the switch |
| `TANDEM_LIVE_TAB_FRAME` | 0 | Covers an evicted tab with its last frame for about 130 ms | Pair with saved frames if a flash shows |
| `TANDEM_FRONT_RELIEF_SECS=10` | -77 MB, browser 167 to 77 MB | No blank tiles added, tab switch and scroll level | Win, on by default |
| `--tandem-discardable-limit-mb=64` | -1 MB | | Noise. Renderers keep their images locked |
| `TANDEM_RELEASE_VIDEO_CAPTURE` | 15 to 18 MB once a media page closes, 0 on fixtures | Restarts cleanly | On by default |
| Unload sooner (2 to 5 min, 60 s, keep frequent tabs) | Saves memory only by reloading tabs people return to | | Keep today's rules |
| GPU switches on the rest (seven tried) | Noise | | Off |
| Ad and tracker frames | 36 MB on fixtures, 0 for people | | Benchmark artefact |

Saved frames and front relief together, 3 runs each against a baseline in the same batch: 1000 MB (994 to 1005) against 1159 MB (1153 to 1230), -159 MB, -14%. Browser 76 MB, renderers 341 MB, GPU 495 MB, utility 21 MB.

What is left:

- GPU, 495 MB. The WebGL map page holds about 370 MB of it, drawing buffers and textures it keeps while hidden. Only losing its context or unloading the tab frees that. The front tab's tiles are 67 MB and ANGLE's base cost about 75 MB.
- Renderers, 341 MB. The app page's script heap and the article's DOM. Only unloading frees them, and quiet tabs already unload after 120 s.
- 36 MB of the total is the two ad frames that blocking stops for people.

Half of today's total is not reachable on these fixtures without unloading tabs people come back to, or dropping a hidden WebGL page's context, which reloads it on return.

#### Fewer processes, December 21 2026

Every Chromium process carries a base cost of its own. These switches fold a service into the browser process, so one base goes. Measured on December 21 2026 on a release dev bundle, CEF 158.0.7, with `just mem-quick` and the feature names checked in the framework's strings. 3 runs each against a baseline in the same batch.

One light page, the forum fixture, which shows the fixed cost without the GPU's tile swings:

| Variant | Total | Range | What moved | Verdict |
| --- | --- | --- | --- | --- |
| As shipped | 391 MB | 390 to 394 | Browser 61, GPU 187, utility 19 | |
| `--enable-features=NetworkServiceInProcess2` | 381 MB, -10 MB (-3%) | 379 to 382 | Utility 19 to 6, browser +2 | Finding. Unsandboxes the network stack |
| `--in-process-gpu` | 362 MB, -29 MB (-7%) | 360 to 362 | No GPU process, browser 230 | Finding. Unsandboxes the GPU stack |
| Both | 349 MB, -41 MB (-11%) | 349 to 362 | | Finding |

On the six quick fixtures the same variants read 1294, 1349 and 1162 MB against 1372 MB, but the baseline alone ran 1190 to 1378 MB, so only the utility's 21 to 7 MB stands out of the noise there.

- Storage in process cannot be tried. CEF 158 has no `StorageServiceOutOfProcess` feature, so the storage service always runs on its own.
- Audio in process is the row in "Utilities and fixed per-process cost" above: -7 MB, and only once a page has touched audio. The quick loop never starts the audio service.
- The spare renderer and renderer process limits were measured before and were left out.

Pages work the same either way. In one background run each, as shipped, network in process and GPU in process all drew and read back WebGL on ANGLE's Metal renderer, kept the map fixture's WebGL context, played the video fixture, and scrolled the article at 242 frames in 2 s. Neither crashed. `just sandbox-check` with each switch showed the cost: the service's helper is gone, and the browser process that now holds it may read and write the home folder and run programs. Every helper left still refused all four probes.

What each costs:

- The browser process is never sandboxed on macOS. The network service runs in Chromium's network sandbox and the GPU process in the GPU sandbox. In the browser process, a bug in HTTP, TLS, QUIC, cookie or cache parsing, or in ANGLE, Metal, Skia, Dawn or a driver, runs with the browser's rights: every file in the home folder, the keychain items tandem holds, and running programs. Those two are the processes that parse the most untrusted input after the renderer.
- Crash isolation goes. Today a network or GPU crash restarts that one process and pages carry on. In process, it ends the app and every tab with it.
- A GPU or driver hang stalls the browser's own threads, so the window and tab strip freeze with the page.
- `--in-process-gpu` is a debugging switch in Chromium. Chrome never ships it on macOS, and no one tests it with Graphite.

The saving is real, a base of about 10 MB for the network process and about 29 MB for the GPU process, but it weakens the sandbox, so none of these is a candidate. No flag was added.

### Energy findings

**Pre-release.** These numbers are for finding waste, not for claims. Nothing about tandem's energy or battery goes on the website, in release notes or anywhere public until both are done:

- GPU and display energy are measured, for the whole machine, not only the CPU's share per process. `powermetrics`, or battery drain over an hour on the same pages in each browser.
- The scenarios have run on real sites: real pages, a real video service with the codec each browser got, and a real news site, with tandem's ad blocking both on and off.

First baseline on December 5 2026, kept in `apps/tandem-memstat/bench/results/energy/`. M4 Pro, on power, other agents working on the same Mac. CPU energy of the whole tree, median of 3 runs, in milliwatts:

| Scenario | tandem | Chrome 158 | Chrome / tandem | Every tandem run below every Chrome run |
| --- | --- | --- | --- | --- |
| idle, 20 tabs | 6.8 | 44.5 | 6.5x | yes |
| background, minimized | 2.2 | 23.1 | 10x | no, ranges overlap |
| video | 67.2 | 104.7 | 1.6x | yes |
| scroll | 17.5 | 39.8 | 2.3x | yes |
| news | 2.7 | 4.6 | 1.7x | yes |

What it says:

- At idle, Chrome wakes the Mac about 180 times a second, tandem about 25. 127 of Chrome's are its GPU process, against 1 to 3 in tandem. One Chrome renderer also spent 30 to 40 mW where tandem's busiest spent 6. Both pages reported `visible` and the other 19 `hidden`, so neither painted more tabs. Which page that renderer ran is not traced yet.
- While a page is busy, the page's own work costs about the same in both: video, scrolling and the news page put renderers and the GPU process within a few milliwatts, with the same wakeups. Both are Chromium. Most of the gap there is Chrome's browser process, about 20 mW in many runs against under 1 mW in tandem. On a fresh profile Chrome runs its own background work, such as component updates. A long used profile may differ.
- Minimized, both are near zero most of the time. Two of Chrome's three runs had its browser process at 21 and 26 mW, which is the same background work. One run was 2.1 mW, below tandem's highest, so no claim.
- In tandem, video took more CPU time than in Chrome, 38% against 34% of a core, at less energy. Where each one's threads ran, on efficiency or performance cores, is not measured.

What it does not say:

- It is CPU energy only. GPU, display and window server energy are in no process's count. Chrome's 127 GPU wakeups a second at idle suggest it draws more there too, but a battery claim needs the whole machine: `powermetrics`, or battery drain over an hour on the same pages.
- Fixture pages, one Mac, timers in hidden tabs not throttled. Confirm on live sites before a public claim, and keep the memory benchmark's rule: claim a gap only where tandem's worst run beats Chrome's best.

#### tandem's own wakeups

An audit of every timer and poll in the shell, the broker, the MCP server, the engine and the chrome. While nothing happens, tandem's own code wakes for:

| What | How often | Since December 2026 |
| --- | --- | --- |
| Hang watch | Every second, for as long as tandem ran, pinging each visible tab's renderer | Only while a watched page's window is on screen. Every 5 s while none is. Its thread stops with no visible page. |
| Idle tab unloading, live counts, cache relief, resource sample | Once a minute, one thread | Unchanged |
| Memory sampler and history | Once a minute, its own thread | Unchanged |
| Telemetry sender | Once a minute | Unchanged, with a test that it stays so |
| Tailors folder check | Every 3 s, only with `TANDEM_TAILORS=1` | Unchanged. Worth a file watcher before tailors ship. |

Everything else, such as the agent polls, the scroll watch and the session writer, runs only while an agent acts or something changed. The three minute timers come to 0.05 wakeups a second, too few to be worth merging.

The hang watch was the one waste: a minimized, covered or sleeping tandem woke its browser process and its front renderer every second. Measured on the baseline, the fixed build against the same code without the fix: minimized, 1.9 against 2.6 wakeups a second in the browser process and 9.6 against 10.4 in renderers. The whole tree woke 14.0 against 14.8 times a second, about 5% fewer. Energy did not move beyond the range between runs, so the gain is small. It stays in, since it removes work nobody sees. `hang_watch` tests hold its tick at no less than 1 s on screen and 5 s off screen.

#### Visibility in every case

Chromium throttles a hidden page's timers and stops it painting, so a browser's energy depends on telling Chromium which pages are on screen. Checked with the fixture pages' `/__visible` reports:

- A tab switch: tandem hides the old tab and shows the new one itself (`LivePage::set_hidden`). Every run had exactly one page visible.
- A minimized window: tandem's page goes `hidden`, through Chromium's own occlusion tracking. tandem tells Chromium nothing itself. With `--disable-backgrounding-occluded-windows`, which turns occlusion tracking off, tandem's minimized page stays `visible` and keeps painting. Chrome hides it either way. tandem as it ships is right, but only because of occlusion tracking. Telling Chromium on minimize and on restore would make it right in every case. Not done yet.
- A covered window: Chromium hides tandem's page, as it does Chrome's. Chrome, though, leaves every tab opened into a covered window `visible`, the bug in [comparing browsers](#fairness). tandem does not.
- A window far off screen: the page stays `visible`, and minimizing it changes nothing, in both browsers. The benchmark moves a window on screen behind other apps before minimizing it.
- A tab opened into a window already minimized: its page reports `visible` and stays so, painting where nobody sees it. Seen in two benchmark runs whose last launch tab opened after the minimize. An agent opening a tab in a minimized tandem would do the same. The benchmark now waits 15 s after the last tab before it minimizes. Telling Chromium on minimize, as above, would fix both.
- Hidden tab throttling: tandem passes no switch that changes it, so it gets Chromium's defaults, including intensive throttling after 5 minutes hidden.
#### The request path, December 2026

Built-in blocking puts tandem's code on every subresource request: CEF asks each tab's request handler on the browser's IO thread, and the handler asks the filter. Agent tabs also turn on DevTools `Network` events, to tell when a page settles. Measured on December 4 2026 on a release bundle, background launches on fresh profiles, with a build that could leave the handler out.

The variants:

- **On**: blocking on, as shipped.
- **Off**: the settings switch off. The handler still runs and asks the filter, which says no before matching.
- **No hook**: the handler returns at once, so no tandem code runs per request.

CEF itself routes every request of a browser through its own proxy, whether or not a handler answers (`CefRequestHandler::GetResourceRequestHandler`, falling back to the request context's). No variant removes that hop, and only a patched CEF could. So what tandem can take out is its own call, which is what these variants compare.

Page loads, `what=page load` on the ten live pages and the six fixtures, each page in front for 8 s in turn, 4 launches per variant, interleaved. Medians in ms:

| Page | Commit on | Off | No hook | Load on | Off | No hook |
| --- | --- | --- | --- | --- | --- | --- |
| `en.wikipedia.org` | 66 | 76 | 67 | 237 | 271 | 230 |
| `github.com` | 669 | 517 | 476 | 948 | 739 | 680 |
| `developer.mozilla.org` | 55 | 40 | 94 | 119 | 101 | 156 |
| `www.youtube.com` | 141 | 124 | 169 | 4614 | 2442 | 3409 |
| `www.bbc.com` | 71 | 67 | 77 | 291 | 350 | 317 |
| `www.reddit.com` | 46 | 37 | 39 | 52 | 43 | 45 |
| `stackoverflow.com` | 61 | 59 | 55 | 940 | 156 | 151 |
| `news.ycombinator.com` | 520 | 535 | 476 | 839 | 837 | 1310 |
| `www.theverge.com` | 54 | 44 | 702 | 2110 | 786 | 2038 |
| Google Maps, a consent page here | 691 | 192 | 231 | 845 | 336 | 957 |
| Six fixtures | 6 to 8 | 6 to 11 | 6 to 7 | 32 to 473 | 38 to 450 | 31 to 471 |

The gaps follow single slow runs, not the variant. GitHub's commit read 150 ms slower with blocking on in all 4 runs, so it was measured again with 6 launches per variant on three pages:

| Page | Commit on | Off | No hook | Load on | Off | No hook |
| --- | --- | --- | --- | --- | --- | --- |
| `github.com` | 518 | 528 | 499 | 749 | 708 | 717 |
| `stackoverflow.com` | 52 | 56 | 59 | 216 | 226 | 219 |
| `www.theverge.com` | 42 | 44 | 40 | 1474 | 960 | 1022 |

Commits match within noise. The Verge's load end with blocking on is either 0.55 to 0.67 s or 2.3 s, 3 runs each, against 0.86 to 1.7 s without. Its commit is the same, so the page shows as soon. The load ends at a different time because the page acts differently when its ads are blocked.

The filter's own time, summed in the handler on the IO thread:

| | Requests per launch | Time per request | Longest call |
| --- | --- | --- | --- |
| On | 1000 to 1200 | 24 to 39 µs | 1.1 to 2.6 ms, once per launch |
| Off | 1200 | 4 to 6 µs | 0.03 to 0.09 ms |

That is 24 to 33 ms of IO thread time across 16 pages, about 2 ms per page. The match alone is 2.8 µs, timed outside the app. The rest is CEF reading the request and the tab's top URL, and adblock-rust parsing the URL. The hiding stylesheet is made on the UI thread when a frame starts: 0.1 to 0.2 ms and 25 KB, 430 rules, on news sites. Nothing on Wikipedia.

How it feels:

- No `slow frame` or `slow scroll event` line in any of the 48 launches.
- The browser process used the same CPU in every variant: 4.1 to 4.7 s per launch on, 4.1 to 4.8 s off, 4.3 to 4.8 s with no hook. Chromium's helpers used less with blocking on, 30 to 34 s against 33 to 37 s off, as fewer ads run.
- A `gpuBenchmarking.smoothScrollBy` scroll of 4000 px, started 0.7 s into the load while the page was still loading, 3 launches each:

| Page | On | No hook |
| --- | --- | --- |
| `www.theverge.com`, frames late at 120 Hz | 2 to 14 of 300 to 324, worst 17 to 108 ms | 5 to 8 of 316 to 322, worst 18 to 42 ms |
| `www.bbc.com`, frames late | 1 to 5 of 322 to 326, worst 25 ms | 2 to 10 of 299 to 326, worst 17 to 108 ms |

Each variant had one bad run, on a different page. A scroll during a heavy load drops a few frames either way, and the drops are the page's own work, not the request path.

Memory, `just mem-quick`, 3 runs:

| Variant | Total | Browser | Renderers |
| --- | --- | --- | --- |
| On | 1241 MB (1236 to 1248) | 189 MB | 7, 325 MB |
| No hook | 1251 MB (1196 to 1307) | 191 MB | 9, 345 MB |
| Lists never loaded | 1318 MB (1270 to 1466) | 182 MB | 9, 339 MB |

The compiled lists hold about 8 MB in the browser process. Their serialized form is 6.1 MB, and it loads in 5 ms. Blocking pays that back: the news fixture's ad and tracker frames are blocked, which saves two renderers.

Agent tabs, with `Network.enable` as before and with both buffer limits at 0:

- Checked first that 0 turns the buffer off in this Chromium. Over DevTools, after a reload, `Network.getResponseBody` still answered most requests, from Blink's own resource cache, which keeps them anyway. What 0 removes is DevTools' extra copy: The Verge's retrievable bodies fell from 10.6 to 7.3 million characters, and YouTube's from 20.4 to 17.5 million, with "Request content was evicted from inspector cache" for the rest. The load event came at the same time with either setting.
- Three agent tabs on The Verge, BBC News and GitHub, each navigated and scrolled four times, 3 launches each: renderers 482 to 503 MB with 0, against 498 to 511 MB before. Totals 788 to 868 MB against 810 to 847 MB. About 3 MB per page, within the range between runs.
- An earlier run with YouTube and Reddit added showed a 110 MB gap. It came from which pages timed out. Agent navigates to YouTube timed out at 30 s in about half the launches with either setting, and Reddit in all of them. Both are worth looking at apart from this.

Verdict:

| Change | Result | Verdict |
| --- | --- | --- |
| Buffer limits of 0 on agent tabs' `Network.enable` | About 3 MB per page in renderers, within run noise. Bounds a copy tandem never reads. | Shipped |
| Leave the request handler out | Same page loads, CPU and frames as with it. Saves about 2 ms of IO thread time per page. | Not done. Blocking needs it. |
| Check only the request types ads use | The filter already returns early for documents. The rest is 2 ms per page. | Not done. Nothing to win. |
| Count settle's in-flight requests from the request handler, dropping `Network.enable` | `Network.enable` costs about 3 MB per page once bodies are off. Doing it in the handler would give every agent request a resource handler and a second path to the same answer. | Not tried |
| Move blocking into Chromium's renderer side subresource filter | See below | Not started |

Chromium's subresource filter (`components/subresource_filter`) matches requests in the renderer against an indexed ruleset that every renderer maps from one file. It would take tandem's call off the IO thread. But CEF's proxy hop stays, since CEF installs it for every browser, and what it would save is the 2 ms per page measured above. It also costs:

- A patch to CEF's Alloy runtime, which does not create the subresource filter's throttle manager or renderer agent, plus our own activation in place of Safe Browsing's.
- Another Chromium patch. Releases ship our own CEF build, so the build is there, but every patch is rebased on each cef-rs bump.
- Rules the indexed format cannot hold: no regular expressions, and less of EasyList's options than adblock-rust reads. Hiding rules would still come from tandem.

At 2 ms per page it is not worth it. Measure again if lists grow a lot, or if `slow frame` lines start to follow loads.

### Idle tabs

- Background tabs held a renderer forever. Human tabs now unload after 10 minutes off screen. See [architecture](architecture/chrome.md#idle-tabs).
- Not yet measured: how much an unload frees. `what=memory unload` now logs it. See [memory per tab](#memory-per-tab-and-idle-unloading).
- Under memory pressure, the largest hidden tabs unload without waiting. See [architecture](architecture/chrome.md#idle-tabs). Each unload logs `what=memory pressure` with the tab's `mb`. Measured on December 4 2026 with `just mem-quick --hold 200 --variant squeeze= --variant-env squeeze=TANDEM_MEMORY_PRESSURE=warn`, 2 runs: 727 MB (722 to 732) against 1011 MB (977 to 1044), -284 MB, -28%. The app and article tabs, the two largest, unloaded at the second and third minute checks, and renderers fell from 324 to 121 MB. Real pressure was not tried. The cost is the same as an idle unload, sooner: the tab loads again when the human opens it.
- Since December 2026 an unloaded tab loads again at the scroll position it was left at. Checked on December 4 2026 in a background run: a Wikipedia article scrolled to 3000 px, hidden, unloaded under pretend pressure and loaded again came back at 3000 px of 6253. Reading the place is one process message as the tab hides, so switching tabs costs nothing more.

#### What unloading costs, December 2026

Measured on December 5 2026 with `just mem-day` on a release bundle: a 6 hour day, seed 1, at 40 times, 2 runs each. The day opens 14 tabs, switches 41 times and goes back 17 pages. Fixture waits are about 150 ms where real pages take seconds, so read the counts, not the waits.

| Setting | Mean total | Returns to an unloaded tab | Back steps missed |
| --- | --- | --- | --- |
| Unload after 10 minutes, 2 pages cached, as shipped | 790 MB | 21.5, 3.6 an hour | 1 of 15 |
| Unload after 5 minutes | 703 MB, -11% | 29.5, +37% | 1 of 15 |
| Unload after 30 minutes | 987 MB, +25% | 18.5, -14% | 1.5 of 15 |
| Never unload | 1483 MB, +88% | 0 | 3.5 of 17 |
| 6 pages cached | 797 MB, noise | 22 | 0 of 15 |

What it shows:

- About half of all switches in this day come back to an unloaded tab. That is the price of the memory unloading saves, and it is high. Real use will say whether people switch back to old tabs as often as the script does.
- 10 minutes sits at the knee. 30 minutes costs a quarter more memory to spare one reload in seven. 5 minutes saves another tenth for a third more reloads.
- Unloading also loses history. The same day had 17 back steps with unloading off and 15 with it on, as a tab that loaded again has no pages to go back to.
- Two cached pages miss about one back step a day. Six miss none, at no memory cost the day shows. The navigation walk above measured six at 279 MB more, so that number decides it, not this one.
- With unloading off, more back steps missed, 3.5 against 1. Not explained yet.

With 90 minutes of pretend warning pressure in the middle of the day, 1 run each:

| Setting | Mean total | Unloads, idle and pressure | Returns |
| --- | --- | --- | --- |
| A minute off screen and 32 MB, as shipped | 749 MB | 23 and 9 | 21 |
| 10 minutes off screen under pressure | 797 MB | 32 and 0 | 22 |
| At least 100 MB | 777 MB | 27 and 5 | 22 |

Pressure unloads mostly take tabs a few minutes before the idle rule would. They lowered the mean by about 50 MB for no more returns. One run each, so this is a direction, not a number.

Recommendations, none applied:

- Keep 10 minutes and the pressure rules.
- Keep two cached pages until real use shows how often people go back three pages or more. The `tab_reloads` event and `just mem-history` now count it.
- Revisit once a week of real history exists. If returns per active hour are high, try keeping the tabs switched to most often loaded longer, rather than raising the time for every tab.

Smoothness, checked the same day on a release bundle with the ten live pages: 40 tab switches in the chrome took 2.6 ms at the median and 10.7 ms at worst, with no `slow frame` line. A `gpuBenchmarking.smoothScrollBy` scroll of the front tab ran 319 frames at 8.3 ms, 120 Hz, with none dropped. Hidden tab heaps were 150 MB of 875 MB of renderers. `Memory.forciblyPurgeJavaScriptMemory` on every hidden tab freed 12 MB, so a per-tab purge is not worth it. What renderers hold is DOM, layout and images, which only an unload frees.

#### Unload timing, December 14 2026

Since `TANDEM_ONE_LIVE_PAGE` went on, a quiet hidden tab with a last frame unloads after 120 s, except the tab left last. 10 minutes is only the rule for the rest: that tab, tabs with unsent input, and tabs with no picture. `just mem-day` serves `no-store` fixtures by default, which keep no picture, so it measures only the 10 minute rule. Every run below adds `--fixtures-cacheable`, as real pages mostly allow.

What a return costs, `just instant-bench --phases tabs --rounds 3`, 12 returns, replay with 50 ms round trips:

| Return | p50 | p95 | Served |
| --- | --- | --- | --- |
| Loaded tab | 2 ms | 6 ms | live |
| Unloaded, pointer rests 216 ms on the row | 12 ms | 18 ms | live page loaded ahead on hover |
| Unloaded, no hover (`--no-row-hover`) | 23 ms | 35 ms | last frame, live page at 108 ms p50 |

- With hover, the load starts about 95 ms before the press and the live page is there at once. Real pages take longer than the replay, so a slow site still shows the frame first.
- With no hover, as a keyboard switch comes, the frame shows within two frames. It is a picture: a click or scroll waits for the live page.
- So an unloaded return looks instant either way. What it still costs is page state, history without patch 0009, and a load.

`just mem-day --fixtures-cacheable`, seed 1, 6 hour day at 30 times. Means per run, range over runs:

| Setting | Mean total | Returns | MB saved per extra return |
| --- | --- | --- | --- |
| As shipped, 120 s with a picture, 10 minutes otherwise | 758 MB (750 to 766), 2 runs | 26.5 | |
| `TANDEM_ONE_LIVE_PAGE=0`, 10 minutes for all | 820 MB (814 to 826), 2 runs | 22 | shipped saves 62 MB for 4.5, 14 |
| 60 s with a picture | 755 MB (748 to 761), 2 runs | 26 | noise |
| Keep the 2 tabs left most often live too | 817 MB (816 to 819), 2 runs | 22 | same trade as 10 minutes |
| 3 minutes otherwise | 682 MB against 746 MB, 1 run | 36 against 26 | 6.4 |
| 5 minutes otherwise | 692 MB against 732 MB, 1 run | 30 against 26 | 10 |

Seed 2, 1 run: as shipped 754 MB and 35 returns, `TANDEM_ONE_LIVE_PAGE=0` 855 MB and 34. The 120 s rule saved 102 MB for one more return there.

What it shows:

- The 120 s rule is not the limit. 60 s changes nothing, since few tabs in this day sit hidden between 1 and 2 minutes with a picture.
- The memory left is the tab left last and the 10 minute rule behind it. Shortening that rule saves more, at about half the memory per return the 120 s rule bought.
- Keeping the tabs switched to most often live (a `TANDEM_KEEP_FREQUENT_TABS` prototype, counts that halve every 30 minutes) gave back exactly the old rule's memory and returns. The day picks tabs by how recently each was shown, so frequency adds nothing over the tab left last. Not kept. Real history may differ.

Recommendation: keep the shipped rules. A shorter 10 minute rule saves memory only by reloading the tab people come back to most.

#### Unloading the page in front while away, December 22 2026

The tab in front and the tab left last stay live, so they are most of what is left while the human works in other apps. Both now unload once tandem has been inactive for 30 minutes. The human turned it on by default on December 22 2026. How it decides is in [architecture](architecture/chrome.md#idle-tabs).

Six fixture pages, one release bundle, window minimized, tabs unloading 3 minutes after they leave the screen, away time 30 s, 3 runs each, medians with the range:

| | Flag off | Flag on | Difference |
| --- | --- | --- | --- |
| After 2 minutes, the tab left last still loaded | 559 MB (557 to 564) | 196 MB (194 to 201) | -363 MB, -65% |
| After 4 minutes, only the front page loaded | 264 MB (263 to 268) | 196 MB (194 to 200) | -68 MB, -26% |

| Role after 4 minutes | Flag off | Flag on |
| --- | --- | --- |
| Browser | 97 MB | 99 MB |
| Renderers | 40 MB | 11 MB |
| GPU | 109 MB | 67 MB |
| Utility | 19 MB | 19 MB |

The front fixture is a light page. The peak did not change.

Real sites, one run and up to three trips away each, window minimized, away time 30 s. Totals just before the unload and 5 s after. Waits count from the window coming back to the page committing and finishing:

| Front page | Before | After | Commit | Done |
| --- | --- | --- | --- | --- |
| Video page | 560 to 617 MB | 259 to 292 MB | 72 to 87 ms | 835 to 1117 ms |
| Video site's home | 418 to 430 MB | 187 to 210 MB | 117 to 145 ms | 569 to 674 ms |
| News front page | 319 to 605 MB | 182 to 213 MB | 42 to 47 ms | 241 to 250 ms |
| Code host repository | 297 to 342 MB | 175 to 217 MB | 43 to 451 ms | 175 to 601 ms |
| Search results | 327 to 361 MB | 228 to 321 MB | 29 to 44 ms | 83 to 121 ms |
| Link list | 206 to 232 MB | 160 to 192 MB | 44 to 46 ms | 61 to 64 ms |
| Encyclopedia article | Never unloaded | | | |

- The last frame goes up when the window comes back, 12 to 44 ms of main thread work as a rule, 167 ms at worst. The live page then takes over.
- A `no-store` page, such as the video site, keeps no picture. It comes back to a blank sheet for 0.5 to 0.8 s.
- These returns came 20 to 40 s after the unload, with a warm HTTP cache and server. Real ones come much later and will be slower.
- On two fixture pages, history and scroll came back. After the return, stepping to the first history entry and forward again over DevTools landed on the right pages at their scroll positions, as with the flag off. The step back loaded its page again, since the back/forward cache goes with the page. The Back button itself was not tested: the script's Back command did nothing with the flag on or off.
- The encyclopedia article stayed loaded on every trip. Its picture was kept, so the unsent input check is the likely cause. Not proven. The 120 s rule shares that check.
- The search page's first reading was taken before its renderer had gone.

The rule replayed over the everyday memory history, December 16 to 21 2026, 5.9 days and 24 stretches in the background:

| Away time | Samples with the page unloaded | Returns to an unloaded page a day | Off the mean total |
| --- | --- | --- | --- |
| 15 minutes | 95% | 1.5 | 130 MB |
| 30 minutes | 94% | 0.7 | 126 MB |
| 60 minutes | 92% | 0.7 | 123 MB |
| 120 minutes | 89% | 0.5 | 119 MB |

The mean total was 582 MB. At 30 minutes the median falls from 531 to 381 MB. Most of the time away sits in a few very long stretches, so the limit hardly matters to the saving.

Limits of the replay:

- The history does not say whether the window was in sight. A window left visible beside another app keeps its page, so the real saving is smaller. How much is unknown.
- Uncovering the window or waking the display also brings the page back, so returns read low. Visits under a minute are missed too.
- It cannot tell a pinned tab, an Essential or a page with unsent input, which stay loaded.
- It counts only the front page's renderer. GPU memory comes on top.
- One person, six days, four returns at 30 minutes.

### Agent responsiveness

Measured November 29 2026 on a release bundle, on the quick loop's fixture pages served from 127.0.0.1, with other builds loading the Mac. Times are from inside an `execute` script.

| Step | `article.html` (long) | `app.html` | `feed.html` | `forum.html` (short) |
| --- | --- | --- | --- | --- |
| `openTab` | 23 ms first, then 2 to 5 ms | | | |
| `navigate`, no snapshot yet | 172 to 375 ms | 162 ms | 118 ms | 35 ms |
| `snapshot` | 1,510 to 1,650 ms | 495 ms | 28 ms | |
| `scroll`, after a snapshot | 1,707 ms | | | 265 ms |
| `navigate`, after a snapshot | 1,756 ms | | | 94 ms |

- Opening an agent's tab is already fast. The tab is about:blank, and DevTools attach on first use for about 45 ms of `Page.enable` and `DOM.enable`.
- `Accessibility.getFullAXTree` is almost all of a snapshot. On the long article it took 1.3 s of the 1.5 s. Every other call in a snapshot was under 30 ms.
- Its reply was 19 MB of JSON for 47,356 nodes. 19,402 of them are `InlineTextBox`, which the snapshot drops (`snapshot::ax::DROPPED`). Name sources are another 22% of the bytes, and the snapshot reads none of them. Chromium has no option to leave either out: DevTools always reads the tree at `kAXModeComplete` (`inspector_accessibility_agent.cc`).
- An agent used to pay it on every action, not only on `snapshot`. Once a snapshot was the baseline, each action's result read the whole tree again to say what changed (`AgentPage::changes`), and a click read it twice, once more to find its ref. So on a long page each click, scroll or type cost 1.5 to 3 s more than on a short one.
- A visible tab the agent took was no faster, 1.55 s, so this is not hidden tab throttling.
- The reply used to be parsed on the UI thread, 85 ms per snapshot, while the human was using the chrome. It now parses on `tandem-devtools`. A `sample` of the browser's main thread over 12 snapshots went from about 160 ms busy per snapshot to about 95 ms. What is left is Chromium's own work on the reply before tandem gets it.

#### An action reads only what it changed

Since November 29 2026 an action's result reads only the parts of the page that changed, and the whole tree only after a new document (`agent/update.rs`, see [architecture](architecture/agents.md#snapshots)). Measured the same day on a release bundle, with the fixtures served by `python3 -m http.server` on 127.0.0.1, in one `scripts/check/agent-check.py` call, two runs each. Times are from inside the `execute` script.

| Step on `article.html`, after a snapshot | Before | After |
| --- | --- | --- |
| `scroll`, two pages | 1,667 to 1,693 ms | 237 to 247 ms |
| `click` on a link | 3,137 to 3,140 ms | 251 to 254 ms |
| `navigate` to `feed.html` | 147 to 157 ms | 152 to 156 ms |
| `navigate` to `article.html`, from `forum.html` | 1,707 to 1,745 ms | 1,640 to 1,691 ms |
| `snapshot` | 1,559 to 1,586 ms | 1,500 to 1,503 ms |

- A scroll on the long article now costs what it costs on `forum.html`, about 235 ms. Nearly all of that is the scroll itself.
- Each step reads its changes with a few calls of under 1 ms each: the tracker's answer, then `getPartialAXTree` and `getChildAXNodes` for each changed subtree. A test page with 6,000 nodes went from about 1.2 s to about 200 ms for each of clicking, typing, hovering a CSS menu, checking a box and changing shadow DOM.
- `Accessibility.nodesUpdated` was tried first and does not work. Chromium sends it only for nodes read with the partial calls, so after `getFullAXTree` it sent only the root. `queryAXTree` reads a subtree in one call, but it waits for a frame, so on a hidden agent tab it hung until the 15 s timeout.
- Checked by reading each patched tree whole as well and comparing every node: the same in all 21 steps on the test page, on a visible and on a hidden tab, and in all 66 incremental reads of the `just bench-size` scripts.
- A navigation still reads the new page whole, so its cost follows the new page's size. So does `snapshot`, which the agent can always trust. A `wait` polls the same way as an action's result.

Next: a snapshot of a long page is still 1.5 s, and so is a `navigate` to one. Building the outline from `DOMSnapshot.captureSnapshot`, and asking for accessibility names only for the nodes it shows, may cut that. It changes what agents see, so check it with `just bench-size` and `just bench-gap`.

### Scrolling

Audit of November 2026, after reports that scrolling stuttered next to Zen on the same Mac.

- Visible tabs render windowed. Each page is a native child `NSView` with Chromium's own compositor layers, not off-screen rendering, so `windowless_frame_rate` and a software paint path do not apply.
- No tandem code runs per scroll frame. The app's `sendEvent:` only checks for Cmd+W. The input monitor for takeover and Ctrl+Tab skips scroll and pointer moves. The pointer tracking for peek does nothing outside compact mode, and nothing while the pointer is still. There are no timers besides the idle tab check once a minute. The `scroll` timing above now measures this directly.
- The cause: the page sat inside a layer that clipped its sublayers to a 14 pt rounded corner (`masksToBounds` with a `cornerRadius`). Core Animation cannot clip sublayers to a rounded shape in place. It draws the whole subtree to an off-screen buffer and masks it, every frame, for the full page at Retina size. It also keeps the window server from showing Chromium's surface directly. While scrolling, every frame is new, so this cost lands on every frame and shows up as dropped frames, worst at 120 Hz.
- The fix: the page is clipped to a plain rectangle, which the GPU does for free, and a ring in the backdrop's color rounds its corners from above. The ring is a layer border, so it has no backing store and covers only the corners. It lets every click and scroll through. See `model::layout::corners`.
- Not yet measured on screen. The off-screen pass happens in the window server, so tandem's own timing cannot see it. Compare with `--show-fps-counter` on the same page before and after, and record the numbers here.
- December 13 2026, `just scroll-bench`, one run of tandem alone, release bundle, M4 Pro MacBook Pro on its 120 Hz display, window in the background: tandem drew at 120 Hz. The page scrolling itself showed a new position on every refresh. The smooth scroll missed 0.8% of refreshes, with a worst gap of 18 ms.
- Still to run: the comparison with Chrome and Zen, `just scroll-bench --browser tandem --browser chrome --browser zen --front`, 3 runs, about 12 minutes on a quiet screen. Record the table here. Make no claim about Arc or Zen scrolling until it has run.
- Chromium's own scrolling is untouched. Threaded scrolling, GPU compositing and smooth scrolling keep their defaults. The only switch tandem sets is `use-mock-keychain`. Smooth wheel scrolling follows the macOS setting, as in Chrome. Trackpad momentum comes from macOS.

### CEF

- GPU compositing is on. No switch disables it.
- No switch turns off background throttling. With `was_hidden` Chromium now throttles hidden tabs.
- Renderer processes use Chromium's default limit. Unchanged.
- Security settings are unchanged.
- A new page shows the light `sheet` until it paints, not Chromium's white. Each browser sets `background_color` to it, and popups inherit it from their opener. Chromium also draws it under a page that sets no background of its own, so it stays light in dark mode too. A dark canvas there hid the dark text of light pages. So that dark mode never flashes light while a new tab waits on the network, a native veil of `sheet` covers each new browser until its first real page commits, then fades out. A blank tab keeps it.
