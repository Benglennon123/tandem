# 0058. Page comments for coding agents

- Status: proposed
- Date: 2026-12-05

Builds on [0028](0028-agents-take-the-humans-tabs.md), [0031](0031-code-mode-is-the-only-way-in.md), [0051](0051-site-rules-for-agents.md) and [0055](0055-the-humans-stuff-survives-any-exit.md).

## Context

The human sees a bug on their own site, on localhost or staging, and wants a coding agent in their editor to fix it. Today they describe the element in words and the agent hunts for it. `listHumanTabs` and `takeTab` let an agent reach the page, but the human has no way to say "this one".

A comment on the element makes "this one" a gesture. The agent gets the page, the element, what is around it and a picture, and fixes the code.

## Decision

### The human points and writes

Comment mode turns on from ⇧⌘M, the tab menu's "Comment on page" or the command bar. It shows one small thing at a time, so it reads as a mode of the page rather than a panel beside it:

- **A pill** at the page's top centre says "Click anything to comment", with the count of open comments and a close button. It is the one sign the mode is on.
- **Highlight and pick.** The tab gets a DevTools session for as long as the mode is on. Chromium's own inspect mode (`Overlay.setInspectMode`, `searchForNode`) highlights what is under the pointer in a quiet ink tint, with no tooltip, and a click picks the element instead of reaching the page. Picking stays on the whole time, so a click elsewhere moves on. Nothing is added to the page to hover. Human tabs otherwise get no DevTools session, and this one goes when the mode ends, unless an agent took the tab meanwhile.
- **One card**, beside the element. On an element with no comment it is a field: Return saves. On an element that has one, or its pin, it is that comment: the words, what an agent did with it, one quiet action (Copy prompt, or Reopen once done) and a menu with the rest.
- **Pins.** A small script in an isolated world draws numbered pins in a closed shadow root, hidden from assistive tech and agents' snapshots, and never takes a click. It finds each element by its CSS path, then its text, then its accessible name, and uses the saved box only to choose between several. A pin it cannot find is not drawn, and the comment says "Can't find this element on the page now". It checks again on scroll, resize, DOM changes and every half second, so pins follow layout changes and reloads.
- **The list** drops from the pill's count: one line per comment, this page's by pin number, then the site's other open ones with their path. A row scrolls to its element and opens its card, or goes to its page first.
- Escape steps back: the card, then the list, then the mode. Showing another tab leaves it.

Pins and the list show only in comment mode, since that is when the page has a DevTools session to draw and find them.

### What a comment holds

`tandem_core::Comment`: the page's URL and title, the human's text, a locator (role and name, a CSS path, the element's text, its box), a short outline of the element and what is around it from the accessibility tree, the viewport, a cropped PNG, who wrote it, its state and the agent's reply.

A comment belongs to its page, the URL without query or fragment, and is listed by site, the origin. The human chose this over per site only or a file synced with the repo.

Comments live in `<profile>/comments/comments.json`, written whole through `tandem-durable`, with each PNG beside it. The new crate `tandem-comments` owns the store. It is plain data like `tandem-tailors`. At most 500 comments, and 2,000 characters each.

Private windows never comment, and their tabs are never listed for agents.

### The agent picks it up

Code mode gets four methods, declared in `comments.d.ts` in the `code` argument while comments are on, as tailors' are:

| Call | What it does |
| --- | --- |
| `comments(o?)` | Open comments, or all, by site. One short line each: ID, page, text, element, state |
| `openComment(id)` | Puts the agent on the page: a tab it has there, else the human's tab there (taken as `takeTab` does), else a new tab. Finds the element with the same locator and returns its ref, the outline, the viewport and the screenshot's path, and marks it taken |
| `resolveComment(id, reply)` | Marks it done with a short reply the human reads |
| `addComment(at, text)` | Leaves the agent's own comment on an element of its page |

The human chose to let agents write comments too. An agent's comment shows its pin and state in the accent. Only the human edits, reopens or deletes. A comment an agent opened goes back to open if it leaves without resolving it. Each call shows in the trail.

### Getting it to the agent

1. **Pull, built.** The human tells their agent "fix my tandem comments". It calls `tandem.comments()` and `openComment`. It works in every MCP client today.
2. **Push, prototyped.** Claude Code's channels are a real push: an MCP server that declares the experimental capability `claude/channel` can send `notifications/claude/channel` with `content` and `meta`, and the running session sees it as a `<channel source="tandem">` message and acts on it. While comments are on, tandem's server declares the capability and sends each new comment the human writes. It reaches the model only in a session started with `--dangerously-load-development-channels server:tandem`, since channels are a research preview with an allowlist. Other clients ignore the notification. `tools/list_changed` and `resources/list_changed` only refresh lists in Claude Code and never start a turn, and its docs do not say it subscribes to resources, so they are no way to push.
3. **Send, built.** Each comment in the list has "Copy prompt", a ready prompt naming the comment and the calls, for any agent, and "Claude Code", which opens `claude-cli://open?q=<prompt>`. That opens a new Claude Code session in a terminal with the prompt typed but not sent. It cannot pick the project, so it starts where Claude Code last ran. T3 Code registers only `t3code://app` and `t3code://pair`, its own window and pairing, with no link that starts a thread with a prompt, so T3 Code gets the copied prompt.

### Telemetry

`comment_added`, with `by` as `you` or `agent`, and `comment_resolved`. Never text, page, element or screenshot.

### Prototype

Behind `TANDEM_COMMENTS=1`. Without it nothing changes, and agents see no new methods.

## Consequences

- The human comments on a page once and any agent with tandem can find the element and fix it, without being told where.
- The card does not follow its element while the page scrolls. It stays where it opened until the human picks again or closes it.
- A human tab in comment mode has a DevTools session, which costs a little while it is on. Inspect mode swallows clicks, so the page cannot be used until the mode ends.
- Pins show only in comment mode. A human who wants to see whether an agent replied opens the mode or asks the agent.
- A locator can fail after a big redesign. The comment then says it cannot find the element, and the agent gets the CSS path and box to reason from.
- The pin script runs in an isolated world, but its shadow host is in the page's DOM while the mode is on, so a page script could notice it.
- Push depends on a Claude Code research preview and a flag the human starts it with. Until channels are general, pull and the prompt are the dependable paths.
- Console and network errors are not attached yet. When agents get them, a comment can carry the page's recent errors.
