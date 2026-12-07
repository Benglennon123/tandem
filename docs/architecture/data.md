# Your data

What tandem keeps in the profile, how it survives a crash, and how quitting saves it. Start with the [overview](../architecture.md).

## Session state

Chromium keeps cookies and storage in the profile's request context. Agent tabs load in it too, so they share the human's logins. A named profile has its own on-disk context, and private windows share one in memory. See [ADR 0026](../adr/0026-chromium-only.md).

`tandem-session` keeps what Chromium does not: `SitePermissions`, the sites the human let use the camera, microphone, location and the like, and the sites where the human turned ad blocking off or on.

`tandem-site-rules` keeps the human's site rules for agents: plain text, told to every agent on the site. They guide agents and stop nothing. See [ADR 0051](../adr/0051-site-rules-for-agents.md).

## Browser session

The chrome saves its model to `<profile>/session.json` so a relaunch picks up where the human left off. `tandem-ui-mac` owns it. Every normal window is saved, see [what is never lost](#what-is-never-lost).

- `model::saved::SavedSession` is the file's shape: the Essentials, spaces, pinned tabs and tabs with URL and title, each pinned and Essential tab's pinned page, folders and which tab sits in which, in Pinned or the tab list, order, the active tab of each space (an Essential or one of its own) and the active space, folded sections and folders, compact mode, sidebar width and typed URLs. It also holds the named profiles and each space's profile. Other normal windows sit in `windows`, each saved the same way, in the order they opened. Default's Essentials sit at the top level and each named profile's in its profile entry. It has a `version` field, now 8. `SavedSession::migrate` reads version 1 files, where each pinned tab's URL becomes its pinned page, version 2 files, which have no Essentials or folders, version 3 files, which have no profiles, version 4 files, which have no folders in the tab list, version 5 files, which have no closed tabs, version 6 files, which save the first window only, and version 7 files, which have one grid of Essentials, kept as Default's. A bump adds a step there, a test, and a fixture in `crates/tandem-ui-mac/tests/fixtures/session/`.
- Restore is a pure function, `SavedSession::restore`, and `SavedSession::restore_or_first_run` picks the launch state. `tests/session_round_trip.rs` checks capture, save, load, migrate and restore over hundreds of generated browsers.
- `store::SessionStore` writes it on a background thread. Each window saves through its own `store::WindowSession`, and the writer puts them in one file. A change is written after 300 ms without changes, or at most 1 s after it was made. The shell flushes it as quitting starts and once the run loop ends.
- Each write goes through `tandem_durable::write`, and loading through `tandem_durable::read`. See [what is never lost](#what-is-never-lost).
- Private windows are never saved, see `model::saved::saves_window` and [ADR 0010](../adr/0010-windows-and-private-windows.md). Splits are not saved.
- Closed tabs are saved, archived ones and agents' included, so the Closed list survives a relaunch (`model::saved::closed`, version 6). Each keeps its page, space by index, section, place, folder by name, who closed it, and when, in seconds since 1970, so ages and "Keep closed tabs" go by the wall clock. An agent's closed tab comes back among your tabs, still marked as the agent's close. With "Until you quit" the controller leaves them out of the file (`SavedSession::without_closed`), so quitting clears them. Until the settings arrive at launch it keeps them, so an early save never drops them.
- On launch only the active tab loads. Other tabs load the first time they are shown.
- Agent tabs are not saved. See [ADR 0007](../adr/0007-session-restore-drops-agent-tabs.md).

## What is never lost

A crash, a forced quit, a kill or power loss never loses the human's stuff. See [ADR 0055](../adr/0055-the-humans-stuff-survives-any-exit.md).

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
- `app_started` reports whether the run before quit normally, for the crash-free sessions rate, and `store_recovered` reports a damaged file. See [telemetry](../telemetry.md).

What can still be lost: up to 1 s of session changes in a crash, the last change to a damaged settings, permissions or tailor file, and what is never saved, such as splits, back history, form fields, scroll places after a relaunch and private windows.

## History

`tandem-history` keeps every committed top-level navigation of a visible tab in `<profile>/history.sqlite`. See [ADR 0009](../adr/0009-pinned-tabs-are-the-bookmarks.md).

- `model::history::HistoryLink` records a visit when a tab's page reports a new URL, and the title when it arrives. Only `http`, `https` and `file` pages are kept.
- Writes go through `HistoryWriter`, one thread every window shares, so the main thread never waits on SQLite. Clearing waits for queued writes first.
- Each page row holds the URL, title, human and agent visit counts, and the last visit and visitor. Each visit row holds its time and visitor.
- The command bar fuzzy matches history and nudges the score by frecency. An agent visit counts a quarter of a human one.
- ⌘Y lists history newest first, with search. ⌘⌫ removes a page. ⇧⌘⌫ clears the last hour or everything, and the typed URLs.
- `agent_tasks` and `agent_lines` keep agent history for the agents page, one task per connection, for 30 days. See [ADR 0050](../adr/0050-agents-page.md).
- There are no separate bookmarks. Pinned tabs fill that role and session restore saves them.
- Before an import reads another browser's data, the human picks that browser's folder in an open panel. Recent macOS blocks reading another app's data otherwise, and the pick grants access to everything inside, with no Full Disk Access. The panel opens on the browser's folder in `Application Support` and says why macOS asks. Full Disk Access stays as the fallback if macOS still blocks it.
- Chrome, Arc and Brave are read as Chromium: `Bookmarks` and a copy of `History` from every profile. Arc's `StorableSidebar.json` adds its spaces, pinned tabs, folders and favorites. Zen and Firefox are read from a copy of each profile's `places.sqlite`.
- Imports from other browsers merge into history once, as the human's visits. Their bookmarks are command bar results only, with no visits. The `imports` table remembers what was merged, even after a clear. See [ADR 0015](../adr/0015-imports-land-in-history.md).
- Unless the human turns it off, an import also fills the window they use. Folders inside the bookmarks bar or toolbar, and other top-level folders such as Arc spaces, become Pinned folders. Loose pages in a favorites root become Essentials. The plan is `model::import_setup`, applied by `model::browser::imported`. Repeats are skipped, so importing twice adds nothing.

## Quitting

Cmd+Q sends `terminate:`, which `tandem-engine-cef::mac` turns into `page::close_all_browsers`. Only the first quit request does anything. Quitting must look immediate, so it runs the app's `runtime::on_quit` hooks before Chromium is asked for anything:

1. Every window is ordered out and the app hides, so focus moves on at once.
2. The session and history are written and waited for.
3. Every browser window closes. That drops its pages and their views. An embedded page reports closed only once its view is freed.

Then every browser is force closed, so no "Leave site?" prompt can wait on a window that is gone. The message loop ends when the last one reports closed, or after 1 second at most. The session is flushed once more and telemetry sends what waits. Then `CefShutdown` runs out of sight, and the process exits. The last writes come before `CefShutdown` because Chromium ends the process if it runs past 10 s. Each step logs `elapsed_ms` since the quit began. A `CefShutdown` still running after 2 s logs `cef still shutting down`. See [slow quits](../performance.md#slow-quits-on-a-busy-disk).
