# Architecture

tandem is one browser shared by a human and their agents. One engine, Chromium through CEF, sits behind one broker. Agents reach the broker over MCP. See [ADR 0030](adr/0026-chromium-only.md).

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
                      |                takeover, action log,
                      |                trail (ADR 0033),
                      |                replay frames (ADR 0034)
                      |
               tandem-engine-cef       implements the
               (every tab)             tandem-engine traits
                      |
                tandem-session         site permissions
```

`tandem-core` holds the shared types and sits under everything.

| Crate | Role |
| --- | --- |
| `tandem-core` | IDs, the agent contract (`Action`, `ActionResult`, snapshots), control state. Plain data. |
| `tandem-engine` | `EngineBackend` and `Page` traits, `EngineError`. A page does everything through `Page::act` and `Page::snapshot`. |
| `tandem-engine-cef` | Chromium via CEF, the engine for every tab. Behind the `cef` feature. Embeds a browser in each tab's view. Drives agent tabs through in-process DevTools (`agent`, `embed::devtools`): navigation and snapshots so far, no input yet. Reports fullscreen and playing audio, see [media](media.md). |
| `tandem-session` | Site permissions per profile, in `<profile>/permissions.json`, the per-site ad blocking switch included. Chromium keeps cookies and storage. |
| `tandem-adblock` | Built-in ad and tracker blocking with Brave's `adblock` engine: EasyList and EasyPrivacy compiled into the app, whether a request is blocked, and which selectors a page hides. No CEF. See [ADR 0048](adr/0048-built-in-ad-and-tracker-blocking.md). |
| `tandem-durable` | Profile files that survive a crash, a forced quit or power loss: a synced write with a backup, and a read that falls back to it. The session, settings, site permissions and tailors use it. See [what is never lost](#what-is-never-lost). |
| `tandem-site-rules` | Site rules for agents, one line of text per rule, in `<profile>/site-rules.sqlite`. The broker tells agents a site's rules, and the agents page's Site rules edit them. See [ADR 0051](adr/0051-site-rules-for-agents.md). |
| `tandem-broker` | Single owner of tab state. Enforces ownership and control. |
| `tandem-mcp` | rmcp server. One `TandemServer` per connection. Its tools are `execute`, which runs agent JavaScript against the `tandem` API, and `screenshot`, plus the recipe tools when recipes are on. `execute` needs the `code-mode` feature, which the app always turns on. See [ADR 0031](adr/0031-code-mode-is-the-only-way-in.md). |
| `tandem-codemode` | Runs agent-written JavaScript in a fresh V8 isolate, one per run, with time, heap and log limits. Behind the `v8` feature. |
| `tandem-v8` | The one V8 platform per process, for code mode. |
| `tandem-recipes` | Recipes: code mode scripts that worked, kept per site in `<profile>/recipes/` and run again without the model. The format, the store, `locate`, the save rules and what a run may do. Plain data. Behind `TANDEM_RECIPES=1`. |
| `tandem-tailors` | Tailors: CSS and JavaScript the human keeps per site, kept in `<profile>/tailors/`. The format, the store, sites turned off, the lint and the fingerprint. Plain data. Behind `TANDEM_TAILORS=1`. See [ADR 0052](adr/0052-tailors-fit-a-site-to-you.md). |
| `tandem-account` | The free, optional tandem account through WorkOS AuthKit: PKCE sign-in in a tab of its own, whose `tandem://` redirect the engine hands to the app, token refresh, and the refresh token in the login Keychain. Browsing never needs it. Behind `TANDEM_ACCOUNT=1`. See [ADR 0063](adr/0063-a-tandem-account-through-workos.md). |
| `tandem-settings` | The human's settings: one versioned file at `<profile>/settings.json`. Search engine, import records, idle tab unloading, the telemetry switches and whether the welcome was shown. |
| `tandem-history` | Browsing history in `<profile>/history.sqlite`: visits by the human and by agents, frecency ranking. |
| `tandem-import` | One-time import of bookmarks and history from Safari, Chrome, Arc, Brave, Zen and Firefox into `<profile>/import/`, then merged into `tandem-history`. Counts saved passwords for setup without reading them. |
| `tandem-extensions` | Chrome extensions from the Web Store: the installed list in `<profile>/extensions/`, the update check, CRX downloads, and the files Chromium and the helper read at launch. See [extensions](#extensions). |
| `tandem-favicons` | Site icons for Essentials and pinned tabs before their first visit: icon links from the HTML head, then `/favicon.ico`, cached by origin in `<profile>/favicons/`. Also measures how well an icon reads on its tile, and tints or plates it when it does not. |
| `tandem-telemetry` | Anonymous usage, error and crash reports to PostHog, only while the human allows it. A closed list of events, a local log of what was sent, and nothing from release builds made without a key. See [telemetry](telemetry.md). |
| `tandem-energy` | How much CPU energy, CPU time and wakeups a browser's process tree uses, by role, from `proc_pid_rusage`. Backs `just energy` and `just energy-now`. See [performance](performance.md#energy). |
| `tandem-responsiveness` | How responsive tandem feels: input lag, chrome actions to frame, main thread hangs and page interactions, recorded from any thread, kept a file per day in the profile and summed up. Plain data and one watcher thread. See [performance](performance.md#responsiveness). |
| `tandem-memory` | How much memory a browser's process tree holds: each process's physical footprint, grouped by role. Backs `just mem` and the `what=memory` log. See [performance](performance.md#memory). |
| `tandem-ui-mac` | Browser chrome for macOS: sidebar, spaces, command bar, compact mode. Native AppKit. Hosts one `NSView` per tab. |
| `tandem-passkeys` | WebAuthn passkeys through the macOS system manager: request checks, response JSON, and the AuthenticationServices bridge. |
| `tandem-access` | The macOS permissions sites reach through tandem: notifications, passkeys, Bluetooth, camera, microphone, location and screen recording. Reads where each stands and asks for it, so the welcome can ask for all of them up front. |
| `apps/tandem-shell` | The app. The visible browser, plus the broker and the MCP server on a background thread. Its `agent_tabs` backend opens agent tabs in the chrome. |
| `apps/tandem-mcp-stdio` | Builds `tandem-mcp`, the command agents run. Pipes stdio to the socket, starts the app if needed, and writes agent configs with `setup`. |
| `apps/tandem-memstat` | `just mem` prints the memory a running tandem uses. `just mem-bench` compares tandem with other browsers under the same load, tabs opened one by one to 60 then left idle for 45 minutes, on fresh profiles. `just mem-quick` compares tandem with variants of itself on local fixture pages. `just responsiveness` sums up the responsiveness tandem kept, and `just responsiveness-bench` measures it the same way every run. |
| `bench/runner` | The agent benchmark: fixture sites served on `127.0.0.1`, task files, checks, and the runner that drives Claude Code through each harness's MCP tools. Knows no engine. See [the methodology](../bench/docs/methodology.md). Not shipped. |

## Dependency rules

- The engine depends on `tandem-engine`, `tandem-core` and `tandem-session`. Never on the broker, and never on `tandem-adblock`: the app sets its `filter::RequestFilter`.
- The broker depends on the engine traits, never on a concrete engine.
- Only apps wire the concrete engine into the broker. Broker and MCP tests use a recording engine of their own that loads nothing, so they test the rules, not pages.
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

Agents drive tandem by sending JavaScript to the `execute` tool, a whole task or a loop over rows in one call. It is the only way in. The one other tool, `screenshot`, exists because a script cannot show the model an image. See [ADR 0031](adr/0031-code-mode-is-the-only-way-in.md).

```text
  agent --execute(code)--> tandem-mcp --spawn--> tandem-codemode thread (fresh isolate)
                              ^                         |
                              |  HostCall(op, args)     |  tandem.snapshot(tab)
                              +-------------------------+
                              |
                         code/api.rs --> broker, as the calling agent
```

1. `execute` starts a thread with a new isolate. It installs `console`, then `code/api.js`, which defines `tandem`.
2. Each `tandem.*` call sends a `HostCall` to the MCP task and blocks until the answer comes back. `code/api.rs` runs it on the broker with the agent's ID, so ownership and control apply.
3. The tool returns `{"result": ..., "logs": [...]}`, or `{"error": ..., "logs": [...]}` as a tool error. A result over 64 KB is refused with a hint to return less.
4. A run stops at 60 s or 128 MB of heap. Neither stops the browser.
5. The agent's code runs in the isolate, not in the page. `tandem.evaluate` is the one call that runs JavaScript in the page. See [page JavaScript](#page-javascript).

### Page JavaScript

`tandem.evaluate(tab, fn, ...args)` runs a function, or a string expression, in the tab's main frame, through `Runtime.evaluate` in the page's own world (`agent/evaluate.rs` in the engine). It returns JSON, at most 256 KB, within 10 s. It fails while a dialog is open. Recipes cannot use it: a replay refuses it, and a run that used it cannot be saved.

The human allows it per site the first time: once, always or never, with always and never kept in `permissions.json`. See [approvals](#approvals). Still to do: refuse on sensitive sites, such as banks, mail and password managers, unless the human allows them, and keep the script's source in the action log, which now records only `evaluate`.

### Console and requests

`tandem.logs(tab, { all?, since?, match?, limit? })` returns the tab's console messages and finished requests as short lines, by default only errors and failures since the main frame's last load. `since: "last"` gives only what is new since the previous call. The engine keeps a bounded journal per page from the first time an agent drives it (`agent/journal` in the engine): console messages from CEF's display handler, without the DevTools `Runtime` domain, and requests from the `Network` events agent pages already turn on. Headers, cookies and bodies are never read. A human's tab keeps nothing. See [ADR 0058](adr/0058-agents-read-a-tabs-console-and-requests.md).

### Approvals

An action that cannot be undone waits for the human. The broker judges each action before it runs, in `tandem-broker/src/guard`: a click on a control named like "Send", "Delete" or "Place order", Enter in a message field, or accepting a `confirm` that deletes. A click at a point is judged by the control under it, which the engine names through a snapshot with `at` set (`agent/pointer/under.rs`). A held action moves the tab to `awaiting_approval`, and the chrome asks in the agent panel's steps, or in a card over the page while the panel is folded (`tandem-ui-mac/src/mac/controller/approval/`). See [ADR 0059](adr/0059-approvals-ask-in-the-agent-panel.md). Allowed, the broker runs the held action itself. `evaluate` asks once per site the same way. `TANDEM_APPROVALS=0` turns it off for test runs. See [ADR 0037](adr/0037-agents-ask-before-what-cannot-be-undone.md).

The app always has the tool. `cargo test --workspace` builds `tandem-mcp` without V8, so it tests the API mapping in `code/api.rs` but not `execute` itself, and the server offers only `screenshot`. `just check-v8` runs the rest: `cargo test -p tandem-mcp --features code-mode`.

`execute` also takes `params` and `tab`, which the code reads as globals of those names. A page method's tab may be left out. `api.js` then sends `null`, and `code/target.rs` puts in the agent's current tab, which the broker keeps: the one it opened or used last, or a new one for a first `navigate`. Where a ref goes, `click`, `hover`, `drag`, `typeText`, `selectOption` and `uploadFile` also take a `{ role, name, near }` query. The run finds it with a `locate` the recipe trace records, then calls the action with its ref. `tandem.locate(tab, { role, name, near })` finds one node by its role, its name and the text of a node around it, on a fresh outline, and throws with what is there when none or several match. The node comes with its children, so `tandem.find` works inside a row it found. `navigate` takes paths relative to the tab's page, such as `./page-2.html` or a bare `page-2.html`. A bare name is a path when it ends in a file extension or has no dot. A snapshot the code returns whole comes back as its `text` and `truncated`, since its nodes are for code and many times bigger.

### Recipes

A recipe is an `execute` script that worked, kept per site with named inputs, run again with `run_recipe` for one tool call and no model. See [ADR 0029](adr/0029-recipes-replay-a-task-without-the-model.md). A prototype, on only with `TANDEM_RECIPES=1`.

1. Each code mode run goes through `code/run.rs`. A `tandem_recipes::Trace` sees every call: the names behind the refs it read, each target `locate` found, and whether it typed into a field that looks secret.
2. A run that returned without an error is the agent's proven run, kept by the broker per agent. `save_recipe` stores it in `<profile>/recipes/` with its site, its first page's path, its input names and its targets. Never input values. It refuses ref literals, tab IDs, secret inputs and runs that typed into a secret field.
3. A saved recipe waits for the human. `tandem-mcp recipes approve <url> <name>` approves it until Settings has a pane. Approval keeps a fingerprint of the site, script and inputs, so a change waits again.
4. `run_recipe` runs an approved recipe in the agent's tab, which must be on its site. The trace refuses calls that reach the human's tabs, leave the site or type into a secret field. A `locate` that misses names the line the proving run matched and what is on the page now, and the result says `stopped`.

### Tailors

A tailor is CSS, and optional JavaScript, the human keeps on a site. It runs on every visit once they approve it. See [ADR 0052](adr/0052-tailors-fit-a-site-to-you.md). A prototype, on only with `TANDEM_TAILORS=1`.

1. `apps/tandem-shell/src/tailors.rs` opens the one `TailorStore` and shares it with the broker, the chrome and Settings. Its listener hands each change to `tandem_engine_cef::tailors::set` as a `TailorSet`.
2. The engine carries the set to renderers in each new browser's extra info, a process message on each change, and again on each main frame load start. The renderer puts the CSS in as a constructed sheet and runs the JS once per page, from `on_context_created`, before page scripts run. `tailors/script.rs` builds that page code and is tested without CEF.
3. Agents call `previewTailor`, `proposeTailor` and `listTailors` in code mode. A preview runs in the agent's own tab through DevTools. A proposal is kept as waiting and never runs. The broker refuses JS on a site where the human denied scripts, and `snapshot` names the tailors on the page.
4. The review card in `tailor_review.rs` shows a waiting tailor over its page, with its CSS on the page and its code as text. Approve makes it live. `tailor_menu.rs` is the page menu, and `mac/settings/tailors.rs` the Settings pane.

## Extensions

Chrome extensions run in tandem's own tabs, which stay Alloy style. Chrome style cannot sit in our views on macOS. See [ADR 0047](adr/0047-extensions-run-in-alloy-tabs.md). It is on for everyone. Installing from the Web Store works. The management pane, popups and the agent guard are still to come.

1. On an extension's Chrome Web Store page, the command bar offers "Add extension to tandem" (`Command::AddExtension`, a page command). `apps/tandem-shell/src/extensions.rs` asks the store's update URL for the newest version on a thread of its own, downloads the CRX into `<profile>/extensions/crx/`, and adds it to `installed.json`. The tab says "Restart to apply".
2. Before CEF starts, `tandem_extensions::prepare` writes `<cef cache>/External Extensions/<id>.json` for each installed extension, and removes the file of one no longer installed. Chromium installs, updates or removes it at launch, under its store ID, and checks its signature.
3. Chrome on the Mac leaves such an extension off until a person approves it, in a dialog Alloy cannot show. tandem's helper extension, written to `<profile>/extensions/helper/` and loaded with `--load-extension` (`runtime::load_extensions`), turns on the IDs in its `allowed.json`, and no others.
4. Each launch checks the store for newer versions in the background. A new one is downloaded and applies after a restart. Chromium's own updater finds updates but never finishes downloading them, so tandem does it.

Not built yet: a pane to see and remove extensions, extension buttons and popups, the `tabs` API, and keeping extensions out of agent snapshots.

## Popups

A page's `window.open` with window features opens a real CEF popup in a small native window above the opener. It keeps `window.opener`, so OAuth and payment popups can report back, and `window.close()` works. Links that ask for a new tab open as tabs. See [ADR 0006](adr/0006-script-popups-in-native-windows.md).

## Session state

Chromium keeps cookies and storage in the profile's request context. Agent tabs load in it too, so they share the human's logins. A named profile has its own on-disk context, and private windows share one in memory. See [ADR 0026](adr/0026-chromium-only.md).

`tandem-session` keeps what Chromium does not: `SitePermissions`, the sites the human let use the camera, microphone, location and the like, and the sites where the human turned ad blocking off or on.

`tandem-site-rules` keeps the human's site rules for agents: plain text, told to every agent on the site. They guide agents and stop nothing. See [ADR 0051](adr/0051-site-rules-for-agents.md).

## Downloads

Visible tabs download through CEF. `tandem-engine-cef::embed::download` handles them.

1. Every download goes to `~/Downloads` with no dialog, except an agent's. A download from a page an agent drives goes to the profile's agent downloads folder, `tandem_core::paths::agent_downloads_dir`. `download::safe_file_name` cleans the name, and `download::unique_path` adds `-2`, `-3` before the extension if the name is taken on disk or by a running download.
2. Progress reaches the chrome as `PageEvent::Download`. The shell turns it into a `DownloadUpdate` for the chrome model in `tandem-ui-mac::model::downloads`.
3. A finished file gets the macOS quarantine attribute through Launch Services' quarantine properties, with the file and page URLs, as Safari does.
4. The downloads button on the sidebar's tool shelf, between settings and agents, opens a card above it with every download this session: progress, cancel, show in Finder and open (`model::downloads::list`, drawn by `mac/controller/downloads/`). With the tabs on top the same card hangs under the toolbar's downloads button. ⌥⌘L (`Command::ShowDownloads`) opens either.
5. A download starts as an agent's when its tab is owned by that agent and the agent has control. Its row's line is in mono, in the accent. Yours stay in ink.
6. An agent's download also reaches the broker, through the page's `PageOwner` as a `PageReport::Download`. The broker gives it an ID, such as `d1`, that the action's `downloads` names. `tandem.readDownload` reads it as text, up to 64 KB, and waits up to 10 s for one still running. The action that starts a download waits for it to begin, so its result names it.

## Browser session

The chrome saves its model to `<profile>/session.json` so a relaunch picks up where the human left off. `tandem-ui-mac` owns it. Every normal window is saved, see [what is never lost](#what-is-never-lost).

- `model::saved::SavedSession` is the file's shape: the Essentials, spaces, pinned tabs and tabs with URL and title, each pinned and Essential tab's pinned page, folders and which tab sits in which, in Pinned or the tab list, order, the active tab of each space (an Essential or one of its own) and the active space, folded sections and folders, compact mode, sidebar width and typed URLs. It also holds the named profiles and each space's profile. Other normal windows sit in `windows`, each saved the same way, in the order they opened. Default's Essentials sit at the top level and each named profile's in its profile entry. It has a `version` field, now 8. `SavedSession::migrate` reads version 1 files, where each pinned tab's URL becomes its pinned page, version 2 files, which have no Essentials or folders, version 3 files, which have no profiles, version 4 files, which have no folders in the tab list, version 5 files, which have no closed tabs, version 6 files, which save the first window only, and version 7 files, which have one grid of Essentials, kept as Default's. A bump adds a step there, a test, and a fixture in `crates/tandem-ui-mac/tests/fixtures/session/`.
- Restore is a pure function, `SavedSession::restore`, and `SavedSession::restore_or_first_run` picks the launch state. `tests/session_round_trip.rs` checks capture, save, load, migrate and restore over hundreds of generated browsers.
- `store::SessionStore` writes it on a background thread. Each window saves through its own `store::WindowSession`, and the writer puts them in one file. A change is written after 300 ms without changes, or at most 1 s after it was made. The shell flushes it as quitting starts and once the run loop ends.
- Each write goes through `tandem_durable::write`, and loading through `tandem_durable::read`. See [what is never lost](#what-is-never-lost).
- Private windows are never saved, see `model::saved::saves_window` and [ADR 0010](adr/0010-windows-and-private-windows.md). Splits are not saved.
- Closed tabs are saved, archived ones and agents' included, so the Closed list survives a relaunch (`model::saved::closed`, version 6). Each keeps its page, space by index, section, place, folder by name, who closed it, and when, in seconds since 1970, so ages and "Keep closed tabs" go by the wall clock. An agent's closed tab comes back among your tabs, still marked as the agent's close. With "Until you quit" the controller leaves them out of the file (`SavedSession::without_closed`), so quitting clears them. Until the settings arrive at launch it keeps them, so an early save never drops them.
- On launch only the active tab loads. Other tabs load the first time they are shown.
- Agent tabs are not saved. See [ADR 0007](adr/0007-session-restore-drops-agent-tabs.md).

## What is never lost

A crash, a forced quit, a kill or power loss never loses the human's stuff. See [ADR 0055](adr/0055-the-humans-stuff-survives-any-exit.md).

- `tandem-durable` writes the session, settings, site permissions and tailors. The bytes go to a temp file synced with `F_FULLFSYNC`. The old file is hard linked as `<name>.bak`. The temp file is renamed over the old one, and the folder is synced. At every moment the file holds the old contents or the new, whole.
- Reading tries the file, then its backup. A file that cannot be read or parsed moves to `<name>.bad`, or `.bad.2` and on, and is never overwritten. Only when both are bad does tandem start that file fresh.
- So a damaged file costs at most the last change to it. A damaged settings file no longer resets every setting, and an unreadable one is never overwritten with defaults.
- The session writer saves at most 1 s after a change. A crash loses at most that second. Over 30 random kills the crash test measured at most 1.03 s.
- Every normal window is saved, in the order it opened. Windows that close while the app quits stay saved. The last window closed stays saved too, until another window saves.
- History and site rules are SQLite. History runs in WAL mode with `synchronous = NORMAL`: a crash loses nothing committed, and power loss can lose the last few commits but never corrupts the file. Site rules use SQLite's defaults, which sync each commit.
- Chromium keeps cookies and site storage, and recovers them itself.
- Killing a renderer or the GPU process loses no tab. The tab shows that its page ended, and Chromium starts a new process for the next page.
- Every format has a fixture. Session files of each version are in `crates/tandem-ui-mac/tests/fixtures/session/`. Whole profiles, one per format change, are in `crates/tandem-ui-mac/tests/fixtures/profiles/`, and `tests/profile_upgrade.rs` opens each with today's build. It fails when a format changes without a new profile.
- `just crash-test` runs the app in the background, kills it at random moments, mid launch and mid save, and checks the session after each. It also kills the renderers and the GPU process. See `scripts/check/crash-test.py`.
- `app_started` reports whether the run before quit normally, for the crash-free sessions rate, and `store_recovered` reports a damaged file. See [telemetry](telemetry.md).

What can still be lost: up to 1 s of session changes in a crash, the last change to a damaged settings, permissions or tailor file, and what is never saved, such as splits, back history, form fields, scroll places after a relaunch and private windows.

## Tabs in the sidebar

`tandem-ui-mac::model::browser` holds a window's spaces and tabs as plain data, one file per job: `arrange`, `closing`, `essentials`, `folders`, `pinned`, `recent` and `page`. Section rules live on `Section`: which one holds agent tabs, which keeps its tabs on close, which holds folders, which can be cleared, which belongs to the window rather than a space. A new section answers the same questions.

- Essentials are a grid of tiles above every space, up to 8, one grid per profile. Only the human adds them: an import makes Pinned folders, never Essentials. Every space shows the grid of its profile, and an Essential loads in that profile. They keep their page and unload on close like pinned tabs. Showing one makes it the space's active tab without leaving the grid or the space. Agent tabs never join. See [ADR 0013](adr/0013-essentials-and-folders.md).
- Folders are named, collapsible groups in a space's Pinned section or tab list, one level deep. Each section's list stays the one order of its tabs. A folder names some of them, and `model::folder::tidy` keeps its tabs together after every change. A folder goes away with its last tab. A folded folder still shows its active tab. A folder takes its section's rules: pinned tabs unload on close, tab list tabs close. Tabs in a folder are never archived or bulk closed. See [ADR 0045](adr/0045-folders-in-the-tab-list.md).
- Ctrl+Tab and Ctrl+Shift+Tab walk the space's tabs in most recently used order. Each space keeps its own order, and an Essential shown in a space joins that space's order. A cycle steps through a snapshot and only reorders when Control comes up, which the app-local event monitor reports.
- Cmd+1..9 and Cmd+Opt+Down and Up go in sidebar order, `Browser::sidebar_order`: Essentials first, left to right, then pinned, tabs and agents. Cmd+9 is the last of them.
- Dragging a row shows an ink insertion line and moves the tab on release. `SpaceLayout::drop_target` picks the nearest gap a tab may land in: agent tabs only in the agent group, yours only outside it. Dropping between Pinned and Tabs pins or unpins. Dropping on a folder header or between its tabs puts the tab in the folder. Over the Essentials grid it picks the slot under the pointer and the line stands upright. With no Essentials yet, the space name takes the drop. Dropping on a space dot moves the tab to that space. Dropping outside the window moves it to another window.
- A tile drags both ways: within the grid it reorders, among the rows it leaves the grid. A folder header drags its folder between top level entries of Pinned and the tab list, pinning or unpinning its tabs as it crosses, `SpaceLayout::folder_drop_target`. A press on a folder header that never moves folds it.
- The Essentials tiles live in one view above the space pages, so they hold still while spaces slide. Each space's layout reserves the same room for them.
- "Clear" on the Tabs header closes every unpinned tab of yours in the space. Agent tabs stay. Bulk closes, from Clear or the tab menu, go on the closed stack as one batch, so one "Reopen closed tab" brings them all back.
- Pinned tabs remember their pinned page. Closing one unloads it in place. See [ADR 0012](adr/0012-pinned-tabs-keep-their-page-and-unload-on-close.md).
- Pinned tabs and Essentials are start points. A link the human clicks in one, to another page, opens in a new tab, so the start page stays put. Typed URLs, history, redirects and form posts stay in the tab, so a login can finish where it started. A link back to the pinned page loads in place. `Tab::opens_link_in_new_tab` decides the URL, `tandem-engine-cef`'s `start_page` decides which navigations count, and the request handler cancels the load and raises `PageEvent::OpenTab`.
- The tab menu, from a right click or Control click, comes from `model::tab_menu`, and so does the folder menu. A middle click closes a row. Cmd+Shift+D duplicates. Renaming a folder asks with a native sheet.
- Closing your tab shows the next of your tabs, never an agent's unless nothing else is left.

## History

`tandem-history` keeps every committed top-level navigation of a visible tab in `<profile>/history.sqlite`. See [ADR 0009](adr/0009-pinned-tabs-are-the-bookmarks.md).

- `model::history::HistoryLink` records a visit when a tab's page reports a new URL, and the title when it arrives. Only `http`, `https` and `file` pages are kept.
- Writes go through `HistoryWriter`, one thread every window shares, so the main thread never waits on SQLite. Clearing waits for queued writes first.
- Each page row holds the URL, title, human and agent visit counts, and the last visit and visitor. Each visit row holds its time and visitor.
- The command bar fuzzy matches history and nudges the score by frecency. An agent visit counts a quarter of a human one.
- ⌘Y lists history newest first, with search. ⌘⌫ removes a page. ⇧⌘⌫ clears the last hour or everything, and the typed URLs.
- `agent_tasks` and `agent_lines` keep agent history for the agents page, one task per connection, for 30 days. See [ADR 0050](adr/0050-agents-page.md).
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

- The gear at the left of the sidebar's tool shelf, Cmd+Comma, the app menu's "Settings…" and "Settings" in the command bar open them in the window the human used last, private or not. With no window open, a normal window opens for them.
- A list of panes runs down the left: Appearance, Search, Tabs, Default browser, Import. The pane you pick shows on the right, under its title and one quiet line, and scrolls when the sheet is short. The arrow keys walk the list.
- They act like a page. The address bar reads "Settings" and the gear stays lit. Showing another tab or space leaves them. Cmd+W, Done and Escape close them. They open again on the pane shown last.
- `cover` places a page in one of two ways: over the whole window for the welcome, or on the sheet for settings. Only one shows at a time. The sidebar and chrome commands keep working on the sheet.
- Both pages share one root view, `mac/settings/stage.rs`, which draws their buttons and takes their keys.
- Appearance options are picked from tiles that draw the window with the option applied (`mac/settings/preview.rs`, geometry in `model::settings_preview`). Density and paper grain are stored in `settings.json` but not drawn yet, so the page leaves them out.
- The sidebar side comes from `appearance.sidebar_side` and lives on `model::Sidebar`, not in the saved session. `model::layout::chrome_layout` puts it on either edge. On the right, peeking measures from the right edge, and the traffic lights stay at the top left above the sheet instead of riding the sidebar. On top, `model::layout::strip` lays the sidebar out as a two-row tab strip across the window. A space's tabs still lay out as a `SpaceLayout`, so rows, hits, drags and holds are shared; only its drop gaps aim along `x`. Compact hides the strip above the window and it peeks from the top edge. The strip has no space name, dots or new space button: its space button opens `model::space_menu::switcher_menu`, which switches spaces, makes one and renames the space. `mac::controller::strip` frames the strip, owns the space, downloads and settings buttons, and hangs the downloads shelf in a card under its button.

## Agents page

One page for every agent, on the sheet like settings. See [ADR 0050](adr/0050-agents-page.md).

- The broker keeps which agents are paused or stopped (`tandem-broker::agents`) and refuses their calls in `authorize`, `open_tab` and `take_tab`. It sends each agent's news, such as connected, holds a tab, call started, paused or gone, to an `AgentHook`.
- `tandem-mcp` refuses a paused or stopped agent's call before it runs, and reports when an `execute` or `run_recipe` call starts and ends.
- The shell posts news, trail steps and control changes to one `model::agent_center::AgentCenter` on the UI thread (`apps/tandem-shell/src/agent_center.rs`). It writes each line to `history.sqlite` through the `HistoryWriter`, while Settings > Privacy > "Keep agent history" is on.
- `mac/controller/agent_center/` draws the page on the cover host. Pause, Resume and Stop go back to the broker through the shell's control reporter.

## Command bar

The floating command bar opens with ⌘T, ⌘L and ⌘Y. `model::command::CommandBar` holds its state as plain data. `mac::controller::command` draws it.

- Typing never waits. The bar ranks at once from what it holds: open tabs, typed URLs, actions, and the history rows of the last lookup, matched again against the new input.
- History is read on a worker thread. The bar asks with `take_history_lookup`, and `history_arrived` takes the answer. An answer for an old input is dropped.
- Rows keep their order by kind: the lead, then matches, then the typed search, then suggestions. Rows that arrive later fill in below. A row the human picked with the arrow keys stays picked.
- Live search suggestions come from the engine's OpenSearch suggest URL, `SearchEngine::suggest_url`. Google, DuckDuckGo and Bing have one. Kagi and custom engines do not. The fetch waits 90 ms for typing to settle, gives up after 1.5 s, and drops a stale answer. There are none in private windows, for input that looks like an address, or when "Show search suggestions" is off in settings.
- Inline completion: when the best match is a page whose host starts with the input, the rest of the host is filled in and selected. Return opens that host, or switches to the tab it came from. A delete key removes the completion. Only pages the human visited complete.
- Actions: typing a command name, such as "pin tab" or "new private window", offers it with its shortcut. Choosing it runs the same `Command` as the menu item. Actions rank below a strong tab or page match, and lead over a search only when the input starts the name.
- Rows keep together by kind under group headers. `model::command::rows` gives each row its `RowKind`, the headers and where rows and headers sit, so the pointer finds a row with `ListLayout::row_at`. When a completed host leads, what was typed waits with the searches. Once something is typed, the first row is the top hit, with no header. Command Return runs a row's second action, `rows::alternate`, through `CommandBar::choose_alternate`. A key monitor in `mac::controller::command::keys` watches Command only while the bar is open.
- ⇧⌘C copies the active tab's URL and says "Link copied" for a moment.
- Loading ahead, on by default and off with `TANDEM_LOAD_AHEAD=0`: the top match's site is warmed through `ContentSource::warm`, and a page the human opens often loads in one hidden page that Return moves into the new tab. The policy is `model::ahead`, the clock and the hidden page `mac::controller::ahead`, the warming `tandem_engine_cef::preconnect`, and what a hidden page may not do `tandem_engine_cef::ahead`. See [ADR 0054](adr/0054-load-ahead-from-the-command-bar.md).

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

A human tab off screen for 10 minutes gives its Chromium browser back. Its row keeps the title, favicon and URL, and selecting it loads the URL again. See [performance](performance.md).

A tab's browser is made asynchronously. The tab gets its page view at once and the browser arrives a moment later. Commands sent in between wait and run on arrival. See [ADR 0014](adr/0014-browsers-arrive-after-their-tab.md).

- `model::unload::IdleTabs` remembers when each loaded tab left the screen and picks the ones due. It never picks the active tab, agent tabs, tabs playing sound or tabs with a download running.
- The shell checks every window once a minute, then checks that live browsers do not outnumber page views. `model::pages::PageViews` owns every page view a window holds. See [live counts](performance.md#live-counts).
- `tabs.unload_idle` and `tabs.unload_after_minutes` in `settings.json` turn it off or change the time.
- Under memory pressure, the minute check does not wait. When macOS reports warning pressure, each window unloads its largest hidden tab, and under critical its three largest. A tab must have been off screen for a minute and hold at least 32 MB, its share of its renderer. The same tabs are safe as above, and turning unloading off turns this off too. `chrome::pressure` reads the level and each process's footprint. `IdleTabs::largest` picks the tabs. The engine knows each tab's renderer from `renderer_sites`. `TANDEM_MEMORY_PRESSURE=warn` or `critical` pretends, for a background run.
- What unloading costs is counted: each return to an unloaded tab, with why it unloaded, how long it was away and how long it took to load, and each back step the back/forward cache missed. They go to the memory history and the `tab_reloads` event. See [what savings cost](performance.md#what-savings-cost).
- A tab that loads again comes back where the human left it. As a tab leaves the screen, the shell asks its page how far it is scrolled (`LiveBrowser::ask_place`). The renderer answers from inside the main frame, and `places` keeps the answer by tab. When an unloaded tab gets a new browser, the first commit of the same URL scrolls back (`tandem_engine_cef::place`). The script retries for about three seconds while the page grows, and stops as soon as the human scrolls, clicks or types. A page that scrolls inside its own container, as many web apps do, reads as at its top and starts there. Back history and form fields are still lost.

## Web panels

A web panel is a small page beside the human's page, such as a chat or music, kept loaded while hidden. See [ADR 0049](adr/0049-web-panels.md).

- Panels are a prototype, on only with `TANDEM_WEB_PANELS=1` at launch. The shell sets `PanelSettings::enabled` from it, and never saves it. Off, the window shows no icons or panel menu items, and holds no panel page.
- The list lives in `settings.json` under `panels` (`tandem_settings::PanelSettings`). Every normal window shows it. A window that changes it sends `WindowRequest::PanelsChanged`, and the coordinator gives the others the new list and the shell saves it.
- `model::web_panel::WebPanels` holds a window's list, its open panel and the page each panel has loaded. `model::web_panel::layout` places the panel beside or over the page, its header and its icon bar. All plain data with tests.
- `mac::controller::web_panels` builds the card and the bar. It asks `ContentSource::view_for_panel` for a page, which the shell makes in the Default profile, and `PageViews` counts it, so the live count check holds.
- Panel pages are outside the `Browser` model, like Glance and quick windows. Idle unload, the session file, history and the broker never see them, so agents cannot drive them.
- "Use phone layout" sets the user agent of that page through DevTools, in `tandem-engine-cef/src/mobile_agent.rs`.

## Windows

The chrome opens any number of windows. `tandem-ui-mac::mac::BrowserWindows` owns them. See [ADR 0010](adr/0010-windows-and-private-windows.md).

- Each window has its own spaces and tabs. A new normal window copies the space names of the last one, empty.
- Drag a tab onto another window to move it there without a reload. Drop it on the desktop to give it its own window.
- Agent tabs open in the most recently focused normal window.
- Private windows share one in-memory CEF request context and one private `tandem-session` session. Neither touches disk, and both end when the last private window closes. Private tabs never reach the broker.
- Each space belongs to a profile. Default uses the global CEF context. A named profile has its own on-disk context and `tandem-session` session, keyed by one `SessionId`. See [ADR 0018](adr/0018-space-profiles.md).
- The session file saves every normal window. A window closed while others stay open leaves it. See [what is never lost](#what-is-never-lost).
- A link from another app opens in a quick window, a small window of its own that belongs to the normal window used last. Its page loads in the active space's profile, and "Open in" moves it into that space as a tab without a reload. Settings > Tabs can open these links as tabs instead. See [ADR 0044](adr/0044-links-from-other-apps-open-in-a-quick-window.md).
- AppKit's own window restoration is off. The app delegate tells AppKit not to save or restore window state, since the session file already restores tandem's windows. See [ADR 0024](adr/0024-launch-without-system-extras.md).

## Control states

Each tab has one owner agent and one control state.

```text
          requestHuman(reason)
  Agent ------------------------> AwaitingHuman
    ^  \                               |
    |   \ human input on tab           | human input
    |    v                             v
    +---------------------------- Human
              handBack
```

The agent may act only in `Agent`. In any other state the broker returns `Paused`.

The human hands back through the shell. The agent can also call `tandem.handBack`, but only to undo its own `tandem.requestHuman`, for example when the human solved a CAPTCHA in a setup with no shell. A tab the human took over stays paused until the human hands it back.

## Action flow

1. The agent's script calls the `tandem` API, such as `tandem.click(tab, ref)` with a `ref` from a snapshot. `code/api.rs` turns it into one `tandem_core::Action`.
2. The broker checks that the agent owns the tab and that the tab is in `Agent`. If not, it returns `NotOwner` or `Paused` and nothing is logged.
3. The broker logs the action and calls `Page::act`. Every action returns the same `ActionResult`: `{engine, url, title, new_tabs, downloads, snapshot}`.
4. An engine error goes back to the agent as is. `Unsupported` means CEF cannot do it yet. `StaleRef`, `Obscured` and `Timeout` say what to do next.

See [ADR 0027](adr/0027-agent-actions-and-snapshots-on-chromium.md).

### Agent tabs in the chrome

An agent's `tandem.openTab()` opens a tab in the agent group of the normal window the human used last, under the broker's tab ID. Its page loads at once, shown or not. The shell's `agent_tabs` backend hands the tab's browser to `tandem_engine_cef::agent::AgentPage`, which drives it through the page's own DevTools: `Page.navigate`, then the lifecycle `load` event of that loader, then a settle with a 50 ms quiet window, as below, since an app fetches or draws its content after `load`. `back`, `forward` and `reload` wait for the main frame's `load`, a move within the document, or a back-forward cache restore. `waitFor` polls the snapshot every 100 ms. The page's requests in flight are tracked from `Network` events for its life (`agent/inflight/`), so a `waitFor` that times out says whether the page has settled, with no request in flight for a second or more, or is still loading. A request in flight over 5 s is taken for a long poll and stops counting. Nothing takes focus. `closeTab` closes its tab through `EngineBackend::close_page`. Dropping the page, as when the agent disconnects, leaves the tab open and hands it to the human. See [ADR 0040](adr/0040-agent-tabs-stay-open-when-the-agent-is-done.md).

A page an agent's page opens, by `window.open` or a `target=_blank` link, becomes a CEF popup browser with a hidden native window (`embed::agent_popup`). It keeps `window.opener`, never takes focus, and is told it is visible so its timers run. The engine reports it with `PageReport::Opened`, and the broker registers it as a tab of the same agent with `opener` set. The opener's next action result names it in `new_tabs`, and `listTabs` shows `opener`. A page that closes, by `window.close()` or because the human closed its tab, reports `PageReport::Closed` and leaves the broker. The human does not see agent popups yet.

### Pointer actions

`click`, `hover`, `drag` and `scroll` live in `tandem-engine-cef/src/agent/pointer/`. The parts that decide what to send are pure and tested without CEF. `act.rs` sends it.

- Aiming: scroll the node into view, take the centre of its largest box in the viewport (`DOM.getContentQuads`, or the box model), and hit-test that point with `elementFromPoint` in the page, going down through shadow roots. A closed root is reached from the target's own side, since its host hides it from the page. The node under the point must be the target, inside it, its label, or a node with the target's role and name, which a virtual list or a re-render draws in its place. Anything else fails with `Obscured`, naming the nearest dialog or landmark above it, or the page's open dialog when the node on top is a bare backdrop. The error gives the cover's ref and up to six controls inside it, such as a cookie banner's buttons, so the agent can close it without a snapshot first.
- Input is trusted mouse events (`Input.dispatchMouseEvent`). It goes straight to the renderer, so it never takes focus and the takeover monitor never sees it.
- `drag` turns on `Input.setInterceptDrags`, presses over the source and moves towards the target. If the page starts an HTML5 drag, the drop is `Input.dispatchDragEvent` with the intercepted data. If not, the moves go on and the button comes up over the target, for pages that drag with pointer events.
- `scroll` turns the wheel one view at a time over the node or the page, and reads the box again after each turn, so pages that load more see it. If the wheel moves nothing, as over a fixed banner, it sets the box's `scrollTop`. The result's `note` says where it ended, such as `scrolled to 40%`.
- After the input, `agent/settle` waits until no frame is loading, no request under 800 ms old is in flight, and layout (`Performance.getMetrics`) has not changed for 150 ms. It stops at 2 s, or 10 s while a frame loads. Some pages change late, after a timer or a debounce. So once a settle is about to end, it waits up to 1 s more for a first change when the scroll ended at the bottom of its box, or the page says it is loading: `aria-busy`, a progress bar, or a short visible text that starts with "Loading".

### Keyboard and form actions

`typeText`, `pressKey`, `fillForm`, `selectOption` and `uploadFile` live in `tandem-engine-cef/src/agent/forms/`. The key table, chords, page functions and option picking are pure and tested without CEF. `act.rs`, `fill.rs` and `choose.rs` send them.

- Text goes in through `Input.insertText`, and keys through `Input.dispatchKeyEvent` with their `key`, `code` and virtual key code. `Emulation.setFocusEmulationEnabled` lets a page in a background window take them. `DOM.focus` focuses the node inside the page only, so the window and app keep their focus, and the takeover monitor never sees it.
- Before typing, a page function selects the field's text for `replace`, or puts the caret at the end for `append`. Date, time, color and range inputs take no typing, so it sets their value and fires `input` and `change`.
- On macOS, shortcuts such as Command or Control with A, C, V or Z name their editing command (`selectAll`, `paste`), since synthetic keys skip the system key bindings.
- `selectOption` sets a native `<select>` by value or label and fires `input` and `change`. An editable combobox gets the value typed, then the matching `option` from `Accessibility.queryAXTree` is clicked. A listbox or radio group is searched inside itself. Anything else, such as a menu button, is clicked open, or hovered when a click opens nothing, and the match is chosen among the menu items, options, or plain links and buttons that opened. A menu takes a path, one value per level: `["Download", "CSV"]` opens each submenu in turn. The clicks inside one action leave the diff alone, so the result shows every change the action made.
- `fillForm` takes one object, keyed by label or ref. `tandem-mcp/src/code/fields.rs` finds each label in the interactive outline, exactly first, then as part of a name. A group of radios takes the option to pick. A label with no field on the page is skipped and named in `missing`, so one object can fill each step of a wizard. A label that fits two fields is an error.
- `fillForm` reads each field's role: text for textboxes, a click only if a checkbox or radio must change, the option for selects, and a number for sliders. An ARIA slider gets arrow keys until it reaches the number.
- `typeText` and `fillForm` also take a `gridcell` or `cell` (`forms/cell.rs`). One that is not editable itself gets a double click, or Enter when that opens nothing, and the text goes into the editor that took focus, which Enter commits.
- `uploadFile` sets the input's files with `DOM.setFileInputFiles`. The broker checks each path first (`UploadPolicy`): it must be a file inside the agent downloads folder, a folder in the uploads settings, or one in `$TANDEM_UPLOAD_DIRS`. Paths are resolved, so `..` and symlinks can't leave a folder. Any other path fails with `upload_refused`, naming the allowed folders.

### Snapshots

`snapshot` reads Chromium's own accessibility tree, `Accessibility.getFullAXTree` for each frame, with each frame inlined under its `iframe`. Shadow DOM is already flat in that tree. The parser in `tandem-engine-cef/src/agent/snapshot/` is pure, and tested on trees captured from the benchmark's fixture pages in `tests/fixtures/ax/`.

- A cross-site frame runs in its own process, which the page's DevTools session cannot see into. The first read turns on `Target.setAutoAttach` with flat sessions, so each such frame attaches as a child session on the same connection (`tandem-engine-cef/src/targets.rs`). Its tree is read through that session, and its `iframe` element is found in its parent's. Refs look the same, `f<frame>e<id>`, and know their frame's session.
- Actions on a node in such a frame call DOM and Runtime methods in its session. Mouse events for the node go to its session too, at its point in the frame's own viewport. Sent to the page, Chromium routes them by a hit test of drawn frames, which lags in an agent's tab, and a press could land on the page and its release in the frame. Key, text and drag input goes to the page, which routes it to the frame with focus or under the pointer. The frame's quads are moved by where its viewport sits in the page, which is the content box of each `iframe` around it (`agent/frames.rs`), to check what is on top and to mark the trail.
- An `iframe` with `role="presentation"` or `"none"` is an `IframePresentational` in the tree, as on Apple's account pages. It holds its frame like any `iframe`.
- A frame that moves to its own process mid-load stops loading in its own session, which the page's never hears. The page's session sends `Page.frameDetached` with reason `swap` for it, and the settle and the requests in flight drop the frame and its requests then. Without that, each load of such a page waited the whole 10 s load cap.
- `draggable` elements get a ref and a `draggable` state, named by their text, so a drag has a source. The tree often ignores them. An unnamed focusable wrapper is named by its text.
- Every node but text gets a ref: `e<backendDOMNodeId>`, or `f<frame>e<id>` inside a frame. A ref stays good for its node's life. A gone node fails with `StaleRef`, unless exactly one node now has its role and name.
- `aria-hidden`, `inert` and unrendered subtrees, hidden inputs among them, are left out. Unnamed wrappers give their children to their parent. A row of plain cells reads as one line, `row "Nordics | 300 | 350"`.
- A dropdown `<select>` reads as one line with the options you can pick, `combobox "Status" [ref=e4] value="Pending" options="Pending | Shipped"`, at most 25 of them. A dropdown with the same options as the one before says `options=as above`, so a table with one in each row lists them once. The options keep their refs, for `locate` and a click, but get no lines. `selectOption` picks one by label.
- `interactive` keeps controls, headings, and the named containers around controls. It keeps `status` and `alert` regions whole, text included, so what a page says after an action shows in its diff. `query` keeps matches with their ancestors and the heading before each, and searches page text too when no control matches. Lists over 60 items show 40, any node with focus, and a count. A first look with no query that is over `max_bytes`, 24 KB by default, shows an outline of up to 8 KB instead, with a count under each node it leaves out. In `full` mode a `max_bytes` the agent sets cuts the text instead. Other text stops at `max_bytes` with a marker.
- A link's `url` is the shortest form `navigate` resolves on this page: `#part` on the same page, `?query` for another query, `./rest` under the page's folder, else its path. Other sites' links stay whole.
- After each action the result's `snapshot` holds what changed since the agent's last snapshot of the tab, at most 8 KB. A new page shows only its new lines. With no snapshot taken yet, there is none. Lines match without their refs, so a list drawn again shows as one note. A long run of removed lines shows only its first and last. When the action moved the page to a new URL, its fragment included, the diff is in full mode, for a page of up to 1,500 nodes and 32 KB of lines, so a route change shows its new text. When a click on the same ref did nothing twice in a row, the second result says doing it again will not help, and a third fails, so a script looping on a dead button stops. An unnamed list item, row or article that holds a control is named in interactive mode by its text outside its controls, joined with ` · ` and cut at 80 characters, such as `listitem "Cobalt Freight · Nov 27 invoice-3576.pdf"`. So an inbox row shows its sender, date and attachment, and its controls need no `near`. In interactive mode, controls whose role and name repeat, such as two "Approve" buttons, carry `near="…"`, the text just before them, unless a named row or list item around them tells them apart. A paragraph's text never joins the text around it. A focusable section, such as a scrolling box of terms with `tabindex`, is not a control, so interactive mode leaves out its prose as it does any other. A checkbox's or radio's label after it is not repeated as text. A `query` match inside an article, list item or row also keeps that record's first part, most often who wrote it.
- An action reads only what it could have changed (`agent/update.rs`). After a full read the main frame's tree is kept, and a tracker in an isolated world (`agent/changes.js`) notes where the DOM changed: mutations, open shadow roots, field values, and the elements near a pointer, key or focus event, for what CSS shows on hover. The action's result reads those subtrees again, a level at a time with `getPartialAXTree` and `getChildAXNodes`, and patches the kept tree (`snapshot/live.rs`). `queryAXTree` would take one call, but it waits for a frame, and hidden agent tabs draw none. A new document, a style change, a modal dialog or too many changed places mean a full read. Other frames are always read whole. `snapshot` itself always reads the whole page. Closed shadow roots, and CSS changes far from the action, go unseen until the next snapshot.
- To capture a new fixture, run the app with `RUST_LOG=tandem::ax_raw=trace` and take a snapshot. The raw trees are in the log.

## Handoff flow

1. The agent hits a CAPTCHA or 2FA and calls `tandem.requestHuman`.
2. The broker sets the tab to `AwaitingHuman` and logs the request.
3. The shell shows the tab and the reason to the human.
4. The human solves it. Cookies land in the profile's Chromium cookie store, which agent tabs and the human's tabs share.
5. The human hands back. The broker sets the tab to `Agent`.
6. The agent's next call succeeds and it carries on.

## Takeover flow

1. The human clicks or types in an agent's visible tab.
2. The chrome sees it through an app-local `NSEvent` monitor. A mouse-down counts if the topmost view under the pointer is inside the tab's page. A key-down counts if the page has keyboard focus and Command is not held. Scrolling does not count.
3. The chrome sets the tab to `Human` in its model, so the sidebar and pill update, and tells the shell through `ContentSource::control_changed`.
4. The shell reports it to the broker with `human_takeover`.
5. The broker sets the tab to `Human`. Agent calls return `Paused`, and the agent's own `handBack` is refused.
6. The human hands back from the pill. The shell calls the broker's `hand_back`.

Agent input never counts as a takeover. CEF sends injected input straight to the renderer, so it never passes through `NSApplication` and the monitor never sees it.

Agent tabs in the chrome use the broker's `TabId`, so takeover and hand back reach the right tab. A chrome tab the broker does not know answers `UnknownTab`, and the change stays local.

The broker's record of control is the only one. Every change, from the agent (`requestHuman`, its own `handBack`), the human, or a page prompt, goes to the broker's `ControlHook`. The shell posts it to the chrome's `set_agent_control`, so the pill always shows what the broker enforces.

## Taking the human's tabs

An agent may work in a tab the human already has open. See [ADR 0028](adr/0028-agents-take-the-humans-tabs.md).

1. `tandem.listHumanTabs()` lists the tabs in normal windows that no agent holds, with `active` on the shown one. Private windows are never listed.
2. `takeTab` makes the tab the agent's under its own ID. The chrome marks it taken (`AgentTab::taken`): it keeps its place in the sidebar and in the saved session, and shows the pill like any agent tab. The engine wraps its browser with `AgentPage::new`, as for a tab the agent opened.
3. The usual rules apply. Only that agent may act. The human's click or key takes it over. `closeTab` is refused with `humans_tab`.
4. `releaseTab`, or the agent disconnecting, gives it back. `AgentPage` clears the page's agent owner, turns off what it turned on (focus emulation, drag interception, the DevTools domains) and removes its DevTools observer. The chrome removes the agent and leaves the tab open.

## When the agent is done

When an agent disconnects or finishes, `Broker::agent_gone` lets go of every tab it held. None of them closes. See [ADR 0040](adr/0040-agent-tabs-stay-open-when-the-agent-is-done.md).

1. A taken tab goes back to the human, as above.
2. A tab the agent opened stays open. `AgentPage` releases it the same way. The shell posts `agent_done` to the chrome, which sets `AgentTab::done`: control goes to the human, the trail ends with "claude is done", and the trail and replay stay.
3. The sidebar says "claude · done" in `ink-3` with no dot. The agent panel says "Done" and has no action, open or folded. Its steps and replay stay.
4. A popup the agent drove closes.
5. Only `closeTab` closes an agent's tab.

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

### Ad and tracker blocking

Every tab blocks ads and trackers, the human's and the agents', popups included. See [ADR 0048](adr/0048-built-in-ad-and-tracker-blocking.md).

1. At start the shell sets the engine's `filter::RequestFilter` (`apps/tandem-shell/src/blocking.rs`). Once the first window shows, `tandem-adblock` reads its compiled lists on a thread of its own and logs `what=adblock`. Until then every request goes through.
2. For each subresource, the tab's request handler asks `embed::blocking` on CEF's IO thread. It skips top-level pages and anything that is not `http`, `https`, `ws` or `wss`, then asks the filter with the URL, its kind, its method and the tab's top page. A blocked request gets a resource handler that cancels it. Others get none from here, and license requests still get `license_watch`.
3. The filter decides whether blocking is on for the top page's origin: a private window's own override first, then the saved `SitePermission::Ads`, then `settings.blocking.ads_and_trackers`. Then the engine decides.
4. When a frame starts a document, its load handler asks the filter for that frame's hiding stylesheet and adopts it into the document, so no element is added.
5. The tab menu and the command bar offer "Turn off blocking on this site" or "Turn on blocking on this site" for a web page. Either saves the override, or forgets it when it matches the global switch, then reloads the page. A private window keeps its overrides in memory until private browsing ends. Agents can change neither switch.

The lists, EasyList and EasyPrivacy, are used under CC BY-SA 3.0. `just adblock-lists` fetches them again.

## Passkey flow

Passkeys use the macOS system manager. See [ADR 0011](adr/0011-passwords-and-passkeys-through-the-system-manager.md).

1. A page in a chrome tab calls `navigator.credentials.create` or `get` with `publicKey`.
2. A renderer shim sends the options to the browser process. The browser adds the frame's URL itself.
3. The browser process refuses a page loading ahead, and the chrome drops it. The shell refuses unless the page is the focused one in front of the key window and the human drives it (`model::sign_in_gate`). The page gets `NotAllowedError`. An agent calls `tandem.requestHuman` instead.
4. `tandem-passkeys` checks the origin and RP ID, then runs the request in the system passkey sheet.
5. The page gets a `PublicKeyCredential`. Keys stay in iCloud Keychain.

It is on only in builds signed with Apple's browser passkey entitlement. tandem cannot read or fill iCloud Keychain passwords. Apple offers no public API for that.

## Site icons

An Essential or an imported bookmark has a URL but no page until the human opens it, so no engine has reported its favicon. `tandem-favicons` finds one without an engine.

1. After each render, a normal window asks for the icons of its Essentials and pinned tabs that have no favicon. Private windows never ask.
2. One cache thread reads `<profile>/favicons/<origin>.json` and `.icon` and hands back what it holds at once.
3. Origins with no entry, or a stale one, go to three fetch threads. Each reads up to 256 KB of the origin's home page, ranks its `<link rel="icon">` and `apple-touch-icon` links by how sharp they will be at 64 px, then tries `/favicon.ico`. Icons declared for `(prefers-color-scheme: dark)`, and GitHub's `<data-base-href>-dark.png` sibling, are dark icons. It keeps an icon for light tiles and, when it is a different one, an icon for dark tiles, each the first answer that is a PNG, ICO, JPEG, GIF or WebP and reads on that tile (`variants`). At most six icons are downloaded per site. SVG is skipped. Requests time out after 8 seconds and send no cookies.
4. A found icon is checked again after a week, a site with none after a day. A refresh that fails keeps the old icon.
5. A tile or row tries its page's own favicon first, then its site's icon for the current appearance, then the other one. `model::icon_fit` shows the first that reads on the tile (`legibility`), else tints a one-color glyph to `ink`, else puts the icon on an `ink` plate (`fix`), else shows the letter. Answers are remembered per icon and appearance, and worked out again when the appearance switches.
6. Essentials tiles whose icons look the same, by a coarse fingerprint of the shown pixels, show title letters instead.

The pixel work is plain Rust on decoded RGBA, with fixture images in the tests, so none of it needs AppKit or the network.
