# 0005. One app hosts the MCP server

- Status: proposed
- Date: 2026-11-25

## Context

tandem had two programs. `tandemd` ran the broker and the MCP server with only the light engine. `tandem-shell` was the browser the human sees, with no broker. An agent and a human could not share a tab, and a user would have to install and start two things.

We ship one product: a browser that agents can drive. Agents should reach it whenever it is open, and should be able to open it when it is not. Setup for Claude Code and other agent tools should be one step.

## Decision

- **The browser process hosts the broker and the MCP server.** At CEF's ready hook, `tandem-shell` starts a thread with a multi-threaded tokio runtime. It builds the broker with the light engine and the CEF engine and serves MCP on the Unix socket. CEF keeps the main thread. CEF pages post their work to the UI thread themselves. The socket lives exactly as long as the browser.
- **One app bundle.** The stdio bridge ships inside it as `Contents/MacOS/tandem-mcp`. It is the only command agent configs name.
- **The bridge starts the app.** If nothing answers on the socket, the bridge runs `open -g -a <its own .app>`, or `open -g -b com.tandem-browser.tandem` when it runs outside a bundle, then waits up to 30 seconds for the socket. `--no-launch` turns this off. `TANDEM_APP` names another app. Its stdout is MCP, so the app never inherits it.
- **A stable socket path.** On macOS it is `~/Library/Application Support/tandem/tandem.sock`. The directory is `0700` and the socket `0600`. `$TANDEM_SOCKET` still overrides it. `$TMPDIR` is a random per-user path on macOS, so it was a poor default.
- **One owner per socket.** `serve_unix` refuses to replace a socket that a live server answers on, and returns `AlreadyRunning`. A stale file is removed. The shell checks before it starts CEF and exits if another tandem is running.
- **`tandem-mcp setup <client>`** writes the agent config: `claude mcp add --scope user` for Claude Code, `mcpServers.tandem` in the Claude Desktop and Cursor JSON configs, and `[mcp_servers.tandem]` in Codex's `config.toml`. `print` writes a generic entry for other tools. Other servers and settings are kept. A config that does not parse is left alone.
- **`tandemd` stays for development and CI.** It needs no CEF. It does not ship.

## Consequences

- Install the app, run one setup command, and any agent tool reaches the same browser the human uses.
- Agents can open the browser on demand. It starts in the background without taking focus.
- Quitting the browser disconnects every agent. There is no headless mode in the shipped app yet.
- Agent tabs that escalate to CEF still open their own CEF window, not a tab in the chrome. Showing agent tabs in the chrome is the next step.
- Two launches in the same instant can both pass the single-instance check. The second server then fails with `AlreadyRunning` and logs it, but its window stays open. A lock file would close this gap.
- Setup and "Connect an agent" are command line only. A menu item in the app is still to do.
- Not yet on Linux: the bridge starts a sibling `tandem-shell` binary, but nothing packages them.

## Alternatives

- **Keep a separate daemon and launch the shell from it.** Two processes to install, update and keep in sync. Sharing tabs across a process boundary needs its own IPC for every engine call.
- **A launchd agent that keeps tandem running.** Always on, even when the human never opens the browser. Heavier than starting on demand, and harder to explain.
- **MCP over HTTP on localhost.** Works for remote clients, but any local process or web page that can reach the port could drive the browser. A user-only Unix socket is the safer default. HTTP can come later behind a token.
