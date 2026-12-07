# 0069. An update that is ready says so

- Status: proposed
- Date: 2026-12-07

## Context

ADR 0023 has release builds check for a new version once a day, download it in the background and install it when tandem quits. Nothing in the chrome said an update was waiting. Many people quit a browser rarely, so they stayed on an old version for weeks, and Sparkle's own reminder is a window of its own that does not look like tandem.

## Decision

- tandem is Sparkle's updater delegate, in `crates/tandem-ui-mac/src/mac/updater/ready.rs`. Sparkle calls `updater:willInstallUpdateOnQuit:immediateInstallationBlock:` once an update is staged. tandem keeps the block, marks the version ready in `crate::model::update`, and returns yes, so Sparkle shows no reminder of its own.
- The update still installs on quit. Nothing restarts by itself, so an agent mid task is never cut off.
- Once an update is ready, tandem says so in three places, all in ink, never the accent:
  - A `shelf-tool` button, `arrow.up.circle`, on the sidebar's tool shelf just before the account button, or at the right end without it. Its tooltip names the version. A click restarts into it.
  - A toast in each open window, once per version: "tandem 0.2.0 is ready to install". It shows with the tabs on top too, where the shelf does not.
  - "Restart to update" in the app menu, after Check for updates. The menu bar is built again when the update is ready. Settings, Updates names the version on its version line, and its button reads "Restart now".
- A restart runs on the next turn of the run loop, so a click or a menu item can ask for it from inside its handler.

## Consequences

Easier:

- People see a new version is waiting and can take it when it suits them.
- A release reaches most installs within days, not whenever each person next quits.

Harder:

- The delegate path runs only in a signed release with Sparkle, so it needs checking on a real update before it is trusted. Tests cover the copy and the shelf layout.
- Restarting closes every tab's page. tandem restores the session, but a page's unsaved form input is lost, as on any quit.
