# Settled decisions

These are settled. Don't propose undoing one unless the human asks. The reasoning lives in the pull request that made it.

## Engine

- Chromium through CEF runs every tab, the human's and the agents'. No second engine and no escalation.
- CEF ships with our own codec build. H.264 and AAC decode through macOS.
- Chromium's sandbox is on in every helper. Nothing turns it off in a release build.
- Patch CEF only for a measured limit inside CEF. Keep each patch small and behind a switch where possible.

## Agents

- One app hosts the browser, the broker and the MCP server. There is no headless daemon.
- Code mode is the only way in. The MCP server offers `execute` and `screenshot`, and every action lives in the `tandem` API.
- Agents may take the human's tabs and must give them back open. Private windows are never listed or taken.
- Agents ask before anything that cannot be undone, and wait for the human's answer. Approvals ask in the agent panel.
- Page prompts are drawn by tandem and pause the agent.
- Session restore drops agent tabs. Agent tabs stay open when the agent is done.
- Recipes stay behind `TANDEM_RECIPES`. They are a deliberate prototype, not dead code.

## The human's side

- Native AppKit chrome through objc2. tandem is Mac only.
- Passwords and passkeys go through the macOS system manager.
- Pinned tabs are the bookmarks. History lives in SQLite.
- The human's data survives any exit, through `tandem-durable`.
- Ad and tracker blocking is built in.
- Extensions come from the Chrome Web Store and run in Alloy tabs.
- Load ahead is on for everyone: links, hover prerender and the command bar.
- Pages move into the next one with View Transitions in the human's tabs. The site's own rules win, and agents' tabs never move.

## Build and release

- One feature set per dependency, through `cargo hakari`.
- Every `TANDEM_*` variable is listed in `crates/tandem-core/src/flags.rs`.
- Releases update themselves through Sparkle and ship as a disk image.
- Telemetry is anonymous, listed in `docs/telemetry.md`, and can be turned off.
- The optional tandem account goes through WorkOS. No secret ships in the app.
