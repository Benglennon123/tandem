# 0051. Tailors fit a site to the way you use it

- Status: proposed
- Date: 2026-12-02

Builds on [0029](0029-recipes-replay-a-task-without-the-model.md), [0031](0031-code-mode-is-the-only-way-in.md) and [0037](0037-agents-ask-before-what-cannot-be-undone.md).

## Context

People want to change the sites they use every day. Hide the Shorts shelf, drop a feed, widen a column, remove a cookie bar that comes back. Arc calls these Boosts: CSS and JavaScript kept per site and put on the page each visit. tandem calls them tailors, since each one fits a site to the way you use it. The line for them is "The site you love, your way." The human chose the name over Boosts, which is Arc's word.

Writing one is the hard part. You open the inspector, find a selector that lasts, write the rule and check it. That is what tandem's agents are good at. An agent can already open the site in its own tab, read it through `snapshot`, run code with `evaluate` and check the result. What it cannot do is keep that change, so it applies every time the human visits.

Three things make this harder than it looks:

- **Tailor JavaScript runs in the page, with the page's powers.** It sees the human's logged in session on that site, every visit, with no agent present. A bad tailor is a lasting cross-site script the human installed.
- **An agent can be led.** A page the agent reads can try to talk it into writing a tailor that sends data out. Approval has to show the human what they approve, and nothing may change after it.
- **It must be on before the page shows.** CSS applied after first paint flashes the thing it hides. Human tabs have no DevTools session ([0027](0027-agent-actions-and-snapshots-on-chromium.md)), so the engine cannot use `Page.addScriptToEvaluateOnNewDocument` there.

## Decision

A tailor is CSS, and optional JavaScript, kept per site and applied on every load of a matching page. Each one can be turned on and off, and so can every tailor on a site at once. The human makes one from Settings or from the page, or asks an agent to make one. Every tailor, whoever wrote it, waits for the human's review on its page, and runs only once they approve it.

### What a tailor stores

| Field | What it is |
| --- | --- |
| `id` | A random ID, stable across edits |
| `name` | A short line the human reads, such as "Hide Shorts" |
| `sites` | Where it applies. See [matching](#how-a-tailor-is-matched-to-a-page) |
| `css` | A style sheet. May be empty |
| `js` | A script, or nothing |
| `run_at` | `ready` (the default, at `DOMContentLoaded`) or `start` (before page scripts) |
| `on` | Whether it applies |
| `made_by` | `you`, or `agent` with the agent's name, such as `claude` |
| `live` | The version the human approved, which is the one that runs, or nothing |
| `approved` | The fingerprint of `live` |
| `waiting` | A new version waiting for review, with who wrote it and when, or nothing |
| `created`, `edited` | Times |

Tailors live in the profile, one JSON file each, in `<profile>/tailors/`, so each space profile ([0018](0018-space-profiles.md)) has its own. Sites turned off live next to them, in `<profile>/tailors/off.json`. A new crate, `tandem-tailors`, owns the format, the store, the lint and the fingerprint. It is plain data with no async and no engine, like `tandem-recipes`, and copies its store: one file per record, written to a temporary file and renamed.

Not in `tandem-settings`: a tailor holds code and who made it, and grows in number like recipes. Not in `tandem-recipes`: a recipe is a task an agent runs on request in its own tab, while a tailor runs on its own in every tab. They share an approval idea and site helpers, not a store.

`tandem_recipes::site::of` and `slug` move to `tandem-core`, since both crates need them and they are pure. The new site pattern type goes there too, because the engine and the broker both match against it.

### How a tailor is matched to a page

`sites` is a list of patterns. A pattern is one of:

- a host, `www.youtube.com`, for that host only
- a domain with a star, `*.youtube.com`, for `youtube.com` and every host under it

Both `http` and `https` match. Ports must match when the pattern names one. Paths are not part of the match, as for recipes. A tailor that cares about a path checks `location` itself. No regular expressions and no "every site": a tailor for every site is an extension, and out of scope.

Tailors apply to the top frame only. A tailor for `example.com` does not run in an `example.com` iframe on another site.

A tailor an agent proposes defaults to the one host it tested on. The human can widen it to the domain when approving.

### How the engine applies one

The engine already puts code in every frame before page scripts run, from the renderer's `on_context_created`, for passkeys (`passkeys/renderer.rs`) and notifications (`notify.rs`). Tailors use the same hook.

1. The app opens the store once and shares it with the broker and the chrome. The store's listener hands the engine every tailor that is on and approved, with the sites turned off, as a `TailorSet` with a generation number, through `tandem_engine_cef::tailors::set`. `TailorSet` and `ActiveTailor` are plain data in `tandem-core`. The broker never reaches the concrete engine.
2. The engine hands the set to renderers two ways. A new browser gets it in its `extra_info`, which every renderer process for that browser receives. A change goes out at once as a `tandem.tailors` process message to every live browser.
3. In the renderer, `on_context_created` for a main frame matches the document's URL against the set and applies what matches:
   - CSS goes in as a constructed style sheet added to `document.adoptedStyleSheets`. Constructed sheets are not blocked by a page's Content Security Policy, unlike a `<style>` element. The sheet is added again at `DOMContentLoaded` and `load` if the page replaced the list.
   - JS runs in the page's main world through the renderer's V8 context, wrapped in a function and a `try`, at `run_at`, once per page. Errors go to the console with the tailor's name and never stop the page. See [why the main world](#why-the-main-world).
4. `extra_info` is fixed when a browser is made, so a renderer can hold an old set. On each main frame load start the browser side sends the current set again, and a renderer that held an older one applies the new set late. Late CSS can flash. This is the rare case, after an edit, in a tab opened before it.
5. A tab can load without tailors: "Reload without tailors" in the page menu and the command bar. It lasts for that one load.

`tandem-mcp tailors` changes the same files from another process. The app looks at the folder every few seconds and sends the set again when it moved.

CSS keeps working on a site that rewrites its page without a load, such as YouTube, since the sheet stays. JS that must follow such a site watches for changes itself. The code mode docs tell agents so.

Tailors apply in agent tabs too, so the agent sees the page the human sees. See [tailors and agents](#tailors-and-agents).

Private windows apply their profile's tailors and cannot make or edit them.

### Why the main world

Chrome extensions run their scripts in an isolated world: the same page, but separate JavaScript globals. We considered it and chose the main world.

- An isolated world does not protect the human. It still reads and changes the page, its form fields and its cookies, and can still send them out. The risk the human approves is the same either way.
- What it buys is robustness. The page cannot see or break the tailor's code, and the tailor cannot clash with the page's globals. Wrapping each tailor in its own function gets most of that.
- The main world can do things an isolated world cannot, such as call a site's own functions or patch `fetch` to drop a feed request. Users of Arc's Boosts rely on this.
- CEF's renderer API gives us the main world's context. An isolated world needs engine work CEF does not offer.

If tailors clash with pages in practice, `run_in: isolated` can come later as an option.

### Tailors and agents

Code mode gets three methods on `tandem`. They are the only agent surface, as [0031](0031-code-mode-is-the-only-way-in.md) asks. They are flat names, like every other method, so each is bound and declared once.

| Call | What it does |
| --- | --- |
| `listTailors(url?)` | The tailors on the agent's page, or on `url`: name, patterns, on, waiting, and code |
| `previewTailor({ css, js?, run_at? } \| null)` | Applies the code to the agent's tab now, and on its loads until it is called with `null`. Returns what the code threw. The agent then reads the page with `snapshot` to check it worked |
| `proposeTailor({ name, sites?, css, js?, run_at?, replaces? })` | Hands a tailor to the human for review, and returns its ID and the lint's flags. `replaces` names one to change. It is kept as waiting and never runs until the human approves |

The `execute` tool's description is at the 4096 characters Claude Code shows, so the three declarations sit in its `code` argument instead, in `tailors.d.ts`, and only when tailors are on. With tailors off, what agents see is unchanged.

A typical run for "hide Shorts on YouTube":

```js
tandem.navigate("https://www.youtube.com/");
const css = "ytd-rich-shelf-renderer[is-shorts], ytd-reel-shelf-renderer { display: none !important; }";
tandem.previewTailor({ css });
if (tandem.snapshot({ query: "Shorts" }).nodes.length) throw new Error("Shorts still showing");
return tandem.proposeTailor({ name: "Hide Shorts", css });
```

`previewTailor` runs in the agent's tab only, through its DevTools session, with `Page.addScriptToEvaluateOnNewDocument` and the same constructed sheet under its own key, so it never touches the tailors the human approved. JS in a preview is page JavaScript, so it goes through `evaluate`'s per-site ask ([0037](0037-agents-ask-before-what-cannot-be-undone.md)). CSS alone does not ask.

Agents cannot turn tailors on or off, delete one or approve their own. `replaces` proposes a change to any tailor, and the human reviews it like a new one. Those choices stay with the human.

In an agent's tab, `snapshot` names the tailors on that page in its first line, such as `tailored: Hide Shorts`, so an agent that cannot find something knows a tailor may hide it. Later: `navigate(..., { tailors: false })` to load one page in the agent's tab without them, like "Reload without tailors".

Later, not in this record: a tailor that applies only in agent tabs, to strip clutter the agent never needs, which shrinks every snapshot of that site. `just bench-size` can measure it.

### Review and approval

Every tailor goes through the same review, whether the human or an agent wrote it.

1. **Wait.** A new tailor, or a change to one, is kept as waiting beside the version that runs. Nothing waiting ever runs.
2. **Review.** The next time the human is on a page it is for, a card shows over the page: who wrote it, the sites, and the full CSS and JS in mono, with nothing folded away. The lint's flags sit above the code. While the card shows, the page shows the tailor's CSS, so the human sees what it does. Its JS does not run until they approve.
3. **Approve.** Approve makes it the version that runs, and turns it on, with a fingerprint of the patterns, CSS, JS and `run_at`. Discard drops what waits. Not now hides the card until the tailor changes.

The card never takes keyboard focus, so a Return meant for the page never approves anything.

### Safety

- **Nothing runs until the human approves it.** The engine only gets tailors that are on and approved. The human's review shows CSS on the page and JS as text. Only an agent's own tab runs a preview's JS.
- **CSS is reviewed too.** CSS alone can send data out, through `url()` and attribute selectors. It is less dangerous than JS but not safe.
- **The lint points at what to read closely.** `tandem-tailors::lint` flags JS that reaches the network or builds code (`fetch`, `XMLHttpRequest`, `sendBeacon`, `WebSocket`, `EventSource`, `import(`, `eval`, `Function`, `src=`, `.cookie`, `localStorage`), and CSS with `@import` or `url()` to another origin. It is a reading aid. It does not block, and passing it proves nothing.
- **Agent tailors with JS stay off sites the human closed.** On a site where the human chose "Don't allow" for `evaluate`, `propose` with JS is refused.
- **Off is always one click away.** Every tailor has a switch. The page menu turns off every tailor on the site. "Reload without tailors" fixes a page a tailor broke.

The fingerprint guards against mistakes, not attackers. Anything that can write the profile can already change cookies and settings.

### In the chrome

A tailor looks the same whoever made it. It is the human's once approved, so it stays in ink, never the accent. While an agent works on one in its tab, that work shows like any agent activity: the trail steps "tried a tailor on the page" and "made a tailor, waiting for you". The review card names who wrote the code, so the human knows whose code they read. The look is in the "Tailors" section of `docs/brand.md`.

- **The page menu**, from "Tailors for this site…" in the page's context menu or the command bar: each tailor with its switch, "Review …" for one that waits, a switch for every tailor on the site, "Reload without tailors" and "Tailor settings…".
- **The review card** shows over the page a waiting tailor is for: Approve, Discard, Not now.
- **Settings** gains a Tailors pane, listed only while tailors are on: waiting tailors first, then the rest, each with its name and sites, a button to turn it on or off and one to delete it, then the sites tailors are off for.
- **The command bar** has "Tailors for this site" and "Reload without tailors".

Later, not built yet: a tailor symbol in the address bar, with a `needs-you` dot when one waits; an editor panel beside the page for writing one by hand, with a live preview; and "Tailor this site" and "Ask an agent to tailor this site" in the command bar. Until the editor, the human writes a tailor by asking an agent.

Model logic, such as the page menu's rows, waiting order and the card's text, is in `crates/tandem-ui-mac/src/model/tailors.rs` as plain data with tests. Matching is in `tandem-core`. The page menu and the review card are `apps/tandem-shell/src/tailor_menu.rs` and `tailor_review.rs`, and the pane is `mac/settings/tailors.rs`.

### Telemetry

One event, `tailor_saved`, with `made_by` (you or agent) and `has_js`. Never the site, name or code. It gets a row in `docs/telemetry.md`.

### Prototype and order of work

Behind `TANDEM_TAILORS=1`, read at launch, like recipes. Without it, nothing changes.

1. Done: `tandem-core` site pattern and `ActiveTailor`. The `tandem-tailors` crate: format, store, sites turned off, lint, fingerprint, with tests.
2. Done: engine: renderer apply, `extra_info`, the change message and the resend on load start. Broker: holds the store, owns the rules on who may change what.
3. Done: code mode `listTailors`, `previewTailor` and `proposeTailor`, with `tailors.d.ts`.
4. Done: chrome: brand section, page menu, the review card, the Settings pane, the command bar.
5. Later: the address bar symbol and the editor panel.

`tandem-mcp tailors` lists, shows, approves, discards, turns on and off, and deletes tailors through the profile, as for recipes.

## Consequences

- The human can change any site they use every day, by hand or by asking an agent in one line. The agent does the inspector work and checks its own result.
- Approved tailor JS runs with the page's powers on every visit, with no agent watching. The human's review is the only check on what it does. The lint helps them read, but a determined script can hide from it.
- Every save waits for an approval, even the human's own. That is one extra click for the human, in return for one path that always shows the code.
- Tailors can break sites, or hide something the human later needs. The page menu shows which apply, turns off a whole site, and "Reload without tailors" is one click.
- Agents see tailored pages, which can make snapshots smaller but can hide what the agent looks for. The snapshot names the tailors so it can tell, and it can load a page without them.
- A tab opened before an edit can apply the new set late, after first paint. CSS can flash once in that case.
- A page that replaces `adoptedStyleSheets` often can drop a tailor's CSS between checks.
- Tailor JS shares the page's globals. A clash is possible, and an isolated world is the fix if it happens.
- Tailors apply to the top frame only, so content in cross-site iframes cannot be changed.
- Each profile keeps its own tailors. There is no sync or sharing yet.
