# Smoke test

A 10 minute check of a new build on real sites, before you dogfood it. It covers what the tests cannot reach: real sign-ins, system dialogs, media, Chromium's own prompts and a relaunch.

Agents never run this. They build, then ask the human to run it, or the items a change touches.

## Before you start

- Install or open the new build. Use your everyday profile, since sign-ins and the session are part of the check.
- Open Console.app on the side, or run the build from a terminal with `RUST_LOG=info`, so a crash or a `slow frame` shows.
- Note your open tabs and spaces. The last item checks they come back.
- If an item fails, write down the URL, what you did and what you saw. Carry on with the rest.

## Sign-in

1. **Google sign-in.** Go to `https://accounts.google.com` and sign in. Correct: the account page loads signed in, and it is still signed in after a reload.
2. **OAuth popup.** Go to `https://www.figma.com/login` and choose Continue with Google. Correct: a small native window opens above the tab ([ADR 0006](adr/0006-script-popups-in-native-windows.md)). Pick the account. The popup closes on its own and the tab is signed in. No blank tab is left behind.
3. **Sign in with Apple.** Go to `https://www.dropbox.com/login` and choose Continue with Apple. Correct: Apple's sign-in opens in a popup or the tab, accepts your Apple Account and returns to Dropbox signed in. Sign out after.
4. **Passkey.** Go to `https://webauthn.io`, enter a test name, register, then authenticate. Correct: the macOS passkey sheet appears both times, and the page reports success. In a build without the passkey entitlement, the page reports that passkeys are not available, with no hang.

## Media

5. **YouTube.** Play any video on `https://www.youtube.com`. Correct: sound and picture start, and the tab shows its speaker. Press `f`. The video grows out of its sheet to fill the screen, with no sideways slide to a new Space. Press Esc. It shrinks back into the tab at the same place in the video, with the traffic lights back.
5a. **Picture in picture.** On a playing YouTube video, right click the player twice and choose Picture in picture from tandem's menu. Correct: a small window floats in the bottom right of the screen with only the video, still playing with sound, and the tab's sheet says "Playing in picture in picture". Hover it: close, back to tab and pause show. Pause and play. Drag it and resize it: it keeps the video's shape. Switch to another app: it stays on top. Press back to tab: the video is back in the page, still playing.
5b. **Automatic picture in picture.** With the YouTube video playing, switch to another tab. Correct: the video floats, still playing. Switch back: it returns to its page. Leave again, then press close on the window: the video stops, and its tab is quiet. Turn off Settings > Tabs > "Picture in picture when you leave a tab", play again and switch tabs: nothing floats, and the sound goes on from the tab.
6. **Camera and mic.** Go to `https://meet.jit.si`, start a meeting with any name. Correct: a prompt over the tab names the site and asks for the camera and microphone. Allow. Your camera shows and the mic meter moves. Leave the meeting. The camera light goes off.

## Prompts

7. **Location.** Go to `https://browserleaks.com/geo`. Correct: a prompt asks for your location. Allow. The page shows a position near you. Reload. It does not ask again.
8. **Notifications.** Go to `https://www.bennish.net/web-notifications.html`, ask for permission and send one. Correct: a prompt asks first. After you allow, a macOS notification appears.
9. **Cookie banner.** Go to `https://www.lemonde.fr`. Correct: the consent banner draws over the page and its buttons work. After you accept, it stays gone on reload.

## Files

10. **Upload.** Go to `https://squoosh.app` and choose Select an image. Correct: the macOS open panel appears. Pick a picture. Squoosh shows it.
11. **Paste an image.** Copy a picture to the clipboard, for example with Cmd+Ctrl+Shift+4. Go to `https://squoosh.app` and press Cmd+V. Correct: Squoosh opens the pasted picture.
12. **Download.** Go to `https://proof.ovh.net/files/10Mb.dat`. Correct: no dialog. The shelf at the bottom of the sidebar shows progress, then the file. Show in Finder finds it in Downloads.
13. **PDF.** Go to `https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf`. Correct: the PDF shows in the tab, not as a download. It scrolls and zooms.

## Page tools

14. **Print.** Open `https://en.wikipedia.org/wiki/Bicycle` and press Cmd+P. Correct: the macOS print dialog appears with a preview of the page. Cancel closes it and the page is unchanged.
15. **Find in page.** On the same page, press Cmd+F and type `wheel`. Correct: matches highlight and the count shows. Return moves to the next match. Esc closes find.
16. **Zoom.** Still there, press Cmd+= twice, then Cmd+-. Correct: the page grows, then shrinks one step. Open another Wikipedia page. It has the same zoom. Press Cmd+0 to reset.

## Tabs

16a. **Folders in the tab list.** Open three tabs. Right click one and choose "New folder with tab". Correct: a sheet asks for a name, and the folder appears in your tabs, not in Pinned, with the tab indented under it. Drag a second tab onto the folder header: it joins. Drag a pinned tab into the folder: it joins and is no longer pinned. Press "Clear" on the hairline: the loose tab closes, the folder and its tabs stay. Drag the folder header up into Pinned: the whole folder moves and its tabs are pinned. Right click the header and choose "Unpin folder": it goes back to the top of your tabs. Right click it, Delete folder > Close its tabs, then Cmd+Shift+T: the folder comes back with its tabs. Set Settings > Appearance > Sidebar to Top: the folder header leads its tabs in the tab row. Set it back.

16b. **Closed tabs.** Close two tabs in this space, switch to another space and close one there. Press the small bin after the gear in the bottom bar. Correct: the tab list gives way to "Closed" with a count, the tabs grouped under each space's name, this space first and newest first, each with how long ago at the right. Hover a row: it lights and a reopen button replaces the age. Click the other space's tab: tandem switches to that space and the tab is back where it was, folder and all, and the panel stays open. Press the back chevron or the bin: the tab list is back. Press Shift+Cmd+Y: the panel toggles. Hide the sidebar (Cmd+B) and press Shift+Cmd+Y: the closed list opens in the command bar instead, and typing filters it. Press Cmd+Shift+T: the newest close still comes back as before. With auto-archive on, an archived tab shows in the same list, marked "archived". Ask an agent to close a tab it opened with `tandem.closeTab`: its row says "claude · closed" in mono, in the accent, and reopening it brings it back as "claude · done". With nothing closed, the panel says "Nothing closed yet". Set Settings > Appearance > Sidebar to Top: no bin, and Shift+Cmd+Y opens the command bar list. Set it back.

## Shortcuts

16c. **Custom shortcuts.** Open Settings > Shortcuts. Correct: every action is listed under File, Edit, View, Developer, Tab, Spaces and History, with its key. Click the key of Duplicate tab and press Cmd+D. Correct: a line asks "⌘D is used by Pin or unpin tab. Use it here instead?" Choose Replace: Duplicate tab shows ⌘D with Reset beside it, and Pin or unpin tab shows None. Open the Tab menu: Duplicate Tab shows ⌘D, and Pin or Unpin Tab is there with no key. Press Cmd+D on a page: the tab duplicates. Click a key again and press Cmd+Space: a line in red says macOS uses it for Spotlight, and it keeps listening. Press Escape: nothing changes and settings stay open. Quit and relaunch: the change is kept. Press Reset all: every key is back and the menu shows them.

## Blocking

16d. **Ads and trackers.** On a fresh profile, the welcome's first step shows "Block ads and trackers", ticked, above the reporting switches. Open a news site with ads, such as `https://www.theguardian.com` or `https://edition.cnn.com`. Correct: the ad slots are empty or gone and the page reads normally. Right click its tab: "Turn off blocking on this site" sits above the closing entries. Choose it. Correct: the page reloads with its ads. Open the command bar and type "blocking": it offers "Turn on blocking on this site". Choose it: the page reloads without them. Turn off Settings > Privacy > "Block ads and trackers" and load another news site: its ads show. Turn it back on. In a private window, turn blocking off for a site, close every private window, and open the site in a new one. Correct: blocking is on there again. A new tab page offers neither action.

## Web panels

16e. **Web panels.** A prototype. Launch normally and right click a tab. Correct: no "Add to web panels", no icons in the sidebar, and View > Toggle Web Panel is greyed. Quit, then launch with the flag: `open --env TANDEM_WEB_PANELS=1 tandem-shell.app`. Open `https://www.notion.so` or any page you would keep beside your work. Right click its tab and choose "Add to web panels". Correct: a bar with its icon and a "+" appears above the downloads shelf, and the panel opens beside the page, across from the sidebar. Its page fills the panel, with no header. The page narrows to make room. Move the pointer to the panel's top edge: a header with back, forward, reload, the site and title, dock and close fades in over the page's top. Move down into the page: it fades out, and a click at the page's top reaches the page. Press Option Command P: the panel closes, and again it opens with the page as you left it. Play a video in it and close the panel: the sound goes on. Drag the panel's inner edge: it grows and shrinks between about 280 and 720 pt, and keeps that width after a relaunch. Press the dock button: it floats over the page with a shadow, and the page widens back. Notion opens in its phone layout, the way new panels start. Right click the icon: "Use desktop layout" reloads it as on a laptop, Mute silences it, "Unload panel" ends its sound, "Remove panel" takes the icon away. Set Settings > Appearance > Sidebar to Right: the panel moves to the left. Open an agent tab with its panel: the agent panel keeps the window's edge, and the web panel sits between it and the page. Set it to Top: the icons sit in the toolbar row. Turn on compact mode: the icons hide with the sidebar and show when it peeks. Open a second window: it has the same icons. A private window has none. Ask an agent to list tabs: the panel is not among them. Quit and launch without the flag: no icons. Launch with it again: the same icons are back.

## Agents

These need an agent connected to tandem over MCP, such as Claude Code.

17. **Agent tab and takeover.** Ask the agent to open a tab and load any page. Correct: a row appears in the agent group and your view stays where it was. Click in its page. The panel says "You have control" and the agent's next step waits. Choose Hand back. The agent carries on.
18. **Agent asks for you.** Ask the agent to call `tandem.requestHuman` with a reason. Correct: the panel says the agent needs you, with the reason, in the needs-you color. Choose Hand back. The panel goes back to the agent working.
19. **Shared sign-in.** In your own tab, sign in to a site, such as `https://github.com`. Ask the agent to open that site in its tab. Correct: the agent's tab is signed in as you, without signing in again.
20. **Agent takes your tab.** With a page of yours shown, ask the agent to take your current tab (`tandem.listHumanTabs`, then `tandem.takeTab`) and scroll it. Correct: the tab stays where it was in the sidebar, the panel says the agent is working, and the page scrolls. Click in it to take over, hand back, then ask the agent to release it. The panel goes and the tab is yours, still open. Private window tabs are never offered.
20a. **Agent trail.** Ask the agent to open Wikipedia, search for "tandem bicycle", open the article and click History in the contents. Switch to its tab. Correct: the agent panel beside the page, across from the sidebar, shows the agent's mark and name, and under "Steps" lists each step in order, with page titles in ink and the latest step in the accent. Press the fold button: the panel folds to a rail with the mark, the dot and the buttons. Press it again to open it. Move the sidebar to the other side: the panel moves across. Ask the agent to type a password into a sign-in page's password field. Correct: the line says "typed into Password", never the text.
20b. **Agent replay.** After 20a, look at the panel. Correct: a replay button sits at the right of the "Steps" row. Press it. Correct: a card over the page, headed "Replay", shows the newest step at once, then plays a short video: one picture per step, about a second each, fading into the next, each with its trail line in mono under it, and a ring in the accent where the agent clicked or a box around the field it typed into. Press the video: it plays again. Press "Close". Close the agent tab, then look in `$TMPDIR` for `tandem-replay-*`. Correct: no video of that tab is left. Turn off Settings > Privacy > "Keep a replay of agent tabs": the replay button goes from the panel. Quit tandem: the `tandem-replay-*` folder is gone.
20c. **Agent marks.** Connect Claude Code, then another agent tandem does not know, such as Codex. Correct: Claude's panel shows the Claude mark in its terracotta and the name "Claude" in the serif. The other shows an open ring with its initial and its name without "mcp" or "client". Both look right in light and dark mode.
20d. **Agent asks before sending.** Ask the agent to write a short message in a chat or mail site you are signed in to and send it. Correct: it types, then stops. The panel says "Approve: click ..." in the needs-you color, and a card over the page asks, with the agent's name, the site and "This can't be undone". The page behind stays readable and Return in the page does not allow it. Choose Don't allow: nothing is sent and the agent says you declined. Ask again and choose Allow: the message sends once. Ask it to buy something in a shop's checkout: the card has no "Allow on this site". Ask the agent to run `tandem.evaluate` on a new site: a card asks to run a script there.
20e. **Agent done.** After 20b, end the agent's session, for example by quitting its client. Correct: its tab stays open where it was. The sidebar line says "claude · done" in grey, with no dot, and the page has no outline. The panel says "Done" in grey, with no dot and no Take over or Hand back, folded or open. The steps still list every step and end with "claude is done", and the replay button still plays. Click and type in the page: it works as your own tab. In a new session, ask the agent to close a tab it opened with `tandem.closeTab`. Correct: that tab closes.
20g. **Agents page.** With an agent working in a tab, press Cmd+Shift+A. Correct: the page shows on the sheet, the address bar reads "Agents", and the agent is listed with its dot. Under "Now" its tab shows with its latest step in the accent, then "Site rules" with "No site rules yet", then "History" with each run and step. Press Go to: the tab shows. Open the page again and press Pause. Correct: the status line says "paused", the dot holds still in grey, and the agent's next call fails with "the human paused you". Press Resume: it carries on. Ask the agent to type a password: the line says "typed into Password", never the text. Press Stop, then Stop again. Correct: the agent's tabs stay open, marked done, and its next call fails. Quit and relaunch tandem: the task is under "Earlier" with its lines. Turn off Settings > Privacy > "Keep agent history": "Earlier" empties. Check light and dark mode.
20h. **Site rules.** Open Settings > Agents. Correct: "No rules yet" in grey. Type `*.wikipedia.org` and "Only read pages here, never edit", and press Add rule. Correct: the rule shows under `*.wikipedia.org`, with "Added by you" and today's date. Type `*.com` and press Add rule: a red line asks for a site such as bank.example. Ask the agent to open `https://en.wikipedia.org`. Correct: it says it was told the rule. On `https://example.org`, ask it to remember "Never click links here" for this site. Correct: its steps say `added a rule for example.org: Never click links here` in mono. Ask it to take that rule back with `tandem.removeSiteRule`, then add it again. Correct: its steps say `removed its rule for example.org: ...`, then add it once more. In a new session on example.org, the agent says it was told the rule, marked "added by" its name. Open Settings > Agents again: the rule shows, with "Added by" and the agent's name in mono, in the accent. Edit it, then remove both rules. Quit and reopen: they stay gone.

## Links from other apps

These need tandem set as the default browser.

20f. **Quick window.** Check Settings > Tabs > "Open links from other apps" reads "In a quick window". Click a link in another app, such as Notes or Mail. Correct: a small window opens over that app, with the site and page title in its bar and "Open in" naming your current space. The main window stays where it was. Scroll and click in the page: it works. Press Command W: it closes and nothing was added to the sidebar. Click another link, then press "Open in" (or Command Return). Correct: the main window comes forward on that space, the page is a new tab at the bottom of Tabs, and it did not reload. Click a link from a space with a Work profile showing: it stays signed in as in Work. Set the menu to "As a new tab" and click a link: it opens as a tab, as before.

## Recovery

21. **Crash.** Open a new tab, type `chrome://crash` and press Return. Correct: the tab shows "This page stopped working". Try again loads a page. Other tabs keep working and tandem does not quit.
22. **Quit and relaunch.** Zoom a page once more, then quit with Cmd+Q and open tandem again. Correct: every space, pinned tab, folder, in Pinned or among your tabs, and open tab is back, in order, with the same tab shown and the sidebar as it was. Zoom is kept for that site. Agent tabs are gone, as [ADR 0007](adr/0007-session-restore-drops-agent-tabs.md) says. A tab an agent took from you is back as yours. Sign-ins from the first items still hold.

## After

- Report each failure with its number, the URL and what you saw.
- Reset what you changed: sign out of test sites if you like, reset zoom, and delete the test download.
