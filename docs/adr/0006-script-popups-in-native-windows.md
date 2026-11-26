# 0006. Script popups in native windows

- Status: proposed
- Date: 2026-11-26

## Context

`on_before_popup` in the embedded tab browser cancelled every popup and opened its URL as a new tab. A new tab is a fresh navigation, so `window.opener` is null. OAuth sign-in ("Sign in with Google, Apple, Microsoft or GitHub") and payment flows (Stripe, PayPal) open a popup and wait for it to post a message back to its opener. In tandem they never heard back.

Links that ask for a new tab, such as `target=_blank` or a middle click, should still open as tabs in the chrome.

A popup keeps its opener only if CEF creates it as a popup browser. There are two ways to show one: a small native window, or a tab in the chrome that hosts the popup browser.

## Decision

- **Only `NEW_POPUP` becomes a popup.** That is `window.open` with window features, which is what sign-in and payment libraries call. Every other disposition still opens as a tab through `PageEvent::OpenTab`.
- **Popups need a user gesture.** A `NEW_POPUP` without one is blocked and logged, as in other browsers.
- **CEF creates and owns a small native window for each popup.** The popup runs on its own client in `crates/tandem-engine-cef/src/popup.rs`. `embed.rs` only delegates to it.
- **The window sits above the opener.** It is sized from the requested features, placed where the page asked or centered over the opener's window, kept on screen, and attached as a child window of the opener's window so it cannot get lost behind it.
- **The title bar shows the page title and the site.** The subtitle is the host, or `Not secure: <host>` for pages not served over https. The human can see who is asking them to sign in.
- **Closing works from script and from the human.** `do_close` returns 0, so `window.close()`, the close button and Cmd+W all let CEF close the window. Cmd+W in a popup closes the popup, not the tab behind it.
- **The geometry and title rules are plain functions** in `popup_rules.rs`, tested without CEF.

## Consequences

- OAuth and payment popups keep `window.opener` and can report back.
- The change stays inside `tandem-engine-cef`. The chrome and the shell need no changes.
- The popup's title bar is the system one, not the paper chrome. It is short lived and asks for trust, so a plain system window fits.
- Popups are not tabs. They do not show in the sidebar, agents cannot see them, and the chrome's other shortcuts still act on the main window.
- `window.open(url)` with no features reports a tab disposition, so it opens as a fresh tab and loses its opener. Chrome keeps the opener there. A later change could host such browsers in a tab.
- A blocked popup gives the human no notice yet.

## Alternatives

- **Show the popup as a tab that hosts the CEF popup browser.** Fits the sidebar, but the chrome would have to adopt a browser it did not create, which means changes to the controller and the shell. A sign-in popup also expects to sit next to its opener, not replace it on screen.
- **Keep opening popups as tabs and fake the opener.** Not possible. The opener link lives in Chromium.
