# What prerendering would take

Research from the feels-instant round, 2026-12-06. No code changed. The decision that followed is in [should tandem patch CEF to prerender link clicks](prerender-decision.md).

With `TANDEM_LINK_AHEAD`, a link's document arrives 3 to 6 ms after the click. What is left at the 95th percentile, about 240 ms, is rendering: render-blocking CSS not in the cache, and layout of very large pages. Only prerendering removes that wait, since the page is laid out and painted before the click. In tandem's tabs every prerender fails with `PreloadingDisabled`.

## Where `PreloadingDisabled` comes from

It comes from CEF, not from Chromium's settings.

1. A speculation rule asks for a prerender. Chromium's `PrerenderHostRegistry::CreateAndStartHost` (`content/browser/preloading/prerender/prerender_host_registry.cc`) checks, in order:
   - the `kPrerender2` feature. It is on by default, and tandem does not turn it off.
   - the initiator's `WebContentsDelegate::IsPrerender2Supported(web_contents, trigger_type)`. A `kPreloadingDisabled` answer ends here, as `PrerenderFinalStatus::kPreloadingDisabled`.
   - then data saver, battery saver, a hidden initiator, a low-memory device, memory pressure, the scheme and origin, DevTools (`kPrerenderingDisabledByDevTools`), and the limit on prerenders at once.
2. Chromium's base `WebContentsDelegate::IsPrerender2Supported` returns `kPreloadingUnsupportedByWebContents`. Chrome's own browser delegate overrides it to allow prerendering. Its exact checks were not read.
3. Every tandem tab is an Alloy browser. Its delegate is CEF's `AlloyBrowserHostImpl`, in `libcef/browser/alloy/alloy_browser_host_impl.cc`:

   ```cpp
   content::PreloadingEligibility AlloyBrowserHostImpl::IsPrerender2Supported(
       content::WebContents& web_contents,
       content::PreloadingTriggerType trigger_type) {
     // Prerender is not supported in CEF. See issue #3664.
     return content::PreloadingEligibility::kPreloadingDisabled;
   }
   ```

   It always says no. No CEF setting, `CefClient` handler or command-line switch reaches it, and CEF lets an app override none of the delegate's methods.

## Can it be turned on without a patch

No.

- **A switch or feature.** The delegate is asked before any memory, settings or DevTools check, and nothing it reads can be changed from outside. `--enable-features=Prerender2` changes nothing, since the feature is already on.
- **A CEF setting or handler.** CEF exposes none for preloading.
- **Chrome style browsers.** Chrome's delegate does say yes, but a Chrome style browser cannot sit in a view tandem owns on macOS. That rules it out for the human's tabs.
- **The command bar load-ahead's hidden page, for links.** It works without a patch, but swapping the tab's browser loses its back history and back/forward cache. See the link-ahead entry in [the instant experiments](instant-experiments.md).

## The smallest change that would turn it on

A patch to CEF, not Chromium: `AlloyBrowserHostImpl::IsPrerender2Supported` returns `kEligible`, ideally behind a CEF command-line switch so it stays off until tandem asks. That is a few lines in one file. tandem already builds CEF from source with its own patches for codecs (`just build-cef-codecs`), so the patch would ride on that build. It still needs the human's approval, as speed patches to Chromium and CEF are on hold.

What the patch would have to check first, not done tonight:

- **CEF issue #3664**, which the comment cites. A prerendered page is a second frame tree in the same `WebContents`. CEF's frame and load notifications assume one main frame per browser, so tandem's load, display and request handlers may see the hidden page's frames, and its address or title may flash in the chrome before the click. The fix may need more than the one function.
- **`AllowedPrerenderingCount`**, which defaults to 2 and is fine. tandem's script asks for one page at a time.
- **Activation**: Chromium hands the prerendered page to the tab on the click, keeping the tab's history and back/forward cache. That is the reason to prefer it over the command bar load-ahead's swap.
- **Analytics**: a prerendered page sees `document.prerendering` and the `prerenderingchange` event, so well-behaved analytics wait for the click. That is better than the command bar load-ahead's hidden page, which CEF gives no `document.prerendering`.

## Cost and gain, estimated

- **Memory.** One renderer per prerendered page, held while the page is visible and the pointer rests on a link. Command bar load-ahead measured a page loaded ahead at 58 MB more at peak, and about 12 MB more on average in a typing session. Link ahead keeps one page at a time per visible tab, and a hidden page drops it, so the cost is one renderer at most, about 60 MB at peak. On the instant bench tandem ends 300 MB below Chrome, so there is room. The 60 tab benchmark, where every renderer counts, would need a check.
- **Time.** A prerender that finished before the click activates in about one frame, under 20 ms. With hover at 80 ms and a 220 ms warning in the bench, most light and middle pages would finish in time: Wikipedia and Kubernetes, held up today by CSS not in the cache, would go from about 100 ms to under 50 ms. Pages heavier than the warning, such as news.ycombinator.com's 970 KB item page, would still wait for the part not done. Expect most link clicks under 50 ms, against 33% with prefetch, and the 95th percentile to fall from about 240 ms to about the heaviest page's leftover. That is an estimate. Chrome under DevTools refuses prerendering too (`PrerenderingDisabledByDevTools`), so neither browser could be measured with it tonight.
- **Waste.** A prerender the human does not click runs the page's scripts, unlike a prefetch, until the pointer moves on. That costs CPU and energy, and the 80 ms hover may need raising for prerender, with prefetch kept for short hovers.

## Sources

Read from Chromium `main` and CEF `master` on 2026-12-06, close to tandem's CEF 158:

- `content/public/browser/web_contents_delegate.{h,cc}`
- `content/browser/preloading/prerender/prerender_host_registry.cc`
- CEF `libcef/browser/alloy/alloy_browser_host_impl.{h,cc}`, `libcef/browser/browser_contents_delegate.{h,cc}`, `libcef/browser/chrome/chrome_browser_delegate.h`
