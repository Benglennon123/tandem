# Should tandem patch CEF to prerender link clicks

Decision record from 2026-12-06. Follows [what prerendering would take](instant-prerender.md).

## Recommendation

Not as it stands. The patch works and is cheap to carry, but prerender on press wins only a third of what was estimated. Ship nothing yet. Two follow-ups decide it:

1. **Find the 4 missed clicks.** In 36 clicks with prerender on, 4 never showed in the bench, always the first site of a run. It looks like a bench race in picking up a prerendered page, not the browser, but that is not proven. A click that never lands is a no-go.
2. **Try prerender from the hover.** A press leaves about 100 ms before the click, too little for most pages to finish. The hover gives 80 ms more. That costs more wasted prerenders, so it needs the same bench and the memory check.

Ship only if links under 50 ms rise well above prefetch's level, with no missed clicks.

Both follow-ups are done, in [links prerendered on hover](instant-experiments.md#links-prerendered-on-hover-2026-12-06). The missed clicks were the benchmark losing the tab's page, not the browser. Prerender after a 120 ms hover took links under 50 ms from 22% to 78%, with no missed clicks, for about 20 MB at the end. It shipped on for everyone in [ADR 0064](../adr/0064-prerender-links-on-hover.md).

Measured on 2026-12-06, `just instant-bench --rounds 3 --phases links --sites 12 --pointer human`, prerender on press against today's link ahead (prefetch), 36 link clicks each, interleaved:

| | Under 50 ms | Under 100 ms | p50 | p95 | Memory end | Memory peak |
| --- | --- | --- | --- | --- | --- | --- |
| Prefetch (today) | 22% | 36% | 108 ms | 206 ms | 589 MB | 833 MB |
| Prerender on press | 31% | 61% | 96 ms | 184 ms | 615 MB | 871 MB |

B minus A per round: p50 -13 ms (-13 to -12), mean -18 ms (-22 to -14), under 50 ms +8 points (+0 to +17), memory end +34 MB, peak +37 MB. 19 of 36 clicks were shown from a prerender. Pages that finished in time showed at once: docs.python.org 20 to 48 ms, bbc 29 to 33 ms. Heavy pages still waited: news.ycombinator.com 97 to 112 ms, kubernetes.io about 100 ms. Back and forward did not change.

The estimate of "most clicks under 50 ms" was wrong because the press is the trigger. A prerender has only the 100 ms the button is held, the same time a prefetch has.

## 1. Why CEF blocks it

CEF turned prerendering off in commit `179cb8bed`, 2024-11-21, "Disable prerendering (see #3664)": "This is not currently supported by CEF's frame tracking model." Before that, Alloy browsers allowed it.

- [CEF #3664](https://github.com/chromiumembedded/cef/issues/3664) was about renderer crashes ("connection retry failed"). Testing on a prerender demo, the maintainer hit a failed check in `~CefFrameHostImpl` when the link was clicked or the browser closed, and a renderer connect timeout. "Yes, prerendering is broken. We should disable it for now." The issue closed in April 2025 for the crash rate. Prerendering stayed off.
- [CEF #3846](https://github.com/chromiumembedded/cef/issues/3846), "Add support for prerendering", opened 2024-11-28, is still open with no work on it. It lists what support needs: a `CefFrame::GetLifecycleState`, prerendered frames that get created and destroyed events but not attached ones, a `CefFrame` that talks to its renderer only while active, an `OnFrameStateChanged` callback, and `OnMainFrameChanged` for the active main frame only.
- The Chrome style delegate is blocked the same way ("including Chrome-created windows without a CEF client"). No CEF setting, handler or switch reaches the check. No CEF version allows it. There is no supported route.
- The CEF forum could not be reached from here.

### What breaks in tandem, from CEF 158's code

Read in `libcef/browser/browser_info.cc` and `browser_contents_delegate.cc` at commit `23f1736`, the CEF tandem builds.

- **The tab's main frame becomes the hidden page.** `CefBrowserInfo::MaybeCreateFrame` sets any new frame with no parent that is not speculative as the browser's main frame. A prerendered page's root frame is exactly that. From the moment the prerender starts, `browser.main_frame()` is the hidden page. That is the bug #3664 found and #3846 would fix ("distinguish prerendering frames on creation"). Activation sets it back (`FrameHostStateChanged`, prerendering to active). A prerender that is never shown is destroyed instead, which is the path that failed the `~CefFrameHostImpl` check.
- **Address and load events fire for the hidden page.** `DidFinishNavigation` checks `IsInMainFrame()`, which is true in a prerendered frame tree, not `IsInPrimaryMainFrame()`. When the hidden page commits, tandem gets `OnLoadStart` and `OnAddressChange` with a main frame. In tandem that:
  - shows the hidden page's address in the address bar (`embed/display.rs`).
  - forgets the current page's icon and sound, places the tab, starts the hang clock and sends `PageEvent::LoadStarted` (`embed/load.rs`).
  - runs `tailors::on_load_start` for a page not on screen.

  With a click about 100 ms after the press, this flashes. With a press dragged off the link, which a person does to cancel a click, the tab may keep the wrong address and main frame until the next navigation.
- **Everything that reads `main_frame()`** would act on the hidden page while it exists: find, page tools, last frames, `listHumanTabs` and taking a tab.
- **Adblock.** The request filter sits in CEF's resource request handler, which already switches requests from a prerendered `about:blank` main frame to the active one (`resource_request_handler_wrapper.cc`). The probe confirmed requests from the hidden page are filtered. The filter judges them against the visible page's address, so first or third party is decided against the page being left. On a same-site link that is the same.
- **Permission prompts.** Chromium defers permission requests, dialogs and other UI from a prerendered page until activation, or cancels the prerender. That is in Chromium, not CEF, so it should hold.
- **Agent tabs.** Chromium refuses prerendering in a page that has a DevTools session attached without a tab target (`devtools_instrumentation::IsPrerenderAllowed`). Agent tabs are driven through in-process DevTools. The probe confirmed an agent tab's own prerender rule did not prerender. Link ahead's script never runs in agent tabs anyway. But with the gate open, a page's own speculation rules would prerender in the human's tabs too. A background run showed one in an agent tab asking for a prerender (`Sec-Purpose: prefetch;prerender`), refused by CEF's gate.
- **Extensions.** Alloy extension tabs (ADR 0047) see the hidden page's frames like any other handler. Not checked further.
- **What sites see.** A prerendered page runs its scripts with `document.prerendering` true and `visibilityState` hidden, then fires `prerenderingchange` on activation. Well-behaved analytics wait for that, and Chromium defers many APIs. Badly behaved ones count a view the person never saw, if the press is dragged off. That is the same as Chrome, which prerenders on its own for some links.

## 2. Cost of carrying the patch

The patch was `scripts/release/cef-patches-experimental/prerender-behind-a-switch.patch`, since shipped as [`cef-patches/0005-prerender-links-on-hover.patch`](../../scripts/release/cef-patches/0005-prerender-links-on-hover.patch) (ADR 0064), 38 lines over 3 files. It does nothing without `--enable-cef-prerender`. It is not in `cef-patches/`, since `build-cef-codecs.sh` applies every patch there. To ship, it would become `0005` after the four macOS decoder patches.

- `alloy/alloy_browser_host_impl.cc`: the gate, behind the switch.
- `browser_info.cc`: no `SetMainFrame` for a frame in the prerendering lifecycle state. Activation already sets it.
- `browser_contents_delegate.cc`: no load start, address change, load end or load error for a prerendered page. On activation, a page that already finished loading gets its load end, as a page from the back/forward cache does.

**Build time.** On the APFS work dir at `/Volumes/cef-build`, after a full release build of the same tree, the patched build took 103 s, distrib 57 s and install 7 s. That is release config with ThinLTO. On the old HFS+ disk every build was a full one, 100 to 150 minutes, and the first attempt today stalled there. The patch rides on builds that happen anyway, at each CEF bump.

**Disk.** Nothing new. The same work dir, 73 GB. A second install dir is 340 MB.

**At each CEF upgrade.** The gate hunk is trivial to refresh. The frame tracking hunks sit in code CEF changes often: `browser_info.cc` changed for bfcache, speculative frames and #3664 itself. Expect them to stop applying now and then, which the script catches before compiling. The bigger risk is behavioural: CEF changes how it tracks frames, and the patch still applies but is wrong. Each bump would need the probe below run again. If CEF lands #3846, the patch shrinks back to the gate, or goes away.

**Risk to the human.** A patched build that misbehaves loses the human's tab state: wrong address, wrong main frame, possibly a crash on a cancelled prerender. Today it saves 13 ms at the median. The probe found none of those failures with the frame tracking hunks, but it is one page, not a day of real use.

## 3. The experiment

What exists:

- **Prerender on press**, behind `TANDEM_LINK_PRERENDER=1`, a `Test` flag on the branch `t3/prerender-experiment`, not merged. A press asks for a prerender as well as the prefetch, in one speculation rule, and the app passes `--enable-cef-prerender`. On a CEF without the patch, Chromium refuses the prerender and the prefetch carries on.
- **The instant bench attaches as Puppeteer does.** It used to connect to each page's own DevTools socket. Chromium refuses prerendering in such a page (`PrerenderingDisabledByDevTools`), in Chrome as much as tandem. Now it goes through the browser socket to the tab target, follows the tab to a prerendered page when it is shown, and adds its probe there too. This also lets Chrome prerender in the bench where sites ask for it, which it could not before.
- **A probe for side effects**, `scripts/check/prerender-probe.mjs`, since replaced by `just prerender-check`. It drives a background run over DevTools on `localtest.me`, a name for this machine that link ahead does not treat as a local network. It presses on a link and drags off, then clicks, then loads a page with its own prerender rule in a human tab and an agent tab. It reports Chromium's preload statuses, the tab's URL as tandem's broker sees it, every request the local server got, and crash lines in the log.

### What the probe found, with the patched CEF and the flag

- **Press dragged off, no click.** The link was prerendered, and its scripts ran with `document.prerendering` true and `visibilityState` hidden. tandem's tab kept the first page's address and title, so the frame tracking hunks work. The prerender stays loaded until the pointer moves to another link or the tab hides. That costs memory and CPU for a page not wanted, and an analytics script that ignores `document.prerendering` would count it.
- **Click.** The prerendered page was shown about 20 ms after the button came up, with `prerenderingchange` fired.
- **Adblock.** `/__utm.js`, `/jquery.adi.js` and `/_lib/ga.js` were blocked on the hidden page as on the visible one. The control script loaded.
- **Agent tab.** A page's own prerender rule did not prerender.
- **Stability.** No crash, no "connection retry failed", the app alive throughout.
- Not yet checked: a page's own prerender rule in a human tab with the probe's fixed session handling, and the patch without its frame tracking hunks, to show they matter.

### Missed clicks

With prerender on, 4 of 36 link clicks never showed within the bench's 5 s: news.ycombinator.com once, docs.python.org twice, kubernetes.io once. A 3-site rerun with prerender on in both arms missed 1 click in 2 of 4 runs, each time the first site of the run, and in those runs one prerender fewer reached the bench's session. The bench read nothing from the tab for 5 s, not the old page, which points at the bench losing the tab's session. A failed click would leave the old page readable. Not proven. The next step is to log the tab's URL from `/json/list` when a click misses.

`just mem-tabs` was not run. It never presses a link, so prerender does not run in it. The instant bench's memory columns measure the cost instead.

## Sources

- CEF commits `179cb8bed` (disable prerendering), `35fc888c7` (frame attach and detach timing), `5afde6759` (prerendering to active), read in the local CEF checkout at `23f1736`.
- CEF issues [#3664](https://github.com/chromiumembedded/cef/issues/3664) and [#3846](https://github.com/chromiumembedded/cef/issues/3846).
- Chromium `content/browser/devtools/devtools_instrumentation.cc` (`IsPrerenderAllowed`), at `158.0.8127.89`.
- [Instant experiments](instant-experiments.md) for link ahead's numbers today, and [cef-codecs](../cef-codecs.md) for build times.
