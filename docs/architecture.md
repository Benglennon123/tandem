# Architecture

tandem is one browser shared by a human and their agents. Two engines sit behind one broker. Agents reach the broker over MCP.

## Components

```text
  Agent (stdio MCP)           Agent (socket MCP)
        |                           |
  tandem-mcp (bridge)               |
        |  bytes over Unix socket   |
        +-------------+-------------+
                      |
  - - - - - - - - - - | - - - - - - - - - -  tandem-shell process
                 tandem-mcp            one connection = one agent
                      |
                tandem-broker          tabs, ownership, handoff,
                      |                takeover, escalation, action log
          +-----------+-----------+
          |                       |
   tandem-engine-lite       tandem-engine-cef      both implement
   (agent workers)          (visible tabs)         tandem-engine traits
          |                       |
          +-----------+-----------+
                      |
                tandem-session         cookies and storage, shared
```

`tandem-core` holds the shared types and sits under everything.

| Crate | Role |
| --- | --- |
| `tandem-core` | IDs, accessibility tree, actions, control state. Plain data. |
| `tandem-engine` | `EngineBackend` and `Page` traits, `EngineError`. |
| `tandem-engine-lite` | Our engine. Lean DOM, html5ever, V8 with DOM bindings, HTTP(S) fetch, accessibility tree. No layout or paint. |
| `tandem-engine-cef` | Chromium via CEF for the tabs the human sees. Behind the `cef` feature. Opens windows and navigates. Reports fullscreen and playing audio, see [media](media.md). No accessibility tree or input yet. |
| `tandem-session` | Cookie jar per session, with RFC 6265 rules, `document.cookie` rules and persistence to the profile. Storage later. |
| `tandem-broker` | Single owner of tab state. Enforces ownership and control. |
| `tandem-mcp` | rmcp server. One `TandemServer` per connection. With `code-mode`, also the `execute` tool and the `tandem` API it binds. |
| `tandem-codemode` | Runs agent-written JavaScript in a fresh V8 isolate, one per run, with time, heap and log limits. Behind the `v8` feature. |
| `tandem-v8` | The one V8 platform per process, shared by the light engine and code mode. |
| `tandem-settings` | The human's settings: one versioned file at `<profile>/settings.json`. Search engine, import records, idle tab unloading, the telemetry switches and whether the welcome was shown. |
| `tandem-history` | Browsing history in `<profile>/history.sqlite`: visits by the human and by agents, frecency ranking. |
| `tandem-import` | One-time import of bookmarks and history from Safari, Chrome, Arc, Brave, Zen and Firefox into `<profile>/import/`, then merged into `tandem-history`. Counts saved passwords for setup without reading them. |
| `tandem-favicons` | Site icons for Essentials and pinned tabs before their first visit: icon links from the HTML head, then `/favicon.ico`, cached by origin in `<profile>/favicons/`. Also measures how well an icon reads on its tile, and tints or plates it when it does not. |
| `tandem-telemetry` | Anonymous usage, error and crash reports to PostHog, only while the human allows it. A closed list of events, a local log of what was sent, and nothing from release builds made without a key. See [telemetry](telemetry.md). |
| `tandem-memory` | How much memory a browser's process tree holds: each process's physical footprint, grouped by role. Backs `just mem` and the `what=memory` log. See [performance](performance.md#memory). |
| `tandem-ui-mac` | Browser chrome for macOS: sidebar, spaces, command bar, compact mode. Native AppKit. Hosts one `NSView` per tab. |
| `tandem-passkeys` | WebAuthn passkeys through the macOS system manager: request checks, response JSON, and the AuthenticationServices bridge. |
| `tandem-access` | The macOS permissions sites reach through tandem: notifications, passkeys, Bluetooth, camera, microphone, location and screen recording. Reads where each stands and asks for it, so the welcome can ask for all of them up front. |
| `apps/tandem-shell` | The app. The visible browser, plus the broker and the MCP server on a background thread. |
| `apps/tandem-mcp-stdio` | Builds `tandem-mcp`, the command agents run. Pipes stdio to the socket, starts the app if needed, and writes agent configs with `setup`. |
| `apps/tandem-memstat` | `just mem` prints the memory a running tandem uses. `just mem-bench` compares tandem with other browsers on the same pages, on fresh profiles. |
| `apps/tandemd` | Headless daemon for development and CI: broker, light engine, MCP socket. Not shipped. |
| `apps/tandem-agentbench` | The agent benchmark: fixture sites served on `127.0.0.1`, task files and checks. Knows no engine. See [benchmarks](benchmarks.md). Not shipped. |

## Dependency rules

- Engines depend on `tandem-engine`, `tandem-core` and `tandem-session`. Never on the broker.
- The broker depends on the engine traits, never on a concrete engine.
- Only apps pick concrete engines and wire them into the broker.
- `tandem-mcp` depends on the broker. It holds no tab state of its own.

## One app

We ship one app. See [ADR 0005](adr/0005-one-app-hosts-the-mcp-server.md).

```text
  tandem-shell.app/Contents/MacOS/
    tandem-shell     main thread: CEF and the chrome
                     thread "tandem-mcp": tokio, broker, MCP socket
    tandem-mcp       the command agent configs name
```

1. The agent tool runs `tandem-mcp`.
2. It connects to the socket. On macOS that is `~/Library/Application Support/tandem/tandem.sock`. `$TANDEM_SOCKET` overrides it.
3. If nothing answers, it starts the app with `open -g` and waits up to 30 seconds.
4. The shell checks that no other tandem owns the socket, starts CEF, and on CEF's ready hook starts the broker and the MCP server.
5. When the browser quits, the socket goes away and agents disconnect.

`tandem-mcp setup claude-code | claude-desktop | cursor | codex | print` points an agent tool at the bundled `tandem-mcp`. `just connect <client>` builds the bundle and runs it.

## Quitting

Cmd+Q sends `terminate:`, which `tandem-engine-cef::mac` turns into `page::close_all_browsers`. Only the first quit request does anything. Quitting must look immediate, so it runs the app's `runtime::on_quit` hooks before Chromium is asked for anything:

1. Every window is ordered out and the app hides, so focus moves on at once.
2. The session and history are written and waited for.
3. Every browser window closes. That drops its pages and their views. An embedded page reports closed only once its view is freed.

Then every browser is force closed, so no "Leave site?" prompt can wait on a window that is gone. The message loop ends when the last one reports closed, or after 1 second at most. The session is flushed once more and telemetry sends what waits. Then `CefShutdown` runs out of sight, and the process exits. The last writes come before `CefShutdown` because Chromium ends the process if it runs past 10 s. Each step logs `elapsed_ms` since the quit began. A `CefShutdown` still running after 2 s logs `cef still shutting down`. See [slow quits](performance.md#slow-quits-on-a-busy-disk).

## Code mode

An agent can send a whole task as JavaScript to the `execute` tool instead of calling one tool per step. See [ADR 0022](adr/0022-code-mode-next-to-mcp-tools.md).

```text
  agent --execute(code)--> tandem-mcp --spawn--> tandem-codemode thread (fresh isolate)
                              ^                         |
                              |  HostCall(op, args)     |  tandem.snapshot(tab)
                              +-------------------------+
                              |
                         code/api.rs --> broker, as the calling agent
```

1. `execute` starts a thread with a new isolate. It installs `console`, then `code/api.js`, which defines `tandem`.
2. Each `tandem.*` call sends a `HostCall` to the MCP task and blocks until the answer comes back. `code/api.rs` runs it on the broker with the agent's ID, so ownership and control apply as for the tools.
3. The tool returns `{"result": ..., "logs": [...]}`, or `{"error": ..., "logs": [...]}` as a tool error. A result over 64 KB is refused with a hint to return less.
4. A run stops at 60 s or 128 MB of heap. Neither stops the browser.

The app always has the tool. The headless daemon needs the feature: `cargo run -p tandemd --features code-mode`.

## Popups

A page's `window.open` with window features opens a real CEF popup in a small native window above the opener. It keeps `window.opener`, so OAuth and payment popups can report back, and `window.close()` works. Links that ask for a new tab open as tabs. See [ADR 0006](adr/0006-script-popups-in-native-windows.md).

## Session state

`tandem-session` holds one cookie jar per `SessionId`. Both engines share it, so a login in one is visible in the other.

- `set_cookie_header` stores a `Set-Cookie` header against the request URL. It applies RFC 6265: `Domain`, `Path`, `Expires`, `Max-Age`, `Secure`, `HttpOnly`, `SameSite`, host-only cookies and replacement by name, domain and path.
- It rejects cookies for public suffixes, for domains the host does not domain-match, and `Secure` cookies from http.
- `cookie_header` returns the `Cookie` header for a URL. It matches domain and path, sends `Secure` cookies only over https, skips expired ones, and orders by path length, then creation time.
- `SessionStore::open(profile)` loads saved jars and writes changes on a background thread. Each session is one versioned JSON file at `<profile>/cookies/<session-id>.json`. Session cookies are dropped on load. The default profile is `tandem_core::paths::default_profile_dir`.

- `script_cookie` and `set_script_cookie` back `document.cookie`. Scripts never see `HttpOnly` cookies and cannot set or overwrite them.

Not yet: `SameSite` enforcement on send, per-domain limits, sync with CEF's cookie manager, `localStorage` and `sessionStorage`. See [ADR 0003](adr/0003-cookie-store-and-persistence.md).

## Downloads

Visible tabs download through CEF. `tandem-engine-cef::embed::download` handles them.

1. Every download goes to `~/Downloads` with no dialog. `download::safe_file_name` cleans the name, and `download::unique_path` adds `-2`, `-3` before the extension if the name is taken on disk or by a running download.
2. Progress reaches the chrome as `PageEvent::Download`. The shell turns it into a `DownloadUpdate` for the chrome model in `tandem-ui-mac::model::downloads`.
3. A finished file gets the macOS quarantine attribute through Launch Services' quarantine properties, with the file and page URLs, as Safari does.
4. The shelf at the bottom of the sidebar lists the three newest downloads with progress, cancel, show in Finder and open.
5. A download starts as an agent's when its tab is owned by that agent and the agent has control. Its row gets the accent outline and a mono status line. Yours stay in ink.

## Light engine

One load in `tandem-engine-lite` runs these steps. The page changes only if every step succeeds.

1. Fetch. `about:blank` and `data:` URLs load without the network. http and https go through `net::Fetcher`.
2. Parse. html5ever writes into the lean DOM. Template contents stay on the document.
3. Scripts. With the `v8` feature, the parser's classic scripts are fetched in order, then run on V8.
4. The document is kept for `accessibility_tree`.

### Network

- reqwest does transport, TLS through rustls with the platform verifier, and gzip, deflate, Brotli and zstd.
- Redirects are followed by hand, up to 20. Each hop reads cookies with `cookie_header` and stores each `Set-Cookie` with `set_cookie_header`. A fragment carries over a redirect that has none.
- `Referer` follows `strict-origin-when-cross-origin`.
- HTML charset: BOM, then the `Content-Type` charset, then a `<meta>` prescan of the first 1024 bytes, then UTF-8 if valid, else windows-1252.
- HTML and XHTML parse as HTML. Plain text shows in a `pre`. HTTP error pages load like any page.
- Bodies over 32 MB, redirect loops and connection failures return `Navigation`.

### Scripts

V8 isolates cannot move between threads, so each load runs its scripts on a thread of its own. The thread asks the async side to fetch scripts that page code inserts.

- Natives in `tandem-engine-lite/src/js/` work on node IDs. `prelude.js` builds `window`, `document`, nodes, elements, events, selectors, timers, `URL`, `history.pushState` and in-memory storage on top.
- After the parser's scripts, the thread fires `DOMContentLoaded` and `load`, runs inserted scripts, then runs timers on a virtual clock. Timers due after 10 virtual seconds are dropped.
- Scripts set by `innerHTML` never run, as in a browser. `nomodule` scripts and data blocks are skipped.
- An uncaught error that is not a `TypeError` or `ReferenceError` is logged, and the page carries on.
- All script work for one load has a 20 second budget.
- `localStorage` and `sessionStorage` last only for one load.
- Without the `v8` feature, scripts are skipped and the parsed page is kept.

### Escalation from a load

The load returns `Unsupported`, so the broker can escalate, when the page:

- is not HTML or text, such as a PDF, or redirects to a scheme other than http or https.
- has a module script.
- calls `fetch`, `XMLHttpRequest.send`, `WebSocket` or a worker.
- reads layout or computed style, uses canvas, shadow DOM or custom elements.
- navigates from script, opens a window or a dialog, or calls `document.write`.
- throws an uncaught `TypeError` or `ReferenceError`, which usually means an API we lack.
- runs past the time budget.

Observers that need layout, such as `IntersectionObserver`, accept calls but never fire.

## Browser session

The chrome saves its model to `<profile>/session.json` so a relaunch picks up where the human left off. `tandem-ui-mac` owns it.

- `model::saved::SavedSession` is the file's shape: the window's Essentials, spaces, pinned tabs and tabs with URL and title, each pinned and Essential tab's pinned page, folders and which pinned tab sits in which, order, the active tab of each space (an Essential or one of its own) and the active space, folded sections and folders, compact mode, sidebar width and typed URLs. It also holds the named profiles and each space's profile. It has a `version` field, now 4. `SavedSession::migrate` reads version 1 files, where each pinned tab's URL becomes its pinned page, version 2 files, which have no Essentials or folders, and version 3 files, which have no profiles. A bump adds a step there, a test, and a fixture in `crates/tandem-ui-mac/tests/fixtures/session/`.
- Restore is a pure function, `SavedSession::restore`, and `SavedSession::restore_or_first_run` picks the launch state. `tests/session_round_trip.rs` checks capture, save, load, migrate and restore over hundreds of generated browsers.
- `store::SessionStore` writes it on a background thread. A change is written after 500 ms without changes, or at most 3 s after it was made. The shell flushes it once the run loop ends.
- Each write goes to a temp file synced to disk, the old file becomes `session.json.bak`, and the temp file is renamed into place. A file that cannot be read or parsed is moved to `session.json.bad` (or `.bad.2` and on, never replacing an earlier one), and loading falls back to the backup.
- Private windows are never saved, see `model::saved::saves_window` and [ADR 0010](adr/0010-windows-and-private-windows.md). Splits and closed or archived tabs are not saved.
- On launch only the active tab loads. Other tabs load the first time they are shown.
- Agent tabs are not saved. See [ADR 0007](adr/0007-session-restore-drops-agent-tabs.md).

## Tabs in the sidebar

`tandem-ui-mac::model::browser` holds a window's spaces and tabs as plain data, one file per job: `arrange`, `closing`, `essentials`, `folders`, `pinned`, `recent` and `page`. Section rules live on `Section`: which one holds agent tabs, which keeps its tabs on close, which can be cleared, which belongs to the window rather than a space. A new section answers the same questions.

- Essentials are the window's grid of tiles above every space, up to 12. They keep their page and unload on close like pinned tabs. Showing one makes it the space's active tab without leaving the grid or the space. Agent tabs never join. See [ADR 0013](adr/0013-essentials-and-folders.md).
- Folders are named, collapsible groups in a space's Pinned section, one level deep. The pinned list stays the one order of pinned tabs. A folder names some of them, and `model::folder::tidy` keeps its tabs together after every change. A folder goes away with its last tab. A folded folder still shows its active tab.
- Ctrl+Tab and Ctrl+Shift+Tab walk the space's tabs in most recently used order. Each space keeps its own order, and an Essential shown in a space joins that space's order. A cycle steps through a snapshot and only reorders when Control comes up, which the app-local event monitor reports.
- Cmd+1..9 and Cmd+Opt+Down and Up go in sidebar order, `Browser::sidebar_order`: Essentials first, left to right, then pinned, tabs and agents. Cmd+9 is the last of them.
- Dragging a row shows an ink insertion line and moves the tab on release. `SpaceLayout::drop_target` picks the nearest gap a tab may land in: agent tabs only in the agent group, yours only outside it. Dropping between Pinned and Tabs pins or unpins. Dropping on a folder header or between its tabs puts the tab in the folder. Over the Essentials grid it picks the slot under the pointer and the line stands upright. With no Essentials yet, the space name takes the drop. Dropping on a space dot moves the tab to that space. Dropping outside the window moves it to another window.
- A tile drags both ways: within the grid it reorders, among the rows it leaves the grid. A folder header drags its folder between top level entries, `SpaceLayout::folder_drop_target`. A press on a folder header that never moves folds it.
- The Essentials tiles live in one view above the space pages, so they hold still while spaces slide. Each space's layout reserves the same room for them.
- "Clear" on the Tabs header closes every unpinned tab of yours in the space. Agent tabs stay. Bulk closes, from Clear or the tab menu, go on the closed stack as one batch, so one "Reopen closed tab" brings them all back.
- Pinned tabs remember their pinned page. Closing one unloads it in place. See [ADR 0012](adr/0012-pinned-tabs-keep-their-page-and-unload-on-close.md).
- The tab menu, from a right click or Control click, comes from `model::tab_menu`, and so does the folder menu. A middle click closes a row. Cmd+Shift+D duplicates. Renaming a folder asks with a native sheet.
- Closing your tab shows the next of your tabs, never an agent's unless nothing else is left.

## History

`tandem-history` keeps every committed top-level navigation of a visible tab in `<profile>/history.sqlite`. See [ADR 0009](adr/0009-pinned-tabs-are-the-bookmarks.md).

- `model::history::HistoryLink` records a visit when a tab's page reports a new URL, and the title when it arrives. Only `http`, `https` and `file` pages are kept.
- Writes go through `HistoryWriter`, one thread every window shares, so the main thread never waits on SQLite. Clearing waits for queued writes first.
- Each page row holds the URL, title, human and agent visit counts, and the last visit and visitor. Each visit row holds its time and visitor.
- The command bar fuzzy matches history and nudges the score by frecency. An agent visit counts a quarter of a human one.
- ⌘Y lists history newest first, with search. ⌘⌫ removes a page. ⇧⌘⌫ clears the last hour or everything, and the typed URLs.
- There are no separate bookmarks. Pinned tabs fill that role and session restore saves them.
- Before an import reads another browser's data, the human picks that browser's folder in an open panel. Recent macOS blocks reading another app's data otherwise, and the pick grants access to everything inside, with no Full Disk Access. The panel opens on the browser's folder in `Application Support` and says why macOS asks. Full Disk Access stays as the fallback if macOS still blocks it.
- Chrome, Arc and Brave are read as Chromium: `Bookmarks` and a copy of `History` from every profile. Arc's `StorableSidebar.json` adds its spaces, pinned tabs, folders and favorites. Zen and Firefox are read from a copy of each profile's `places.sqlite`.
- Imports from other browsers merge into history once, as the human's visits. Their bookmarks are command bar results only, with no visits. The `imports` table remembers what was merged, even after a clear. See [ADR 0015](adr/0015-imports-land-in-history.md).
- Unless the human turns it off, an import also fills the window they use. Folders inside the bookmarks bar or toolbar, and other top-level folders such as Arc spaces, become Pinned folders. Loose pages in a favorites root become Essentials. The plan is `model::import_setup`, applied by `model::browser::imported`. Repeats are skipped, so importing twice adds nothing.

## First-run welcome

The first launch opens a welcome that fills the browser window. `model::welcome` holds its steps, its copy, its flow and motion, its layout and the Essentials it suggests. The view lives in `mac/settings/welcome/`. `mac::controller::cover` hosts it in the window.

- A fresh profile opens the window filling the screen's visible frame, not macOS full screen, with the sidebar closed and no tab. Later launches use the frame AppKit saved, if it is still on a screen. See `model::windows::first_frame`.
- Steps: a greeting, import, Essentials, search engine, default browser. Import, search and the default browser reuse the settings sections and share the settings page's `Prefs`, so a choice shows in Settings too.
- The welcome covers the sidebar, the page and the command bar. While it shows, the sidebar does not peek and chrome commands and their menu items are off, so Return and Escape reach it. The traffic lights stay.
- Essentials are suggested from history, so they are the human's own most visited sites after an import, one per host. Local hosts and pages only agents visited are left out. The top four start ticked. "Start browsing" adds the ticked ones to the window. "Skip setup" and Escape leave without adding any.
- When it closes on a window with no tabs, the command bar opens.
- `settings.welcome.shown` is set when it opens, so leaving it early does not bring it back. The app menu's "Welcome to tandem" opens it again over the window the human used last.
- Titles use the display serif, the only place in the app it appears.

## Settings

Settings show on the page sheet, where a web page would be, with the sidebar beside them. See [ADR 0020](adr/0020-settings-open-in-the-page.md). `model::settings_page` holds the panes, their copy and the layout. The view is `mac/settings/page.rs`, and `mac::controller::cover` hosts it.

- The gear at the left of the sidebar's bottom bar, Cmd+Comma, the app menu's "Settings…" and "Settings" in the command bar open them in the window the human used last, private or not. With no window open, a normal window opens for them.
- A list of panes runs down the left: Appearance, Search, Tabs, Default browser, Import. The pane you pick shows on the right, under its title and one quiet line, and scrolls when the sheet is short. The arrow keys walk the list.
- They act like a page. The address bar reads "Settings" and the gear stays lit. Showing another tab or space leaves them. Cmd+W, Done and Escape close them. They open again on the pane shown last.
- `cover` places a page in one of two ways: over the whole window for the welcome, or on the sheet for settings. Only one shows at a time. The sidebar and chrome commands keep working on the sheet.
- Both pages share one root view, `mac/settings/stage.rs`, which draws their buttons and takes their keys.
- Appearance options are picked from tiles that draw the window with the option applied (`mac/settings/preview.rs`, geometry in `model::settings_preview`). Density and paper grain are stored in `settings.json` but not drawn yet, so the page leaves them out.
- The sidebar side comes from `appearance.sidebar_side` and lives on `model::Sidebar`, not in the saved session. `model::layout::chrome_layout` puts it on either edge. On the right, peeking measures from the right edge, and the traffic lights stay at the top left above the sheet instead of riding the sidebar. On top, `model::layout::strip` lays the sidebar out as a two-row tab strip across the window. A space's tabs still lay out as a `SpaceLayout`, so rows, hits, drags and holds are shared; only its drop gaps aim along `x`. Compact hides the strip above the window and it peeks from the top edge. The strip has no space name, dots or new space button: its space button opens `model::space_menu::switcher_menu`, which switches spaces, makes one, renames the space and picks its profile. `mac::controller::strip` frames the strip, owns the space, downloads and settings buttons, and hangs the downloads shelf in a card under its button.

## Command bar

The floating command bar opens with ⌘T, ⌘L and ⌘Y. `model::command::CommandBar` holds its state as plain data. `mac::controller::command` draws it.

- Typing never waits. The bar ranks at once from what it holds: open tabs, typed URLs, actions, and the history rows of the last lookup, matched again against the new input.
- History is read on a worker thread. The bar asks with `take_history_lookup`, and `history_arrived` takes the answer. An answer for an old input is dropped.
- Rows keep their order by kind: the lead, then matches, then the typed search, then suggestions. Rows that arrive later fill in below. A row the human picked with the arrow keys stays picked.
- Live search suggestions come from the engine's OpenSearch suggest URL, `SearchEngine::suggest_url`. Google, DuckDuckGo and Bing have one. Kagi and custom engines do not. The fetch waits 90 ms for typing to settle, gives up after 1.5 s, and drops a stale answer. There are none in private windows, for input that looks like an address, or when "Show search suggestions" is off in settings.
- Inline completion: when the best match is a page whose host starts with the input, the rest of the host is filled in and selected. Return opens that host, or switches to the tab it came from. A delete key removes the completion. Only pages the human visited complete.
- Actions: typing a command name, such as "pin tab" or "new private window", offers it with its shortcut. Choosing it runs the same `Command` as the menu item. Actions rank below a strong tab or page match, and lead over a search only when the input starts the name.
- ⇧⌘C copies the active tab's URL and says "Link copied" for a moment.

`mac::latest` runs the two workers. Each keeps only the newest job, so a burst of keystrokes costs one read and one fetch.

## Pointer targets

Whether a click goes to the chrome or to a page is decided in `tandem-ui-mac::model::pointer`, as plain data with unit tests.

- `HitRule` is what one view's `hitTest:` does. Every override in `mac/` asks it: a decoration lets every point through, even at alpha zero. Build views laid over the page that only paint with `Surface::decoration`.
- `WindowScene` is the window's stack of layers in every mode: sidebar expanded, compact or peeking, split, Glance, command bar, find bar, pill, downloads, page dialogs, covers and HTML fullscreen. `target_at` gives `Chrome(part)` or `Page(tab)`.
- Takeover and split focus ask the scene whether a click landed in a page. Debug builds compare it with AppKit's own hit test and log a warning if they disagree. A new overlay over the sheet goes in the scene too.

## Split view

Two tabs of one space share the page sheet side by side, yours and yours or yours and an agent's. `model::split` holds the pair and its geometry, `model::browser::split` the rules, and `mac::controller::split` the views.

- A `SplitPair` joins two tabs, left and right, with the left pane's share of the sheet, held between 20 and 80 percent. A tab sits in one split at a time. Two agent tabs never share a sheet.
- The space's active tab is the focused pane, so focus needs no state of its own. A click in the other pane activates its tab before the click reaches the page, and then counts as input there, so it can take over an agent's tab.
- Showing a tab outside the pair hides the split but keeps it. Showing either tab again shows both.
- Closing, unloading or moving either tab to another space or window ends the split. If the closed tab had focus, its mate takes it and fills the sheet. Reordering, pinning or making an Essential keeps the split.
- `SplitLayout` turns the sheet size and ratio into two pane frames and a 1 px `rule` divider, on whole points. The controller puts them straight onto the page views.
- The focused page stays in `Ui::mounted`. The mate is held beside it. When focus crosses the rule the two trade places without leaving the sheet, so neither page remounts.
- An agent's pane keeps its outline in its state's color with or without focus. The sheet's own outline gives way to the panes'. The control pill centres over the focused pane.
- The tab menu offers "Open in split view", "Swap split panes" and "Close split view". The command bar has the same, plus "Focus other pane". `Opt+Cmd+S` splits the active tab with the next one or ends its split. `Opt+Cmd+\` moves focus across.
- Splits are not saved with the session yet, and the divider does not drag yet. `model::split::ratio_at` is the maths for it.

## Idle tabs

A human tab off screen for 30 minutes gives its Chromium browser back. Its row keeps the title, favicon and URL, and selecting it loads the URL again. See [performance](performance.md).

A tab's browser is made asynchronously. The tab gets its page view at once and the browser arrives a moment later. Commands sent in between wait and run on arrival. See [ADR 0014](adr/0014-browsers-arrive-after-their-tab.md).

- `model::unload::IdleTabs` remembers when each loaded tab left the screen and picks the ones due. It never picks the active tab, agent tabs, tabs playing sound or tabs with a download running.
- The shell checks every window once a minute, then checks that live browsers do not outnumber page views. `model::pages::PageViews` owns every page view a window holds. See [live counts](performance.md#live-counts).
- `tabs.unload_idle` and `tabs.unload_after_minutes` in `settings.json` turn it off or change the time.

## Windows

The chrome opens any number of windows. `tandem-ui-mac::mac::BrowserWindows` owns them. See [ADR 0010](adr/0010-windows-and-private-windows.md).

- Each window has its own spaces and tabs. A new normal window copies the space names of the last one, empty.
- Drag a tab onto another window to move it there without a reload. Drop it on the desktop to give it its own window.
- Agent tabs open in the most recently focused normal window.
- Private windows share one in-memory CEF request context and one private `tandem-session` session. Neither touches disk, and both end when the last private window closes. Private tabs never reach the broker.
- Each space belongs to a profile. Default uses the global CEF context. A named profile has its own on-disk context and `tandem-session` session, keyed by one `SessionId`. See [ADR 0018](adr/0018-space-profiles.md).
- The session file saves the first window only, for now.
- AppKit's own window restoration is off. The app delegate tells AppKit not to save or restore window state, since the session file already restores tandem's windows. See [ADR 0024](adr/0024-launch-without-system-extras.md).

## Control states

Each tab has one owner agent and one control state.

```text
          request_human(reason)
  Agent ------------------------> AwaitingHuman
    ^  \                               |
    |   \ human input on tab           | human input
    |    v                             v
    +---------------------------- Human
              hand_back
```

The agent may act only in `Agent`. In any other state the broker returns `Paused`.

The human hands back through the shell. The agent can also call `hand_back`, but only to undo its own `request_human`, for example when the human solved a CAPTCHA in a setup with no shell. A tab the human took over stays paused until the human hands it back.

## Action flow

1. The agent calls `click` or `type_text` with a `node_ref` from its last `snapshot`.
2. The broker checks that the agent owns the tab and that the tab is in `Agent`. If not, it returns `NotOwner` or `Paused` and nothing is logged.
3. The broker logs the action and calls the engine's `Page` method.
4. If the light engine returns `Unsupported`, the broker escalates the tab to CEF and retries the action once. Without a CEF engine it returns `CannotEscalate`.
5. The broker returns the engine that ran the action, so the agent knows if the tab moved.

## Handoff flow

1. The agent hits a CAPTCHA or 2FA and calls the `request_human` tool.
2. The broker sets the tab to `AwaitingHuman` and logs the request.
3. The shell shows the tab and the reason to the human. If the tab runs in the light engine, it is escalated first so there is something to see.
4. The human solves it. Cookies land in `tandem-session`.
5. The human hands back. The broker sets the tab to `Agent`.
6. The agent's next call succeeds and it carries on.

## Takeover flow

1. The human clicks or types in an agent's visible tab.
2. The chrome sees it through an app-local `NSEvent` monitor. A mouse-down counts if the topmost view under the pointer is inside the tab's page. A key-down counts if the page has keyboard focus and Command is not held. Scrolling does not count.
3. The chrome sets the tab to `Human` in its model, so the sidebar and pill update, and tells the shell through `ContentSource::control_changed`.
4. The shell reports it to the broker with `human_takeover`.
5. The broker sets the tab to `Human`. Agent calls return `Paused`, and the agent's own `hand_back` is refused.
6. The human hands back from the pill. The shell calls the broker's `hand_back`.

Agent input never counts as a takeover. CEF sends injected input straight to the renderer, so it never passes through `NSApplication` and the monitor never sees it.

The chrome reports with its own tab IDs. Agent tabs in the chrome must use the broker's `TabId` once broker tabs show in the chrome. Until then the broker answers `UnknownTab` and the change stays local.

## Page prompt flow

Pages ask for the camera, microphone, screen, location, notifications or clipboard, and open `alert`, `confirm`, `prompt` and "Leave site?" dialogs. See [ADR 0008](adr/0008-page-prompts-pause-the-agent.md).

1. CEF calls tandem's dialog or permission handler. `tandem-engine-cef::prompts` turns the request into a `Prompt`.
2. For permissions, saved answers in `<profile>/permissions.json` apply first. A saved allow does not apply to an agent's page.
3. The shell draws a `TabPrompt` over that tab's page. A dialog gets a scrim and blocks the page. A permission request does not.
4. If an agent drives the page, the prompt names it, and the broker moves the tab to `AwaitingHuman` with a short reason. Agent calls return `Paused`.
5. The human answers. Permission answers are saved for the origin. The tab goes back to the agent, unless the human took over in the meantime.

Web notifications from allowed origins go to the macOS notification center.

## Request flow

A tab's request handler, in `tandem-engine-cef/src/embed/request.rs`, covers what an embedded browser drops when nothing handles it. The plain rules live in `tandem-engine-cef::requests`.

- **HTTP login.** A site or proxy that asks for a username and password gets a `TabPrompt` with both fields. The password field hides what you type. Cancel fails the request.
- **Links to other apps.** `mailto:`, `tel:`, `sms:` and FaceTime links you click open their app at once. Any other scheme, or any app link a page opens without a click, asks first: "example.com wants to open another app".
- **Certificate errors.** The load is refused, and the tab shows why. Visit anyway trusts that host and port until tandem quits. Nothing is saved.
- **Failed loads, ended pages and hangs.** The page reports `PageEvent::LoadFailed` with Chromium's net error code, `PageEvent::Crashed` with CEF's termination status, or `PageEvent::Unresponsive`. `tandem-ui-mac::model::problem` sorts each into a `ProblemKind` and turns that into copy and choices: Try again, Go back, Visit anyway for a certificate, or Reload page and Wait for a hang. The shell covers the tab with a `ProblemPage` on the sheet, over Chromium's own error page. The next page to commit clears it. Only that tab is covered. Other tabs keep their own browsers and keep working.
- **Hang watch.** `embed::hang` pings each visible page's renderer once a second. The renderer answers from the thread that runs the page's scripts. A page silent for 8 seconds counts as hung, and its next answer clears the problem. JavaScript dialogs and open DevTools stop the clock. Chromium's own hang monitor, which notices only after input goes unanswered, reports the same way, and its callback is what Reload page uses to end the stuck renderer. Before Chromium has called the page hung, Reload page gives the tab a new browser instead, which starts its history over.
- **GPU process.** A crashed GPU process is restarted by Chromium, and pages repaint on their own. CEF reports nothing, so tandem shows nothing.

These apply to the human's tabs. Agent tabs in CEF do not have them yet.

## Passkey flow

Passkeys use the macOS system manager. See [ADR 0011](adr/0011-passwords-and-passkeys-through-the-system-manager.md).

1. A page in a chrome tab calls `navigator.credentials.create` or `get` with `publicKey`.
2. A renderer shim sends the options to the browser process. The browser adds the frame's URL itself.
3. The shell refuses if an agent controls the tab. The agent calls `request_human` instead.
4. `tandem-passkeys` checks the origin and RP ID, then runs the request in the system passkey sheet.
5. The page gets a `PublicKeyCredential`. Keys stay in iCloud Keychain.

It is on only in builds signed with Apple's browser passkey entitlement. tandem cannot read or fill iCloud Keychain passwords. Apple offers no public API for that.

## Escalation flow

1. The light engine returns `EngineError::Unsupported` for a click or type, or the agent calls the `escalate` tool.
2. The broker calls `escalate(tab, Cef)`. It checks ownership and control first.
3. The CEF backend opens a page on the same `SessionId`, so it sees the same cookies.
4. The broker reloads the tab's last URL there and swaps the page behind the same `TabId`. The last URL is the one the agent last navigated to, even if that load failed, or the URL the page reached after a later action.
5. The broker logs an `Escalate` action. If opening or loading the CEF page fails, the tab stays in the light engine.
6. The agent keeps using the same tab ID. Only the engine changed.

Escalating a tab that already runs in CEF does nothing. `navigate` does not escalate on its own yet. The agent calls `escalate` when a load returns `Unsupported`.

Page state that is not in cookies or storage, such as in-memory JS state, does not carry over. Escalation is a reload, not a migration.

## First milestone

Load a real page in the light engine, run its JS through V8, return an accessibility tree over MCP.

Done: the MCP server, broker, tab ownership, the accessibility tree builder, the html5ever sink into the lean DOM, network fetch with redirects, cookies, compression and charsets, and DOM bindings for V8. An agent can load an http or https page over MCP and read its accessibility tree. Pages that need more return `Unsupported`.

Next: turn on the `v8` feature in the apps, keep the isolate alive after load so `click` and `type_text` can run page handlers, `fetch` from script, module scripts, and persistent `localStorage`.

## Site icons

An Essential or an imported bookmark has a URL but no page until the human opens it, so no engine has reported its favicon. `tandem-favicons` finds one without an engine.

1. After each render, a normal window asks for the icons of its Essentials and pinned tabs that have no favicon. Private windows never ask.
2. One cache thread reads `<profile>/favicons/<origin>.json` and `.icon` and hands back what it holds at once.
3. Origins with no entry, or a stale one, go to three fetch threads. Each reads up to 256 KB of the origin's home page, ranks its `<link rel="icon">` and `apple-touch-icon` links by how sharp they will be at 64 px, then tries `/favicon.ico`. Icons declared for `(prefers-color-scheme: dark)`, and GitHub's `<data-base-href>-dark.png` sibling, are dark icons. It keeps an icon for light tiles and, when it is a different one, an icon for dark tiles, each the first answer that is a PNG, ICO, JPEG, GIF or WebP and reads on that tile (`variants`). At most six icons are downloaded per site. SVG is skipped. Requests time out after 8 seconds and send no cookies.
4. A found icon is checked again after a week, a site with none after a day. A refresh that fails keeps the old icon.
5. A tile or row tries its page's own favicon first, then its site's icon for the current appearance, then the other one. `model::icon_fit` shows the first that reads on the tile (`legibility`), else tints a one-color glyph to `ink`, else puts the icon on an `ink` plate (`fix`), else shows the letter. Answers are remembered per icon and appearance, and worked out again when the appearance switches.
6. Essentials tiles whose icons look the same, by a coarse fingerprint of the shown pixels, show title letters instead.

The pixel work is plain Rust on decoded RGBA, with fixture images in the tests, so none of it needs AppKit or the network.
