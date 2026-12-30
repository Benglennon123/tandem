# Brand guidelines

How tandem looks, moves and speaks. Follow this when you build UI, write copy or make anything public. If something here gets in the way of a good result, change this file first. Do not quietly break it.

## What tandem is

tandem is the Mac browser you share with your coding agents, built to make the web feel instant without eating all your memory. Pages render before you click, and it aims to use less memory than Chrome, Zen and the rest. Agents work beside you, with your logins, for as little as each task can cost.

It is a work in progress, and the copy should say so. We measure every change to make it faster, lighter and cheaper.

Speak of you and your agents together, never agents as an add-on. Say what tandem is first, then lead with speed and feel.

One line: **The Mac browser you share with your coding agents.** It says what tandem is to someone who has never heard of it.

## Personality

- **Calm.** Like a clean desk and a fresh sheet of paper. Nothing competes for attention.
- **Productive.** Fast, keyboard first, no ceremony. Every element earns its place.
- **Friendly.** Warm, not cold. Helpful, not cute.
- **Opinionated.** It looks right the moment you open it. A few good choices beat many settings.

We take inspiration from Zen's focus and quiet chrome, then make it warmer and friendlier.

## Principles

1. **The page is the hero.** The browser chrome stays quiet. Web content gets the space.
2. **Paper, not glass.** Warm, flat surfaces told apart by tone and hairlines. No blur, no gradients, no heavy shadows. The one exception is the active tab of a sidebar floating over the page: it is a hole in the paper, with glass in it.
3. **Color means agent.** The interface is ink on paper. The accent appears only where an agent is working. You can always tell at a glance who is in control.
4. **Hide, then reveal.** Controls show on hover, focus or ⌘K. The resting state is nearly empty.
5. **Keyboard first.** Every action has a shortcut. The command bar reaches everything.
6. **Motion explains.** Animation shows a change of state. It never decorates.

## Logo

The mark is two overlapping circles. The solid one is you. The open one is your agent. Together they make a tandem.

- The wordmark is always lowercase: `tandem`. Never "Tandem" or "TANDEM", even at the start of a sentence.
- The mark is drawn in ink. Never fill it with the accent color.
- Keep clear space around the mark of at least half its height.
- Do not rotate, stretch, outline or add effects to it.

### App icon

The app icon is the mark on a flat tile, with no gradient or accent. In light mode it is `ink` on `paper`. In dark mode it is `sheet` on dark `paper`, so the circles turn light and bright. The mark takes the system's glass highlight and a neutral shadow, so it looks lit in the Dock like other macOS 26 icons. Glass appears here and in the active tab over a page, and nowhere else. The solid circle sits left, the open one right. Where the ring crosses the solid circle it leaves a gap, so both shapes read.

While tandem is in alpha, a flat ink band runs across the top of the tile, with "ALPHA" cut out of it in Geist Medium capitals, tracked wide. It is its own flat layer, `Assets/alpha.svg`, without the glass, so the word stays crisp at Dock size. The mark keeps its size and sits 40 below centre, in `Assets/mark.svg`, to clear the band. The band is ink, like the mark, never the accent. It goes when tandem leaves alpha, and the mark moves back to centre.

The source is `apps/tandem-shell/AppIcon.icon`, an Icon Composer file. Edit it in Icon Composer, or edit `icon.json` and `Assets/mark.svg` by hand. `just bundle-shell` compiles it with `actool`, which needs Xcode.

A dev build uses `apps/tandem-shell/AppIconDev.icon`: the same mark a fifth smaller, over a rounded ink bar with no word in it, on a `wash` tile. The bar and the deeper tile are the clue, so a dev build and the everyday app are told apart in the Dock and Cmd+Tab. It is ink, never the accent. `just shell` compiles this one, and `dev-env.sh` sets `TANDEM_APP_ICON`.

The disk image opens on a sheet of `paper` that retells the mark. The app sits in a solid `wash` circle, you. Applications sits in an open `rule` hairline ring, your agent. Where the ring crosses the solid circle it leaves a paper gap, as in the mark. The arrow runs through the lens where they meet: an `ink` stroke, with a dotted accent stroke riding beside it. Below, one line in the serif in `ink`, "Drag tandem to Applications." Under it the agent replies in mono, in the accent, after its working dot: "I'll meet you there." The mark and wordmark sit top left. The version and commit sit bottom right in mono `ink-3`. The app icon is also the volume icon. `scripts/release/dmg/background.swift` draws it.

## Color

The palette is warm paper and ink, plus one accent. Values are hex, sRGB.

### Paper (light, the default)

| Token | Value | Use |
| --- | --- | --- |
| `paper` | `#F4F1EA` | Window and sidebar background |
| `sheet` | `#FBFAF6` | Raised surfaces: command bar, menus, cards, the page sheet, the browser canvas in both modes |
| `wash` | `#ECE8DF` | Hover rows and controls |
| `rule` | `#E2DDD2` | Hairlines and dividers |
| `ink` | `#22201C` | Primary text and icons |
| `ink-2` | `#6B665D` | Secondary text |
| `ink-3` | `#857F74` | Placeholders, disabled, hints |

### Ink (dark)

| Token | Value | Use |
| --- | --- | --- |
| `paper` | `#1A1917` | Window and sidebar background |
| `sheet` | `#2B2A26` | Raised surfaces, the page sheet |
| `wash` | `#252420` | Hover rows and controls |
| `rule` | `#3A3833` | Hairlines and dividers |
| `ink` | `#F2EEE6` | Primary text and icons |
| `ink-2` | `#B4AFA5` | Secondary text |
| `ink-3` | `#7E786F` | Placeholders, disabled, hints |

Dark mode is warm charcoal, never pure black. Light mode is warm paper, never pure white.

In dark mode the steps run paper, wash, sheet from deep to light, with clear room between them, so hover stays below the active tab and the page lifts off the desk. The accent and status colors in dark mode are bright enough to catch the eye on charcoal.

### Agent accent

The accent marks agent activity and nothing else: the working dot, an agent tab's status line, the page outline, the control pill and agent text in logs. Your own actions, focus rings and buttons stay in ink.

| Accent | Light | Dark |
| --- | --- | --- |
| Ink blue (default) | `#3A5BB8` | `#A4B9FF` |
| Graphite | `#55524C` | `#C8C3B9` |
| Moss | `#44703F` | `#A3D69B` |
| Clay | `#9E5233` | `#F4A783` |
| Plum | `#7A4E8C` | `#D6A9EC` |

### Status

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| `needs-you` | `#95610F` | `#F6B95A` | An agent is waiting for you |
| `danger` | `#B4443A` | `#F59A90` | Errors and destructive actions |

Status colors appear as a dot or a short label. Never as a filled background.

### Private windows

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| `private-paper` | `#E6E1D6` | `#121110` | Window and sidebar background of a private window |

A private window is told apart at a glance, by tone and by its own words, never by color. It must look unlike a normal window in either appearance:

- It is always dark, whatever the system or Settings say, so in light mode the whole window turns from paper to ink. Pages keep their own `color-scheme`.
- It sits on `private-paper`, a shade deeper than dark `paper`, so it still stands apart from a normal window in dark mode. Everything that paints the sidebar's paper paints `private-paper` there, the unfolded Closed list and the Downloads card included.
- The address bar's empty state says "Search privately", with `eye.slash` in place of the magnifying glass.
- The tool shelf shows `eye.slash` and "Private" in `ink` on a `wash` pill, where "Alpha" sits in a normal window.
- An empty private window says "Private window" in `display` serif, then "Nothing here is saved, and agents can't see it." in `body`, `ink-2`.

Never use the accent: agents never see private windows.

### Increase Contrast

With Increase Contrast on in System Settings, the quiet tokens step up, so secondary text and hairlines hold. Everything else keeps its value.

| Token | Light | Dark |
| --- | --- | --- |
| `ink-2` | `#4A463F` | `#D6D1C7` |
| `ink-3` | `#5C574F` | `#ABA59A` |
| `rule` | `#8F897D` | `#7A766E` |

### Website

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| `bezel` | `#22201C` | `#131210` | The laptop frame the website's hero window sits in. Flat, with a `rule` hairline in dark mode |

## Type

| Role | Typeface | Fallback |
| --- | --- | --- |
| Interface | Geist | System UI font |
| Agent and code | Geist Mono | SF Mono, system monospace |
| Display | Newsreader | Georgia, system serif |

- Geist carries all interface text. Geist Mono is its mono, so the two share proportions and sit level on one line.
- The app bundles Geist and Geist Mono in `apps/tandem-shell/bundle/Fonts`, so every Mac shows them. The site self-hosts subsets of all three.
- Mono is the agent's voice: status lines, tool calls, logs, URLs being typed. If you see mono, an agent said it.
- The serif is only for big, quiet moments: onboarding, empty states, the new tab greeting, and an agent's name at the top of its panel. Nowhere else in the chrome.

### Scale

| Token | Size / line | Weight | Use |
| --- | --- | --- | --- |
| `caption` | 11 / 14 | 500 | Group headers, badges, shortcuts |
| `small` | 12 / 16 | 400 | Secondary labels, hints |
| `body` | 13 / 18 | 400 | Tab titles, menus, most UI text |
| `title` | 15 / 20 | 500 | Panel titles |
| `heading` | 20 / 26 | 500 | Settings sections, and the command bar input at 400 |
| `name` | 22 / 28 | 400 | An agent's name at the top of its panel, serif |
| `display` | 32 / 38 | 400 | Onboarding and empty states, serif |
| `hero` | 44 / 50 | 400 | The first-run welcome's titles, serif. Only there |

Use two weights at most in one view. Use sentence case everywhere. Group headers may use `caption` in sentence case with ink-3, never all caps.

## Space and shape

- **Grid:** 4 pt. Use 4, 8, 12, 16, 24, 32 and 48.
- **Radius:** 6 for controls and pills, 10 for rows and cards, 14 for the page sheet and floating panels.
- **Lines:** 1 px hairlines in `rule`. Prefer a tone change over a line. Never use both.
- **Shadow:** one only, for floating surfaces such as the command bar and menus: `0 8 24 rgba(34, 32, 28, 0.08)`. In dark mode, use a `rule` hairline instead.
- **Page sheet:** web content sits on a sheet inset 8 pt from the window edge, with the 14 pt radius, like paper on a desk. The sheet is `sheet`, in normal and private windows alike. The browser canvas under a page is the light `sheet` in every appearance, never Chromium's white. A page that sets no background is a light page, so a dark canvas would hide its text. Pages that support dark mode get a dark canvas from Chromium through `color-scheme`. Until a new browser's first page commits, a veil of `sheet` in the current appearance covers it, then fades out over `fast`. A blank tab keeps the veil.
- **Last frame:** a tab that loads again after it unloaded shows the picture of its page from when the human left, on the sheet, until the live page first paints, then fades out over `fast`. The picture is the page, so it carries no mark and no accent. If the page has not painted after `frame-stale` (1.5 s), the picture dims to `frame-dim` (80 percent over `sheet`) over `base`, so it cannot pass for the live page. After 6 s the plain sheet shows instead. A click, scroll or key on the picture takes it away at once. With Reduce Motion it dims and goes without a fade.
- **Agent outline:** 2 pt around the page sheet, 1 pt on the control pill. Never on sidebar rows.
- **Texture:** an optional paper grain on the sidebar at 2 to 3 percent opacity. Off by default.

## Motion

| Token | Duration | Use |
| --- | --- | --- |
| `fast` | 120 ms | Fades, hover, small state changes |
| `base` | 200 ms | Rows, pills, menus |
| `settle` | 160 to 240 ms | A space thrown by a swipe coming to rest |
| `layout` | 240 to 380 ms | Sidebar collapse, peek, space switching at 240, page fullscreen at 380 |
| `breathe` | 2.4 s loop | The agent working dot |

- Ease out for things that enter, ease in for things that leave. No bounce, no overshoot.
- Motion starts on the input that caused it, in the same frame. No delay before it moves.
- Hover lights in the same frame and fades out over `fast` once the pointer leaves. State, such as the active tab, always changes in one frame.
- A toolbar, shelf or copy button dips to `rule` the moment it is pressed, then eases back over `base`. A button with nothing to do stays still.
- Spaces follow the fingers one to one. Let go, and the slide starts at the speed the fingers had, so a harder flick rests sooner, within `settle`. A short quick flick switches as a long slow swipe does. Flicking back stays. Resting before you let go throws nothing.
- A new row fades in over `fast` where it belongs while the rows under it move out of its way. A closed row goes at once and the rest close up over `base`.

| Token | Control points | Use |
| --- | --- | --- |
| `ease-out` | 0.2, 0.9, 0.3, 1.0 | Entering: the sidebar peeking or expanding, rows, fades in |
| `ease-in` | 0.3, 0.0, 0.8, 0.15 | Leaving: the sidebar hiding or collapsing, the traffic lights with it |
- The only looping animation is the working dot. It breathes slowly; it does not blink.
- Respect Reduce Motion. Replace movement with a short fade, and stop the breathing.
- Going to another page of the same site is a push. The new page slides in by 32 px over `layout` (320 ms) with `ease-out`, opaque by 60% of the way, from the right going forward and from the left going back. The old page stays solid and drifts 12 px the other way on the same curve. Never a cross-fade, so no frame shows both pages half see-through. With Reduce Motion both only fade, over `fast`.
- Page fullscreen grows the page out of its sheet as the window grows to the screen, over `layout` (380 ms) with `ease-out`. Leaving shrinks it back over `layout` (240 ms) with `ease-in`. It never slides to a new Space. Inside a native fullscreen window, and with Reduce Motion, it dips out and back in over `fast` twice.

## Tabs in the sidebar

Tab handling is yours, so it stays in ink.

| Token | Value | Use |
| --- | --- | --- |
| `row-height` | 36 pt | A tab row, a folder row and the "New tab" row |
| `agent-row` | 40 pt | An agent tab's row: its title, then the status line |
| `row-favicon` | 18 pt, radius 5 | The favicon, or its letter stand-in, in a row |
| `hold` | 0.5 s | How long a dragged tab rests on a row before the hold takes |
| `drop-line` | 2 pt, `ink`, radius 1 | Where a dragged tab will land |
| `tab-slope` | 34 pt long, 12 pt high | The S-curve above and below the active tab where it widens into the page |
| `tab-glass` | 65 percent | The page's color over the glass in the active tab, while the sidebar floats over a light page |
| `tab-glass-dark` | 80 percent | The same over a dark page, where text behind the tab stands out more |
| `clear-width` | 44 pt | The "Clear" button at the right end of the tabs hairline |
| `essential-icon` | 20 pt | The favicon in an Essentials tile, smaller in a small tile so it keeps 5 pt around it |
| `essential-tile` | 40 pt high, at least 48 pt wide, 6 pt apart | An Essentials tile in the sidebar |
| `tile-radius` | 22.5 percent of the shorter side, continuous curve | An Essentials tile's corner, a squircle at any size |
| `tile-rest` | `wash` at 50 percent | An Essentials tile at rest, so it reads as a tile |
| `icon-plate` | `ink`, radius 5 on the 20 pt icon, icon at 70 percent | Behind a site icon that reads on neither appearance's tile any other way |
| `folder-indent` | 16 pt | How far tabs in a folder sit in from loose tabs |
| `list-scroller` | 3 pt wide, `ink-3`, fully round, at least 24 pt long | The scroll bar at the sidebar's right edge while your tabs overflow |

- The active tab is a hole cut through to the page. Its row takes the color the page shows beside it, and runs flat into the page's left edge, like a folder tab. Until the page reports a color, the row is `sheet`. Its left corners are round, and above and below it a `tab-slope` widens it into the page on one long S-curve with no corner, so the two read as one sheet cut like a paper folder. The slopes mirror with the sidebar on the right. A sidebar floating over the page keeps the same cut, and in dark mode its edge hairline leaves the edge to run around the tab, so the cut shows on a page as dark as the paper. In light mode its shadow breaks there too.
- The page's color is the page, not tandem, so it may be any color, pure white and black included. It shows nowhere but through the active tab. It follows the page as you scroll, and when the page changes by itself. The row's ink is the Paper or the Ink set, whichever reads best on that color, whatever the window wears. A quiet status line steps up from `ink-3` to `ink-2`.
- While the sidebar floats over the page, the active tab is glass. The paper has a real hole there. The live page shows softly through macOS's clear glass, under the page's own color at `tab-glass`, so the title still reads. Here the color is what lies under the tab, not beside it. Glass brightens a dark page, so the color over it is darker by as much and the tab comes out in the page's own color. Before macOS 26 there is no glass, only the color. The hole morphs when the tab's row moves. Beside the page nothing lies behind the sidebar, so the tab is solid. It is solid too while you drag it, and with Reduce Transparency or Increase Contrast on.
- Hover is `wash` at 60 percent, so it never looks like the active tab.
- Essentials, pinned tabs, the hairline and the "New tab" row hold still. Your tabs and the agent tabs under them scroll beneath the "New tab" row once they run past the foot. While they overflow, the `list-scroller` shows how far down you are. While any are scrolled under, a `rule` hairline runs along the list's top, inset like the tabs hairline. The newly active tab scrolls into view.
- The active tab's title is `ink` in medium weight. Every other tab title is `ink-2`, so the tab you are on reads first.
- Hold a dragged tab on the middle of another tab for `hold` and that row takes `wash` and a 1 pt `ink` outline, and the drop line hides. Letting go makes a folder of the two and asks for its name. Holding on a folded folder opens it. The row edges still aim between rows.
- A dragged row follows the pointer. The other rows hold still and the line shows where it lands. Near a side of the page it opens in split view, see [Split view](#split-view). Over a space dot, that dot fills as the active one does. Letting go settles rows with `base`.
- No heading sits in the tab list. The address bar, Essentials, pinned tabs and your tabs run as one column.
- Pinned tabs come first, with no header. One `rule` hairline parts them from your tabs, and the "New tab" row sits just under it.
- "Clear" shows in `ink-2` at the hairline's right end while it is hovered, and turns `ink` under the pointer. The line stops short of it.
- A pinned tab that left its pinned page shows a small return arrow in `ink-3`, the size of the close button. Its tooltip says "Back to pinned page".
- The address bar ends in a copy button: a `doc.on.doc` symbol in `ink-3` on the `control` radius. Under the pointer it takes `wash` and its symbol turns `ink`, while the bar stays at rest. Its tooltip names the shortcut, "Copy URL  ⇧⌘C". It shows only when the tab has a URL, and it is yours, so never the accent.
- The tab menu uses the native menu, in sentence case: "Duplicate tab", "Move to space", "Back to pinned page".

### Tab card

Rest the pointer on a tab's row and a small card comes beside the sidebar, with its two quickest actions. It is yours, so it is paper and ink. The idea comes from [Ardia](https://github.com/ardia-browser/ardia)'s tab hover card.

| Token | Value | Use |
| --- | --- | --- |
| `tab-card-width` | 248 pt | The card |
| `tab-card-icon` | 20 pt | The site icon |
| `tab-card-button` | 48 pt | A button's height |
| `tab-card-delay` | 800 ms | How long the pointer rests on a row before the card comes, so passing over the list shows nothing |
| `tab-card-leave` | 160 ms | How long the card waits while the pointer heads for it |

- The card is a `sheet` on the row radius with the one shadow, in line with its row. The site icon, the title in `ink` and the site in `ink-3` sit over the buttons.
- A button is a `wash` tile with its symbol over its word. "Pin" keeps the tab, and says "Unpin" on a pinned one. "Split" puts the tab beside the one showing, and says "Unsplit" on a tab in a split. The tab showing has no "Split".
- An agent's tab offers only "Split". A tab with nothing to offer gets no card.
- It fades in and out over `fast`. A press, a scroll or a drag in the sidebar takes it away, and that row brings no card until the pointer leaves it.
- The tab's menu has the same actions, so the card is hidden from VoiceOver.

### Tabs on top

The Top sidebar setting lays your tabs across the top of the window, in a strip, instead of down the side. It keeps the sidebar's rows, fills and agent rows, but gives each row one job.

| Token | Value | Use |
| --- | --- | --- |
| `strip-height` | 82 pt | The tab row, 40 pt, the toolbar row, 34 pt, and 8 pt under it |
| `strip-tab` | 32 pt | A tab's height in the strip, and the side of an Essentials tile there |
| `strip-tab-min` | 96 pt | The narrowest a tab gets. Past that your tabs scroll |
| `strip-tab-max` | 220 pt | The widest a tab gets when there is room to spare |
| `strip-icon` | 34 pt | A pinned tab and the new tab button: the row favicon with 8 pt either side |
| `strip-folder-min`, `strip-folder-max` | 72 pt, 160 pt | A folder header among the pinned icons or your tabs. It hugs its name between the two |
| `strip-space-max` | 200 pt | The widest the space button gets, and never more than a sixth of the window. Longer names truncate |

- The tab row is where you are and what is open. The traffic lights, then the space button, then Essentials as square tiles, pinned tabs as icons with their folders, your tabs with theirs, and a "+". Agent tabs keep the row's right end, after an upright `rule` hairline, so agents stay in view however many tabs you open. Each shows its title over the agent's status line and its dot, as in the sidebar.
- The toolbar row is what you do with the page. The sidebar toggle, back, forward and reload, the address bar, then the tool shelf's own tools: update, downloads, agents, settings, and the account alone at the outer end. What comes and goes sits first, so agents and settings never move. The agents button keeps its `needs-you` dot.
- The space button names the space in `body` medium and `ink`, then a chevron. A space is its own profile, so the profile goes unsaid. It sits on the address bar's fill, so it reads as a control at rest. Its menu lists every space, the one shown greyed, then "New space…" and "Rename space…". It takes the place of the space name, the space dots and the new space "+".
- Your tabs share the room left, between `strip-tab-min` and `strip-tab-max`. A pinned icon has no title and no close button. Its title shows as a tooltip. Its speaker or return arrow sits in its top right corner.
- A title runs to the tab's end. It stops short only while a close button, a speaker or an agent's dot shows there.
- Past `strip-tab-min` your tabs scroll. The space button, Essentials, pinned tabs, the "+" and agent tabs hold still. An upright `rule` hairline marks each end where more tabs wait. The newly active tab scrolls into view. Scroll either way over the tab row to move along it. Over the toolbar row, or while every tab fits, a sideways swipe changes space.
- In a narrow window agent tabs become icons with their dot in the corner, then pinned tabs join the scroll. Nothing is ever out of reach.
- Close tabs with the pointer and the rest keep their width until the pointer leaves the tab row, so the next close button comes under it.
- A secondary click on the empty tab row offers "New tab", "Reopen closed tab", "Closed tabs" and "Clear tabs".
- A double click on empty strip or sidebar does what a double click on a title bar does in macOS.
- With the keys in the strip, Left and Right walk along it. On a folder they fold and unfold it first.
- The active tab is a plain `sheet` tab. The address bar sits between it and the page, so it does not run into the page.
- Dragging a tab moves it along the row, and the drop line stands upright. Move a tab to another space from its menu.
- Compact hides the strip above the window. Touching the top edge slides it down over the page with `layout` and `ease-out`, and moving down past it hides it again with `ease-in`. The traffic lights ride with it.
- The downloads button shows only while there are downloads. It opens the Downloads card under it, its right edge in line with the button's. The button stays lit on `wash` while the card is open.
- While downloads run, the button's glyph becomes a `download-ring`: a `rule` track around a small down arrow, filling clockwise from the top with the bytes received across every running download. It is `ink-2` for yours, and the accent only when every running download is an agent's. It fills and never spins. With no known size it shows the track alone. Reduce Motion sets each new length at once.

| Token | Value | Use |
| --- | --- | --- |
| `download-ring` | 18 pt, 2 pt stroke, round caps, 8 pt arrow | The progress ring on the downloads button and a running download's row |

### Downloads

- With the sidebar, downloads live on the tool shelf, after the gear: a `shelf-tool` `arrow.down.circle`, `wash` on hover and while its card is open, tooltip "Downloads  ⌥⌘L". It always shows, so the shelf never shifts. While downloads run, a `download-ring` takes the arrow's place and fills.
- Pressing it, or ⌥⌘L, opens the Downloads card above it: a `sheet` card with the 14 pt radius and the one shadow, inset 8 pt from the sidebar's edges, so it never runs into the page. It grows to fit, up to 60 percent of the room above the button, then scrolls. Pressing again closes it. In compact mode ⌥⌘L peeks the sidebar with the card open. A private window's card is `private-paper`.
- At the card's top, "Open folder" and "Clear" in `caption` `ink-2`, turning `ink` on hover. "Clear" shows only while a download is finished. Then a row per download this session, newest first. With none it says "No downloads yet" in the serif.
- A row is `agent-row` high, as a closed tab's: the file's own Finder icon at 16 pt, as a favicon, then the name in `ink-2`, turning `ink` on hover, over a `small` line in `ink-3` with progress, size or outcome. The slot at its right holds a `download-ring` while it runs and how long ago it finished after ("now", "5m", "3h"). On hover the row takes the hover fill and its button takes the slot: cancel while running, show in Finder when done, remove when it failed. A click on a finished row opens the file.
- An agent's download has its line in mono, in the accent, "claude · 4.2 of 10 MB", and its ring in the accent. Yours stay in ink.

### Download notices

- The card is closed most of the time, or the sidebar is hidden. So when one of your downloads starts, finishes or fails, the toast at the top of the page says so: "Downloading report.pdf", "Downloaded report.pdf", "Couldn't download report.pdf". A long name keeps its start and its extension.
- An agent's download gets no notice. Its row in the card says it, in the agent's voice.

### Spaces

- The space row ends in a "+" after the space dots: a 20 pt `ink-2` plus on the `control` radius, `wash` on hover, tooltip "New space". It sits over the shelf's last control, so the two line up. It is yours, so never the accent.
- The name of the space you are in starts the space row, on its text column, in `body` medium and `ink`, so the dots read as places. The space you are in is never a hint. A long name truncates before the dots. Its secondary click opens the space's menu.
- Closed tabs end the tab list, like a settled list: a "Closed" row in `body` medium `ink-2`, the count in `caption` `ink-3`, as a folder header's, and a `chevron.up` at its right, `wash` on hover, tooltip "Closed tabs  ⇧⌘Y". It shows only while a tab is closed. Pressing it unfolds the list upward from the row, on `paper`, under a `rule` hairline inset as the tab list's own. It slides up out of the row over `layout` (240 ms) with `ease-out`, and the tabs above give it room in the same motion. Folding slides it back down into the row with `ease-in`. With Reduce Motion it fades in and out over `fast` and nothing slides. It grows to fit, up to 60 percent of the tab list, then scrolls. The row is its header, lit with its chevron turned down until it folds again. At the list's top, a search field on the address bar's well, "Search closed tabs", narrows the list by title, site or space as you type. Opening it, by the row or ⇧⌘Y, puts the keys in the search. Up and Down move a highlight through the rows, and the highlight follows the pointer. While a search finds anything and nothing else is lit, the first match is. Return reopens the highlighted tab, or the first one when none is. Escape clears the search, then closes the panel. With nothing found it says "No closed tabs match". Closed tabs sit under their space's name in `caption` `ink-3`, the space showing first, newest first. A row is `agent-row` high: the title in `ink-2`, turning `ink` on hover, then a `small` line in `ink-3` with the site, "archived · site" for auto-archive, and how long ago at the right ("now", "5m", "3h"). The highlighted row takes the hover fill, its title turns `ink`, and its age gives way to a reopen button. A tab an agent closed has its line in mono, in the accent, "claude · closed · site". With nothing closed it says "Nothing closed yet" in the serif.
- The agents button follows downloads on the tool shelf, with your other tools: a `shelf-tool` `brain`, `wash` on hover and while the agents page shows, tooltip "Agents and site rules  ⇧⌘A". It opens the agents page. It is yours, so never the accent, even while agents work.
- While the tandem account is on, its button sits alone at the shelf's right end, under the "+": a `shelf-tool` head in a circle, `person.crop.circle` while signed out and `person.crop.circle.fill` while signed in. Both stay `ink-2`, never the accent: the account is yours. `wash` on hover. Signed out, the tooltip says "Sign in to tandem" and a click signs in. Signed in, it says "Signed in as" and the email, and a click opens settings on the Account pane. It shows a glyph, not initials, which read poorly at 13 pt. With the tabs on top it ends the toolbar row.
- Once a new version has downloaded, a restart to update button sits just before the account button, or at the shelf's right end without it: a `shelf-tool` `arrow.up.circle` in `ink-2`, `wash` on hover, tooltip "tandem 0.2.0 is ready. Restart to update." A click restarts into it. The update is yours, so never the accent. Each window also says "tandem 0.2.0 is ready to install" once in the toast.
- While any agent, in any window, waits on you, a still 6 pt `needs-you` dot sits 3 pt inside the button's top right corner, clear of what is around it, and the tooltip says "An agent needs you  ⇧⌘A". It is a status dot, never a fill, and it never breathes. The glyph stays `ink-2`. It goes the moment nothing waits.
- "New space…" (the "+", Control Shift N, or the command bar) asks for a name in a sheet on the window, then shows the new space. A blank name becomes "Space N".
- Double-click the space name on the space row, or choose "Rename space" in the command bar, to rename the space you are in.

### The foot

The sidebar ends in two shelves, sorted by job. The space row says where you are. The tool shelf holds what you do. Nothing mixes words and controls in one strip.

| Token | Value | Use |
| --- | --- | --- |
| `space-row` | `row-height`, 36 pt | The space name, the space dots and the "+", as a tab row |
| `shelf` | 40 pt: a `shelf-tool` with 6 pt above and below | Settings, downloads and the agents button on the left, the account button alone at the right while the account is on, the update button before it while an update is ready, web panel icons between |
| `shelf-tool` | 28 pt target, 13 pt symbol, medium, `ink-2`, `control` radius | Every control on the shelf. The toolbar's button, so top and bottom match |

- The first tool is centred on the favicon column of the rows above, and the account button mirrors it at the right. Your tools on one side, you on the other. Tools sit a toolbar step apart, as back, forward and reload do.
- The Closed row ends the tab list, just above the space row.
- Web panel icons fill the room after agents from the right, ending in their "+" just before the account button, or at the shelf's right end without it. When they run out of room they wrap into rows above, each ending at the same place, and the space row rises to make room. The tools stay level with the bottom row.
- No hairline parts the foot from the list. The tone of the rows is enough.
- After the agents button, a small "Alpha" tag says tandem is early and still getting better. `caption` in `ink-2` on a `wash` pill with the `control` radius, 8 pt either side of the word. Its tooltip says "tandem is early. It gets faster and better with every update." It is ink, never the accent. A private window shows its `eye.slash` "Private" pill there instead. It gives way when the shelf runs out of room.
- The foot holds only places to go and tools: spaces, settings, downloads, agents, panels and the account. Tab actions stay with the tabs.

### Essentials

- Essentials are a grid of favicon tiles under the address bar, the same in every space. Tiles are slim, `essential-tile` high, and squircles with the `tile-radius` corner. Rows span the sidebar's width edge to edge, with nothing left over, so the grid sits in the column's flow like the rows under it.
- The grid takes the fewest rows that keep tiles at least 48 pt wide, then spreads the tiles evenly over them: 5 tiles are 3 and 2, not 4 and 1. A row holds at least 3 slots, so one tile still reads as a grid. A slot with no tile is a `rule` hairline with no fill, in the same squircle. It holds 8 and no more. An empty grid takes no room but a thin band under the address bar, where a dropped tab starts it.
- With tabs on top, the tiles sit in one row in the strip, with no empty slots, up to the same 8.
- The grid holds still while spaces slide. Only the pages under it move.
- A tile at rest sits on `tile-rest`. Hover fills it with `wash` and shows the page title as a tooltip. The active tile gets `wash` and a 1 pt `ink` outline. Tiles are yours, so never the accent.
- A tile that left its pinned page shows the return arrow in `ink-3` in its top right corner.
- Every tile icon reads on `tile-rest`, in Paper and in Ink. An icon reads when at least 40 percent of it stands 2:1 or more off the tile, or when it fills its square with its own background. When it does not, the tile tries, in order: the site's icon for this appearance, such as its dark mode icon; the icon as a one-color glyph in `ink`; the icon on an `icon-plate`. A blank icon shows the letter. Never the accent.
- When two tiles would show the same icon, both show letters instead, taken from the page title, so they read apart.
- Icons are fitted again the moment the appearance switches.
- Menu copy: "Add to Essentials", "Remove from Essentials". Over the grid, the drop line stands upright between tiles.

### Folders

- A folder header is a row in the Pinned section or among your tabs: the group header's chevron and count in `ink-3`, the folder's name in `body` and `ink`. Its tabs sit `folder-indent` in. A folder looks the same in both.
- A folded folder still shows its active tab under the header.
- Menu copy: "New folder with tab", "Remove from folder", "Rename folder…", "Pin folder" or "Unpin folder", and "Delete folder" with "Keep its tabs pinned" (or "Keep its tabs" among your tabs) or "Close its tabs". A new folder is called "New folder" until you name it.

## Agents in the interface

The core of tandem is showing who is in control. Every agent tab is in one of five states.

| State | Sidebar row | Page | Pill |
| --- | --- | --- | --- |
| Agent working | "claude · working" in the accent under the title, and a breathing accent dot | Accent outline around the page sheet | "Take over" |
| Needs you | The reason in `needs-you` under the title, and a still `needs-you` dot | `needs-you` outline | "Hand back" with the reason |
| You have control | "claude · you have it" in `ink-3`, no dot | No outline | "Hand back" |
| Kept by you | "claude · kept by you" in `ink-3`, a small `ink-3` lock where the dot sits | No outline | A lock before "Kept by you", then "Hand back" and "Unlock" |
| Done | "claude · done" in `ink-3`, no dot | No outline | The panel says "Done" in `ink-3`, no dot, and has no action. Its steps and replay stay |

- You have control is soft: the agent may take the tab back with `handBack`. Kept by you is the hard block: only you hand it back.
- The open panel has two buttons side by side: the strong one ("Take over" or "Hand back") and "Keep control" on `wash` with a lock. On a kept tab the second says "Unlock", which lets the agent take the tab back. The rail shows both as icons. The sidebar's tab menu has the same: "Take over" or "Hand back", "Keep control", and on a kept tab "Let claude take it back".
- Agent names and status lines use mono.
- Agent tabs sit below your tabs, under one `rule` hairline. No panel and no outline: the words and the dot say who is in control.
- An agent tab's row is `agent-row` high. Its title sits on the first line. Under it, the status line in `caption` mono names the agent, then the state: "claude · working" in the accent, the agent's reason in `needs-you` ("claude · needs a code"), or "claude · you have it" in `ink-3`. With no reason given, it says "needs you".
- A dot sits at the row's right, where the close button goes, and gives way to it on hover. It breathes in the accent while the agent works and holds still in `needs-you` while it waits. It hides once you have control.
- A new tab joins its agent's other tabs. Agent rows hover and select like any row, and the active one joins the page.
- With "Only when it needs me", a working tab's line turns `ink-3` and its dot hides.
- An agent tab never steals focus from you. It never opens a window or plays a sound unless it needs you.
- When an agent needs you, say why in one short line.
- When an agent finishes or disconnects, its tabs stay open and become yours. They keep their trail and replay. The trail ends with "claude is done". Nothing moves and nothing flashes. If the agent comes back before you use the tab, it may take it up again, and the tab shows it working as before.

### The trail

What an agent did in its tab, step by step, so you never have to ask.

| Token | Value | Use |
| --- | --- | --- |
| `trail-width` | 480 pt | The trail card |
| `trail-row` | 20 pt | One step |
| `trail-header` | 28 pt | The header that says "Steps" |
| `trail-rows` | 14 | The most steps shown at once. Older ones scroll |

- The control pill says "Steps" in `ink-2` between its message and its action. Pressing it opens and closes the trail for every agent tab. It starts open.
- The card hangs 8 pt under the pill, centred on it: a `sheet` with the 14 pt radius and the one shadow. "Steps" heads it in `caption` and `ink-3`.
- Steps are `small` mono in `ink-2`, the agent's voice. While the agent works, its latest step is in the accent. The page each run of steps landed on heads it in `small` `ink`, the interface face. Your own steps, such as "you took over", are `small` `ink-2` in the interface face.
- Steps read as short lines in the past tense: `typed "tandem bicycle" into Search and pressed Enter`, `clicked History`, `read the page`. A script says what it did, such as `read the title of 115 videos`, never "ran a script". Never a ref, never JSON, never a password.
- A line is never cut short. A long one wraps onto as many rows as it needs.
- The newest step sits at the bottom. Scroll to go back. Past 200 steps the oldest go, and the first line says how many.
- Fade in and out over `fast`. Nothing moves.

### The replay

A short video of what an agent did in its tab: one frame per step, marked where it acted.

| Token | Value | Use |
| --- | --- | --- |
| `replay-hold` | 0.8 s | How long each step shows. The last shows 1.6 s |
| `replay-fade` | 200 ms | The cross-fade between steps. A cut with Reduce Motion |
| `replay-width` | 1280 px | The widest the video gets |
| `replay-band` | 56 px | The caption band under each frame, `sheet` |
| `replay-caption` | 20 px mono | The step's trail line, in `ink`, the agent's voice |
| `replay-mark` | 4 px accent stroke, 4 px pad | The ring for a click, or the box around a field |
| `replay-header` | 28 pt | The card's header, "Replay" and "Close" |
| `replay-inset` | 32 pt | Between the page sheet's edge and the card |

- The control pill says "Replay" in `ink-2` between "Steps" and its action, once the tab has a frame. It is yours, so never the accent.
- Pressing it puts the video together and plays it in a card over the page: a `sheet` with the 14 pt radius and the one shadow. "Replay" heads it in `caption` and `ink-3`, "Close" sits at its right in `caption` `ink-2`. While the video is made, the card shows the latest frame.
- In the video, the mark is in the accent: it shows where the agent acted. The caption is the step's line from the trail, word for word.
- Pressing the video plays it again. Fade the card in and out over `fast`. Nothing moves.

### The agent panel

An agent tab's controls, trail and replay sit in one panel docked beside the page.

| Token | Value | Use |
| --- | --- | --- |
| `name` | 22 / 28 serif, 400 | The agent's name |
| `mark` | 28 pt, 24 pt on the rail | The agent's mark beside its name |

- The panel is warm charcoal, the Ink `paper`, in both modes. It sits across from the sidebar: sidebar on the left puts it on the right, and the other way round. With tabs on top it goes on the right. The fold icon mirrors with it.
- Its header is the agent's mark, then its name in the serif, then the status line under it with the working dot.
- When the agent has said what it is doing, through `execute`'s `task`, that line sits under the header, across the panel, in mono `small` and `ink-2`. It is the agent's own words, so mono. It wraps onto as many lines as it needs and is never cut short, and the button and steps move down to make room.
- A known agent shows its maker's mark in the maker's own color, and its maker's name: `gemini-cli-mcp-client` reads "Gemini". A maker's color too dark to read on charcoal (under 3:1) is drawn in `ink` instead. This is the one place a color other than ours appears in the chrome. It names the agent, so it never means activity.
- Any other agent gets tandem's open ring, the agent half of the logo, with its initial in the serif. Its name drops the words clients add, such as "mcp" and "client".
- Steps in the panel use the interface face. The status line and the sidebar rows keep mono.
- When the agent asks you to approve something, the ask sits in the steps, right under the line "asked you to approve: click "Complete booking"". That line's marker is a still `needs-you` dot and its text is `ink`. Under it, in `small` `ink-2`, the reason, such as "On opentable.co.uk. This can't be undone.", then the buttons: Allow filled with `ink`, then "Allow on this site" and "Don't allow" on `wash`. They flow onto a second row when the panel is too narrow. A payment has no "Allow on this site". The buttons never take keyboard focus. Nothing covers the page.
- Once you answer, the ask goes and the steps say what you chose: "you allowed: click "Complete booking"", "you allowed it on this site" or "you didn't allow it".
- Folded, the panel becomes a rail: the open button at its top, a chevron toward the page in `ink` on `wash`, so it reads at a glance, then the mark, the dot, take over and replay. A press anywhere else on the rail opens it, and the pointer anywhere on the rail lights the open button.
- The fold button keeps one spot, open or folded: the panel's outer top corner, the same distance from the window's edge. Fold and open without moving the pointer. On a left panel the fold comes before the mark.
- ⌥⌘B opens or folds the panel, as ⌘B shows or hides the sidebar. The fold button's tooltip names it.
- In a window too narrow for the page beside the open panel, the page keeps the rail's room and the open panel floats over the page's edge, with the one shadow. Opening always works.
- The marks are their makers' trademarks, from Simple Icons. They only say which agent is at work.

### The agents page

Every agent in one place, on the page sheet like settings.

| Token | Value | Use |
| --- | --- | --- |
| `agents-mark` | 40 pt | The agent's mark beside its name at the head |
| `agents-list-mark` | 20 pt | An agent's mark in the list |
| `agents-list-row` | 48 pt | One agent in the list: its name over its state |
| `agents-body` | 720 pt | The widest the agent column gets. The list and the column sit centred on the sheet |
| `agents-button` | 30 pt | Pause, Resume and Stop |
| `agents-action` | 26 pt | Go to, Take over and Hand back on a tab card |
| `agents-time` | 52 pt | The column of times at the left of the history |
| `agents-icon` | 20 pt | The site icon on a tab card |

- The head is the agent's mark and its name in the `name` serif, as the agent panel shows them, with the status line under it in mono and its dot. A maker's color under 3:1 on the sheet is drawn in ink.
- Under the head, its figures side by side: tabs, steps, runs and time, each a `title` number over a `caption` word in `ink-3`. Pause and Stop sit at their right. A hairline closes the head.
- Buttons are chips with the `control` radius: a hairline outline in `rule` with ink words, Stop with `danger` words. The one strong action is filled with ink: Hand back on a tab that waits, and Resume. Stop asks once, with its question in `ink-2` and a Stop filled with `danger`. Never the accent: these are the human's actions.
- The list has "Needs you", "Agents" and "Earlier", each a `caption` header in `ink-3`. An agent row is its mark, its name in medium `body`, and its state in mono `caption`: the accent while it works, `needs-you` while it waits, else `ink-3`. The picked row has a `wash` fill with the `row` radius.
- Section names, "Now", "Site rules" and "History", are medium `small` in `ink-2`.
- A tab card is a hairline outline in `rule` with the `row` radius, `needs-you` while the tab waits. It holds the site icon, the title in medium `body` with the host in `small` `ink-3`, and under them the agent's voice in mono: the latest step in the accent with a breathing dot while it works, the reason in `needs-you` while it waits.
- An empty section shows one quiet `small` line in `ink-3` on a `wash` panel.
- The history is a timeline, as in the agent panel: times in mono `caption` down the left, a hairline through the markers, a square for a page and a dot for a step. The latest step is the accent, breathing while the agent works. Each run is headed by a "Run 2" tag on `wash`, then how it went in mono, in the accent while it runs.
- "Connect an agent" is second in the list, after "Site rules", with a `link` symbol in `ink-2` and "On this Mac" in `caption` `ink-3`. With no agents yet, the page opens on it.
- Connect an agent shows the same in the welcome and here. A `wash` card has a row per agent app, `agents-list-row` high at least and split by `rule` hairlines: its mark at `agents-list-mark`, its name in `body` `ink`, and at the right either a native button ("Connect", "Use this one", "Connect again", "Try again") or one `small` `ink-2` word ("Connected", "Not installed"). A `small` line under the name says more: `ink-2`, or `danger` for a problem with what to do next. The word comes from the app's config, never from the press. Apps not on this Mac go last.
- Once an app is connected, a second `wash` card says "Try a first task", with what to do first in `small` `ink-2`, the task in `body` `ink`, since you are the one who says it, and a Copy button that then reads "Copied". Never the accent: no agent is at work yet.
- While it shows, the address bar reads "Agents" with the `brain`, the symbol on the tool shelf's agents button.

## Prompts

Site permission requests and page dialogs (alert, confirm, prompt, "Leave site?") appear as a card over the tab that asked. They never take over the window, so other tabs and the chrome stay usable.

| Token | Value | Use |
| --- | --- | --- |
| `prompt-width` | 420 pt | The prompt card |
| `prompt-code` | 280 pt | The most a code box in a card grows before it scrolls, such as a tailor's code |
| `prompt-scrim` | `paper` at 72 percent | Behind a dialog that blocks the page. Flat, no blur |

- The card is a `sheet` with the 14 pt radius and the one shadow, 24 pt padding.
- A dialog blocks its page, so it gets the scrim. A permission request does not. The page keeps working.
- The title names the site and what it wants: "meet.google.com wants to use your camera". Pages speak as "example.com says".
- Buttons are yours, so they are ink: the accepting one filled with `ink`, the other on `wash`. Return accepts, Escape declines.
- The save card for a password asks "Save this password?" beside the site's tile, with the site, the username and eight dots under it. It has a `rule` hairline edge in both modes, so it stands clear of a dark page. "Never here" sits apart on the left, since it lasts.
- When an agent's tab asks, one mono line in the accent names it: "Claude is asking". The human always decides.
- An agent asks before it does what cannot be undone in its panel's steps (see "The agent panel"). Only while the panel is folded to its rail, or not showing, a card over the page asks instead: `Click "Send"?`, then "On mail.google.com. This can't be undone." Its quieter third button, such as "Allow on this site", sits on `wash` between the two. It never takes keyboard focus, so Return in the page never allows anything.
- Fade in with `fast`. Nothing moves.

### Sign-in chooser

When a site asks to sign in with an account you hold elsewhere, such as "Sign in with Google", a chooser card shows over the tab.

| Token | Value | Use |
| --- | --- | --- |
| `sign-in-width` | 360 pt | The chooser card |
| `sign-in-row` | 52 pt | An account's row |
| `sign-in-avatar` | 32 pt | An account's round picture |
| `sign-in-icon` | 20 pt | The provider's icon beside the title |
| `sign-in-close` | 24 pt | The close button |
| `sign-in-button` | 32 pt | "Continue as" |

- The card is a `sheet` with the 14 pt radius, the one shadow and a `rule` hairline edge. The title names the site, "Sign in to stackoverflow.com", with the provider under it in `small` ink-2, "with google.com".
- Each account is a row: its picture, or its first letter on a disc, then its name over its email. Rows are clear until the pointer is over one, then `wash`. "Use another account" has a plus on its disc and reads in ink-2.
- With one account, "Continue as Ada" fills the card's width in `ink`. With more, the rows are the answers.
- A quiet line in `small` ink-2 at the foot says what the site will get, on a first sign-in.
- A small cross in the corner closes it, as Escape does. No Cancel button.
- A site that asks as its page loads gets the card in the page's top right corner, and the page keeps working. One you asked by pressing its button gets it centred over a scrim.
- Only the human's tabs show it. An agent's tab never does.

## Feedback

Help, "Send feedback" and the Privacy pane open a small window of its own, `prompt-width` wide on `paper`, with 24 pt padding and a see-through title bar that reads "Send feedback".

| Token | Value | Use |
| --- | --- | --- |
| `feedback-message` | 140 pt | The height of the message box |
| `feedback-button` | 88 pt | The width of Cancel and Send |

- One `body` `ink` line asks: "What's working, what isn't, what you'd like." Under it the message box is `wash` with the 10 pt radius. Then "Email, optional" in `small` `ink-2` over a native field.
- One `small` `ink-2` note says what leaves the Mac. A status line under it is `ink-2`, or `danger` for a problem.
- Buttons are yours, so they are ink. Send sits right, Cancel beside it. Command-Return sends, since Return makes a new line. Escape closes.
- After sending, the status reads "Thanks. We read every message." and Cancel becomes Done. Never the accent: the message is yours.

## Command bar

- A floating card on `sheet`, 14 radius, with the one shadow, or a `rule` hairline in dark mode. Behind it, the page gets the flat `prompt-scrim`, so the card stands clear of whatever the page shows. The sidebar stays as it is.
- It opens by dropping 8 pt into place as it fades in, over `base` with `ease-out`, while the scrim fades in over `fast`. With Reduce Motion it only fades.
- The input is `heading` at 400 weight, 56 pt high. Its icon shows where Return goes: the `magnifyingglass` in `ink-3` until something is typed, then the highlighted row's favicon or symbol. A row with only a letter keeps the magnifier.
- When the input completes a host inline, what Return does follows it in `ink-3`, after a dash, such as "Switch to tab".
- Once something is typed, the first row is the top hit, 52 pt high: a 24 pt icon, the title in `title`, and its address under it in `small` `ink-3`. It has no header.
- The other results are one line each, 36 pt high: an icon, the title in `body` `ink`, then quiet detail in `small` `ink-3`. Letters that match what was typed turn medium.
- Rows have the 6 pt radius, concentric with the card: its 14 less the 8 they sit in from its edge.
- The icon tells the kind at a glance: a site's favicon or its letter for tabs and pages, `magnifyingglass` for searches, `command` for actions, `globe` for a typed address.
- Rows of one kind sit together under a `caption` `ink-3` header: "Open tabs", "Pages", "Actions", "Search". Before anything is typed they read "This space" and "Recent". The history and closed lists have none.
- The highlighted row takes the `wash` fill and says what Return does at its right, such as "Switch to tab". Holding Command shows its second action there instead, which Command Return runs: "Open in background" from a new tab, "Open in new tab" from Command L. Other rows keep that place for a quiet note: a tab's space when it is in another one, an action's shortcut, or an agent tab's status in mono, in the accent or `needs-you`.
- For the first five opens of a launch, a `rule` hairline and a 32 pt foot of key hints close the card: the key in `caption` `ink-2`, what it does in `ink-3`, such as "↵ open  ↑↓ move  esc close". After that the card ends with the list.
- VoiceOver hears the highlighted row as it changes: its title, detail and note.

## Glance

Shift-click a link to preview it in a Glance: a card over the page that opened it. A quick look leaves the sidebar alone.

| Token | Value | Use |
| --- | --- | --- |
| `glance-fill` | 85 percent | Of the page sheet the card takes each way, so the page that opened it shows all around |
| `glance-inset` | 32 pt | The least space between the page sheet's edge and the card, in a small window |
| `glance-scrim` | `paper` at 45 percent | Behind the card. Lighter than `prompt-scrim`, so the page stays in view. Flat, no blur |
| `glance-max-width` | 1040 pt | The widest the card grows |
| `glance-header` | 40 pt | The header row above the previewed page |
| `glance-grow` | 92 percent | How large the card starts as it opens, and ends as it closes, about the link |

- The card is a `sheet` with the 14 pt radius, the one shadow and a `rule` hairline edge, centered on the page sheet. The edge keeps it crisp in dark mode, where there is no shadow. Behind it, the page gets the flat `glance-scrim`. A Glance is a layer you lift off, not a place you went, so the page that opened it stays in sight around the card.
- The header is a `wash` bar, so the card reads as its own small window. It names the site in `ink`, then the page title in `ink-2`, then the space in `ink-2`, "Open as tab" in `ink`, the card's one main action, and a close button in `ink-2`. A `rule` hairline sits under it.
- The space is the one whose sign-ins the page loads with, the opener's at first: its name in `small` and a `chevron.down`, 16 pt before "Open as tab". It shows only when the window has more than one space. Pressing it lists every space under a "Use sign-ins from" heading, the current one checked. Picking a space of another profile loads the page again there. "Open as tab" then puts it at the end of that space and shows the space, as a quick window does. A private window has no profiles, so it shows no space.
- Glance is yours, so it is paper and ink. No accent.
- Escape, the close button or a click on the scrim dismisses it. "Open as tab" or Command Return makes it a tab just below the one that opened it, keeping the page.
- Switching tabs dismisses it. A link Shift-clicked inside a Glance replaces it.
- It grows out of the link you clicked: the card starts at `glance-grow` about the point where you Shift-clicked and scales to full size over `layout` (240 ms) with `ease-out`, while it and the scrim fade in over `fast`. A click outside the card grows it from the nearest point of its edge. Only a transform moves, on the render server, so the page inside never lays out on the way.
- Closing draws it back toward the link as it and the scrim fade out, over `fast` with `ease-in`, and the page goes once they are gone. "Open as tab" puts the page in its tab at once, then the card empties to its header and edge and grows out to the page sheet's edges over `layout` (240 ms) with `ease-out`, fading as it goes, so the page shows through the whole way and you see the card become the tab. With Reduce Motion, opening only fades and closing and "Open as tab" are a cut.
- The header's buttons are measured to their text, never a fixed width.

## Split view

Two tabs of a space side by side on the page sheet. It is yours, so it is paper and ink. No accent, except the outline an agent's pane keeps.

| Token | Value | Use |
| --- | --- | --- |
| `split-pane-min` | 320 pt | The narrowest pane a dropped tab may make. On a narrower page nothing opens |
| `split-reach` | 24 pt | How far past the sidebar a dragged tab goes before it leaves the list, so a loose reorder never splits |
| `split-edge` | 25% | How much of the page's width, at each side, opens a pane. The middle opens nothing |
| `split-slack` | 24 pt | How far past its side a held tab keeps the pane open, so it never flickers |
| `split-card` | 168 x 112 pt | A held tab once it is out of the list |

- In the sidebar the two tabs are one block, the left pane's row right over the other, with no outline and no line between them. With tabs on top the two sit side by side.
- While the split is on the page, the block is the active tab: one cut, two rows tall, that runs into the page in the focused page's color. The focused title is `ink` and medium weight, its mate's `ink-2`. While it is not, the block is `wash`, so you always see which tabs are split.
- Grouping moves no tab for good. The group shows at one tab's place: a pinned tab's before one in your list, yours before an agent's. The other goes back to its own place when the split ends. An Essential keeps its tile and shows a row in the group too.
- Pull a row off the block and the block hides. Letting go ends the split, and the tab lands at the drop line. Let go on the block and nothing changes.

- One `rule` hairline parts the panes. The pane with focus has no mark of its own.
- Past the sidebar the held tab becomes a small page: a `sheet` card on the row radius with the one shadow, its site icon over its title, centered on the pointer. The page from before the press shows again, and the drop line hides, as nothing lands in the list.
- Near the left or right side of the page, the page slides over and an empty pane opens where the tab would land. It is `wash` with a 2 pt `ink-3` outline on the sheet radius, 8 pt of `paper` from the page. It never shows the tab's own page, so it reads as a place and not as a result. It opens over `fast` with `ease-out` and closes over `fast` with `ease-in`.
- Letting go puts the tab in the pane, with focus. The page beside it does not move. Let go in the middle, over the sidebar or with Escape and the page is as it was.
- On a page already split, all of it is panes. The empty pane fades in over the one the tab would take. A tab already on the page trades sides.
- Only layers slide. A page lays out once for its new size, never on each move.
- One light trackpad tap as a pane opens. None as it closes or as the tab lands. Nothing else in tandem taps.
- With Reduce Motion nothing slides. The page takes its place at once and the empty pane fades in over `fast`.

## Picture in picture

A tab's video in a small window that floats over every app. See [media](media.md#picture-in-picture).

| Token | Value | Use |
| --- | --- | --- |
| `pip-width` | 400 pt | The window's long side when it opens |
| `pip-min` | 240 pt | The smallest its long side gets |
| `pip-screen-inset` | 16 pt | Between the window and the screen's edges when it opens, in the bottom right |
| `pip-button` | 28 pt | A round button over the video |
| `pip-pad` | 8 pt | Between a corner button and the window's edges |
| `pip-bar` | 36 pt | The bar over a call |
| `pip-call` | 400 by 300 pt | A call under its bar when it opens, unless its page asks for a size |
| `pip-call-min` | 240 by 160 pt | The smallest a call gets, under its bar |
| `pip-call-most` | 80 percent | The most of the screen's width and height a call opens at |
| `pip-music` | 380 by 88 pt | The music player when it opens |
| `pip-music-min` | 320 pt | The narrowest it gets |
| `pip-music-most` | 560 pt | The widest it gets |
| `pip-music-pad` | 12 pt | Around and between its parts |
| `pip-cover` | 64 pt | The song's cover, with `radius-row` corners |
| `pip-play` | 40 pt | Its round play button |
| `pip-play-symbol` | 16 pt | The symbols of its controls |
| `pip-music-close` | 20 pt | Its close button |
| `pip-music-close-symbol` | 9 pt | The symbol inside its close button |
| `pip-line` | 3 pt | The line that shows how far the song is |
| `pip-symbol` | 12 pt | The symbol inside a button, medium weight |
| `pip-letterbox` | `#1A1917` | Around a video of another shape, in every appearance: Ink `paper`, as video sits on dark |

- The window is the video and nothing else: no title bar, no frame of its own beyond the system's rounded corners and shadow. It keeps the video's shape.
- Its three buttons are `sheet` circles with `ink` symbols, so they read on any picture: close at the top left, back to tab at the top right, play or pause in the middle. They fade in over `fast` while the pointer is over the window and out when it leaves. Nothing moves.
- A call takes clicks, so nothing covers it. A `paper` bar above it holds close at the left, the site's name in `small` and `ink-2` in the middle, and back to tab at the right. They always show. The bar drags the window, which takes any shape.
- A song with no video shows as the music player: a `paper` card with the cover at the left, the song's name in `title` and `ink` over its artist in `body` and `ink-2`, and previous, play and next at the right. Play is a solid `ink` circle with a `paper` symbol, the one strong button. The others have no circle, and turn `ink-3` when the page has no use for them. Under them runs a thin line, `ink` on `rule`, that steps once a second. It is left out when the page does not say how far the song is. Close at the cover's corner and back to tab on the cover are `sheet` circles that fade in over `fast` under the pointer. A song with no cover shows a note on `wash`. The player gets wider or narrower, never taller, and fades in and out.
- Going back to its tab, the window flies onto the page's sheet over `layout` (240 ms) with `ease-out`, and the page takes the video back where it lands. Closing it fades it out over `fast` with `ease-in`. With Reduce Motion, going back fades too.
- Picture in picture is yours, so it is paper and ink. No accent. An agent's tab never floats.
- A window the page opened itself fades out instead of flying, as its page never left the tab.
- While the page of the tab on screen is away in the floating window, its sheet says "Playing in picture in picture" in `body` and `ink-2`.
- The window fades in over `fast`. Reduce Motion keeps the fade, as it moves nothing.

## Quick window

A link from another app, such as Slack or Mail, opens in a quick window: a small window of its own, over the app it came from. Read it and close it, or move it into a space.

| Token | Value | Use |
| --- | --- | --- |
| `quick-size` | 960 by 720 pt | A new quick window, centred on the screen in use. It never grows past the screen less 48 pt on each side |
| `quick-min` | 480 by 360 pt | The smallest it can be made |
| `quick-bar` | 40 pt | The bar above the page, which holds the traffic lights. The main window's toolbar height |
| `quick-lights` | 84 pt | Room kept at the bar's left for the traffic lights |
| `quick-cascade` | 24 pt | How far each further quick window steps down and right |
| `quick-rule` | 24 pt | The width of the link rule button, after "Open in" |

- The window is `paper`. The page sits on a `sheet` inset 8 pt from the window's edges, with the 14 pt radius, like the main window's page sheet.
- The bar names the site in `ink`, then the page title in `ink-2`, as Glance does. The full address is its tooltip. "Open in Work", naming the space, sits at the bar's right in `ink-2`. A long space name reads "Open in space". The traffic lights close it.
- With more than one space, a `chevron.down` in `ink-2` follows "Open in". Its menu lists every space under "Always open github.com in", then again for the site with the first part of its path, such as `github.com/work`. Picking one makes a link rule and moves the page there now. Nothing suggests a rule: the button waits to be pressed.
- A link that a rule covers skips the quick window. It opens as a tab in the rule's space.
- A quick window is yours, so it is paper and ink. No accent.
- "Open in" or Command Return moves the page into that space as a tab and brings the main window forward, keeping the page. Command W or the close button discards it.
- Light or dark follows the main window.
- Fade in with `fast`. Nothing moves. Reduce Motion skips the fade.

## Web panels

Small pages beside the page, such as a chat, music or notes, opened from icons in the sidebar. A prototype, shown only with `TANDEM_WEB_PANELS=1`.

| Token | Value | Use |
| --- | --- | --- |
| `panel-header` | 40 pt | The header that comes in over the top of the panel's page |
| `panel-reveal` | 8 pt | The strip along the panel's top edge that brings the header in |
| `panel-gap` | 8 pt | Between a docked panel and the page sheet |
| `panel-float-inset` | 8 pt | Between a floating panel and the page sheet's edges |
| `panel-grip` | 8 pt | The strip on the panel's inner edge that drags its width |
| `panel-icon` | 28 pt | One panel's icon in the bar |
| `panel-favicon` | 18 pt | The site icon inside it |

- The panel is a `sheet` with the 14 pt radius. Docked, it sits beside the page sheet like a second sheet, with no shadow. Floating, it is a card over the page with the one shadow.
- It sits across the page from the sidebar, so the selected tab still runs into its page. Its top, bottom and outer edge line up with the page sheet's. An agent's panel keeps the window's edge, and the web panel sits between it and the page.
- The page fills the whole panel. The header stays away until the pointer reaches the panel's top edge, then fades in over the page's top and fades out once the pointer leaves it. It holds back, forward and reload, then the site in `ink` and the page title in `ink-2`, as Glance does, then the dock or float button and close. It is `sheet` with a `rule` hairline under it.
- The icons sit at the right of the sidebar's tool shelf, ending with a "+". See [The foot](#the-foot). With tabs on top they sit in the toolbar row. An open panel's icon is lit like a selected tile, with an `ink` hairline outline, as the active Essential has.
- Panels are yours, so they are paper and ink. No accent.
- Fade the panel in over `fast`. Nothing moves. Reduce Motion skips the fade.

## Welcome

The first launch opens on a welcome on the page sheet, with the sidebar out beside it. What you pick lands in the sidebar as you pick it, so tandem builds itself while you watch. It is the one place for big type.

| Token | Value | Use |
| --- | --- | --- |
| `welcome-column` | `settings-body` | The width of the welcome's column. It sits centred on the sheet, 48 pt from its top and bottom at least |
| `welcome-shift` | 24 pt | How far a new step slides as it fades in |
| `welcome-button` | 40 pt | The height of the welcome's buttons |

- It has four steps at most, one decision each: import, Essentials, agents, default browser. A step with nothing to decide is left out. Search and site permissions are not here. They have good defaults or are asked for when a site needs them.
- The welcome sits on `sheet`, like any page. Titles are `hero` in the serif, `ink`. The line under each is `title` size at 400, `ink-2`.
- The title rests at the same height on every step, so only the body changes.
- The browsers to import from sit in a card, the default one first, with "Your default" beside its name in `small` `ink-2`. Under it, one line of `small` checkboxes for blocking and the two reports, always in view.
- An Essential joins the sidebar's grid the moment it is picked and leaves when it is unpicked. Imported folders and favorites arrive the same way. Rows and tiles come in as they always do.
- The agents step adds nothing to the sidebar by itself. An agent's first tab does, in the accent, when it is really working.
- The foot shows "2 of 4" in `caption` `ink-2`, then "Back" in quiet words, or "Skip setup" on the first step. At the right sits the way on. It is filled with `ink`, its words in `sheet`, only when it does the step or the step is done. Moving on without it is quiet words in `ink-2`, such as "Start fresh", "Later" or "Not now". It is all yours, so never the accent.
- Return presses the filled button and does nothing when there is none. Escape leaves. So does opening any tab. Leaving keeps what was picked.
- A new step fades in over `base` and slides `welcome-shift` the way you went, in the same frame as the press. Reduce Motion keeps a `fast` fade and nothing moves.
- The welcome fades in over `fast` and out over `base`, ease in. With no page open, the command bar opens after it.

## Settings

Settings show on the page sheet, where a web page would be, with the sidebar beside them. They stay quiet: no serif and no big type.

| Token | Value | Use |
| --- | --- | --- |
| `settings-nav` | 176 pt | The width of the list of panes on the left |
| `settings-row` | 32 pt | The height of one line in that list |
| `settings-search` | 28 pt | The height of the search field over the list |
| `settings-body` | 496 pt | The width of a pane's body. The list, a 48 pt gap and the body sit centred on the sheet, 48 pt from its left edge at least. A narrow sheet tightens both to 24 pt |
| `settings-gear` | `shelf-tool` | The gear, first on the sidebar's tool shelf. The toolbar's button size, so it reads as the way in |
| `import-icon` | 32 pt | A browser's own app icon at the start of its import row, as Finder shows it |
| `menu-icon` | 16 pt | A company's icon beside its name in a pop-up menu, such as each search engine's site icon |

- The page sits on `sheet`, like any page. A native search field, "Search settings", heads the list. Typing keeps only the panes whose name or settings match and turns to the first. The pane's title sits level with the field, `heading` in `ink`. There is no line under it.
- The list has three groups: General, Appearance, Tabs, Agents and Privacy with no header, then "Your things" and "tandem", each a `caption` header in `ink-3`. Rows are `body`. The pane showing has a `wash` row with the 6 pt radius and `ink` words. The others are `ink-2` on nothing.
- A pane's body is cards of settings, one row per setting. A card is `wash` with the 10 pt radius, its rows split by `rule` hairlines inset 16 pt. A row is 44 pt high at least: its name in `body` `ink` on the left, at most one short hint under it in `small` `ink-2`, and its control on the right. A short `caption` header in `ink-3` may head a card. A `small` `ink-2` line may follow one.
- On and off is a native switch. A choice is a native pop-up menu, 160 pt wide at least. An action is a native button with a short verb, such as Show, Open or Allow. A state with no action is one `small` `ink-2` word, such as "Allowed". Picture tiles, as for the theme, run the card wide under their row's name.
- When a row names another company, such as a browser to import from or a search engine, it shows that company's real icon: the app's own icon from macOS, or the site's icon. tandem never keeps a copy. A missing icon leaves the name alone, never a stand-in. Never the accent.
- Hints say only what you need to decide. Longer explanations belong in the docs, not under a switch.
- "Done" is a quiet button in `ink-2` at the foot of the list, its words on the list's words, `welcome-button` high. Escape does the same. Never the accent.
- The sidebar's tool shelf starts with the gear, `settings-gear` in `ink-2` like the other tools, so the shelf reads as one family. It is first, on the favicon column, so it is found at a glance. The foot carries no logo or wordmark: the window is already tandem. It has a `wash` fill on hover and while settings show.
- While settings show, the address bar reads "Settings" with a gear.
- Settings fade in over `fast`, and so does each new pane. Nothing slides.
- The passwords pane lists logins by site, each a `password-row` with the site's icon or letter on a `password-tile` in `rule`, the site in `body` `ink` and the username under it in `small` `ink-2`. A click opens one in place on `wash` with the 10 pt radius: username and password, with native buttons to copy, show and delete. Only Delete's words are `danger`. One `small` line says what Show will ask for, how long the unlock lasts or when the clipboard clears. A hidden password is always eight dots. A shown one is in the interface face, never mono: it is yours, not an agent's. A deleted login leaves one `ink-2` line with Undo. Never the accent.

| Token | Value | Use |
| --- | --- | --- |
| `password-row` | 48 pt | The height of a login's row |
| `password-tile` | 28 pt | The tile behind a site's icon, in the pane and on the save card |
| `password-icon` | 18 pt | The site icon on that tile |
| `password-label` | 72 pt | The names beside an open login's values |

- Link rules sit under "Links from other apps" in the General pane. The form is on top: a site field, a menu of spaces, then Add, or Save and Cancel while a rule is edited. Each rule under it is a row: the site, "Opens in Work" as its hint, and Edit and Remove. A rule whose space is gone says so in the same `ink-2` hint. A problem with the form takes the place of its hint in `danger`.
- The About pane ends with an "Open source licenses" row and an Open button. It leaves settings and opens the licenses in a tab.
- The shortcuts pane lists every action under its menu's name, a `caption` header in `ink-3`. Each row has the name in `body` `ink` and its keys on a native button, `shortcut-keys` wide, in `caption`. A changed action shows "Reset" in `small` `ink-2` beside it, `shortcut-reset` wide. While a button listens it reads "Type keys", and one `small` line under the row says what to do: `ink-2` for the hint, `ink` with Replace and Cancel when another action has the keys, `danger` when macOS or a standard menu item keeps them. Never the accent: these are your own keys.

| Token | Value | Use |
| --- | --- | --- |
| `shortcut-keys` | 112 pt | The width of an action's keys button |
| `shortcut-reset` | 56 pt | The width of the Reset button beside it |

- The agents page lists "Site rules" first, with a `list.bullet` symbol in `ink-2` and "For every agent" in `caption` `ink-3`, in ink because the rules are yours. Picked, the column shows "Site rules" in the display face and a `body` `ink-2` line under it, then the form and the rules. It lists site rules under each site, a `caption` header in `ink-3`. Each rule is `body` `ink`, with Edit and Remove on native buttons at its right. Under it, a `small` line says who added it and when: `ink-2` for you, mono in the accent for an agent, since that line is agent activity. The form on top is a site field and a rule field, then Add rule, or Save and Cancel while a rule is edited. A problem with the form is one `small` line in `danger`. Rules you write are never in the accent.

## Voice

Calm, plain and a little warm. We talk like a good pair programmer.

- Short sentences. Say what happened, then what you can do.
- Sentence case. No exclamation marks. No emoji in the interface.
- Talk about agents plainly: "Claude is working", not "AI magic in progress".
- Say "you", not "the user".

| Do | Don't |
| --- | --- |
| needs you | Action required! |
| You have control | Manual mode enabled |
| Back to Claude | Return control to AI agent |
| Couldn't load this page | Oops! Something went wrong |
| No tabs yet | Nothing to see here 👀 |

## Customization

tandem ships with one look that works. You can change it to suit you, and change the sites you visit with tailors.

| Setting | Options | Default |
| --- | --- | --- |
| Theme | Light, Dark, Match system | Match system |
| Agent accent | Ink blue, Graphite, Moss, Clay, Plum | Ink blue |
| Density | Comfortable, Compact | Comfortable |
| Sidebar side | Left, Right, Top | Left |
| Paper grain | On, Off | Off |
| Agent activity | Show everything, Only when it needs me | Show everything |

Density and paper grain are not built yet, so settings leave them out. Show an option only once it changes what you see.

Every option that changes how tandem looks is picked from tiles that show it: a small drawing of the window with that option applied, its name underneath. Never a menu of names. The tile picked has a 2 pt `ink` outline and `ink` words. The others have a `rule` hairline and `ink-2` words. Tiles use the 10 pt radius and sit 12 pt apart (`preview-gap`). Rows of up to three share one tile size. Match system draws light on the left half and dark on the right.

On the right, the sidebar takes the window's right edge and peeks from it. The traffic lights stay at the window's top left, over a strip of `paper` above the page sheet, so the sheet's top lines up with the address bar.

## Tailors

A tailor changes how one site looks or works, every visit: "The site you love, your way." Say "a tailor for youtube.com" and "Tailor this site". A page with tailors on is "tailored".

- A tailor looks the same whoever made it. Once approved it is the human's, so it stays in ink, never the accent. Only an agent's work on one, in its own tab and trail, shows in the accent, like any agent activity.
- The review card is a prompt card over the page it is for. Its title names the site or the tailor, such as "Review a tailor for www.youtube.com" or "Review a change to “Hide Shorts”". The message says who wrote it and where it runs. The code shows in full in mono on `wash`, up to `prompt-code` high, then scrolls. Nothing is folded away.
- Buttons: Approve (filled `ink`), Discard (on `wash`) and Not now. The card never takes keyboard focus.
- While the card shows, the page shows the tailor's CSS, so the human sees what it does. Its JS waits for Approve.
- The page menu and Settings use switches and checks in ink. A waiting tailor says "waiting for your review" in `ink-2`, never a warning color.
- With no tailors yet, Settings says so in one calm line and suggests asking an agent.

## Keyboard and VoiceOver

The chrome works without the mouse, and VoiceOver can say and press everything in it.

| Token | Value | Use |
| --- | --- | --- |
| `focus-ring` | 2 pt `ink`, on the item's own radius, inside its edge | The sidebar item keyboard focus is on |

- Keyboard focus is yours, so the ring is `ink`, never the accent. It shows only while the keys are in the sidebar, and wins over hover and the hold outline.
- F6 moves the keys from the page to the sidebar, onto the active tab, and back. In the sidebar, Up and Down move the ring, Home and End jump to the ends, Return or Space opens, Delete closes a tab, Left and Right fold and unfold a folder, Control Return or Shift F10 opens the item's menu, and Escape goes back to the page.
- Every control has a VoiceOver label: short, sentence case, naming the thing and never its role. "Close tab", not "Close tab button". VoiceOver says the role.
- A tab says its title, then only what matters: pinned, loading, muted, playing sound, away from its pinned page.
- An agent's tab says whose it is and how it is going, in the words of its status line: "Inbox, claude's tab, working", "claude's tab, needs you, confirm the payment", "claude's tab, done".
- VoiceOver speaks up for an agent only when the human needs to know: when it needs you, and when it is done. Never for each step. Waiting on you is said at once, done is said politely after what VoiceOver is saying.
- Web pages read through Chromium's own accessibility, turned on while VoiceOver runs.

## Checklist for new UI

- Does the page still get the most space?
- Is the accent used only for agent activity?
- Can you reach it from the keyboard and the command bar?
- Does VoiceOver say what it is in a few words, and can it press it?
- Does it work in Paper and Ink, and with Reduce Motion on?
- Is all copy in sentence case, plain and short?
