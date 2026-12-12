# 0081. Chat with an agent in its panel

- Status: proposed
- Date: 2026-12-12

## Context

Agents reach tandem from other apps: T3 Code, Claude Code, Codex (ADR 0079). The human watches them in the agent panel (ADR 0035) but can only talk to them in that other app. People who chat with Claude or ChatGPT in a web page asked to do it in the browser instead. Web chats can't reach the Mac, and we chose not to run a relay.

The agent apps the human already has can run without a window. Claude Code's `claude -p` reads and writes JSON lines, takes MCP servers on its command line, and runs on the human's own plan.

## Decision

- **The agent panel gets two views, Steps and Chat,** as text tabs under its hairline. Everything the panel shows today stays: the header, Take over or Hand back, Replay, the task line and every step. Steps stays the full record. What the human asked lands in it as their own line.
- **Chat** shows the conversation. Each run folds into one card that opens into its steps. The live run breathes in the accent. The human's words sit on `wash` in ink.
- **An ask box sits under both views,** with a "This tab" chip and which agent runs. It shows only when tandem can run that agent. For an agent another app drives, the panel is as it was.
- **On a tab no agent holds,** ⌥⌘B opens the panel with Chat alone, so the human can start one there.
- **tandem runs the human's installed Claude Code** for each chat, one process per tab: `claude -p` with JSON lines in and out, no built-in tools, and only tandem's MCP server, `tandem-mcp` from this app, with `execute` and `screenshot` allowed. It can't read or change files or run commands. It runs in a folder in the profile, on the human's own plan.
- **The agent works in the human's tab.** The first message says which tab the human is on. The agent takes it with `takeTab`, so the usual control, trail, approvals and site rules apply.
- `crates/tandem-chat` starts the process and reads its stream. The JSON parsing is pure and tested. The conversation and its rows are plain data in `tandem-ui-mac`'s model.
- Behind `TANDEM_CHAT`, off until it feels right.

## Consequences

- A chat costs what Claude Code costs the human. tandem pays nothing and holds no key.
- Codex is next. Its headless mode needs its own reader.
- Anthropic's terms limit third-party products built on a person's claude.ai sign-in. tandem starts the human's own installed `claude`, as T3 Code does. Check before a public release.
- The process ends when the tab closes, when the human stops the agent, or when tandem quits.

## Alternatives

- **A separate chat panel.** Two panels about one agent split its record. The human asked for the chat to sit with the steps.
- **Calling the API with a key.** Clearly allowed and in tandem's control, but billed per use and one more secret to keep.
- **A relay for claude.ai and chatgpt.com.** See ADR 0079.
