# 0020. Settings open in the page

- Status: accepted. The layout inside the page is ADR 0078
- Date: 2026-11-28

## Context

Settings opened in a small window of their own, found only through the app menu or Cmd+Comma. It floated over the browser like a dialog and felt like a different app. A first try covered the whole browser window, like the welcome. That still felt like leaving the browser: the sidebar, your tabs and the address bar all went away.

## Decision

Settings show on the page sheet, where a web page would be. The sidebar, the address bar and the command bar stay. A gear at the left of the sidebar's bottom bar opens them, as do Cmd+Comma, the app menu and "Settings" in the command bar.

Settings behave like a page you visited. The address bar reads "Settings". Picking a tab or a space, or opening a new tab, leaves them. Cmd+W, Done and Escape close them.

The welcome still covers the whole window, since it comes before there is anything to browse. Both share one root view (`mac/settings/stage.rs`) and one host in the chrome (`mac::controller::cover`), which places a page over the window or on the sheet. Only one shows at a time.

## Consequences

- Settings are always one click away, and they look like the rest of tandem.
- There is no separate window to manage, focus or lose behind the browser.
- The tab under settings stays loaded and comes back when they close.
- The sheet can be narrow, so the layout tightens its gaps before anything clips.
