# 0064. Prerender links on hover

- Status: accepted, amended by 0071 for pages that route their own links
- Date: 2026-12-06

## Context

Link ahead (ADR 0062) prefetches a link before the click. The document then arrives a few ms after the click, but render-blocking CSS and layout still take most clicks past 50 ms: 22% were under 50 ms on the instant bench with a person's pointer. Only prerendering, which lays the page out before the click, removes that wait.

CEF refuses prerendering in every browser (CEF issues #3664 and #3846). Its frame tracking took a prerendered page's main frame for the browser's. [The prerender decision](../research/prerender-decision.md) patched that and measured prerender on press: only +8 points under 50 ms, since a press leaves 70 to 140 ms. It also saw clicks that never showed.

The follow-up, [links prerendered on hover](../research/instant-experiments.md#links-prerendered-on-hover-2026-12-06), prerendered after a 120 ms rest on a link. Under 50 ms went from 22% to 78%, p50 from 102 to 41 ms, p95 from 186 to 110 ms, for about 20 MB at the end and 34 MB at peak. Chrome had 0% under 50 ms on the same bench. The missed clicks were the benchmark losing the tab's page, not the browser: 0 of 288 clicks missed once it was fixed.

The human decided on 2026-12-06 to ship it on for everyone. They accept that a hovered page runs its scripts before the click, so a site may count a view the human never saw. The trials with the first users will show how much is wasted, and the hover can change from there.

## Decision

Every human tab prerenders a link once the pointer has rested on it for 120 ms, or on press, on tandem's CEF. There is no flag. Prefetch stays as ADR 0062 has it.

The patch is `scripts/release/cef-patches/0005-prerender-links-on-hover.patch`, built into every tandem CEF by `just build-cef-codecs`. It does nothing without `--enable-cef-prerender`, which tandem always passes. With it:

1. **Only the human's tabs.** A browser may prerender only if its extra info has `cef.prerender`. tandem sets it on human tabs, never on a private window, an agent's tab or a popup. A tab an agent takes has a DevTools session, and Chromium refuses to prerender there. Link ahead's script is off in it too.
2. **Nothing opens from a page not on screen.** CEF would report a prerendered page's navigations to `OnBeforeBrowse` as the tab's main frame. The patch keeps them from the client altogether, so tandem never asks to open another app, follows a `tandem://` link or opens a tab for them. A navigation to a scheme a page cannot load is cancelled, which cancels the prerender. The patch refuses popups from a prerendered page. Chromium itself cancels a prerender that asks for a login, a download or a certificate exception, and defers permission prompts until the page is shown.
3. **The tab shows only the page on screen.** A prerendered page stays out of the browser's main frame, and out of its load and address callbacks, until it is shown. The address bar, title, icon and lock follow the page shown.
4. **Pages whose policy refuses the rule.** On MDN, go.dev and postgresql.org the Content-Security-Policy refuses an inline speculation rule. The script hands those links to the browser process through a `cef-speculation` message, and the patch sets that frame's speculation candidates through Chromium's `PreloadingDecider`. It takes only a same-origin `http` or `https` link of the active main frame. In-process DevTools was not used, since a page with a DevTools session never prerenders.
5. **Start points never prerender.** A click that shows a prerendered page skips the navigation checks, `OnBeforeBrowse` among them. A pinned tab or an Essential opens a link that leaves it in a new tab, a check that runs there. So a start point prefetches but never prerenders.
6. **The rest of link ahead's rules hold.** Same origin, no action words or one-time keys, no modifier keys, one link at a time per page, dropped when the page hides. A prerender the pointer leaves for 400 ms drops back to a prefetch.

`just prerender-check` checks 2, 3 and 1 for agent tabs in a background run: the address bar's URL after a hover, a cancelled press and a click, nothing opened from a prerendered page, and an agent page's own prerender rule refused.

## Consequences

- Most link clicks show within 50 ms. A prerendered page costs one renderer while it is held, about 35 MB, at most one per visible tab.
- A hovered page runs its scripts. About two thirds of a wasted prerender per click on the bench, almost all from the pointer stopping on other links on its way. Analytics that ignore `document.prerendering` count those views. If the trials show too much waste, raise the 120 ms in `ahead.js`, or prerender only where the page's own load was slow, as hover prefetch does.
- Every CEF upgrade must reapply the patch. Its frame tracking hunks sit in code CEF changes often. If CEF lands #3846, most of the patch goes away. Run `just prerender-check` after each upgrade.
- A dev build on the official CEF download, without tandem's patches, prefetches as before and never prerenders.
- A pinned tab's page with its own prerender rules, on a link that leaves the start page, would show that page in the pinned tab. Pages prerender only same-site links of their own, and start pages leave by site, so this should be rare.
