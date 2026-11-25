# Architecture

tandem is one browser shared by a human and their agents. Two engines sit behind one broker. Agents reach the broker over MCP.

## Components

```text
  Agent (stdio MCP)           Agent (socket MCP)
        |                           |
  tandem-mcp-stdio                  |
        |  bytes over Unix socket   |
        +-------------+-------------+
                      |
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
| `tandem-engine-lite` | Our engine. Lean DOM, html5ever, V8, network, accessibility tree. No layout or paint. |
| `tandem-engine-cef` | Chromium via CEF for the tabs the human sees. Behind the `cef` feature. Opens windows and navigates. No accessibility tree or input yet. |
| `tandem-session` | Cookie jar per session, with RFC 6265 rules and persistence to the profile. Storage later. |
| `tandem-broker` | Single owner of tab state. Enforces ownership and control. |
| `tandem-mcp` | rmcp server. One `TandemServer` per connection. |
| `apps/tandemd` | Headless daemon: broker, light engine, MCP socket. |
| `apps/tandem-shell` | The visible browser. Opens one CEF window on a URL. Broker not wired in yet. |
| `apps/tandem-mcp-stdio` | Pipes stdio to the socket for stdio-only clients. |

## Dependency rules

- Engines depend on `tandem-engine`, `tandem-core` and `tandem-session`. Never on the broker.
- The broker depends on the engine traits, never on a concrete engine.
- Only apps pick concrete engines and wire them into the broker.
- `tandem-mcp` depends on the broker. It holds no tab state of its own.

## Session state

`tandem-session` holds one cookie jar per `SessionId`. Both engines share it, so a login in one is visible in the other.

- `set_cookie_header` stores a `Set-Cookie` header against the request URL. It applies RFC 6265: `Domain`, `Path`, `Expires`, `Max-Age`, `Secure`, `HttpOnly`, `SameSite`, host-only cookies and replacement by name, domain and path.
- It rejects cookies for public suffixes, for domains the host does not domain-match, and `Secure` cookies from http.
- `cookie_header` returns the `Cookie` header for a URL. It matches domain and path, sends `Secure` cookies only over https, skips expired ones, and orders by path length, then creation time.
- `SessionStore::open(profile)` loads saved jars and writes changes on a background thread. Each session is one versioned JSON file at `<profile>/cookies/<session-id>.json`. Session cookies are dropped on load. The default profile is `tandem_core::paths::default_profile_dir`.

Not yet: `SameSite` enforcement on send, per-domain limits, sync with CEF's cookie manager, `localStorage` and `sessionStorage`. See [ADR 0003](adr/0003-cookie-store-and-persistence.md).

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

## Handoff flow

1. The agent hits a CAPTCHA or 2FA and calls the `request_human` tool.
2. The broker sets the tab to `AwaitingHuman` and logs the request.
3. The shell shows the tab and the reason to the human. If the tab runs in the light engine, it is escalated first so there is something to see.
4. The human solves it. Cookies land in `tandem-session`.
5. The human hands back. The broker sets the tab to `Agent`.
6. The agent's next call succeeds and it carries on.

## Takeover flow

1. The human clicks or types in an agent's visible tab.
2. The shell reports it to the broker with `human_takeover`.
3. The broker sets the tab to `Human`. Agent calls return `Paused`.
4. The human hands back when done.

## Escalation flow

1. The light engine returns `EngineError::Unsupported`, or the agent asks for a human.
2. The broker calls `escalate(tab, Cef)`.
3. The CEF backend opens a page on the same `SessionId`, so it sees the same cookies.
4. The broker reloads the tab's last URL there and swaps the page behind the same `TabId`.
5. The agent keeps using the same tab ID. Only the engine changed.

Page state that is not in cookies or storage, such as in-memory JS state, does not carry over. Escalation is a reload, not a migration.

## First milestone

Load a real page in the light engine, run its JS through V8, return an accessibility tree over MCP.

Done: the MCP server, broker, tab ownership, the accessibility tree builder, the html5ever sink into the lean DOM, and a V8 eval path behind the `v8` feature. An agent can load a `data:text/html` URL over MCP and read its accessibility tree.

Left: network fetch, and DOM bindings for V8.
