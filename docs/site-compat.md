# Site compatibility

"Sites just work" is the top reason people stay with a browser or leave it. Chromium covers most of it. tandem adds layers that can still break a site: ad and tracker blocking and its hiding stylesheet, tailors, Chromium features tandem turns off (`crates/tandem-engine-cef/src/switches.rs`), scripts tandem injects, and gaps in CEF. The site compatibility suite checks real sites against those layers, so we hear about a broken site before a user does. What blocking catches on the public ad block and privacy test pages is in [privacy-tests.md](privacy-tests.md).

## Run it

```sh
just site-compat                     # every site, blocking on and off, about 1.5 minutes
just site-compat --chrome            # and stock Chrome as a baseline, about 2 minutes
just site-compat --chrome --jobs 1   # one app per browser, for a slow or busy Mac
just site-compat --only youtube --only cnn --mode on
just site-compat --mode chrome       # one leg alone: on, off or chrome
just site-compat --from target/site-compat/<time>.json   # judge a run again, no network
just site-compat --from <a>-on.json --from <b>-chrome.json   # merge legs run apart
just site-compat --chrome --runs 3   # each site three times in each browser
just site-compat --baseline          # report only what changed since the newest kept run
just site-compat --only bbc --baseline bench/baselines/sites/2026-12-04.json
```

Four more suites sit beside it, each described below: `just site-features` for web platform features on local pages, `just site-journeys` for a few steps on 15 key sites, `just site-everyday` for about 60 sites people who are not developers use, and `just site-wide` for a shallow pass over about 360 top sites.

## How it is quick

The main list in all three browsers took about 30 minutes, one site at a time with a fixed 5 second wait on each, one browser after another. Since 2026-12-06 it takes about 2 minutes, the bundle check included.

- Every browser runs at once: tandem with blocking on, tandem with blocking off and Chrome.
- Each browser is split across `--jobs` apps, 4 by default, each on its own temp profile with its own share of the sites. A tandem app's log holds only its own visits, so console errors and blocked requests stay with their site.
- Each browser starts at a different point in the list, so a site never gets its three visits at the same moment. A run still visits each site once per browser, as before, so the suite asks no more of a site than it did.
- A page is read when it is ready, not after a fixed wait: it has loaded, every expected selector shows, and its text held still for two reads 250 ms apart (`bench/sites/ready.js`). `--settle` is now the most it waits, 5 seconds for the main list. The same script runs in both browsers, so neither gets more time than the other.

The local feature suite takes under a minute and the journeys about a minute. The wide pass has not been timed since.

It builds the bundle, then writes `target/site-compat/<time>.json`, a summary beside it as `.md`, and each app's log. Each leg is also kept as `<time>-on.json`, `-off.json` or `-chrome.json` as soon as it finishes, so a leg that fails loses nothing before it. It needs the network. Sites change, so a result can move between runs with no change in tandem.

Nothing comes in front of your work. tandem launches the way `scripts/dev/launch-test.sh` does, and hidden as well: `open -g -j`, `TANDEM_LAUNCH_BACKGROUND=1`, a temp profile, socket and CEF cache, and SIGTERM to quit. Chrome launches through Launch Services hidden and without activating (`open -g -j`), its window placed off screen, on a temp profile, and each site opens in a background tab. It quits with SIGTERM.

## What it checks

The sites live in `bench/sites/sites.toml`: about 60 across search, mail, office, chat, social, video, news, shopping, checkout, banking style sign-in, maps, developer tools, AI chat and media players. Each lists CSS selectors that must show, such as a search box, a heading or a player. Checks are logged out only. The suite never signs in, types, submits a form or buys anything.

For each site, tandem opens an agent tab over MCP `execute`, loads the page, waits until it is ready, at most 5 seconds, and runs one probe in the page (`bench/sites/probe.js`). The same probe runs in Chrome, so both browsers are read by the same code. It reads:

- whether the page loaded, or showed a browser error page
- whether the site showed a bot check or block page instead of itself
- each expected selector, found and visible
- for sign-in pages, whether a form field or sign-in frame shows
- what tandem's hiding stylesheet hid: it takes the stylesheet off for a moment, measures what it matched, checks the expected selectors again, and puts it back
- for video sites, whether a muted `<video>` plays. For DRM sites, whether Widevine is offered
- spinners still showing, and whether a consent dialog shows
- text saying the browser is unsupported or out of date, or telling you to switch or download Chrome
- which web APIs from a list of about 35 the browser lacks, such as WebRTC, FedCM, WebGPU, Web Bluetooth and the Badging API, and the client hint brands it sends

Permissions a page asks for are recorded and never granted. In tandem the engine logs each permission prompt it shows (`prompt shown`), and each request it turns down without asking because it has no prompt for it (`permission request denied`), and the suite reads both from the log. No one answers the prompt. Chrome gets a recorder, run before the page's own script, that notes each ask (camera, microphone, screen, location, notifications, clipboard, MIDI, storage access) and refuses it at once. So Chrome never shows a prompt, and no device grant can reach macOS. tandem's page then waits where Chrome's hears no, which never favours tandem. A prompt in an agent tab hands the tab to the human, so a site that asks on load can't be read in tandem. Zoom's web client does this.

The app's log adds what the page cannot see. The suite runs tandem with `RUST_LOG=info,tandem::console=debug,tandem::adblock=trace`, so the engine logs each console error and each blocked request. Both are off by default. It also logs a renderer that ended and a page that stopped responding.

Console errors are sorted by who caused them:

- **Blocking**: a request the blocker cancelled, or an error naming one.
- **Injected**: script tandem put in the page, which has no source address.
- **Site**: everything else. These do not count against tandem. Most big sites log some.

## Verdicts

- **Works**: everything expected showed.
- **Degraded**: the page loaded but something was missing, a video did not play, Widevine was not offered, the hiding stylesheet hid main content, tandem's injected script threw, or the load never finished in 30 seconds.
- **Broken**: an error page, a crash, a hang, a bot check, no expected content at all, or a sign-in page with no form.

A site can carry a known limit in the list, such as Spotify's Widevine licence. The report shows it apart, so it does not hide a new problem.

## The local feature suite

`just site-features` checks the web platform features real sites lean on, on fixture pages the runner serves on 127.0.0.1. It needs no network and takes under a minute. tandem runs with blocking on, and Chrome runs with the same probe.

```sh
just site-features                                   # tandem and Chrome
just site-features --mode on --tailor bench/sites/tailors/feature-pages.json   # with a tailor on every page
just site-features --only popup --only download
```

The pages live in `bench/fixtures/features/`, the list in `bench/sites/features.toml`. Each page checks its feature itself in `window.__feature()`, which the probe calls in both browsers, and a page whose check fails is broken. Two need the runner first: `download` clicks a link and reads the saved file back, through `tandem.click` and `readDownload` in tandem and DevTools in Chrome, and `upload` puts `bench/files/cv-ada-lovelace.txt` in a file input for the page to read.

It covers popups that answer their opener, same origin, cross origin and from a `target=_blank` link, a popup with no click, which must be blocked as Chrome blocks it, the permission states a fresh profile reports, which must all be `prompt` as in Chrome, downloads, uploads, the clipboard and notification permissions, the camera and microphone API, codecs, a stream through Media Source Extensions played in the agent's tab, Web Audio, cookies and storage, IndexedDB, a service worker, the origin private file system, fullscreen, picture in picture, print, WebGL 2, WebGPU, WebAssembly with SIMD, workers and Web Crypto.

Nothing in it asks for a person, so nothing shows on the screen. It never asks for a camera, microphone, location or notification, never goes fullscreen, opens picture in picture or prints, and never writes the clipboard. Those checks read only whether the page may ask. WebRTC between two peers in one page needs mDNS, which needs macOS's Local Network permission, and a browser without it may get a macOS prompt. So it has its own list, `bench/sites/features-webrtc.toml`, to run when the human is there.

`--tailor FILE` approves a tailor body in tandem's fresh profile and turns tailors on. The kept one, `bench/sites/tailors/feature-pages.json`, restyles every feature page and marks it, so each check's note ends "(tailored)" when it applied. `--env KEY=VALUE` passes a variable to tandem, such as `RUST_LOG=debug`. Extensions are on by default since #332, so every run has tandem's helper extension. Installing one from the Web Store needs the human.

## Journeys

`just site-journeys` takes a few steps on 15 key sites, logged out, in tandem and in Chrome: open a search's results and then a result, open a news article and scroll, play a video, pan a map with the keyboard, open a product from a search, open a repository's issues, a question, a guide and a story. The list is `bench/sites/journeys.toml`. Each step is a `click`, `scroll`, `press`, `expect` or `play`, run in the page by `bench/sites/journey.js`, the same code in both browsers. A step marked `navigates` must change the page's address. The journey stops at the first step that fails, and `expect` is checked on the page it ends on. A journey never signs in, submits a form or adds to a cart. Searches open by their results address. It takes about a minute.

YouTube's player stops a video a script starts, in Chrome too, so its journey checks only that the player and title show. Vimeo's plays one.

## Everyday sites

`just site-everyday` runs the main suite's checks on `bench/sites/everyday.toml`: 61 sites people who are not developers use, which the main list does not have. They cover video meetings, office and design tools, streaming and music, shopping and checkout, banks, school and work sign-in, government, maps, airlines and booking. tandem runs with blocking on, beside Chrome. It takes about 3 minutes. Run it before a release, with `just site-compat --mode on --mode chrome` for the main list, which has the rest of the everyday sites: mail, Docs, Teams, WhatsApp, Netflix, Spotify, Amazon, Chase and PayPal.

Its expectations are loose on purpose: something to click or type in, or a sign-in form. It looks for what the browser gets wrong more than for each site's content: "unsupported browser" text, a permission asked for or refused, a web API tandem lacks, and DRM.

The results are below, under Results.

## The wide pass

`just site-wide` opens about 360 of the most visited sites, the Tranco top 400 of 2026-12-04, in tandem and in Chrome. It checks each only for what breaks a site outright: a crash, a hang, a browser error page, a bot check or a blank page. A blank page shows no text, no image, drawing or player, and no frame. It took about an hour per browser before every browser ran at once, and has not been timed since. Run it at most once a night. Many of the top sites are CDNs and APIs with no page for a person. Those fail in Chrome too, so only sites tandem fails and Chrome passes matter.

`bench/sites/wide.py` writes the list, `bench/sites/wide.toml`, from `bench/sites/tranco-top1000.csv`. It skips adult sites, machine-made host names, and every site `sites.toml` visits, so the wide pass never adds visits to the sites that bot check. A site in the list is `shallow`: it needs no expected selectors.

## Repeats

Sites change from one visit to the next: a slow ad, a consent dialog that comes and goes, a bot check after many visits. One visit is not enough to call a site broken. `--runs N` visits each site N times in each browser, each run on a fresh profile. A run visits every site in every browser before the next run starts, so visits to one site are spread out. A site's verdict is what most of its runs got, so it works only if more than half its runs work. A tie counts as the worse verdict. When the runs disagree, the report marks the site flaky and lists each run's verdict. Use `--runs 3` before you call a site broken, and keep the full suite to one run every couple of hours, so the suite does not trigger bot checks itself.

## Against a baseline

`--baseline FILE` compares the run with a kept results file and reports only the sites whose verdict moved, worse first. With no file, it takes the newest main list run in `bench/baselines/sites/`, the file named by its date alone. Pass the other suites' files by name. The baseline is judged again with the current site list and rules, so a rule change never reads as a site change. A change that the site's own runs also disagreed on is marked flaky. The comparison goes to `<time>-changes.md`, and stdout shows only it. Use it after a change to the engine, blocking or tailors, with `--only` on the sites the change could touch.

## Blocking on against off

tandem runs twice, once with `blocking.ads_and_trackers` on, as it ships, and once off, each on a fresh profile. A site that is worse with blocking on is marked a likely false positive: it got a worse verdict, an expected element shows only with blocking off, its text fell by 40% or more, a video plays only with blocking off, or its form fields disappeared. Script errors that appear only with blocking on, and the requests blocked, are listed too, but do not mark a site on their own.

### Bot protection

EasyPrivacy blocks the scripts and collectors of bot protection vendors: DataDome's `js.datadome.co/tags.js` and `api-js.datadome.co`, the first-party `dd.` hosts sites such as NYT serve DataDome from, and HUMAN's (PerimeterX) `client.perimeterx.net` and `px-cloud.net`. A site behind one of them then sees no check from the visitor and answers with a block page or a captcha. That fits what happened on 2026-12-04: NYT and Forbes, both behind DataDome, blocked tandem, a human tab in tandem included, while Chrome, with no blocker, passed. It is not the whole story: on 2026-12-05, after hours with no visits, both worked in tandem with the checks still blocked, so the network's reputation counted most. Since 2026-12-05 tandem's own list, `crates/tandem-adblock/lists/tandem.txt`, lets these through, as Firefox's tracking protection does for what it files as anti-fraud. The vendors still see the visitor, which is the price of the site working. That is a choice for the human to keep or reverse.

## The Chrome baseline

`--chrome` visits each site in stock Chrome with the same probe, the same wait and the same three kinds of console error. To stay fair, Chrome runs with no extensions and no blocker, headed rather than headless, so its user agent and bot checks are a real Chrome's. It gets the same focus emulation tandem's agent tabs have. Hidden and off screen, macOS would count its window hidden, so Chrome runs with `--disable-backgrounding-occluded-windows`, `--disable-renderer-backgrounding` and `--disable-background-timer-throttling`. Chrome sets `navigator.webdriver` to true while DevTools drives it, and bot checks read it, so it also runs with `--disable-blink-features=AutomationControlled`. A person's Chrome says false, and so does tandem. Before 2026-12-05 the baseline said true, so it looked more automated than tandem did. tandem's agent tabs draw off screen and are not throttled either, and the probe records `document.visibilityState` to show both pages counted as visible. A problem Chrome has too is the site's, and the report says so. tandem with blocking off is the closest match to Chrome. Compare those two for tandem's own problems.

tandem keeps Widevine off for now, so DRM sites report no Widevine in tandem. Chrome ships the CDM inside its app, so it offers Widevine there.

## Locale and languages

Pages format dates and numbers in the default `Intl` locale, which Chromium takes from its own locale. tandem ships only English strings, and Chromium cannot pick a locale it has no folder for, so until 2026-12-05 every page formatted as `en-US`: a British user saw 1/31/2026, and `Intl` said `en-US` while `navigator.language` said `en-GB`, a mismatch bot checks look for. Now the bundle keeps each language's folder with a link to the English strings, and the engine sets the locale from the first macOS language, resolved as Chrome resolves it (`languages.rs`). The languages pages see end with `en-US,en`, as Chrome's do, so an en-GB Mac sends `en-GB,en-US,en`, as Chrome does, where tandem sent `en-GB,en`.

## How much tandem looks like Chrome

Bot checks such as DataDome score how much a browser looks like the one it says it is. On 2026-12-04, NYT and Forbes showed tandem, and a human tab in tandem, a DataDome page while Chrome passed. Later Chrome was blocked too. To see what tandem does differently without visiting those sites again, a local echo server on 127.0.0.1 recorded the headers and what a page can read, from a human tab and an agent tab in tandem and from the suite's Chrome, on the same Mac.

Fixed, as plain tandem mistakes:

- The blocker stopped DataDome's and HUMAN's checks from running, so the sites behind them got no signals from the visitor. A likely part of the block pages, though on 2026-12-05 NYT and Forbes worked in tandem even before the fix. See Bot protection above.
- `Intl` formatted in `en-US` while `navigator.language` said `en-GB`. Bot checks compare the two, and pages showed US dates. See Locale and languages above.
- `navigator.languages` and `Accept-Language` were `en-GB, en`, where Chrome sends `en-GB, en-US, en`.
- Agent tabs said `document.hasFocus()` false until the agent first typed. They now emulate focus from the start, as the suite's Chrome does.
- Every human tab carried `window.__tandemMedia` and `window.__tandemPip`, and showed the source of the functions the media watcher replaced. See Known noise from tandem below.
- The suite's Chrome said `navigator.webdriver` true, so the baseline looked more automated than tandem. It now says false, as a person's Chrome does.

The same in both: the user agent format, `navigator.platform`, `vendor`, plugins, `window.chrome`, the WebGL renderer, screen, time zone, hardware concurrency, `webdriver` false, the `Sec-Fetch` headers and every other request header but the two below.

Still different, each needing a decision:

- **Brands.** tandem's client hints name `Chromium` 158 and a GREASE brand. Chrome's name `Google Chrome` 158 too. tandem must not claim to be Google Chrome. Since CEF 158 the versions match. On 2026-12-13 no site of 122 said tandem was unsupported, so the missing Chrome brand costs nothing seen yet. Adding a `tandem` brand, as Brave and Edge add theirs, is a choice to make.
- **Where `Accept-Language` sits.** Chrome sends it last, after `Accept-Encoding`. tandem sends it after `Accept`, before the `Sec-Fetch` headers, on every request, because CEF adds it in its own request layer. Some bot checks read header order. Only a CEF patch moves it.
- **Window size.** A human tab's `outerWidth` and `outerHeight` equal its inner size, since the page fills tandem's window, as in a full screen window. Chrome's outer height includes its toolbar. A tell for checks that look for headless browsers, and not one tandem can change without lying about its window.
- **Replaced functions.** The media watcher's replacements read as native code, but without their names, as `function () { [native code] }`. Making them exact means replacing `Function.prototype.toString`, which checks also look for.
- **Agent input.** The bot signals probe (`just bench-size --probe bench/probe/signals`) still flags how agents type and click: text arrives in one input event with no key presses, a click holds the button for 0 to 2 ms, and the first action comes within 100 ms of load. These are tandem's agent tools, not the browser, and affect only agent tabs.

## Bot detection pages

`just fingerprint` opens the public bot detection pages, CreepJS (`abrahamjuliot.github.io/creepjs`) and `bot.sannysoft.com`, and a probe page of our own (`bench/sites/fingerprint-probe.html`, served on 127.0.0.1), in six setups:

- **chrome**: stock Chrome, hidden and off screen, the site suite's switches. Each page opens in a background window, so Chrome never becomes the active app. No DevTools client touches the tab until the page has had time to finish.
- **tandem-human**: a human's tab in tandem, opened from the command line as a link from another app is. The agent takes it only to read it, after it settled.
- **tandem-agent**: an agent tab, opened and loaded through `execute`, with DevTools on from before the load, as in every agent task.
- **playwright**, **chrome-devtools** and **browser-use**: Playwright MCP, Chrome DevTools MCP and browser-use, each run as agentbench runs them (`bench/runner/src/run/harness.rs`, the same pins, a test keeps them in step), which is headless. Each opens the page with its own navigate tool and reads it with its own evaluate tool, which is what an agent told "open this page and report what it says" does. No model runs, so the run is free and repeatable.

Every browser runs in the background, and tandem and Chrome quit with SIGTERM. tandem runs with blocking on, as it ships. The script is `bench/sites/fingerprint.mjs`, the reader that runs in every page is `bench/sites/fingerprint-read.js`. It writes `target/fingerprint/<time>.md` and `.json`.

A full run takes 12 to 18 seconds. `just fingerprint --quick` reads only the probe page, visits no public page, and takes under 10 seconds, the bundle check included. Run the quick mode after a change that may alter what a page sees, and the full run before keeping a result.

How it is quick:

- Every setup runs at once, and every page in its own browser: a Chrome, a tandem or a tool's server per page. So no page shares a window or tab strip with another, and a public site gets one visit per setup, six at a time.
- A page is read when it says it is done and two readings in a row agree, not after a fixed wait. The reader sets `ready`: the probe sets `done` 4.2 s after its last check, sannysoft when its last results are in (a permission query, a broken image from another site and its fingerprint scan), and CreepJS when it draws its three scores. Chrome and the human tab must not see DevTools while a page loads, so their first read waits a set time per page (`QUIET_FIRST_READ`), well past the longest any page took in the other setups. If a page is not ready by then it is read again, and the run says so.
- Agent tabs open once the tools' browsers are up. A tool's browser launching while an agent tab opens can give the tab a screen with no menu bar, which CreepJS scores as `noTaskbar`.
- npx runs the pinned tools from its cache without asking the registry (`prefer-offline`). The pin is exact, so it is the same package.
- `scripts/release/bundle-shell-macos.sh` leaves a debug bundle in `target/bundle` alone when its inputs have not changed, about 0.5 s instead of 5.

The first version took about 8.5 minutes from start to exit: 4 minutes of fixed 12 s waits, one page after another, then 4 more as Node waited out the MCP client's unanswered timeouts.

The tools' own defaults are headed: Playwright MCP and Chrome DevTools MCP start a visible Chrome, and browser-use shows a window when a display exists. Those windows come to the front, so they were not run. `just fingerprint --headed --only playwright,chrome-devtools,browser-use` runs them, for the human to start when they are away from the Mac.

### 2026-12-06

Two runs, the same in all but one value. Kept as `bench/baselines/sites/2026-12-06-fingerprint.md`. tandem was a dev build of `25d28fc8` on `nightly/site-reliability-20261205`, Chromium 156.0.8078.100. Chrome was 158.0.8127.108. The tools were `@playwright/mcp@0.0.86`, `chrome-devtools-mcp@1.14.0` and `browser-use[cli]==1.0.9`, each on HeadlessChrome 158.

| Setup | CreepJS headless | CreepJS like headless | CreepJS stealth | sannysoft fails |
|---|---:|---:|---:|---|
| Chrome | 0% | 25% | 0% | none |
| tandem, human tab | 0% | 25% | 0% | none |
| tandem, agent tab | 0% | 25% | 0% | none |
| Playwright MCP | 67% | 44% | 0% | HeadlessChrome user agent |
| Chrome DevTools MCP | 100% | 31% | 0% | HeadlessChrome user agent, webdriver |
| browser-use | 100% | 31% | 0% | HeadlessChrome user agent, webdriver |

Chrome's 25% "like headless" is four checks every Chrome on a Mac trips (`hasKnownBgColor`, `noContentIndex`, `noContactsManager`, `noDownlinkMax`). tandem trips the same four and no others, in both kinds of tab. The headless tools add `HeadlessChrome` in the user agent, in a page and in a worker, and Chrome DevTools MCP and browser-use add `navigator.webdriver` true. Their screens are made up (1280 by 720, 3840 by 2160, 800 by 600) with no menu bar, and Playwright's page has no `prefers-color-scheme` of its own. The probe agrees with all of this.

What tandem raises that Chrome does not:

- **Agent tabs have no window size.** `outerWidth` and `outerHeight` are 0 in an agent tab, while the tab says it is visible and focused. An agent tab's page view is made when the agent opens it, but it goes into a window only when the human opens the tab (`open_agent_tab` in `crates/tandem-ui-mac/src/mac/controller/updates.rs`), and Chromium reads the outer size from the view's window. Chrome's own background tabs read 0 too, but say they are hidden. A visible page with no outer size is an old headless tell. CreepJS and sannysoft do not score it, and the headless tools show it too. The honest fix is to give an agent tab's view a real window while the human is not looking at it, such as an off screen holder the size of the window the tab belongs to. That is a change to how agent tabs draw, which has had frame timing trouble before, so it is a proposal, not done here.
- **A human tab opened at launch can read no window size either.** In one of two runs, the page loaded before its view was in the window, and read 0. It is the same cause, at launch only. A tab the human opens reads its window.
- **Brands and version**, as above: `Chromium` 156 and no `Google Chrome`. No page here scored it.
- The human tab's `document.hasFocus()` was false because the app was launched in the background, so its window was never key. That is true of the human's tandem too when they are in another app, and is not a flag.

What tandem does not raise: `navigator.webdriver` is false in both tabs, the user agent and client hints match each other and a worker's, plugins, `window.chrome`, codecs, the WebGL renderer, screen, languages and `Intl` locale are a real Mac's and match Chrome's.

DevTools side effects: tandem's agent tabs never turn on the `Runtime` domain, which leaks to a page through a console call that reads an error's stack. The probe checks for it, but that check fired nowhere, not even in the tools that turn `Runtime` on, so Chromium 156 and 158 no longer give it away this way. Agent tabs do turn on focus emulation (`Emulation.setFocusEmulationEnabled`) so key and text input reach a page in the background, as the site suite's Chrome does. A page reads that as a focused tab.

### Since the parallel run

The parallel run reads the same CreepJS scores, sannysoft results and probe values as the kept run, with two exceptions, both explained:

- **Chrome's `document.hasFocus()` is now false.** The first version opened Chrome's tab in the foreground, and Chrome made itself the active app, in front of the human's work, even when launched with `open -g -j`. Chrome now opens its pages in background windows and is never active, so its page has no focus, like tandem's human tab launched in the background. The site suite's Chrome (`bench/sites/chrome.mjs`) still opens a startup window, which makes Chrome the active app at launch.
- **The human tab's outer size** is the window's in most runs and 0 in some, the launch race described above.

Two more things the parallel runs showed, about tandem, kept out of the results by the run's design:

- Three agent tabs opened at once in one tandem can give one of them a 1024 by 768 view, not the window's size. Each agent page now gets its own app.
- An agent tab opened while other browsers launch can read a screen with no menu bar (`screen.availHeight` equals `screen.height`).

### Decisions for the human

- **Agent tabs say they are not automated.** Chrome sets `navigator.webdriver` true when DevTools or WebDriver drives it, and the W3C WebDriver spec means it for a browser under remote control. tandem drives agent tabs through in-process DevTools, which does not set it, so agent tabs say false. tandem hides nothing on purpose here: there is no code that clears it. But an agent tab is under remote control, so declaring it would be the plain reading of the spec. Declaring it would also get agent tabs blocked where the human's tabs are not, on the same profile. Options: keep false, as now; set it true in agent tabs (the `AutomationControlled` Blink feature, per tab, if CEF allows it); or tell sites through the site rules the human keeps. A site's terms that forbid automated access apply to an agent whatever this flag says.
- **The window size of agent tabs**, above. A real window, not a made up size.

### Possible claim

For the human to judge. Honest: "Agents work in tandem's real, visible browser, in your profile, so sites see the same browser you use. On CreepJS and bot.sannysoft.com, tandem's agent tabs score like Chrome. The headless setups agent tools run by default in agentbench show HeadlessChrome and, for two of them, navigator.webdriver." Not to claim: that tandem gets past bot detection, CAPTCHAs or a site's rules, or that it is undetectable. Agent input still reads as automated (see Agent input above), and the tools' headed modes, not yet measured, may score closer to Chrome. Measure those before comparing with them in public.

## Code

The runner is `tandem-agentbench sites`, in `bench/runner/src/sites/`. The pure parts have unit tests that need no network or CEF:

- `list.rs`: the site list.
- `observe.rs`: what a visit saw.
- `logscan.rs`: reading the app's log and sorting console errors.
- `verdict.rs`: works, degraded or broken.
- `diff.rs`: blocking on against off.
- `report.rs`: the JSON and the summary.
- `signals.rs`: what sites ask of the browser, tandem against Chrome: unsupported text, permissions and missing APIs.
- `runs.rs`: repeats, the verdict most runs got, and flaky sites.
- `regress.rs`: a run against a kept baseline.
- `local.rs`: the fixture server for local feature pages.
- `tailor.rs`: tailors approved in tandem's profile for a run.

`tandem.rs` and `chrome.mjs` each take a site's step and journey, then run the probe.

`tandem.rs` drives tandem and `chrome.rs` runs `bench/sites/chrome.mjs`, which drives Chrome over DevTools with Node 22.

To add a site, add it to `sites.toml` with selectors that show logged out, run `just site-compat --only <name> --chrome`, and check Chrome passes it. If Chrome fails it, the selectors are wrong.

## Results

Kept runs live in `bench/baselines/sites/`: `2026-12-04.md` and `2026-12-05.md` for the main list, `2026-12-05-features.md`, `-journeys.md` and `-wide.md` for the other suites, and `2026-12-13-everyday.md` for the everyday sites. The wide pass's JSON is kept gzipped. Judge a kept run again with `--from`, or compare a new run with it with `--baseline FILE`.

### 2026-12-13, everyday sites

The everyday list and the main list, in tandem with blocking on and in Chrome, one run each, then the sites that differed again with blocking off and two runs. 122 sites in all. PostHog had almost nothing to add: in 90 days, two `page_load_failed` timeouts and one refused connection, and no `missing_feature`.

| Category | Sites | What fails in tandem | Chrome | Likely cause |
|---|---|---|---|---|
| Video streaming | Netflix, Disney+, Prime Video, Max, Hulu, Apple TV, BBC iPlayer | Pages load, but no Widevine key system. Apple TV drew a blank page | Offers Widevine. Apple TV works | Widevine is kept out for now (`widevine.rs`). Apple TV: EasyPrivacy blocked the config it loads before it starts. Fixed |
| Music | Spotify, Apple Music, Deezer, YouTube Music, SoundCloud | No Widevine on Spotify, Apple Music and Deezer | Offers Widevine | Widevine kept out |
| Video meetings | Google Meet, Zoom, Zoom web client, Teams, Webex | The Zoom web client asks for notifications as it loads. The prompt hands the agent tab to the human, so it can't be read. Teams for work and Webex show nothing logged out | Zoom works, its ask refused. Teams and Webex the same | A prompt pauses the agent. Teams and Webex: the site's |
| Office and design | Google Docs, Sheets, Microsoft 365, Notion, Figma, Canva | Nothing | Works | |
| School and work sign-in | Google, Microsoft (2), Apple, Okta, Clever, Canvas, Google Classroom | Okta checks for the Okta Verify app on this Mac, and tandem refuses that local network access without asking | Same verdict. The probe can't see a local network prompt | tandem has no prompt for local network access |
| Banking | Chase, Bank of America, Wells Fargo, Citi, Capital One, American Express, Barclays, HSBC UK, PayPal, Wise, Stripe | Nothing | Works | |
| Shopping and checkout | Amazon and cart, Walmart and cart, Target and cart, Best Buy, Costco, AliExpress, Tesco, IKEA, eBay, Etsy, Apple bag, Allbirds cart | Nothing. eBay's and Etsy's selectors fail in both | Works | |
| Government | GOV.UK and its sign-in, NHS, USA.gov, IRS, Login.gov, SSA | Nothing | Works | |
| Maps | Google Maps, Apple Maps, Bing Maps, OpenStreetMap, Waze, Google Earth | Nothing | Works | |
| Airlines and booking | United, Delta, American, Ryanair, British Airways, Booking.com, Airbnb, Expedia, Google Flights | Nothing tandem-only for sure. American drew nothing in both browsers on one run and in tandem only on the next. Booking.com is flaky in both | Same, flaky | The site's, until a third run says otherwise |
| Every page | All | No `IdentityCredential`, the FedCM API behind "Sign in with Google" prompts | Has it | Off on purpose: CEF 158 crashed when a page asked for FedCM. CEF patch 0016 and `TANDEM_FEDCM=1` turn it on, with tandem's own account chooser (#488) |

No site said tandem was unsupported or out of date, and none did in Chrome. tandem sends the same user agent as Chrome 158. Its client hints name Chromium 158 without Google Chrome, and no site minded.

Widevine and VMP: tandem keeps the CDM out, so every DRM site gets no key system: Netflix, Spotify, Disney+, Prime Video, Max, Hulu, Apple TV, Apple Music and Deezer. With `TANDEM_WIDEVINE=1`, Spotify's and Netflix's licence servers refuse every request with 403, because tandem has no VMP signature (see [media.md](media.md)). Disney+, Prime Video, Max and Hulu ask for a licence only once you are signed in and playing, so a logged-out run can't confirm them. They likely fail the same way, since they are known to check VMP too.

Chrome failed some main list sites that tandem passed: Outlook, Teams, Amazon, PayPal and Instagram. Those are Chrome visits caught by bot checks or slow loads, and don't count for or against tandem.

### 2026-12-06, Vimeo plays again

The suites now use a Vimeo video served clear. In tandem and Chrome alike:

| Suite | tandem | Chrome |
|---|---|---|
| `vimeo`, blocking on and off | works, playing, ready state 4 | works |
| `vimeo-watch` journey | played to 2.5 s | played to 2.5 s |
| Local features, 25 cases with `mse-playback` | 25 work | 25 work |
| `just media-test --suite all` | 25 of 25, Vimeo played 5 s, 150 frames | |

A Vimeo video served only with Widevine stays a known limit, with Netflix and Spotify. We plan to apply to Google for a Widevine agreement in the future.

### 2026-12-06, the fast runner

The first run with every browser at once, on main with CEF 158, took 116 seconds for all three browsers.

| | Works | Degraded | Broken |
|---|---:|---:|---:|
| tandem, blocking on | 54 | 5 | 2 |
| tandem, blocking off | 55 | 4 | 2 |
| Chrome | 55 | 1 | 5 |

- **Netflix and Spotify**: no Widevine, since main keeps the CDM out. Their known limit, as for Vimeo videos served only with Widevine. We plan to apply for a Google agreement in the future.
- **Discord sign-in**: a navigation timeout under load. Visited again, it works.
- **Stack Overflow**: a Cloudflare check. Visited again, Chrome got it too, after many visits that day.
- **Vimeo**: the video loaded its metadata and `play()` never settled, in agent tabs, blocking on and off. Not CEF 158 and not agent tabs. Vimeo serves the suite's old video, 76979871, only encrypted, for Widevine and PlayReady, and tandem keeps the Widevine CDM out since the evening of 2026-12-05, after that day's runs. With no key system the player still appends the encrypted segments, so 6 seconds buffer and nothing decodes. `just media-test --suite all` passed because that suite turns Widevine on. With `TANDEM_WIDEVINE=1` the same agent tab plays it. The site suite, the `vimeo-watch` journey and media-test now use 22439234, which Vimeo serves clear, and the feature suite has `mse-playback`, a local stream played in the agent's tab. Fixed, see above.

The journeys took 51 seconds: 12 of 15 work in tandem, against 14 in Chrome. Vimeo is the case above, Stack Overflow the same bot check, and Bing's result page failed in Chrome too when visited again.

### 2026-12-05, overnight

In short: tandem now does as well as Chrome on every suite, except three sites of the wide pass that stalled under load and work when visited again.

| Suite | tandem | Chrome |
|---|---|---|
| Main list, 61 sites, 02:12 | 60 work, 1 degraded, 0 broken | 58 work, 1 degraded, 2 broken |
| Main list, blocking off, 02:12 | 60 work, 1 degraded, 0 broken | |
| Main list, 04:14, every fix in | 59 work, 1 degraded, 1 broken | 59 work, 1 degraded, 1 broken |
| Local features, 22 cases | 22 work | 22 work |
| Two cases added later: a popup with no click, permission states | 2 work | 2 work |
| The same, with a tailor on every page | 22 work | |
| The same, with extensions on | 22 work | |
| Journeys, 15 sites | 15 work | 15 work |
| Wide pass, 362 top sites | 225 work, 3 degraded, 134 broken | 226 work, 3 degraded, 133 broken |

Main list, against 2026-12-04 (`--baseline`): NYT, Forbes, Etsy and PayPal sign-in went from a bot check to working, in tandem, blocking off and Chrome alike, after hours with no visits. So the earlier checks were most likely this network's reputation after many visits, more than tandem. Bank of America works too, and three more runs of it, blocking on and off, all worked. Its "likely false positive" in the run was a shorter page variant, gone on the next runs. YouTube is still degraded in all three: the probe cannot start its player. Chrome alone was broken on Reddit and Stack Overflow, by bot checks.

NYT, Forbes and Etsy were visited once more with blocking on and the bot protection exceptions in: all three work.

The last main list run, at 04:14 with every fix in, is the kept `2026-12-05.md`. Against the 02:12 run, three verdicts moved, each a page still loading with almost no text when read: Stack Overflow in tandem with blocking on, eBay with blocking off, and Stack Overflow in Chrome, which went the other way. Chrome hit the same stall on Stack Overflow and the Daily Mail in the 02:12 run, so it is the sites' challenge pages reloading, not tandem. Visited again, blocking on and off, Stack Overflow, the Daily Mail and eBay all work. The suite marked the Daily Mail and Stack Overflow "likely false positive" in that run for the same stall. A rule worth adding later: a page still loading with no text should be visited again before it is judged.

Wide pass: 133 sites fail in both browsers, nearly all CDNs, APIs and DNS hosts with no page for a person. tandem was worse than Chrome on three: baidu.com, reg.ru and imdb.com showed a blank page still loading when read. This run had two browsers and builds going at once. Visited again in tandem, blocking on and off, all three work. reg.ru serves a script check page that reloads itself, and imdb.com redirects, so a busy machine can catch either mid load. Three sites tandem passed and Chrome did not were the same kind of timing. Twitter, f5.com and nginx.com were first marked degraded for errors that were Chromium's reports on their own headers, which the log scan now counts as the site's.

Features: every case passes in both, including popups that answer their opener across origins, a download read back, an upload read by the page, a service worker, OPFS, WebGL 2, WebGPU, Wasm with SIMD and Web Audio. WebRTC between two peers in a page failed once in tandem and passed in Chrome, since tandem's mDNS candidates did not resolve. That needs macOS's Local Network permission, so the case is kept apart, for the human to run.

Memory: every engine change ran `just mem-quick` before and after. Two runs of the base build gave 1277 and 1176 MB at 6 tabs, and the changes gave 1262 to 1316 MB, all inside that spread, with the browser, renderer and GPU processes flat.

### 2026-12-04, the first baseline

Kept runs live in `bench/baselines/sites/`. The first is `2026-12-04.md`, 61 sites in all three browsers. Six sites were visited again after a check was fixed, and those visits replace the first ones: `x` in all three, and `google-results`, `bing`, `duckduckgo`, `amazon` and `amazon-cart` in tandem.

| | Works | Degraded | Broken |
|---|---:|---:|---:|
| tandem, blocking on | 55 | 1 | 5 |
| tandem, blocking off | 55 | 1 | 5 |
| Chrome | 53 | 1 | 7 |

What works: search, mail, office, chat, social, video, most news, shopping and checkout pages, sign-in pages, maps, developer tools and AI chat apps all show what they should, in tandem as in Chrome. No renderer crashed and no page hung.

Blocking found no false positive. With blocking on, no site lost content, media or a form. What the hiding stylesheet hides on these sites is ads: Google's sponsored results (`#tads`), Bing's ad rows, DuckDuckGo's ad and product rows, and the sponsored rows in Amazon's cart. So no exception was needed. If one is, add it this way: a site turns blocking off for itself with `SitePermission::Ads`.

What does not work, and why:

- **NYT, Forbes, Etsy and PayPal sign-in**: a bot check page, DataDome or similar, in tandem and in Chrome alike in the kept run. Earlier the same evening, tandem got these checks while Chrome passed, and so did a human tab in tandem. Later, after the suite had visited them many times, Chrome got them too. So the network may have been rate limited by the suite itself. Check again from a fresh network: `just site-compat --chrome --only nytimes --only forbes --only etsy --only paypal-login`. If tandem still fails alone, compare its fingerprint with Chrome's. tandem's client hints name only Chromium 156, with no Google Chrome brand, against Chrome 158, and its `navigator.languages` is `en-GB, en` against Chrome's `en-GB, en-US, en`.
- **Bank of America**: its sign-in fields did not show in either tandem run, but did in Chrome. Run again alone, it works in tandem. Treat it as flaky until it fails twice.
- **YouTube**: the player loads, but a muted video did not move in 4 seconds, in tandem or in Chrome. The probe cannot start YouTube's player, so this is the probe's limit, not tandem's.
- **Spotify and Netflix**: no Widevine, since tandem keeps it off for now. Both carry it as a known limit. See Widevine in [licenses](licenses.md).

## Fixed along the way

On 2026-12-05, each in its own pull request into `nightly/site-reliability-20261205`:

- **Pages formatted dates and numbers in `en-US` for everyone** (#274). Chromium's locale fell back to `en-US`, since the bundle kept only English strings, so `Intl` and `toLocaleString` ignored the macOS language. See Locale and languages.
- **The page languages lacked `en-US`** (#275), unlike Chrome's.
- **Agent tabs said they had no focus** until the agent typed (#276).
- **The media watcher ran in sandboxed frames and named itself on every page** (#279). See Known noise from tandem.
- **The blocker stopped bot protection checks** (#284). See Bot protection. A decision for the human.
- **Release bundles failed** in `licenses_page.py`, which read `source.json` as a Rust report (#272).
- **Bench, media test and agent check apps showed a window** (#267, #280). They launch hidden now.
- **The Chrome baseline said `navigator.webdriver` true** (#273), so it looked more automated than tandem.

On 2026-12-04:

- **Agent navigation on YouTube took 30 seconds and timed out.** YouTube's script starts a second document (`&themeRefresh=1`) before the first one loads. An agent's `navigate` waited for the first document's `load`, which never comes. It now follows a document the page starts in its place (`agent/navigation.rs`, `replaced_by`). YouTube went from a 30 second timeout to about 3 seconds. Any site that replaces its document before load gains the same. This was agents only. The human's tabs never waited on it.
- **The engine can log console errors and blocked requests.** `tandem::console` at debug logs each console error with its source. `tandem::adblock` at trace now logs the blocked address. Both are off by default.

## Known noise from tandem

Until 2026-12-05 the browser ran tandem's media watcher in every frame when it loaded, so a sandboxed frame that may not run script refused it and logged "Blocked script execution in 'about:blank'". On a test page with one sandboxed frame, that was 3 lines. The renderer now runs the watcher as each frame's script context is made, as the passkey shim and page timing do, and a frame that may not run script makes no context, so nothing asks it. The watcher also no longer adds `window.__tandemMedia` and `window.__tandemPip` to every page, and what it replaces, such as `HTMLMediaElement.prototype.play`, still reads as native code.

The first baseline put "Blocked script execution" on 12 sites down to the watcher. Most of those lines name the site's own script as their source, such as YouTube's player or Cloudflare's challenge, which writes to a sandboxed frame of its own. They are the site's, and the suite now counts them so.
