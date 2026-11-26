# 0014. Browsers arrive after their tab

- Status: proposed
- Date: 2026-11-26

## Context

Each tab in the chrome gets its Chromium browser the first time it is shown, and again after it unloads from idle. The browser was made with `create_browser_sync`, inside the render that shows the tab. On a release build that took 15 to 21 ms on the main thread, so the first show of a tab missed a frame. See [performance](../performance.md#tab-creation).

`browser_host_create_browser` returns at once and hands the browser to `on_after_created` later. That means a tab has a page view and an entry in the page map before it has a browser. The chrome sends commands to a page as soon as it asks for its view: show it, focus it, hide it again, navigate, find, mute, zoom. None of them may be lost.

## Decision

- `EmbeddedBrowser` owns a slot, `browser_slot::Slot`, instead of a browser. It is pending until `on_after_created` fills it.
- Everything that acts on a page goes through `EmbeddedBrowser::with_live`. It runs at once on a live browser. On a pending one it queues, and the queue runs on arrival in the order it was sent.
- The methods that act on a browser live on `LiveBrowser`, a cheap handle to an arrived browser. It never closes the page. `EmbeddedBrowser` still closes on drop.
- Dropping a page whose browser is still being made marks the slot abandoned. The browser is closed the moment it arrives, and its queue is dropped. A browser that arrives after quitting began is closed too.
- Only the first browser to arrive counts. Popups get their own client, so this is a guard, not a case we expect.
- In the shell, page tools and passkey tracking attach on arrival. A show that queued before the browser arrived checks the window still shows the tab, so a tab hidden in the meantime never takes focus.
- The slot is plain data, generic over the browser, so its rules have unit tests without CEF.

## Consequences

Easier:

- Showing a tab for the first time, or after it unloaded, never waits for Chromium. The render that shows it took a median 6 ms, down from 18 ms.
- Code that talks to a page does not care whether its browser exists yet.

Harder:

- Work on a page is now a closure that must be `Send` and `'static`, so it takes owned values.
- A page's browser ID is known only after arrival. Code that needs it, such as passkey tracking, runs in a queued job.
- For a few milliseconds a new tab shows an empty view before Chromium draws into it.
