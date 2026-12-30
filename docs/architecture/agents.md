# How agents drive tandem

How an agent connects, runs a script, acts on a page and reads it back. Start with the [overview](../architecture.md).

## One app

We ship one app.

| In `tandem-shell.app/Contents/MacOS/` | What runs there |
| --- | --- |
| `tandem-shell`, main thread | CEF's browser process and the AppKit chrome |
| `tandem-shell`, thread `tandem-mcp` | tokio, the broker and the MCP socket |
| `tandem-mcp` | The command agent configs name. A pipe from stdio to the socket |

```mermaid
sequenceDiagram
    participant A as Agent tool
    participant B as tandem-mcp
    participant S as tandem-shell
    A->>B: runs it, speaks MCP on stdio
    B->>S: connects to tandem.sock
    alt nothing answers
        B->>S: open -g, wait up to 30 s
    end
    S->>S: start CEF, then broker and MCP server
    B-->>A: bytes piped both ways
```

1. The agent tool runs `tandem-mcp`.
2. It connects to the socket. On macOS that is `~/Library/Application Support/tandem/tandem.sock`. `$TANDEM_SOCKET` overrides it.
3. If nothing answers, it starts the app with `open -g` and waits up to 30 seconds.
4. The shell checks that no other tandem owns the socket, starts CEF, and on CEF's ready hook starts the broker and the MCP server.
5. When the browser quits, the socket goes away and agents disconnect.

### Connecting an agent app

The welcome's last step and the agents page have a Connect button for Claude Code, Claude Desktop, Cursor and Codex. `tandem-mcp setup claude-code | claude-desktop | cursor | codex | print` does the same from a terminal, and `just connect <client>` builds the bundle and runs that. All of them use `tandem-connect`.

- It changes only tandem's own entry in the app's config, and only on a press. The file keeps its other bytes, its permissions and any symlink to it. If the app writes the file at the same moment, tandem starts over from the new contents. A file that does not parse is left alone.
- What a row says is read from the config each time. "Connected" means the entry runs this copy's `tandem-mcp`, on this app's socket, and the command is there. An entry for another copy, or for one that has moved, says so and offers to connect again.
- The entry holds the app's path, wherever the app is. If tandem moves later, the agents page offers "Connect again". An update keeps the path.
- From a disk image, or the read-only copy macOS runs of an app opened straight from Downloads, the path would soon be gone. tandem then says to drag it to Applications, and offers no button.
- Claude Desktop and Cursor count as installed when their app is in `/Applications` or `~/Applications`. Claude Code and Codex can sit anywhere, so they count once they have left their own files: `~/.claude.json` and `~/.codex`.

## Code mode

Agents drive tandem by sending JavaScript to the `execute` tool, a whole task or a loop over rows in one call. It is the only way in. The one other tool, `screenshot`, exists because a script cannot show the model an image.

```mermaid
sequenceDiagram
    participant A as Agent
    participant M as tandem-mcp
    participant V as V8 isolate
    participant B as Broker
    participant P as Page
    A->>M: execute(code)
    M->>V: new isolate, run code
    loop each tandem.* call
        V->>M: HostCall(op, args)
        M->>B: code/api.rs, as this agent
        B->>P: Page::act or Page::snapshot
        P-->>V: result
    end
    V-->>A: result and logs
```

1. `execute` starts a thread with a new isolate. It installs `console`, then `code/api.js`, which defines `tandem`.
2. Each `tandem.*` call sends a `HostCall` to the MCP task and blocks until the answer comes back. `code/api.rs` runs it on the broker with the agent's ID, so ownership and control apply.
3. The tool returns `{"result": ..., "logs": [...]}`, or `{"error": ..., "logs": [...]}` as a tool error. A result over 64 KB is refused with a hint to return less.
4. A run stops at 60 s or 128 MB of heap. Neither stops the browser.
5. The agent's code runs in the isolate, not in the page. `tandem.evaluate` is the one call that runs JavaScript in the page. See [page JavaScript](#page-javascript).

### Page JavaScript

`tandem.evaluate(tab, fn, ...args)` runs a function, or a string expression, in the tab's main frame, through `Runtime.evaluate` in the page's own world (`agent/evaluate.rs` in the engine). It returns JSON, at most 256 KB, within 10 s. It fails while a dialog is open. Recipes cannot use it: a replay refuses it, and a run that used it cannot be saved.

A script that only reads runs without asking. The broker first runs it with V8's `throwOnSideEffect` (`Page::read`), which stops it, past any `catch`, before it can change the page, send a request or await. It still asks when a password field is filled, or when the script names cookies or site storage (`tandem-broker/src/guard/reading.rs`). The storage check goes by the script's text, so it is not a wall. V8 is strict: `new URL`, `Object.assign`, `cloneNode` and every `await` count as more than a read.

A script that fetches or waits is not put to the human. It is refused at once, and the error tells the agent to `navigate` to each page and read it there. It goes by the words in the script (`async`, `await`, `then`, `fetch`, `XMLHttpRequest`), and only on a site where the human has not decided on scripts.

For any other script, the human allows it per site the first time: once, always or never, with always and never kept in `permissions.json`. Never stops reads too. See [approvals](#approvals). Still to do: refuse on sensitive sites, such as banks, mail and password managers, unless the human allows them, and keep the script's source in the action log, which now records only `evaluate`.

### Console and requests

`tandem.logs(tab, { all?, since?, match?, limit? })` returns the tab's console messages and finished requests as short lines, by default only errors and failures since the main frame's last load. `since: "last"` gives only what is new since the previous call. The engine keeps a bounded journal per page from the first time an agent drives it (`agent/journal` in the engine): console messages from CEF's display handler, without the DevTools `Runtime` domain, and requests from the `Network` events agent pages already turn on. Headers, cookies and bodies are never read. A human's tab keeps nothing.

### Approvals

An action that cannot be undone waits for the human. The broker judges each action before it runs, in `tandem-broker/src/guard`: a click on a control named like "Send", "Delete" or "Place order", Enter in a message field, or accepting a `confirm` that deletes. A click at a point is judged by the control under it, which the engine names through a snapshot with `at` set (`agent/pointer/under.rs`). A held action moves the tab to `awaiting_approval`, and the chrome asks in the agent panel's steps, or in a card over the page while the panel is folded (`tandem-ui-mac/src/mac/controller/approval/`). Allowed, the broker runs the held action itself. An `evaluate` that does more than read asks once per site the same way. `TANDEM_APPROVALS=0` turns it off for test runs.

The app always has the tool. `cargo test --workspace` builds `tandem-mcp` without V8, so it tests the API mapping in `code/api.rs` but not `execute` itself, and the server offers only `screenshot`. `just check-v8` runs the rest: `cargo test -p tandem-mcp --features code-mode`.

`execute` also takes `params` and `tab`, which the code reads as globals of those names. A page method's tab may be left out. `api.js` then sends `null`, and `code/target.rs` puts in the agent's current tab, which the broker keeps: the one it opened or used last, or a new one for a first `navigate`. Where a ref goes, `click`, `hover`, `drag`, `typeText`, `selectOption` and `uploadFile` also take a `{ role, name, near }` query. The run finds it with a `locate` the recipe trace records, then calls the action with its ref. `tandem.locate(tab, { role, name, near })` finds one node by its role, its name and the text of a node around it, on a fresh outline, and throws with what is there when none or several match. The node comes with its children, so `tandem.find` works inside a row it found. `navigate` takes paths relative to the tab's page, such as `./page-2.html` or a bare `page-2.html`. A bare name is a path when it ends in a file extension or has no dot. A snapshot the code returns whole comes back as its `text` and `truncated`, since its nodes are for code and many times bigger.

### Recipes

A recipe is an `execute` script that worked, kept per site with named inputs, run again with `run_recipe` for one tool call and no model. A prototype, on only with `TANDEM_RECIPES=1`.

1. Each code mode run goes through `code/run.rs`. A `tandem_recipes::Trace` sees every call: the names behind the refs it read, each target `locate` found, and whether it typed into a field that looks secret.
2. A run that returned without an error is the agent's proven run, kept by the broker per agent. `save_recipe` stores it in `<profile>/recipes/` with its site, its first page's path, its input names and its targets. Never input values. It refuses ref literals, tab IDs, secret inputs and runs that typed into a secret field.
3. A saved recipe waits for the human. `tandem-mcp recipes approve <url> <name>` approves it until Settings has a pane. Approval keeps a fingerprint of the site, script and inputs, so a change waits again.
4. `run_recipe` runs an approved recipe in the agent's tab, which must be on its site. The trace refuses calls that reach the human's tabs, leave the site or type into a secret field. A `locate` that misses names the line the proving run matched and what is on the page now, and the result says `stopped`.

## Action flow

1. The agent's script calls the `tandem` API, such as `tandem.click(tab, ref)` with a `ref` from a snapshot. `code/api.rs` turns it into one `tandem_core::Action`.
2. The broker checks that the agent owns the tab and that the tab is in `Agent`. If not, it returns `NotOwner` or `Paused` and nothing is logged.
3. The broker logs the action and calls `Page::act`. Every action returns the same `ActionResult`: `{engine, url, title, new_tabs, downloads, snapshot}`.
4. An engine error goes back to the agent as is. `Unsupported` means CEF cannot do it yet. `StaleRef`, `Obscured` and `Timeout` say what to do next.



### Agent tabs in the chrome

An agent's `tandem.openTab()` opens a tab in the agent group of the normal window the human used last, under the broker's tab ID. Its page loads at once, shown or not. The shell's `agent_tabs` backend hands the tab's browser to `tandem_engine_cef::agent::AgentPage`, which drives it through the page's own DevTools: `Page.navigate`, then the lifecycle `load` event of that loader, then a settle with a 50 ms quiet window, as below, since an app fetches or draws its content after `load`. `back`, `forward` and `reload` wait for the main frame's `load`, a move within the document, or a back-forward cache restore. `waitFor` polls the snapshot every 100 ms. The page's requests in flight are tracked from `Network` events for its life (`agent/inflight/`), so a `waitFor` that times out says whether the page has settled, with no request in flight for a second or more, or is still loading. A request in flight over 5 s is taken for a long poll and stops counting. Nothing takes focus. `closeTab` closes its tab through `EngineBackend::close_page`. Dropping the page, as when the agent disconnects, leaves the tab open and hands it to the human.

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
