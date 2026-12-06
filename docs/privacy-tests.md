# Privacy tests

How tandem's built-in ad and tracker blocking (ADR 0048) and its privacy do on the public test pages people use, next to other browsers. The site compatibility suite ([site-compat.md](site-compat.md)) checks that blocking breaks nothing. This page checks what it blocks.

## Run it

```sh
just bundle-shell
just privacy-tests --browser tandem       # blocking on, as it ships
just privacy-tests --browser tandem-off   # blocking off, the control
just privacy-tests --browser chrome       # stock Chrome, no extensions
just privacy-tests --browser tandem --only turtlecute --only coveryourtracks
```

Each run writes `target/privacy/<browser>.json`: each page's text, ad shaped boxes, visible frames, and what the page can read about the browser. IP addresses are replaced with `<ip>` before anything is written. It needs the network, and takes about 4 minutes per browser.

The runner is `bench/sites/privacy.mjs`. Run one browser at a time. Two browsers at once share the network, and turtlecute counts a request that times out as blocked.

## Fair by construction

- Same pages, same order, same waits, same clicks. One probe function runs in the page in both browsers: in tandem through `tandem.evaluate` over MCP `execute`, in Chrome through DevTools `Runtime.evaluate`. tandem's snapshot is kept beside it.
- Both launch hidden and never take focus. tandem launches as `scripts/dev/launch-test.sh` does: `open -g -j`, `TANDEM_LAUNCH_BACKGROUND=1`, a temp profile, socket and CEF cache. Chrome launches as the site suite's baseline does: `open -g -j`, a temp profile, its window off screen, no extensions. Both quit with SIGTERM.
- tandem waits 5 seconds after its socket opens, so the first page is not let through before the blocker has loaded. ADR 0048 lets requests through until then.
- Cover Your Tracks is started by pressing its "Test your browser" button with the same in-page click in both.
- WebRTC gathers ICE candidates, which can make macOS ask for Local Network access. It runs only with `--webrtc on`, on a Mac where the app already has that access.

## Results, December 5 and 6 2026

Versions: tandem at `a1e155e0`, agent tabs over MCP (debug bundle, official CEF 158.0.6, Chromium 158.0.8127.89), `adblock` 0.13.6, EasyList and EasyPrivacy fetched 2026-12-02. Chrome 158.0.8127.108. macOS 27.2.1, Apple silicon.

Two rounds, one browser at a time. The two rounds agreed except where a range is shown.

| Test | tandem | tandem, blocking off | Chrome |
|---|---|---|---|
| [turtlecute](https://adblock.turtlecute.org/), blocked of 130 | 80 | 7 to 13 | 7 |
| [adblock-tester](https://adblock-tester.com/), points of 100 | 96 | 41 | 46 |
| [canyoublockit](https://canyoublockit.com/testing/), AdSense slots and ad frames showing | 0 | 4 slots, 4 to 5 frames | 4 slots, 5 frames |
| [canyoublockit extreme](https://canyoublockit.com/extreme-test/), ad shaped boxes showing | 0 | 3 | 3 |
| [Cover Your Tracks](https://coveryourtracks.eff.org/): tracking ads blocked | Yes | No | No |
| Cover Your Tracks: invisible trackers blocked | Yes | No | No |
| Cover Your Tracks: fingerprint | nearly unique, 16.1 to 16.8 bits | nearly unique, 15.8 to 16.4 bits | nearly unique, 16.8 to 17.4 bits |
| [browserleaks canvas](https://browserleaks.com/canvas) | unique, same signature as Chrome | unique, same | unique |
| [browserleaks fonts](https://browserleaks.com/fonts) | 356 fonts | 356 fonts | 356 fonts |
| [browserleaks WebRTC](https://browserleaks.com/webrtc), one run | No leak, mDNS host names | not run | No leak, mDNS host names |

Read the scores with care:

- turtlecute counts a request that times out as blocked, so a browser with no blocker scores above 0. Stock Chrome scored 28 in an earlier run made alongside other browsers. tandem's 80 held in every run.
- adblock-tester gives stock Chrome 41 to 46 points with nothing blocked. Several of its checks guess from file size and timing.
- Cover Your Tracks' fingerprint bits move between runs as its 45 day sample moves. All three were in the same range. Earlier runs said "unique" for each.
- Chrome over DevTools reports `navigator.webdriver` as true, tandem's agent tabs report false. No page here scored on it.

### What tandem does as well as a blocker should

- **Request blocking.** Ad networks, analytics and error reporting that EasyList and EasyPrivacy name are blocked: Google Ads, DoubleClick, Media.net, Google Analytics, Hotjar, Mouseflow, Lucky Orange, Sentry, Bugsnag, Facebook, LinkedIn, Reddit and the like. adblock-tester's script loading and execution checks all pass.
- **Ads on the page.** canyoublockit's AdSense slots and frames are gone. Its extreme test, with third party ad networks, shows no ad shaped box.
- **Cover Your Tracks.** "Strong protection against Web tracking": tracking ads blocked, invisible trackers blocked.

### Gaps

| Gap | Where it shows | Kind | Proposal |
|---|---|---|---|
| Generic hiding by class and id | turtlecute's two cosmetic tests, bait divs with classes such as `.adsbox`, `.textads` and `.banner_ads`. Likely also adblock-tester's one failed check, the gif banner's block visibility: its image is blocked but its box stays | Missing feature | Build the second step ADR 0048 names: collect a page's classes and ids in the render process, ask `adblock`'s `hidden_class_id_selectors`, and add what it returns to the hiding stylesheet. Brave and uBlock Origin do this. Measure style recalculation on a long page before shipping |
| Phone, app and smart TV telemetry hosts | 43 of turtlecute's 126 hosts: Xiaomi, Oppo, Realme, Huawei, Yandex Metrica, Unity Ads, Apple's app analytics, Yahoo's ad hosts, TikTok's ad API | List coverage | These are DNS blocklist targets, not what EasyList and EasyPrivacy aim at. uBlock Origin's defaults add Peter Lowe's list and uBlock filters, Brave adds its own. Adding a list is a license and false positive decision for the human. Peter Lowe's terms and uBlock filters' GPL-3.0 both need checking first |
| Bait scripts on the test site | turtlecute's `ads.js` and `pagead.js`, first party scripts on its own domain | List coverage, by design | EasyList does not list them. Nothing to do: a real site's script with those names is not an ad |
| Fingerprint | Nearly unique on Cover Your Tracks and unique on browserleaks, in tandem and in Chrome alike. Same canvas signature, same 356 fonts | Missing feature, by design for now | tandem does what Chrome does. Fingerprint protection, as in Brave's farbling or Firefox's resist fingerprinting, is a separate decision. tandem's client hints name only Chromium, with no Google Chrome brand, and its `navigator.languages` is shorter than Chrome's. That sets it apart from Chrome in a fingerprint, as [site-compat.md](site-compat.md) notes |
| Global Privacy Control | `navigator.globalPrivacyControl` is unset, and no `Sec-GPC` header is sent, as in Chrome | Missing feature | Brave and Firefox send GPC by default. It is one header and one property, but it changes what tandem tells every site, so it is the human's call |
| Scriptlets | Not on these pages, but sites that rebuild ads or block blockers need them | Missing feature, by design | ADR 0048 leaves them out until a scriptlet source with a usable license is chosen |
| WebRTC | browserleaks: "No Leak". Host candidates are mDNS names, no local IP. The public IP shows through STUN | Same as Chrome | Chromium's default policy. Hiding the public IP needs a policy switch that breaks some calls. Leave as Chrome does |

No small gap had a clear fix in code, so this work fixes none. The two biggest, generic hiding and more lists, are proposals above.

### Not compared

- **Brave** is not installed on this Mac.
- **Chrome with uBlock Origin Lite** cannot run hidden. Chrome 158 ignores `--load-extension`, so the extension was not loaded (the run showed AdSense frames, as stock Chrome does). Installing it from the Web Store needs a visible window.
- **Firefox, Zen and Safari** are installed but not driven. The runner speaks DevTools, which they do not.
