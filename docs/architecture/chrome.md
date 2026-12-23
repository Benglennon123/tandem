# The chrome

The native macOS window around the pages: sidebar, command bar, windows, split view, settings and the welcome. Model logic is plain data in `tandem-ui-mac/src/model/`, drawn by AppKit in `mac/`. Start with the [overview](../architecture.md).

## Tabs in the sidebar

`tandem-ui-mac::model::browser` holds a window's spaces and tabs as plain data, one file per job: `arrange`, `closing`, `essentials`, `folders`, `pinned`, `recent` and `page`. Section rules live on `Section`: which one holds agent tabs, which keeps its tabs on close, which holds folders, which can be cleared, which belongs to the window rather than a space. A new section answers the same questions.

- Essentials are a grid of tiles above every space, up to 8, one grid per profile. Only the human adds them: an import makes Pinned folders, never Essentials. Every space shows the grid of its profile, and an Essential loads in that profile. They keep their page and unload on close like pinned tabs. Showing one makes it the space's active tab without leaving the grid or the space. Agent tabs never join.
- Folders are named, collapsible groups in a space's Pinned section or tab list, one level deep. Each section's list stays the one order of its tabs. A folder names some of them, and `model::folder::tidy` keeps its tabs together after every change. A folder goes away with its last tab. A folded folder still shows its active tab. A folder takes its section's rules: pinned tabs unload on close, tab list tabs close. Tabs in a folder are never archived or bulk closed.
- Ctrl+Tab and Ctrl+Shift+Tab walk the space's tabs in most recently used order. Each space keeps its own order, and an Essential shown in a space joins that space's order. A cycle steps through a snapshot and only reorders when Control comes up, which the app-local event monitor reports.
- Cmd+1..9 and Cmd+Opt+Down and Up go in sidebar order, `Browser::sidebar_order`: Essentials first, left to right, then pinned, tabs and agents. Cmd+9 is the last of them.
- Dragging a row shows an ink insertion line and moves the tab on release. `SpaceLayout::drop_target` picks the nearest gap a tab may land in: agent tabs only in the agent group, yours only outside it. Dropping between Pinned and Tabs pins or unpins. Dropping on a folder header or between its tabs puts the tab in the folder. Over the Essentials grid it picks the slot under the pointer and the line stands upright. With no Essentials yet, the space name takes the drop. Dropping on a space dot moves the tab to that space. Dropping outside the window moves it to another window.
- A tile drags both ways: within the grid it reorders, among the rows it leaves the grid. A folder header drags its folder between top level entries of Pinned and the tab list, pinning or unpinning its tabs as it crosses, `SpaceLayout::folder_drop_target`. A press on a folder header that never moves folds it.
- The Essentials tiles live in one view above the space pages, so they hold still while spaces slide. Each space's layout reserves the same room for them.
- "Clear" on the Tabs header closes every unpinned tab of yours in the space. Agent tabs stay. Bulk closes, from Clear or the tab menu, go on the closed stack as one batch, so one "Reopen closed tab" brings them all back.
- The Closed list's × button, or ⌘⌫ on its highlighted row, forgets one closed tab for good. Its batch mates stay closed. The command bar's closed list takes ⌘⌫ the same way.
- Pinned tabs remember their pinned page. Closing one unloads it in place.
- Pinned tabs and Essentials are start points. A link the human clicks in one, to another page, opens in a new tab, so the start page stays put. Typed URLs, history, redirects and form posts stay in the tab, so a login can finish where it started. A link back to the pinned page loads in place. `Tab::opens_link_in_new_tab` decides the URL, `tandem-engine-cef`'s `start_page` decides which navigations count, and the request handler cancels the load and raises `PageEvent::OpenTab`.
- The tab menu, from a right click or Control click, comes from `model::tab_menu`, and so does the folder menu. A middle click closes a row. Cmd+Shift+D duplicates. Renaming a folder asks with a native sheet.
- Closing your tab shows the next of your tabs, never an agent's unless nothing else is left.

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
- Loading ahead, on by default and off with `TANDEM_LOAD_AHEAD=0`: the top match's site is warmed through `ContentSource::warm`, and a page the human opens often loads in one hidden page that Return moves into the new tab. The policy is `model::ahead`, the clock and the hidden page `mac::controller::ahead`, the warming `tandem_engine_cef::preconnect`, and what a hidden page may not do `tandem_engine_cef::ahead`.

`mac::latest` runs the two workers. Each keeps only the newest job, so a burst of keystrokes costs one read and one fetch.

## Windows

The chrome opens any number of windows. `tandem-ui-mac::mac::BrowserWindows` owns them.

- Each window has its own spaces and tabs. A new normal window copies the space names of the last one, empty.
- Drag a tab onto another window to move it there without a reload. Drop it on the desktop to give it its own window.
- Agent tabs open in the most recently focused normal window.
- Private windows share one in-memory CEF request context and one private `tandem-session` session. Neither touches disk, and both end when the last private window closes. Private tabs never reach the broker.
- Each space belongs to a profile. Default uses the global CEF context. A named profile has its own on-disk context and `tandem-session` session, keyed by one `SessionId`.
- The session file saves every normal window. A window closed while others stay open leaves it. See [what is never lost](data.md#what-is-never-lost).
- A link from another app opens in a quick window, a small window of its own that belongs to the normal window used last. Its page loads in the active space's profile, and "Open in" moves it into that space as a tab without a reload. Settings > General can open these links as tabs instead.
- AppKit's own window restoration is off. The app delegate tells AppKit not to save or restore window state, since the session file already restores tandem's windows.

## Split view

Two tabs of one space share the page sheet side by side, yours and yours or yours and an agent's. `model::split` holds the pair and its geometry, `model::browser::split` the rules, and `mac::controller::split` the views.

- A `SplitPair` joins two tabs, left and right, with the left pane's share of the sheet, held between 20 and 80 percent. A tab sits in one split at a time. Two agent tabs never share a sheet.
- The space's active tab is the focused pane, so focus needs no state of its own. A click in the other pane activates its tab before the click reaches the page, and then counts as input there, so it can take over an agent's tab.
- Showing a tab outside the pair hides the split but keeps it. Showing either tab again shows both.
- Closing, unloading or moving either tab to another space or window ends the split. If the closed tab had focus, its mate takes it and fills the sheet. Reordering, pinning or making an Essential keeps the split.
- `SplitLayout` turns the sheet size and ratio into two pane frames and a 1 px `rule` divider, on whole points. The controller puts them straight onto the page views.
- The focused page stays in `Ui::mounted`. The mate is held beside it. When focus crosses the rule the two trade places without leaving the sheet, so neither page remounts.
- An agent's pane keeps its outline in its state's color with or without focus. The sheet's own outline gives way to the panes'. The control pill centres over the focused pane.
- Dragging a tab onto the page splits too. `model::split_drop` follows the pointer to a side of the page and has the frames of the slide, `model::browser::split_drop` says what a drop there makes, `mac::controller::split_drag` opens the empty pane while the tab is held, and `split_card` draws it and the card in hand. Pressing a row already shows its tab, so `Shown` remembers what the page was before the press: that is the page to split, and what shows again once the tab leaves the list. The browser is not split until the drop.
- Resting on a tab's row brings a card with Pin and Split, after Ardia's hover card. `model::tab_card` has its timing, buttons and layout, `mac::controller::tab_card` runs the clock and draws it, and a press is the same `TabAction` the tab's menu sends.
- The tab menu offers "Open in split view", "Swap split panes" and "Close split view". The command bar has the same, plus "Focus other pane". `Opt+Cmd+S` splits the active tab with the next one or ends its split. `Opt+Cmd+\` moves focus across.
- Splits are not saved with the session yet, and the divider does not drag yet. `model::split::ratio_at` is the maths for it.

## Idle tabs

A human tab off screen for 10 minutes gives its Chromium browser back. Its row keeps the title, favicon and URL, and selecting it loads the URL again. See [performance](../performance.md).

A tab's browser is made asynchronously. The tab gets its page view at once and the browser arrives a moment later. Commands sent in between wait and run on arrival.

- `model::unload::IdleTabs` remembers when each loaded tab left the screen and picks the ones due. It never picks the active tab, agent tabs, tabs playing sound or tabs with a download running.
- The shell checks every window once a minute, then checks that live browsers do not outnumber page views. `model::pages::PageViews` owns every page view a window holds. See [live counts](../performance.md#live-counts).
- `tabs.unload_idle` and `tabs.unload_after_minutes` in `settings.json` turn it off or change the time.
- Under memory pressure, the minute check does not wait. When macOS reports warning pressure, each window unloads its largest hidden tab, and under critical its three largest. A tab must have been off screen for a minute and hold at least 32 MB, its share of its renderer. The same tabs are safe as above, and turning unloading off turns this off too. `chrome::pressure` reads the level and each process's footprint. `IdleTabs::largest` picks the tabs. The engine knows each tab's renderer from `renderer_sites`. `TANDEM_MEMORY_PRESSURE=warn` or `critical` pretends, for a background run.
- The tab in front and the tab left last also unload once the human has been away for 30 minutes (`AWAY_AFTER`), or for the unload time in settings if that is longer. "Never unload" in settings turns this off too.
  - Away means tandem is not the active app, the same reading memory relief uses. The tab left last goes once that has lasted the limit.
  - The tab in front, and its split mate, also wait until the window has been out of sight for the limit. `NSWindow.occlusionState` says so: covered, minimized, on another Space or with the display off. A window partly visible beside another app keeps its page.
  - The page is asked for its last frame, scroll position and unsent input first, and unloads on a later check. Its sheet keeps the frame.
  - The page loads again when the window comes into sight or becomes key, whichever is first (`back_in_sight`), under its last frame. A frame is kept for 90 minutes, or 2 hours with a longer unload time. After that the return starts from a blank sheet.
  - Pinned tabs, Essentials, sound, downloads, calls, camera, microphone, screen share, picture in picture, HTML fullscreen, open DevTools, unsent input, agent tabs, private windows and streaming sites in WebKit stay loaded. So does a page that does not answer. Video that is paused or muted does not, and may lose its place.
- What unloading costs is counted: each return to an unloaded tab, with why it unloaded, how long it was away and how long it took to load, and each back step the back/forward cache missed. They go to the memory history and the `tab_reloads` event. See [what savings cost](../performance.md#what-savings-cost).
- A tab that loads again comes back where the human left it. As a tab leaves the screen, the shell asks its page how far it is scrolled (`LiveBrowser::ask_place`). The renderer answers from inside the main frame, and `places` keeps the answer by tab. When an unloaded tab gets a new browser, the first commit of the same URL scrolls back (`tandem_engine_cef::place`). The script retries for about three seconds while the page grows, and stops as soon as the human scrolls, clicks or types. A page that scrolls inside its own container, as many web apps do, reads as at its top and starts there. Back history and form fields are still lost.

## Pointer targets

Whether a click goes to the chrome or to a page is decided in `tandem-ui-mac::model::pointer`, as plain data with unit tests.

- `HitRule` is what one view's `hitTest:` does. Every override in `mac/` asks it: a decoration lets every point through, even at alpha zero. Build views laid over the page that only paint with `Surface::decoration`.
- `WindowScene` is the window's stack of layers in every mode: sidebar expanded, compact or peeking, split, Glance, command bar, find bar, pill, downloads, page dialogs, covers and HTML fullscreen. `target_at` gives `Chrome(part)` or `Page(tab)`.
- Takeover and split focus ask the scene whether a click landed in a page. Debug builds compare it with AppKit's own hit test and log a warning if they disagree. A new overlay over the sheet goes in the scene too.

## VoiceOver and the keyboard

What VoiceOver says is plain data with tests in `tandem-ui-mac::model::access`: a role, a label and a state for every sidebar row, tile, space dot, toolbar button, shelf tool and agent panel button. `mac::access` puts it on the views.

- The chrome draws its controls as `Surface`s, and one `EventView` per part takes every click. A surface that is one control answers VoiceOver's press with a click at its own spot, sent through that `EventView`. So VoiceOver, Full Keyboard Access and the sidebar keys run the code a mouse click runs.
- A control hides its labels and icons from VoiceOver, so it reads as one thing. Spaces off screen are hidden whole.
- `model::access::announce::Announcer` says when an agent tab starts to need the human, at once, and when it is done, politely. Nothing else.
- F6 runs `Command::FocusSidebar`. `model::sidebar_focus` holds the ring and the keys. While the ring shows, the sidebar is first responder, and a click elsewhere ends it.
- Increase Contrast swaps the quiet tokens for `Color::contrast_pair` in `mac::style`.
- Web pages read through Chromium's own accessibility. CEF keeps it off until the app turns it on, so `tandem-engine-cef`'s `screen_reader` turns it on in every browser while VoiceOver or another assistive app asks for it.
- `cargo run -p tandem-ui-mac --example chrome -- --snapshot <png> --accessibility` logs the tree VoiceOver would find, from inside the app.

## First-run welcome

The first launch opens a welcome that fills the browser window. `model::welcome` holds its steps, its copy, its flow and motion, its layout and the Essentials it suggests. The view lives in `mac/settings/welcome/`. `mac::controller::cover` hosts it in the window.

- A fresh profile opens the window filling the screen's visible frame, not macOS full screen, with the sidebar closed and no tab. Later launches use the frame AppKit saved, if it is still on a screen. See `model::windows::first_frame`.
- Steps: a greeting, import, Essentials, search engine, default browser. Import, search and the default browser reuse the settings sections and share the settings page's `Prefs`, so a choice shows in Settings too.
- The welcome covers the sidebar, the page and the command bar. While it shows, the sidebar does not peek and chrome commands and their menu items are off, so Return and Escape reach it. The traffic lights stay.
- Essentials are suggested from history, so they are the human's own most visited sites after an import, one per host. Local hosts and pages only agents visited are left out. The top four start ticked. "Start browsing" adds the ticked ones to the window. "Skip setup" and Escape leave without adding any.
- When it closes on a window with no tabs, the command bar opens.
- `settings.welcome.shown` is set when it opens, so leaving it early does not bring it back.
- Titles use the display serif, the only place in the app it appears.

## Settings

Settings show on the page sheet, where a web page would be, with the sidebar beside them. `model::settings_page` holds the panes, their copy and the layout. The view is `mac/settings/page.rs`, and `mac::controller::cover` hosts it.

- The gear at the left of the sidebar's tool shelf, Cmd+Comma, the app menu's "Settings…" and "Settings" in the command bar open them in the window the human used last, private or not. With no window open, a normal window opens for them.
- A list of panes runs down the left: Appearance, Search, Tabs, Default browser, Import. The pane you pick shows on the right, under its title and one quiet line, and scrolls when the sheet is short. The arrow keys walk the list.
- They act like a page. The address bar reads "Settings" and the gear stays lit. Showing another tab or space leaves them. Cmd+W, Done and Escape close them. They open again on the pane shown last.
- `cover` places a page in one of two ways: over the whole window for the welcome, or on the sheet for settings. Only one shows at a time. The sidebar and chrome commands keep working on the sheet.
- Both pages share one root view, `mac/settings/stage.rs`, which draws their buttons and takes their keys.
- Appearance options are picked from tiles that draw the window with the option applied (`mac/settings/preview.rs`, geometry in `model::settings_preview`). Density and paper grain are stored in `settings.json` but not drawn yet, so the page leaves them out.
- The sidebar side comes from `appearance.sidebar_side` and lives on `model::Sidebar`, not in the saved session. `model::layout::chrome_layout` puts it on either edge. On the right, peeking measures from the right edge, and the traffic lights stay at the top left above the sheet instead of riding the sidebar. On top, `model::layout::strip` lays the sidebar out as a two-row tab strip across the window. A space's tabs still lay out as a `SpaceLayout`, so rows, hits, drags and holds are shared; only its drop gaps aim along `x`. Compact hides the strip above the window and it peeks from the top edge. The strip has no space name, dots or new space button: its space button opens `model::space_menu::switcher_menu`, which switches spaces, makes one and renames the space. `mac::controller::strip` frames the strip, owns the space, downloads and settings buttons, places the shelf's agents, update and account buttons at the toolbar row's end, and hangs the downloads shelf in a card under its button. Once tabs reach their narrowest, the items after `SpaceLayout::fixed` scroll along `x`, with the offsets of `model::sidebar_scroll`. Rows are built again when the sidebar moves between a side and the top, as their heights differ.

## Web panels

A web panel is a small page beside the human's page, such as a chat or music, kept loaded while hidden.

- Panels are a prototype, on only with `TANDEM_WEB_PANELS=1` at launch. The shell sets `PanelSettings::enabled` from it, and never saves it. Off, the window shows no icons or panel menu items, and holds no panel page.
- The list lives in `settings.json` under `panels` (`tandem_settings::PanelSettings`). Every normal window shows it. A window that changes it sends `WindowRequest::PanelsChanged`, and the coordinator gives the others the new list and the shell saves it.
- `model::web_panel::WebPanels` holds a window's list, its open panel and the page each panel has loaded. `model::web_panel::layout` places the panel beside or over the page, its header and its icon bar. All plain data with tests.
- `mac::controller::web_panels` builds the card and the bar. It asks `ContentSource::view_for_panel` for a page, which the shell makes in the Default profile, and `PageViews` counts it, so the live count check holds.
- Panel pages are outside the `Browser` model, like Glance and quick windows. Idle unload, the session file, history and the broker never see them, so agents cannot drive them.
- "Use phone layout" sets the user agent of that page through DevTools, in `tandem-engine-cef/src/mobile_agent.rs`.

## Site icons

An Essential or an imported bookmark has a URL but no page until the human opens it, so no engine has reported its favicon. `tandem-favicons` finds one without an engine.

1. After each render, a normal window asks for the icons of its Essentials and pinned tabs that have no favicon. Private windows never ask.
2. One cache thread reads `<profile>/favicons/<origin>.json` and `.icon` and hands back what it holds at once.
3. Origins with no entry, or a stale one, go to three fetch threads. Each reads up to 256 KB of the origin's home page, ranks its `<link rel="icon">` and `apple-touch-icon` links by how sharp they will be at 64 px, then tries `/favicon.ico`. Icons declared for `(prefers-color-scheme: dark)`, and GitHub's `<data-base-href>-dark.png` sibling, are dark icons. It keeps an icon for light tiles and, when it is a different one, an icon for dark tiles, each the first answer that is a PNG, ICO, JPEG, GIF or WebP and reads on that tile (`variants`). At most six icons are downloaded per site. SVG is skipped. Requests time out after 8 seconds and send no cookies.
4. A found icon is checked again after a week, a site with none after a day. A refresh that fails keeps the old icon.
5. A tile or row tries its page's own favicon first, then its site's icon for the current appearance, then the other one. `model::icon_fit` shows the first that reads on the tile (`legibility`), else tints a one-color glyph to `ink`, else puts the icon on an `ink` plate (`fix`), else shows the letter. Answers are remembered per icon and appearance, and worked out again when the appearance switches.
6. Essentials tiles whose icons look the same, by a coarse fingerprint of the shown pixels, show title letters instead.

The pixel work is plain Rust on decoded RGBA, with fixture images in the tests, so none of it needs AppKit or the network.
