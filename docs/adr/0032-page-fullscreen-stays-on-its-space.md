# 0032. Page fullscreen stays on its Space

- Status: proposed
- Date: 2026-11-29

## Context

A page asks for fullscreen when you press `f` on YouTube or a video's fullscreen button. tandem put the window into native fullscreen for it. Native fullscreen moves the window to a new Space, and macOS slides the whole screen sideways to get there, both ways. In dogfooding that slide felt heavy for a video.

Two ways out were weighed.

- Keep native fullscreen with a custom animation, through `customWindowsToEnterFullScreenForWindow:` and `window:startCustomAnimationToEnterFullScreenWithDuration:`. The window still moves to a new Space, so the system still owns part of the motion, and the delegate dance has to hand frames to the system on its schedule.
- Skip native fullscreen. The window turns borderless and grows to cover its screen on the Space it is on, with the Dock and menu bar hidden through presentation options. Firefox does the same for page fullscreen by default.

## Decision

Page fullscreen skips native fullscreen. The window keeps what it was, turns borderless, and its frame animates to the screen while the page grows out of its sheet in step. Leaving runs it backwards and puts the window back exactly. A window already in native fullscreen keeps its frame, and the page fades over it. Reduce Motion fades instead of moving. ⌃⌘F still uses native fullscreen.

## Consequences

- No Space slide, and the motion is ours, in brand timing.
- The window class can become key while borderless, so the page keeps its keys and Esc.
- While a page covers the screen the window cannot go into native fullscreen, move or resize, and its frame is not saved.
- Mission Control shows the window on the current Space, not on a Space of its own.
- Resizing a Chromium page on every step of the window's animation costs more than a layer animation. If it stutters on large screens, animate a snapshot instead.
