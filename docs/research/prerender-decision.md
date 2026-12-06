# Should tandem patch CEF to prerender link clicks

Decision record from 2026-12-06. Follows [what prerendering would take](instant-prerender.md).

## Recommendation

Not now. Do it later, when both of these hold:

1. **A patched CEF rebuilds in minutes.** That needs an APFS work dir. On the HFS+ build disk every CEF build is a full one, about 100 to 150 minutes. An APFS image now exists at `/Volumes/cef-build`, and its first full build started on 2026-12-06 at 13:48. After that, a patch change should recompile only what it touches.
2. **The patch fixes CEF's frame tracking too, not just the gate.** Opening the gate alone makes CEF point the tab's main frame, address and load events at the hidden page. That is about 20 lines over 2 files, the first step of CEF issue #3846.

Then run the one-hour experiment below. Ship only if the press-without-click case leaves the tab exactly as it was, nothing crashes, and links get faster.

The gain is still an estimate: most link clicks under 50 ms, against 33% with prefetch, for about 60 MB per page drawn ahead. Tonight's build stalled before it finished, so nothing was measured with prerender on.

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
- **Adblock.** The request filter sits in CEF's resource request handler, which already switches requests from a prerendered `about:blank` main frame to the active one (`resource_request_handler_wrapper.cc`). Requests from the hidden page should still be filtered. Not tested.
- **Permission prompts.** Chromium defers permission requests, dialogs and other UI from a prerendered page until activation, or cancels the prerender. That is in Chromium, not CEF, so it should hold.
- **Agent tabs.** Chromium refuses prerendering in a page that has a DevTools session attached without a tab target (`devtools_instrumentation::IsPrerenderAllowed`). Agent tabs are driven through in-process DevTools, so they are probably refused. Not tested. Link ahead's script never runs in agent tabs anyway. But with the gate open, a page's own speculation rules would prerender in the human's tabs too. A background run showed one in an agent tab asking for a prerender (`Sec-Purpose: prefetch;prerender`), refused by CEF's gate.
- **Extensions.** Alloy extension tabs (ADR 0047) see the hidden page's frames like any other handler. Not checked further.
- **What sites see.** A prerendered page runs its scripts with `document.prerendering` true and `visibilityState` hidden, then fires `prerenderingchange` on activation. Well-behaved analytics wait for that, and Chromium defers many APIs. Badly behaved ones count a view the person never saw, if the press is dragged off. That is the same as Chrome, which prerenders on its own for some links.

## 2. Cost of carrying the patch

The gate is one hunk in one file, kept in [`scripts/release/cef-patches-experimental/prerender-behind-a-switch.patch`](../../scripts/release/cef-patches-experimental/prerender-behind-a-switch.patch). It allows prerendering only when tandem passes `--enable-cef-prerender`. It is not in `cef-patches/`, since `build-cef-codecs.sh` applies every patch there. To ship, it would become `0005` after the four macOS decoder patches, and grow by the frame tracking fixes:

- `browser_info.cc`: no `SetMainFrame` for a frame in the prerendering lifecycle state. Activation already sets it.
- `browser_contents_delegate.cc`: `OnAddressChange` and `OnLoadStart` only for the primary main frame. A load end or title for the hidden page is held, or sent again on activation.

About 20 lines in 3 files, and tandem keeps no state of its own about it.

**Build time.** CEF builds on an external SSD formatted HFS+. Siso sees every output as stale there, so each run is a full build: 101 and 110 minutes for the decoder builds, 149 and 152 minutes for the earlier codec builds (`docs/cef-codecs.md`). The patch would ride on builds that happen anyway, at each CEF bump, so it adds no builds of its own. But each change to the patch, while developing it, costs a full build. On an APFS work dir, a change in `libcef` should recompile a few files and relink the framework with ThinLTO. Not measured. Expect tens of minutes, mostly the link.

**Disk.** Nothing new. The same work dir, 73 GB. A second install dir is 340 MB.

**At each CEF upgrade.** The gate hunk is trivial to refresh. The frame tracking hunks sit in code CEF changes often: `browser_info.cc` changed for bfcache, speculative frames and #3664 itself. Expect them to stop applying now and then, which the script catches before compiling. The bigger risk is behavioural: CEF changes how it tracks frames, and the patch still applies but is wrong. Each bump would need the probe below run again. If CEF lands #3846, the patch shrinks back to the gate, or goes away.

**Risk to the human.** A patched build that misbehaves loses the human's tab state: wrong address, wrong main frame, possibly a crash on a cancelled prerender. That is worse than the 60 to 100 ms the patch saves.

## 3. The experiment, started and not finished

What exists on this branch:

- **Prerender on press**, on the branch `t3/prerender-press-flag` only, not merged. A `TANDEM_LINK_PRERENDER=1` flag made a press ask for a prerender as well as the prefetch, in one speculation rule, and passed `--enable-cef-prerender`. It was written before link ahead shipped for everyone (#350, ADR 0062), so it needs redoing on the new link ahead code for the experiment.
- **The instant bench attaches as Puppeteer does.** It used to connect to each page's own DevTools socket. Chromium refuses prerendering in such a page (`PrerenderingDisabledByDevTools`), in Chrome as much as tandem. Now it goes through the browser socket to the tab target, follows the tab to a prerendered page when it is shown, and adds its probe there too. With it, tandem's prerender reached CEF's gate (`PreloadingDisabled`), so the tooling is ready. This also lets Chrome prerender in the bench where sites ask for it, which it could not before. Earlier Chrome baselines may have been slightly slow on such sites.
- **A probe for side effects**, [`scripts/check/prerender-probe.mjs`](../../scripts/check/prerender-probe.mjs), a Node script driving a background run over DevTools: press on a link and drag off, then click, then a page's own prerender rule in a human tab and an agent tab. It reports Chromium's preload statuses, the human tab's URL as tandem's broker sees it, every request the local server got, and crash lines in the log. Run against the unpatched CEF, it showed the prefetch, the refused prerender, and no side effects.

The patched CEF build started at 11:22 into `~/.local/share/cef-prerender`, in the same tree as the decoder build. It stalled at 23,617 of about 69,000 steps around 12:13: eight Blink compiles spun for 90 minutes and wrote nothing. It was stopped at 13:50, and the tree was put back. Restarting meant at least two more hours on the HFS+ disk, ahead of another build waiting for the machine. The cause is not known. Swap was at 7.5 GB at the time.

### The one-hour experiment, once a rebuild is cheap

1. Apply the gate and the frame tracking hunks. Build into a separate install dir, never `cef-codecs`.
2. `CEF_PATH=~/.local/share/cef-prerender just bundle-shell --release`.
3. Redo the press wiring from `t3/prerender-press-flag` on today's link ahead. Then, interleaved, under the bench lock: `just instant-bench --rounds 3 --phases links --sites 12 --pointer human --ab "" "TANDEM_LINK_PRERENDER=1"`. `--ab` must come last. Read links under 50 ms, p50 and p95, wasted loads, memory end and peak. Then `just mem-tabs`.
4. The side-effect probe, `node scripts/check/prerender-probe.mjs target/bundle/tandem-shell.app on`, then `off`. Pass when:
   - after a press dragged off, the tab's URL, title and main frame are still the first page's, and the prerender is cancelled.
   - after a click, the page is shown from the prerender (`activationStart` above 0) and its beacon fires `prerenderingchange`.
   - ad requests the blocker stops on the shown page are stopped on the hidden page too.
   - an agent tab's own prerender rule is refused, or the agent's tab is unaffected.
   - the app is alive and the log has no crash or "connection retry failed" lines.
5. Then a day of real use by the human on a build with the flag on, watching for a wrong address after a cancelled click.

## Sources

- CEF commits `179cb8bed` (disable prerendering), `35fc888c7` (frame attach and detach timing), `5afde6759` (prerendering to active), read in the local CEF checkout at `23f1736`.
- CEF issues [#3664](https://github.com/chromiumembedded/cef/issues/3664) and [#3846](https://github.com/chromiumembedded/cef/issues/3846).
- Chromium `content/browser/devtools/devtools_instrumentation.cc` (`IsPrerenderAllowed`), at `158.0.8127.89`.
- [Instant experiments](instant-experiments.md) for link ahead's numbers today, and [cef-codecs](../cef-codecs.md) for build times.
