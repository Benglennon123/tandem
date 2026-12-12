# 0079. Connect an agent in the app

- Status: accepted
- Date: 2026-12-12

## Context

Connecting an agent took a command line: `tandem-mcp setup <client>` (ADR 0005). People who chat with Claude or ChatGPT in a web page asked how to give it tandem. Web chats can't: their MCP connectors run on Anthropic's and OpenAI's servers and need a public HTTPS server with OAuth. A relay that reaches the Mac would do it, but it costs money to run and opens the browser to the internet. We chose not to build it now.

Everything can still work on one Mac. Each company has a desktop agent that runs local MCP servers, on the same account as its web chat. T3 Code runs Claude Code and Codex together and is how tandem is built day to day.

## Decision

- **Connect an agent** is a pane on the agents page (ADR 0050), second in its list after Site rules. Its row reads "Optional". tandem never asks for it on launch.
- It lists T3 Code, Claude Code, Claude, Codex and Cursor. T3 Code leads, tagged "Recommended". Apps on this Mac follow, then the rest as "Not on this Mac".
- Each app has Connect or Disconnect. Connect points the app's config at the `tandem-mcp` bridge inside this tandem, then asks the human to restart the app. Disconnect removes only tandem's entry.
- T3 Code reads the Claude Code and Codex user configs, so connecting it writes `~/.claude.json`, and `~/.codex/config.toml` when Codex is set up.
- Claude Code is now set up by editing `~/.claude.json` directly, as `claude mcp add --scope user` does, so it works without the `claude` command on the path.
- A note on the pane says web chats can't reach the Mac, and to use the Claude app or Codex on the same account.
- `crates/tandem-connect` finds the apps and edits the configs. `tandem-mcp setup` and the pane both call it, so there is one way to connect. `setup` gains `t3-code`.

## Consequences

- No new network surface. The socket stays the only way in.
- claude.ai and chatgpt.com in a browser still can't drive tandem.
- tandem edits files other apps own. It keeps every other key, writes through a rename, and leaves a file it can't parse alone and says so. A write to `~/.claude.json` while Claude Code writes it could lose one of the two writes.
- An app finds the new entry only after a restart.

## Alternatives

- **A hosted relay with OAuth**, so web chats reach the Mac. Needed for claude.ai and chatgpt.com. Costs a service to run and a security review. Left for later, likely as a paid tier.
- **An HTTP listener on localhost.** Web chats call from their servers, not the page, so it doesn't help them, and any local page could reach it.
- **Running Anthropic's Chrome extension inside tandem.** It would drive pages around agent tabs, trails and approvals.
