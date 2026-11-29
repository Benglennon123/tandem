# Market research and problem validation

What exists today for agent browsers, where developers hit walls, and how that shapes tandem's priorities.

## The landscape

Current tools fall into three groups. None solve the full loop for a developer who runs external agents all day and still wants their own browser.

### 1. AI browsers with a built-in chatbot

Examples: Dia, Perplexity Comet, OpenAI Atlas, Opera Neon, Fellou, Strawberry, Deta Surf.

- They fork Chromium or wrap webviews and put their own chat sidebar and agent loop inside the browser.
- Developers already run Claude Code, Codex, Cursor or OpenCode. They do not want another locked-in chatbot inside their browser. They want their existing agents to drive their browser.
- Most ship loud chrome: chat drawers, floating buttons, gradients and constant prompts. That is the opposite of tandem's calm paper-and-ink design.

### 2. MCP bridges and Chrome extensions

Examples: `@playwright/mcp`, `BrowserMCP`, Claude in Chrome, Stagehand, `browser-use` over CDP.

- These connect external agents to Chrome, either by launching a Playwright instance or by attaching over the Chrome DevTools Protocol (CDP) or an extension.
- They validate the MCP + accessibility tree approach, which is much cheaper in tokens and more reliable than raw DOM dumps or vision-only clicks.
- They break down on session sharing, multi-agent concurrency and focus control.

### 3. Headless layout-less engines and cloud browsers

Examples: Lightpanda (Zig, V8, no layout or paint), Browserbase, Hyperbrowser, Anchor Browser.

- Cloud browsers offer live WebRTC views for human takeover, but run on remote IPs without local sessions and feel laggy to interact with.
- Layout-less engines start fast and save memory, but hit compatibility cliffs on modern SPAs when used alone without a real Chromium fallback.

## Validated pain points

Feedback from GitHub issues (`microsoft/playwright-mcp`, `browser-use/browser-use`) and Hacker News threads highlights four recurring complaints.

### 1. Profile locks and multi-agent collisions

One of the most common issues in `playwright-mcp` (#769, #942) is `Error: Browser is already in use for mcp-chrome-profile, use --isolated`.

- A Chromium profile directory can only be owned by one process.
- Running two Claude Code or Codex sessions at once either fails with a lock error or forces `--isolated`, which starts an empty browser with no logins.
- **How tandem solves it:** one app hosts one broker over a Unix socket ([ADR 0005](adr/0005-one-app-hosts-the-mcp-server.md)). Each MCP connection is an `AgentId` with its own tab ownership, all sharing the same broker and session store without profile lock collisions.

### 2. Login walls, bot blocks and Chrome CDP restrictions

Developers repeatedly report that fresh headless browsers hit login walls and bot checks immediately.

- To work around this, developers try to attach agents to their daily Chrome with `--remote-debugging-port`.
- Recent Chrome releases block `--remote-debugging-port` on the default user profile directory. Users are forced to copy profiles to `/tmp` or maintain a second Chrome binary and log into every site twice.
- **How tandem solves it:** tandem is the user's real browser. Logins happen once in `tandem-shell`, cookies live in `tandem-session`, and agents work in background or visible tabs inside the same session.

### 3. Focus stealing and clumsy human handoff

When an extension or CDP script drives a user's open Chrome window, it fights for the active tab and mouse focus. When it hits a 2FA prompt or CAPTCHA, there is no clean way to pause, alert the human, and resume.

- **How tandem solves it:** agent tabs never steal focus. Every tab has an explicit control state (`Agent`, `AwaitingHuman`, `Human`) enforced by the broker and shown in the sidebar and page outline. Clicking into an agent tab takes over immediately; clicking `Hand back` resumes the agent.

### 4. Context window bloat from full snapshots

A major complaint on `playwright-mcp` (#889) and HN evaluations is token burn from unbounded accessibility tree dumps.

- A single complex page like Wikipedia can dump over 100k tokens into an agent's context window on every turn.
- Multi-step verification tasks can easily burn 1M+ tokens across 40 turns if snapshots are not bounded.
- **Implication for tandem:** `tandem-mcp` must keep snapshots compact by default. Pruning redundant wrapper nodes, supporting subtree scoping, capping snapshot size, and returning compact state after actions are high-leverage wins.

## The light engine risk and priority order

We later removed the light engine and went Chromium only. See [ADR 0030](adr/0026-chromium-only.md). The findings below are why.

Independent benchmarks and post-mortems on layout-less engines like Lightpanda show a clear trade-off:

- A layout-less V8 + DOM engine uses less memory than Chromium and loads simple pages faster.
- However, the modern web spec surface is huge. When an engine skips layout or misses DOM APIs, modern SPAs often fail to hydrate or fail silently. A tuned `chrome-headless-shell` still beats custom light engines on reliability across real sites while using around 500 to 700 MiB of RAM.

### What this means for tandem

1. **The broker, shared sessions, handoff UI and CEF backend are the primary product value.** Developers are blocked by profile locks, auth walls, focus stealing and token bloat, not by Chromium's memory footprint.
2. **Escalation ([ADR 0001](adr/0001-two-engines-behind-one-broker.md)) is what makes the light engine viable.** Because `tandem-broker` can escalate any tab from `tandem-engine-lite` to `tandem-engine-cef` under the same `TabId` and session, tandem gets 100% web compatibility from CEF while using the light engine for fast background fetches, simple pages and CI tests (`tandemd`).
3. **Do not block shipping on full web compatibility in `tandem-engine-lite`.** Ship the end-to-end human and agent loop on CEF first, and let the light engine grow iteratively with open-source contributions.

## Open-source strategy

Shipping tandem as open source aligns with the research findings:

- **Trust:** developers will not put their daily cookies and authenticated sessions into a closed-source browser from a new project. Open-source Rust builds immediate trust.
- **Distribution:** adoption in the Claude Code, Cursor, Codex and OpenCode communities runs on GitHub and word of mouth. One-command setup (`tandem-mcp setup`) removes adoption friction.
- **Long-tail Web APIs:** an open repo lets users and their coding agents contribute missing DOM bindings to `tandem-engine-lite` as they hit edge cases on real sites.
