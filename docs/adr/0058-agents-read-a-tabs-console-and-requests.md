# 0058. Agents read a tab's console and requests

- Status: proposed
- Date: 2026-12-05

Builds on [0027](0027-agent-actions-and-snapshots-on-chromium.md) and [0031](0031-code-mode-is-the-only-way-in.md).

## Context

A coding agent changes code, reloads its tab and needs to see what broke. The `tandem` API had nothing for that. `tandem.evaluate` could read some state, but it misses errors thrown before it ran, and a page script cannot see failed requests, status codes or CORS refusals. Playwright MCP and Chrome DevTools MCP have console and network tools, but in a fresh, logged-out browser. tandem has the human's logins, so the same loop works on staging, authed localhost and dashboards.

Agent cost is mostly tool output and cache writes, so whatever comes back must be small by default.

## Decision

### The call

One call, `tandem.logs(tab?, { all?, since?, match?, limit? })`, returns `{ console: string[], network: string[], note? }`.

- By default only what went wrong: console errors, uncaught exceptions included, and requests that failed, were blocked or got a status of 400 or more.
- `all: true` adds every console level and every request.
- `since` is `"load"`, the main frame's last document load and the default, or `"last"`, only what came after the previous `logs` call. A reload-and-check loop stays small either way.
- `match` keeps lines that contain it, in any case. `limit` caps each list, 20 by default and 200 at most.
- Lines, not objects. A line costs a few tokens, an object with keys several times that, and a script can still filter lines with string methods:

```text
error: Uncaught TypeError: x is undefined (/app.js:12)
error: Failed to load resource: the server responded with a status of 404 (Not Found) (/api/user)
404 GET /api/user (fetch, 12 ms, 300 B)
failed GET localhost:9999/x: ERR_CONNECTION_REFUSED (fetch, 3 ms)
failed GET api.other.test/data: CORS MissingAllowOriginHeader (fetch)
```

- URLs on the page's own origin read as a path. Others drop the scheme. Long ones lose their middle. The same line again in a row counts up, `x3`, instead of repeating.
- `note` says what was left out: lines past the limit, requests still loading, and how many requests the ad blocker stopped, which are not errors of the page.
- One call rather than `console` and `network` apart: the usual question is "what broke", and each declaration costs tokens in the `execute` description on every task.
- The `execute` description was already at Claude Code's 4,096 character cut, so the declaration is one line with no comment, and names only `all` and `since`. `match` and `limit` work, and the `note` names them when lines were left out. Room came from the API's own layout: its members lost their indent and its wrapped comments are one line each. No call's wording changed.

### Where it is kept

- The engine keeps a journal per page, from the first time an agent drives it: up to 500 console messages and 500 finished requests, oldest dropped first. It goes when the agent hands the tab back or the tab closes. A human's tab keeps nothing.
- Console messages come from CEF's display handler, which sees every frame's console, Chromium's own messages such as failed loads and CORS refusals included. It needs no DevTools `Runtime` domain. `Runtime.enable` is a known way for a page to tell it is being driven, which bot checks look for, so agent tabs never turn it on. The cost: an uncaught exception comes as its message and source line, without a stack. `console.error(error)` still carries the top of the stack in its text, and a line keeps its first four lines.
- Requests come from the DevTools `Network` events agent pages already turn on to tell when a page settles. A navigation the agent starts turns them on before the load, so the first load's requests are kept.
- The parsing and buffering are a pure module, `agent/journal`, with its own tests. DevTools JSON stays in the engine crate. The broker and MCP pass `tandem_core::devlog` types through.

### Privacy

- Only the tab's owner reads it: an agent tab, or a human tab the agent took. Private tabs are never taken, so they never have a journal.
- A request keeps its method, URL, resource type, status, failure, timing and size. Headers, cookies and bodies are never read. DevTools keeps no bodies either (`maxTotalBufferSize: 0`).
- Nothing reaches telemetry. Each read is one step in the trail, "read the console and requests", and one entry in the action log.

### Not done

- Response bodies, through something like `tandem.responseBody(id)`. A body can hold the human's data, and keeping them costs memory. That is the human's call. `tandem.evaluate` with `fetch` can read a body today, under the script approval of [0037](0037-agents-ask-before-what-cannot-be-undone.md).
- Messages and requests from before the agent first drove a tab it took. The human's tabs keep no journal.

## Consequences

- An agent sees what broke after a reload in one call, at a few hundred bytes when little did.
- The `execute` description is 4,094 characters, one more than before, and two under the cut. The next call added needs room made first, such as declarations loaded only when asked for, as tailors are.
- An agent that wants a stack trace has to log it itself, or reproduce the error with `tandem.evaluate`.
- If agents need a call per kind later, it is an API change, measured with `just bench-size` and `just bench-gap` first.
