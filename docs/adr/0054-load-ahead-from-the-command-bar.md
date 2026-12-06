# 0054. Load ahead from the command bar

- Status: accepted
- Date: 2026-12-04

## Context

The chrome is fast: a tab switch takes 2.6 ms and scrolling holds 120 Hz. What still feels slow is waiting for a page after Return in the command bar. On live sites the page took a median of 184 ms to commit and 311 ms to load after Return, even for sites in the HTTP cache. Most of that is the network: looking the host up, opening a connection, TLS, then the server.

While the human types, the bar's top match usually says where they are going well before Return. Chrome uses the same signal for preconnect and prerender from the omnibox. Memory is the cost to watch. Renderers and the GPU hold most of tandem's memory, so a page loaded ahead must be one page, briefly.

## Decision

The command bar works ahead on its top match. It was behind `TANDEM_LOAD_AHEAD=1` while it was proven, and since 2026-12-05 it is on by default. `TANDEM_LOAD_AHEAD` stays as a test switch: `0` turns it off for comparisons. The policy is plain data in `tandem_ui_mac::model::ahead`. The chrome runs it in `mac/controller/ahead.rs`.

- **Warm.** Once the top match holds still for 80 ms, its site is warmed in the active space's profile. CEF has no preconnect call. `tandem_engine_cef::preconnect` looks the host up with `resolve_host`, then, for a site the human visited before, sends a `HEAD` for its root with the profile's cookies. That leaves an open, TLS-ready socket in the pool the navigation uses. A request without cookies would open its socket in another pool and help nothing. The request reads no body and follows no redirect. It sends `Sec-Purpose: prefetch`, as Chromium's prefetch does, so the server can tell it from a visit and need not count it. A site warmed in the last minute is not warmed again.
- **Load ahead.** When the top match is a sure pick, it loads in a hidden, muted page 250 ms after it became the top match. A sure pick means all of these:
  - The bar opened for a new tab. Command L only warms, since loading in place would cost the tab its history.
  - At least two characters are typed, and they start the page's address, past the scheme and `www.`.
  - The page, or for a site's root the site's most visited page, has two or more visits by the human and frecency of at least 100. Agent visits do not count.
  - Its path and query hold no word that does something when loaded, such as `logout`, `delete`, `checkout` or `unsubscribe`, and no one-time key such as `token` or `code`.
- **Guard rails, as Chromium's prerendering keeps them.** The hidden page starts blank and loads once `tandem_engine_cef::ahead` holds it, so its main request already sends `Sec-Purpose: prefetch;prerender`. A server can refuse it or not count it as a visit. Until it is opened, the first dialog, popup, download, HTTP login, permission request (even one already granted), passkey or nearby sign-in, or link to another app it asks for is refused, and so is the page: the chrome drops it and does not load it ahead again while the bar is open. Return then loads it the usual way. Nothing loads ahead under memory pressure or in Low Power Mode.
- **Return.** If the page loading ahead is the one Return opens, it moves into the new tab with its live view, as a quick window's page moves into a space (ADR 0044). It does not load again. Its visit goes to history only then.
- **Limits.** One page loads ahead at a time. It is dropped as soon as the top match changes, the bar closes, the window closes, or after 15 seconds without Return. Never in a private window, never for an agent's tab, and only for `http` and `https`.
- **Measuring.** Every page Return opens logs `what=command open` with `commit_us` and `loaded_us` from Return. `TANDEM_LOAD_AHEAD=lookup` and `=warm` stop short of loading, for comparison. `scripts/dev/ahead-test.sh` times all four modes on live sites in background runs, through the typing probe, `TANDEM_TYPE_SCRIPT`.

## Consequences

- On 8 live sites, 24 opens per mode, the median from Return to commit went from 184 ms to 73 ms with warming, and to 0 ms with loading ahead. To loaded, 311 ms to 220 ms and 0 ms. See [performance](../performance.md#loading-ahead).
- A page loaded ahead costs one more renderer while the bar is open: about 12 MB more renderer memory on average in a typing session, and 58 MB more at peak on the site runs. It costs nothing at rest.
- In a realistic session, 6 of 22 pages loaded ahead were not opened: a change of mind, or a pause on a match before typing on. A wasted load is a GET of a page the human visits often, with their cookies. The server is told it is a load ahead, but the page's scripts are not: CEF gives a page the app loads no `document.prerendering`, so analytics on it may count a visit that was not made. The action word list and the guard rails keep out what matters most, but they are heuristics.
- The warming `HEAD` is a real request to the site. It is labelled with `Sec-Purpose: prefetch`, but a server may still ignore that. Warming goes only to sites the human visited.
- Link hover preconnect in pages is left for later.
- Before it is on by default, the human should judge the feel and watch for sites that misbehave on a load they did not open.
