# 0017. Shift-click opens a Glance

- Status: proposed
- Date: 2026-11-27

## Context

Chromium opens a Shift-clicked link in a new window. tandem has no use for a bare new window per link, and a new tab for every quick look fills the sidebar. Arc and Zen answer this with a preview card over the current page.

## Decision

A Shift-clicked link opens in a Glance. CEF reports it as a `NEW_WINDOW` disposition with a user gesture, either from `on_open_urlfrom_tab` or from `on_before_popup`. The engine turns both into `PageEvent::Glance`. Every other new tab or window request keeps its current path.

The Glance page is a real page with its own `TabId`, asked from the content source like any tab's, but it sits in no space. The chrome routes its title, URL and loading reports to the Glance model in `model::glance`. Dismissing drops the page. "Open as tab" inserts the same tab below its opener and hands over the live view, so the page does not load again.

The Glance loads in a space's profile, see ADR 0018. It starts in the opener's space, and the space button in its header moves it to another. A space of another profile loads the page again as a new page, since a page cannot change profile. "Open as tab" in the opener's space puts the tab below the opener. In another space it goes to the end of that space, which then shows. Either way the chrome notes the profile the page was made in, so a mismatch loads it again.

Escape and Command Return are read by an app-local key monitor that runs only while a Glance is open, because the previewed page holds focus and the keys never reach a menu.

## Consequences

- A quick look costs one page and no sidebar row.
- The window answers `has_tab` for the Glance page too, so its events find their window.
- The Glance belongs to the tab on screen. Switching tabs or windows closing drops it, and it is not saved with the session.
- Agents cannot open a Glance. It is for the human's own browsing.
