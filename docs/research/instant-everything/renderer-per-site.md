# One renderer per site

A spin-off of [the page is already here](../instant-everything-round.md), backlog item 7, 2026-12-08. Branch `t3/instant-renderer-per-site`.

Goal: a site's tabs share one renderer process, so three tabs from one site cost one process, not three. Site isolation stays as it is: tabs of different sites never share.

## Answer

ANSWER

## What this Chromium offers

CEF 158 (Chromium 158.0.8127). Read in the Chromium source on the CEF build image.

- **`--process-per-site`.** Every main frame of a site goes to the one process for that site, with no cap (`ProcessReusePolicy::kProcessPerSite`). Works in tandem through `TANDEM_CHROMIUM_SWITCHES` today. Measured below.
- **`ProcessPerSiteUpToMainFrameThreshold`.** On by default on desktop. A new main frame may reuse a process of its site while that process holds fewer than 2 main frames, back/forward cached and prerendered pages included, and while its memory plus one more page stays under 2 GB. It never does anything in tandem, for three reasons, each its own gate in `render_frame_host_manager.cc` and `render_process_host_impl.cc`:
  1. `ProcessPerSiteForDSE`, on by default on desktop, limits it to the default search engine's site. Chrome itself shares only search result tabs.
  2. Once DevTools has attached to any frame since launch, it is off for the rest of the run, unless `MainFrameProcessReuseAllowDevToolsAttached` is on. tandem attaches its in-process DevTools to a human tab every time it keeps the tab's last frame as it leaves the screen (`embed/last_frame.rs`), and to every agent tab. So it turns off within a minute of use.
  3. Even past that, a process with DevTools attached to any of its frames is never reused, by a check no feature turns off, since DevTools assumes one main frame per renderer (crbug.com/40269649).
  4. Localhost and IP address sites never share, unless `MainFrameProcessReuseAllowIPAndLocalhost` is on. The memory fixtures are all `*.localhost`. This is why the December 2026 try in [performance](../../performance.md#tab-lifecycle-and-process-model-december-2026) read as noise.
- **`--renderer-process-limit`.** A soft cap on renderers. Over it, Chromium reuses any process it may, which with site isolation means one locked to the same site. Below it, nothing changes. Not tried: it caps all tabs, not a site's, and picking a number is a policy of its own.

So the threshold mode is the safer design, capped at 2 or a few pages a process, but tandem cannot use it without either keeping DevTools off human tabs or a CEF patch to the reuse check. Only `--process-per-site` was measurable tonight.

## Memory

MEMORY

## Speed

SPEED

## What it costs

COSTS

## Not done

NOTDONE
