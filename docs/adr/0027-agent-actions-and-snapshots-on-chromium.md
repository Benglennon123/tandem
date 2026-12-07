# 0027. Agent actions and snapshots on Chromium

- Status: proposed
- Date: 2026-11-29

Builds on [0026](0026-chromium-only.md). Its tools are now calls of code mode's `tandem` API, with `execute` and `screenshot` the only tools. See [0031](0031-code-mode-is-the-only-way-in.md).

## Context

Every agent tab now runs in CEF, but CEF's `Page` returns `Unsupported` for `accessibility_tree`, `click` and `type_text`. Agents also lack tools for hover, drag, scrolling, keys, selects, uploads, history, waiting, downloads and closing tabs. On the [agent benchmark](../../bench/docs/methodology.md) tandem scores about zero, while Playwright MCP passes most tasks.

Each new kind of input could be its own `Page` method and its own result type. That grows the engine trait with every tool and lets each tool report back in its own shape.

Playwright MCP's `browser_evaluate` lets an agent run page JavaScript. It works around missing tools, and so hides the gaps the benchmark is meant to show.

## Decision

### The contract

- `Page::act(Action)` replaces `click` and `type_text`. `Action` is one enum in `tandem-core/src/action.rs`: click, type, fill, select, hover, drag, press key, scroll, upload, navigate, back, forward, reload and wait.
- `Page::snapshot(SnapshotOptions)` replaces `accessibility_tree`.
- Every action returns the same `ActionResult`: `{engine, url, title, new_tabs, downloads, snapshot}`. By default `snapshot` holds only what changed.
- DevTools protocol details stay inside `tandem-engine-cef`. The broker and the MCP server sees only `tandem-core` types.

### The actions

This first shipped as one MCP tool per action. Since [0031](0031-code-mode-is-the-only-way-in.md) they are calls of the `tandem` API that `execute` runs, and `screenshot` is the only other tool.

Kept: `openTab`, `listTabs` (it gains `opener`), `requestHuman` and `handBack`.

| Call | Arguments |
| --- | --- |
| `snapshot` | `tab, { mode: interactive or full, ref?, query? }` |
| `click` | `tab, ref, { button?, count?, modifiers? }` |
| `typeText` | `tab, ref, text, { mode: replace or append, submit? }` |
| `fillForm` | `tab, { label or ref: value }`. What a value means depends on the field's role |
| `selectOption` | `tab, ref, values` |
| `hover` | `tab, ref` |
| `drag` | `tab, from, to`. Real HTML5 drag and drop |
| `pressKey` | `tab, key, { ref? }` |
| `scroll` | `tab, { ref?, to: down, up, top, bottom or into_view, pages? }` |
| `uploadFile` | `tab, ref, paths` |
| `navigate` | `tab, url`, or `{ to: back, forward or reload }` |
| `waitFor` | `tab, { text?, gone?, ref?, timeout_ms }` of at most 10000 |
| `readDownload` | `id`. Returns text, up to 64 KB |
| `closeTab` | `tab` |

There is no call that runs page JavaScript. The agent's script runs in a sandbox, not in the page. `tandem.evaluate` later added one, still without guard rails. See [page JavaScript](../architecture/agents.md#page-javascript).

`uploadFile` reads only from allowed folders. The profile's agent downloads folder is allowed by default, so a download can be uploaded again. A settings list in `tandem-settings` adds more. Any other path is refused with an error that names the allowed folders.

### Snapshots

- Compact text by default, one line per node, like Playwright's YAML. Code mode gets JSON.
- A line has the role, the name, the ref, the states and `value=`, plus `url=` on links. States are checked, expanded, selected, pressed, disabled, required, invalid with its message, focused, level, a slider's min, max and now, and scrollable with a percentage.
- Built from Chromium's own accessibility tree, one tree per frame, with frames and open shadow roots inlined. A cross-site frame in its own process is read through its own DevTools session, attached with `Target.setAutoAttach`, so it reads and acts like any other frame. Mouse events for a node in it go to that session, in the frame's own viewport. Routed through the page, Chromium's hit test of drawn frames lags in an agent's tab, and a press could land on the page and its release in the frame. Key, text and drag input still goes to the page, which gives it to the focused frame. Hidden inputs, `inert` and `aria-hidden` subtrees are left out.
- Refs are opaque strings, such as `e123`, or `f2e45` inside a frame. Each is tied to one node for its lifetime through `backendDOMNodeId`, never built from DOM IDs.
- A ref to a node that is gone fails with `StaleRef`. If exactly one node now has the same role and name, the broker points the ref there and says so.
- `interactive` mode keeps only what an agent can act on, plus the headings and text that name it. Long lists collapse ("… 4,980 more rows"). `query` filters by text. `max_bytes`, 24 KB by default, caps the output and ends it with a truncation marker.

### On CEF

- Agent tabs open in the chrome, in the agent group of the window the human used last, under the broker's tab ID. They used to open as separate CEF Views windows that the chrome never saw, which never returned from `open_tab` in the background-launched app and would have taken focus.
- The DevTools protocol runs inside the process, through `SendDevToolsMessage` and a message observer, in `embed/devtools.rs`. The observer is added the first time an agent drives a page, so the human's tabs never get one.
- Navigation goes through `Page.navigate` and waits for the lifecycle `load` event of its loader. A `load_url` sent while a new browser was still loading `about:blank` was dropped.
- Clicks scroll the node into view, take the centre of its box, check what is under that point, then send trusted mouse events. If an overlay covers the target, the click fails with `Obscured {by, name}`.
- Keys and text use Chromium's key and text input calls. `selectOption` sets the value on the node and fires `input` and `change`. `drag` uses Chromium's drag interception. Uploads set the file input's files. `scroll` sends a mouse wheel event over the box. `waitFor` polls the accessibility tree.
- After each action the page settles before the result returns, without fixed sleeps.
- A `window.open` from an agent tab registers as an agent tab with the same owner, and keeps `opener`.
- Agent downloads go to a folder per profile that the broker knows, never `~/Downloads`.
- Injected input never takes focus and never counts as a takeover.

### When the tree is not enough

Some pages need more than the accessibility tree. These close the gaps.

- `screenshot`: `tab, ref?, full_page?`. It captures the viewport, one element or the whole page through `Page.captureScreenshot`, and returns an MCP image. Images are JPEG at quality 60. Image pixels are viewport CSS pixels unless the region is wider than 1568, the most Claude reads at full size, when it is scaled down. A full page is cut at 3200 CSS pixels. The result says how a point in the image maps to a click. Code mode gets the bytes.
- `click` also takes `x, y` in viewport CSS pixels instead of `ref`, for canvas and other things outside the tree. It uses the same pointer path as a click by ref, with the same check of what is under the point.
- JavaScript dialogs in an agent tab never show to the human and never block the agent. The dialog handler keeps Chromium's callback. Each `ActionResult` and snapshot shows the open dialog as one line, and `handle_dialog` (`tab, accept, text?`) answers it. Any other action on that tab fails with a one-line error until it does. `beforeunload` counts as a dialog. Dialogs in the human's tabs show as before.
- An HTTP login in an agent tab fails the navigation at once, with an error that says to put the user and password in the URL or call `tandem.requestHuman`. Chromium sends credentials from the URL when the site asks, so no credentials tool is needed.
- A certificate error in an agent tab fails the load with an error that names it and says to call `tandem.requestHuman`. Agents never accept a certificate. One the human accepted earlier in the session is trusted, as in the human's tabs.

Both failures are a line of text, not a prompt, because a prompt the agent cannot see is a hang. Credentials in the URL are the simpler of the two ways through: nothing new to store and no new tool.

### The human channel

The `human-*` benchmark tasks need someone to act as the human. A development-only connection, behind a flag, offers `human_open_tab`, `human_navigate`, `human_takeover` and `human_hand_back`. The runner uses it with the fixture server's `/__bench/runs/<run>/human/<action>`.

## Consequences

- One action path and one result shape. A new kind of input is a new `Action` variant, not a new trait method.
- Agents see what changed after each action, so most tasks need fewer snapshots.
- Without a page JavaScript call, a task tandem cannot do shows as a failed task. That points at the missing call.
- Uploads cannot read arbitrary files, so an agent cannot send a file it was not given.
- The engine trait changes. The shared fake engine is gone: the broker and MCP tests each keep a small recording engine that loads nothing, so they test rules, and page behaviour is tested in the engine's pure modules and a background run.
- A page an agent cannot read from the tree can still be seen and clicked, at a cost in context. Screenshots stay opt in.
- Credentials in a URL can end up in the agent's transcript. The human gives them in the task, so they are already there.
- The human channel is test-only. It never ships in a release build.
