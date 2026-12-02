# 0049. Web panels

- Status: proposed
- Date: 2026-12-02

## Context

Some pages stay open all day beside the work: a chat, music, notes, a calendar. As tabs they fight the work for the one page sheet. Zen's web panels put them in a small panel beside the page instead, opened from icons in the sidebar, docked or floating, resizable, with an option to ask for a site's phone layout. They keep their session while hidden. Zen is Firefox based and MPL-2.0, so we take its behaviour, not its code.

## Decision

A web panel is a small page beside the human's page, opened from an icon. tandem keeps at most 12.

- Panels are a prototype behind `TANDEM_WEB_PANELS=1`, read at launch, as recipes are behind `TANDEM_RECIPES=1`. They need more work before everyone sees them, and not everyone wants pages beside the page. Without the flag, tandem shows no icons, no "Add to web panels" in the tab menu, no panel commands in the command bar, and greys "Toggle Web Panel" in the View menu. The list in `settings.json` stays either way, so launching with the flag again brings the same icons back. Settings has no panel controls yet. A switch there comes when panels leave the prototype.

- Panels are global. The list lives in `settings.json` under `panels`, in `tandem-settings`. Every space and every normal window shows the same icons. A change in one window reaches the others.
- Each window loads its own page for a panel the first time the human opens it there. The page loads in the Default profile, whatever space is showing. Private windows have no panels.
- One panel is open at a time in a window. Closing it hides the page but keeps it loaded, so music keeps playing and a chat keeps its place. "Unload panel" gives the page back. Removing a panel closes its page in every window.
- A panel sits across the page from the sidebar: right for a left or top sidebar, left for a right one. The selected tab's row runs into its page, so a panel on the sidebar's side would cut it off. With an agent panel open too, the agent panel keeps the window's edge and the web panel sits between it and the page.
- Docked, the page narrows to make room. If the page would go under 480 pt, the panel floats instead. Floating, it is a card over the page with the one shadow. The mode is one setting for every panel.
- The page has the whole panel. Its header, with back, forward, reload, the site, dock and close, stays away until the pointer reaches the panel's top edge, then fades in over the page's top. It fades out when the pointer leaves it. A panel is narrow, so a header that always shows would take room the page needs.
- Each panel keeps its own width, 280 to 720 pt, dragged from its inner edge and saved when the drag ends.
- "Use phone layout" sends Chrome on Android's user agent and client hints to that panel's page, through DevTools `Emulation.setUserAgentOverride`. Turning it on or off reloads the page. A panel is about a phone's width, so new panels start with it on. Sites that send phone browsers away to their app, such as Slack and WhatsApp Web, start on the desktop site instead, from a short list in `tandem-settings`. Only the user agent changes. There is no touch emulation, so the mouse, scrolling and keys work as on any page.
- The icons sit in a bar above the downloads shelf at the sidebar's foot, ending with a "+". With tabs on top they sit in the toolbar row before downloads. With panels on but none added, there is no bar. The first panel comes from a tab's menu, "Add to web panels", or the command bar.
- In compact mode the icons hide with the sidebar and show when it peeks. A docked panel still narrows the page.
- Panel pages are not tabs. They are not in the `Browser` model, so idle unload, the session file, tab search, browsing history, reopen closed tab and the broker never see them. Agents cannot see or drive them.
- Panel pages refuse full screen and picture in picture.

## Consequences

- A panel page costs what a tab costs: one Chromium browser, in the same renderer as other pages of its site. It never unloads on its own, which is the point. `PageViews` counts panel views, so the live count check still holds.
- Each window loads its own copy of an open panel. Two windows with the same chat open hold two pages. Sharing one page view across windows is left for later.
- Panels are not offered to agents. Letting an agent read a panel would need its own grant in the broker and is left for later.
- Named profiles cannot hold a panel yet. A panel in a Work profile would need the profile stored with it.
