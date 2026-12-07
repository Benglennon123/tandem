# Pages before you ask

The bar is a page on screen within 50 ms of the human's intent. Most of a wait is the network, so tandem reads intent early, from typing, a resting pointer or a press, and starts the work before the click. How it reaches into Chromium to do this is in [how tandem reaches into Chromium](chromium.md). Start with the [overview](../architecture.md).

```mermaid
flowchart LR
    subgraph intent["What the human does"]
        T["Types in the<br/>command bar"]
        L["Rests on or<br/>presses a link"]
        S["Rests on a<br/>sidebar row"]
        B["Goes back<br/>or forward"]
        R["Returns to a<br/>hidden tab"]
    end
    subgraph work["What tandem has ready"]
        W["Warm connection"]
        H["Page loaded<br/>in a hidden view"]
        P["Prefetched document"]
        PR["Prerendered page"]
        C["Back/forward cache"]
        F["Last frame"]
    end
    T -- "80 ms still" --> W
    T -- "sure pick, 250 ms" --> H
    L -- "press" --> P
    L -- "rest 120 ms" --> PR
    S -- "rest 120 ms" --> H
    B --> C
    R --> F
```

## The guard rails, everywhere

A page loaded ahead is a real request with the human's cookies, sent before they commit. Every path keeps these rules:

- Only the human's tabs in normal windows. Never a private window, never an agent's tab.
- Only `http` and `https`, and for links, only the same origin.
- A link or command bar match is never loaded ahead when its address has an action word, such as `logout`, `delete` or `unsubscribe`, or a one-time key such as `token` or `code`. The rules are in `tandem_core::acting`.
- Every request says `Sec-Purpose: prefetch`, so a server can refuse it or not count it.
- A page not yet on screen may not open a popup, download, sign-in or other app. It is dropped, or Chromium cancels the prerender.
- The command bar and sidebar load nothing ahead under memory pressure or in Low Power Mode.

## The command bar

While the human types, the top match says where they are going. Once it holds still for 80 ms, its site is warmed: a host lookup and a `HEAD` with the profile's cookies leave a TLS-ready socket. When the match is a sure pick, a page the human opens often, it loads in one hidden, muted view, and Return moves that view into the new tab.

From Return to commit, 184 ms became 73 ms with warming and 0 ms with the page loaded ahead. See [ADR 0054](../adr/0054-load-ahead-from-the-command-bar.md) and [command bar](chrome.md#command-bar).

## Links

A script in each human tab, `link_ahead/ahead.js`, watches the pointer. A press prefetches the link through a speculation rule. A rest of 120 ms prerenders it, so the page is laid out before the click. On a slow network, an 80 ms hover prefetches too. A prerender the pointer leaves for 400 ms drops back to a prefetch.

Prerendering needs CEF patch 0005, since stock CEF refuses it. With a person's pointer, clicks under 50 ms went from 22% to 78%, and the median from 102 ms to 41 ms. Chrome had 0% under 50 ms on the same bench. A held prerender costs about 35 MB, one at most per visible tab. See [ADR 0062](../adr/0062-link-ahead-for-everyone.md) and [ADR 0064](../adr/0064-prerender-links-on-hover.md).

## The sidebar

A tab hidden for 10 minutes unloads to save memory. Resting the pointer on its row for 120 ms loads it again in the background, so the press shows a page already painted. A row in the Closed list warms its site's connection instead. The unloaded return went from a median of 105 ms to 15 ms. See [ADR 0070](../adr/0070-sidebar-rows-load-ahead-on-hover.md) and [idle tabs](chrome.md#idle-tabs).

## Coming back to a tab

As a tab leaves the screen, tandem keeps a picture of it, its last frame, in memory. When the tab comes back unloaded, the picture shows within a frame or two while the live page loads: 16 ms in place of 101 ms. The first click, scroll or key lifts it, so input never lands on a stale page. Patch 0007 copies the frame without a DevTools session.

Never kept: private windows, agent tabs, pages that said `Cache-Control: no-store`, and pages with a password or code field in use. Only the 12 newest are kept, for 30 minutes at most, never on disk, and a sign-out on the site drops them. See [ADR 0061](../adr/0061-last-frame-on-for-everyone.md).

The tab also scrolls back to where the human left it, from the place its renderer reported as it hid.

## Back and forward

Chromium's back/forward cache keeps recent pages frozen, so going back is instant. tandem keeps two pages per tab, not Chromium's six, since each holds its renderer and GPU tiles. Going back once or twice stays instant. See [the back/forward cache](../performance.md#the-backforward-cache).

## Measuring it

`just instant-bench` times each path in tandem and Chrome with a person's pointer, on replayed sites, and counts every wasted request. See [instant navigations](../performance.md#instant-navigations) and the experiments in [`docs/research/`](../research/).
