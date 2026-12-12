# 0061. Last frame on for everyone

- Status: proposed
- Date: 2026-12-06

Builds on [0054](0054-load-ahead-from-the-command-bar.md). Measured in `docs/research/instant-experiments.md`.

## Context

A tab hidden for 10 minutes unloads. When the human comes back it loads again, and the sheet shows for about 100 ms. `TANDEM_LAST_FRAME` showed the picture of the page from when the human left instead, until the live page painted. Returning took 16 ms in place of 101 ms on the instant bench. The human approved it for everyone on 2026-12-06.

The picture is a page the human left. It may show a bank balance, a mail, a medical page or a one-time code. It can also pass for the live page while the page loads, so a click on it lands somewhere else. And its capture costs memory.

Chrome keeps a page whose main document says `Cache-Control: no-store` in its back and forward cache for 3 minutes, not 10, and evicts it on a cookie change. Safari never keeps such a page on HTTPS (`BackForwardCache.cpp`). Chrome keeps its tab thumbnails in memory only, captured through `CopyFromSurfaceSecure`, and drops one when the page changes domain. We follow the stricter of the two.

## Decision

The flag goes. The picture is on for every human tab in a normal window. The rules are plain data in `tandem_ui_mac::model::last_frame`, with tests.

### What is captured

- A tab is captured as it leaves the screen, as a JPEG of about 100 KB. CEF patch 0007 copies the page's surface without a DevTools session, and the page's main frame answers the checks below over a process message.
- Never in a private window.
- Never while an agent drives the tab. The agent reads pages through snapshots and needs no picture. A capture would open a second DevTools session beside the agent's, and the human may never have seen the page.
- Never when the main document said `Cache-Control: no-store`. The site asked not to be kept, and Safari agrees. A handler on each main frame navigation notes the header (`embed/no_store.rs`).
- Never when a password or one-time code field has focus or holds a value. A check that cannot answer counts as a refusal (`frame_guard.rs`).

### Where it lives and when it goes

- Memory only, in the browser process. Never on disk, never in telemetry.
- Only the 12 newest are kept.
- A frame goes when its tab shows live again or closes, when its space moves to another profile, when history is cleared, under any memory pressure, 30 minutes after the tab left the screen, and when any tab commits a sign-out address on its site, such as `/logout` or `/signout`. A site here is the last two labels of the host, so a sign-out on `accounts.example.com` drops `mail.example.com`. Matching too much drops more, never less.

### The stale picture

- The picture catches every click and scroll. They would land on a page the human cannot see yet. A press, a scroll or a key gives way at once: the picture goes, and the live page shows if it has committed, or the sheet until it does. The press itself is not passed on, so it never lands in the wrong place. A key goes on to the page as it would in any loading tab.
- If the live page has not painted after 1.5 s, the picture dims to 80 percent over the sheet, over `base`. After 6 s it gives way to the sheet. A failed load lifts it at once, for the problem page. With Reduce Motion the picture dims and goes without a fade.
- The picture carries no mark of its own. It is the page, so it stays in ink, and the dim says it is not live.

### Memory

PR #346 traced the capture's cost to the readback itself, not the kept JPEGs or the DevTools session, and could not remove it. Capping the kept frames at 12 bounds what they hold, about 1.2 MB, and memory pressure drops them all. The readback cost stays. The bar is that tandem stays below Chrome on `just mem-tabs` at 20 and 60 tabs.

Update, 2026-12-07: the cost was not the readback. It was the DevTools session around each capture: the release messages sent after it, and the screenshot's clip, which draws the page again at another viewport. Patch 0007 captures without either. Seen frames, which capture every page load, then cost +8 MB on the instant bench in place of +80 MB, and nothing measurable on `just mem-tabs`. See `docs/research/instant-experiments.md`.

`just mem-tabs 20,60`, 2 runs each, interleaved, 2026-12-06:

| | 20 tabs | 60 tabs |
| --- | --- | --- |
| main, no frames | 2390 MB | 5668 MB |
| this change | 2456 MB | 5825 MB |
| Chrome 158 | 2818 MB | 7092 MB |

The change costs 66 MB (+3%) at 20 tabs and 157 MB (+3%) at 60, all in renderers: the GPU process is level this time (1136 MB against 1136 MB). tandem stays 13% below Chrome at 20 tabs and 18% below at 60. Chrome's page viewport is 1280x733 against tandem's 1280x820, so Chrome paints about 11% less of each page.

`just instant-bench --phases tabs --sites 5 --rounds 3`:

| | main | this change | Chrome |
| --- | --- | --- | --- |
| unloaded return p50 | 98 ms | 16 ms | 106 ms |
| unloaded return p95 | 134 ms | 37 ms | 115 ms |
| under 50 ms | 0% | 100% | 0% |
| memory end | 467 MB | 480 MB | 625 MB |

## Consequences

- Returning to an unloaded tab feels instant on most pages.
- Login pages, pages with a code typed and `no-store` pages, which include many banks, show the sheet as before.
- A picture can still show a signed-in page after a sign-out the sign-out words do not catch, such as one done from another app. It shows only until the live page paints, at most 6 s, and never longer than 30 minutes after the tab was left.
- A click on the picture does nothing but reveal the page. The human clicks again.
- The memory cost is about 3 percent. Cutting it needs the capture to happen just before unload, which needs the page's view kept alive past release. See the experiment notes.
