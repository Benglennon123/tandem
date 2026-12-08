# One renderer per site

A spin-off of [the page is already here](../instant-everything-round.md), backlog item 7, 2026-12-08. Branch `t3/instant-renderer-per-site`.

Goal: a site's tabs share one renderer process, so three tabs from one site cost one process, not three. Site isolation stays as it is: tabs of different sites never share.

## Answer

Not on. `--process-per-site` is the only way this CEF shares a renderer between a site's tabs, and it does: 3 tabs of one site took 1 renderer in place of 3, and the other site kept its own. But it has no cap, so a crash or a hung page sheet's End takes every tab of the site, and one busy tab stalls the rest, the tab in front included. Chromium's safer mode, which shares at most 2 pages a process under a memory check, is on in this Chromium but never acts in tandem (below). It needs a CEF patch, so it is left for the human.

Memory and speed numbers: see below. The measurement lock was held by other workers' benches most of the night.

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

`node scripts/check/renderer-share-check.mjs target/bundle/tandem-shell.app "<switches>"`, release bundle, background launch. Three tabs on `a.test`, one on `b.test`, through a local proxy so they are real site names. Then the first tab's renderer is crashed with `Page.crash`, and the others are asked to evaluate `1`. Then two fresh tabs on `c.test` and one more on `b.test` open, `c1` runs a 6 s loop, and the others are timed.

| Switches | Renderers, 1 tab then 4 | After a1 crashes | c1 busy 6 s: c2, b2 |
| --- | --- | --- | --- |
| none | 4, 9 | a2, a3, b1 answer in 1 to 2 ms | 1 ms, 0 ms |
| `--process-per-site` | 4, 6 | a2 and a3 crash with it, b1 answers | c2 no answer in 4 s, b2 1 ms |
| `MainFrameProcessReuseAllowDevToolsAttached` | 4, 9 | all answer | 1 ms, 0 ms |
| same, `ProcessPerSiteForDSE` off | 2, 9 | all answer | 1 ms, 0 ms |
| same, threshold 4 | 2, 9 | all answer | 1 ms, 0 ms |

The threshold rows share nothing, as the source says they cannot: the probe opens tabs with `PUT /json/new`, which makes a DevTools host for each, and a process with one is never reused. A probe with no DevTools at all, tabs given on the command line, only ever loaded the first tab, since tandem loads restored and extra tabs when they are shown. So the threshold mode is untested in the app, but the source says tandem's own frame capture would stop it the same way.

With `--process-per-site`, as the source says:

- **Crash blast radius.** A crash, an out of memory kill, or the hung page sheet's End takes every tab of the site with it. `embed/hang.rs` ends a hung page through Chromium's `terminate`, which ends the process, so ending one hung mail tab ends every tab of that site.
- **One main thread per site.** A busy tab holds up every other tab of its site, hidden ones included. In the probe a 6 s loop in one tab left the other with no answer for the full 4 s wait. The tab in front shares a main thread with every background tab of its site, so a background mail tab syncing, or an agent's tab on the same site, can delay the human's input and frames. Chromium's hang monitor would then call the front tab hung for something another tab did.
- **Memory in one process.** One process may grow past what any one tab would. Chromium's 2 GB per process check belongs to the threshold mode only. `--process-per-site` has no cap.
- **Site isolation holds.** `b.test` stayed in its own process in every row. Chromium keys the shared process by site within one browser context (`GetSoleProcessHostForSite`), so a profile or private window with its own context gets its own. Not checked in the app tonight.

`just responsiveness-bench` was not run: it is not under the measurement lock, so it would have run on top of the other workers' timed benches, and its fixture and live pages are one tab per site, which `--process-per-site` does not change. The probe above measures the cost directly.

## Not done

- **The threshold mode in the app.** Making it work needs `MainFrameProcessReuseAllowDevToolsAttached` and `ProcessPerSiteForDSE` off by switch, plus a CEF patch that skips the per-process DevTools check in `IsBelowReuseResourceThresholds` for in-process sessions, or tandem detaching its frame capture session once the frame is taken. That is the version worth trying: same-site sharing capped at 2 to 4 pages a process and under 2 GB, so a crash or hang reaches a few tabs, not all. Measuring it also needs a bench that opens tabs without DevTools, since `just mem-tabs` opens every tab with `PUT /json/new`.
- **`--fixtures-cacheable`.** It lives on `t3/instant-one-live-page`, not yet in the nightly branch, so the memory runs here serve fixtures `no-store` as before. It changes whether a last frame is kept, not how tabs share renderers.
- **Quitting.** Every background launch in the probe logged `pages did not close in time. quitting anyway`, then never exited on SIGTERM, with or without any switch. The probe now kills it after 15 s, as `scripts/dev/launch-test.sh` does. Worth a look on its own: it may be tonight's display being off.
