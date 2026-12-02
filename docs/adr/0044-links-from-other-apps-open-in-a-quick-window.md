# 0044. Links from other apps open in a quick window

- Status: proposed
- Date: 2026-12-02

## Context

When tandem is the default browser, a link clicked in Slack or Mail opened as a new tab in the window used last, and brought that window forward. Most of these links are read once. Each one left a tab behind, and the jump to the main window pulled the human out of the app they were in. Arc answers this with Little Arc: a small window of its own for each link.

## Decision

A link from another app opens in a quick window, unless the links setting says to open it as a tab. The setting is `links.from_other_apps` in `tandem-settings`, `quick_window` or `tab`, and the quick window is the default.

- A quick window is a small `NSWindow` of its own, over the app the link came from. Its bar holds the traffic lights, the host, the page title and "Open in" with the space's name. The page sits on a sheet inset like the main window's.
- Its page is a real page with its own `TabId`, in no space, like a Glance's (ADR 0017). The model lives in `tandem-ui-mac::model::quick`. Both share `model::side_page` for page reports and the header, and the Glance's Command Return key monitor.
- Each quick window belongs to the normal window used last when it opened. That window's `PageViews` holds its page, so the live counts and the leak check include it, and `has_tab` answers for it, so its page events find their window. Closing that window closes its quick windows.
- The page loads in the profile of the active space at the moment it opens, and "Open in" or Command Return moves it to that same space, so the live page moves without loading again (ADR 0018). If that space is gone, it joins the active space and loads again if the profile differs.
- Closing the window, with its close button or Command W, drops the page. Nothing is saved: quick windows are not in the session, and their visits reach history only once they move into a space, as a Glance's do.
- Menu commands made while a quick window is key go to it: Command W closes it, page commands such as Back, Reload and zoom reach its page, and Copy URL copies its address. A command for the main window, such as a new tab, brings that window forward and runs there.
- With no normal window open, a link opens as a tab in a new window, as before. Links given on the command line at launch still open as tabs.

## Consequences

- A link from another app costs one page and no sidebar row, and the human stays where they were.
- Agents cannot see quick windows. They hold no sidebar tab, so `human_tabs` never offers them.
- A quick window has no find bar or address editing yet. Command F does nothing in it.
- A quick window always moves to the space that was active when it opened. Picking another space is later work.
