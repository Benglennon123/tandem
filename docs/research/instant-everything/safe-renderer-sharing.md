# Safe renderer sharing

A follow-up to one renderer per site (PR #412), 2026-12-08. Branch `t3/safe-renderer-sharing`.

Goal: the memory `--process-per-site` saved, without its two risks. It has no cap, so a crash, an out of memory kill or the hung page sheet's End takes every tab of a site. And one busy tab stalls all the site's other tabs, the one in front included.

## Answer

Update, later the same day: both costs below are gone, with the saving kept. See [Without the two costs](#without-the-two-costs).

Update, after one live page went on in #423: the saving no longer lasts. It holds only while background tabs wait out the 120 s before they unload, and over a day it is about 2%. Leave the flag off. See [With one live page on](#with-one-live-page-on).

Chromium's capped mode now works in tandem, behind `TANDEM_SHARE_RENDERERS`, off. It needs CEF patch 0011. Up to 3 tabs of one site share a renderer process while it stays under 2 GB. An agent's tab never shares with the human's.

- Memory, 20 tabs on 10 sites: -251 MB (-11%), 24 renderers to 14. The same as uncapped `--process-per-site` last night.
- Memory, 20 tabs on 20 sites: nothing can share, and the change is within the noise.
- A crash or End reaches at most 3 tabs. The hung page sheet names the other tabs it reloads.
- The cost: a busy background tab of the same site adds input lag to the tab in front, when they share. A tab of another site never does.

- `just instant-bench`, display on: -133 MB (-15%) at the end, -81 MB at the peak. Speed is level overall. Link clicks under 50 ms fell 17 points in every round, and the same link clicked again rose 33 points.

## Speed

`just instant-bench --rounds 3 --ab "" "TANDEM_SHARE_RENDERERS=1"`, release bundle, default phases. The display was on, so frame timings hold. Results in `bench/baselines/instant/20261208-share-renderers.json`.

| | A, off | B, on |
| --- | --- | --- |
| Memory at the end, median (range) | 885 MB (883 to 886) | 753 MB (738 to 782) |
| Peak | 885 MB | 805 MB |
| CPU | 16.4 s | 15.9 s |
| Prerendered, shown, wasted | 21, 18, 3 | 25, 18, 7 |

B minus A, median over 3 rounds (range):

| | p50 | Under 50 ms |
| --- | --- | --- |
| All | +0 ms (-7 to +4) | +0 pts (+0 to +2) |
| Link click | -3 ms (-8 to +24) | -17 pts (-33 to -17) |
| Back, forward | +1 ms, -1 ms | +0 |
| Link again | -21 ms (-21 to -17) | +33 pts (+17 to +33) |
| Typed | -3 ms (-26 to +17) | +0 |
| Typed revisit | -4 ms (-7 to +16) | +0 |
| Typed again | -2 ms (-6 to +6) | +0 (-25 to +25) |
| Tab return, unloaded return | +2 ms, +1 ms | +0 |

Memory: -133 MB (-147 to -101) at the end, nearly all renderers (-130 MB). Each site has one tab here, so the saving comes from pages loaded ahead in hidden tabs and prerendered pages, which now join their site's process. Last night's uncapped switch saved 111 MB.

Speed: level, with one cost and one gain that both repeat in every round. A first link click under 50 ms fell 17 points, from 67% to 44%, with p50 the same. The page loaded ahead for it now runs on the main thread of the page the human is on, so both share it as the click lands. The same link clicked again rose 33 points. That fits the shared process being warm already. More prerendered pages went unused, 7 against 3. Not broken down tonight.

## Why it never acted before

`ProcessPerSiteUpToMainFrameThreshold` is on by default. Four gates kept it off in tandem. One more showed up while measuring.

1. `ProcessPerSiteForDSE` limits it to the default search engine. The flag turns it off.
2. Once DevTools has attached anywhere, it is off for the run (`WasEverAttachedToAnyFrame`).
3. A process is never reused when any of its frames has a DevTools host. A host is not a session. `RenderFrameDevToolsAgentHost` holds a reference to itself until its frame goes, so any target listing (`/json/list`, `Target.getTargets`) or `/json/new` makes every tab's frame unshareable for good. So did tandem's memory relief, which sent a protocol message through whichever tab came first.
4. Localhost and IP sites never share. The flag turns on `MainFrameProcessReuseAllowIPAndLocalhost`.
5. A tab tandem opens with an address commits its first page in the empty process it was made with. Chromium only applies the reuse policy to a new SiteInstance, and the first page takes the tab's unassigned one. Chrome has the same gap. `PreferWarmRendererProcess`, on by default on Android only, moves the first page to a process of its site when one has room. The flag turns it on. Without it the first memory run shared nothing, 24 renderers in every arm.

Detaching DevTools after a frame capture (option a) was not needed and would not have been enough. Patch 0007 already captures frames without a session. Gate 3 counts hosts, not sessions, and an agent's tab would still have joined a human's process, since Chromium checks only the process it joins, not the tab that joins.

## CEF patch 0011

`scripts/release/cef-patches/0011-share-renderers-between-a-sites-tabs.patch`, four files, behind the feature `TandemProcessReuse`, off.

- CEF's DevTools controller marks a tab the first time it sends a protocol message for it. Every agent tab gets one before its first page, since an agent tab opens at `about:blank` and loads through `Page.navigate`. `Tandem.*` methods (frame capture, discard) never mark.
- A marked tab, or a popup it opened, never joins another tab's process. No tab joins a process that holds a marked tab.
- Those two replace gates 2 and 3. DevTools hosts made by the benches, a remote debugging client or a listing no longer count.
- `Tandem.relieveMemory` sends the moderate memory pressure notification without a session. The engine uses it when the flag is on, so freeing caches marks no tab.

Built on the APFS image into `/Volumes/cef-build/install-renderer-share`, never the shared CEF: 7 minutes, then 3 for the relief method. Bundled with `CEF_PATH=/Volumes/cef-build/install-renderer-share just bundle-shell --release`.

## Safety

`TANDEM_SHARE_RENDERERS=1 node scripts/check/renderer-share-check.mjs target/bundle/tandem-shell.app`, release bundle, background launch. Sites are real names through a local proxy. Off is the same build with the flag off.

| Check | Off | On, cap 3 |
| --- | --- | --- |
| Renderers for 4 tabs of `a.test` | +5 (one each, plus a spare) | +3 (a1 to a3 share, a4 alone, plus a spare) |
| A 2nd `b.test` tab | +1 | +0, joins the first |
| Crash a1 | a2, a3, a4, b1 answer | a2 and a3 crash with it. a4 and b1 answer |
| Agent opens `d.test/agent` through MCP, with a lone human `d.test` tab that has room | +1 | +1, its own process |
| Crash the agent's tab | human `d.test` tab answers | human `d.test` tab answers |
| Key lag in front, same-site tab idle | p50 0, p95 1 ms | p50 0, p95 1 ms |
| Key lag in front, same-site background tab busy in 50 ms tasks | p50 0, p95 1, max 1 ms | p50 27, p95 48, max 50 ms |
| Same-site background tab stuck 6 s | front tab answers in 1 ms | front tab: no answer in 4 s. Other site: 1 ms |

The same checks on `*.localhost` names, as the fixtures use, gave the same crash result. Launch URLs, which tandem opens itself, shared 4 tabs of a site into 2 processes, against 4 off.

How each rule holds:

- **Cap.** At most 3 pages a process, back/forward cached and prerendered ones included, and only while the process plus one more page stays under 2 GB. Cap 3 gives all of the 251 MB. Cap 2 gives 84% of it.
- **Crash and End reach.** At most 3 tabs, never the whole site. `embed/hang.rs` ends a hung page through Chromium's `terminate`, which ends the process. The sheet now says "1 other tab of this site reloads with it." or "2 other tabs…", from which tabs' main frames answered from the same process (`renderer_sites`). When the human chooses Reload, those tabs load again too, rather than showing "Something outside tandem ended it".
- **Agents.** Kept out both ways by the mark. A tab an agent takes over from the human is marked from then on, so nothing new joins it, but tabs already sharing with it stay until they navigate. A human tab given back keeps its mark. Both only lose sharing.
- **Busy tab in front.** Not avoided. Chromium chooses the process as the page loads, before anyone knows which tab will be busy, and keeping visible tabs out would undo most of the saving. With cap 3 the tab in front shares with at most 2 others. A background tab that runs nonstop is rare: hidden pages have their timers throttled, and the probe needed a `MessageChannel` loop to stay busy. The cost when it happens is up to one task's length of extra lag: 27 ms p50, 48 ms p95 with 50 ms tasks. A stuck neighbour makes the front tab look hung, and the sheet then says the neighbour reloads with it.
- **Site isolation.** Holds. `b.test` never joined `a.test` in any row. Chromium keys the shared process by site within one browser context, so private windows and other profiles, each with their own context, never share with the main one. Not checked in the app.

`just responsiveness-bench` was not run. It opens one tab per site and has no way to keep a busy same-site tab in the background, so it would not see this cost. The probe measures it directly.

## Memory

`just mem-tabs 20 --runs 2` with three variants, `ProcessPerSiteMainFrameThreshold` 2, 3 and 4, each with `TANDEM_SHARE_RENDERERS=1`. Release bundle on CEF with patch 0011, M4 Pro, 24 GB.

| Session | Arm | 20 tabs, median (range) | Peak | Renderers | Renderer MB |
| --- | --- | --- | --- | --- | --- |
| Same site | off | 2304 MB (2297 to 2311) | 3390 MB | 24 | 1078 |
| Same site | cap 2 | 2093 MB (2073 to 2112), -211 MB, -9% | 3096 MB | 16 | 906 |
| Same site | cap 3 | 2053 MB (2043 to 2063), -251 MB, -11% | 3046 MB | 14 | 862 |
| Same site | cap 4 | 2022 MB (2005 to 2039), -282 MB, -12% | 3025 MB | 14 | 854 |
| Own sites | off | 2312 MB (2296 to 2329) | 3426 MB | 24 | 1079 |
| Own sites | cap 2 | 2297 MB (2286 to 2308), -16 MB | 3175 MB | 24 | 1073 |
| Own sites | cap 3 | 2333 MB (2293 to 2372), +20 MB | 3403 MB | 24 | 1097 |
| Own sites | cap 4 | 2371 MB (2300 to 2443), +59 MB | 3368 MB | 24 | 1129 |

Results in `bench/baselines/memory/20261208-share-renderers-same-site.json` and `-own-sites.json`.

On the usual session nothing shares, with 24 renderers in every arm, so the switch changes no process. Cap 3's range covers the baseline's. Cap 4 read higher in one of its two runs. Last night's +85 MB with `--process-per-site` did not come back at cap 2 or 3. That switch changes more than reuse: it sends every navigation of a site to one process, prerenders and loads ahead included.

Cap 3 is the default for the flag: all of the saving for one more tab in reach of a crash than cap 2. Cap 4 saves 31 MB more on this session and reaches 4 tabs. A cap given in `TANDEM_CHROMIUM_SWITCHES` wins over the flag's.

## Without the two costs

A follow-up, 2026-12-08, branch `t3/share-renderers-no-lag`. Goal: keep the saving, lose the typing lag and the slower first clicks.

### What changed

- **Prerendered pages never share.** Patch 0011's reuse check also skips a prerender frame tree. The page loaded for a click lays out on a main thread of its own, as before #418. After the click it stays in that process until its next navigation. One line in `UpdateProcessReusePolicyForMainFrame`.
- **Hidden neighbours freeze.** While a page is shown, the hidden human pages in its renderer process are frozen. They run no task until they are shown, or no shown page shares their process. Chromium lets a page run again when it is shown. `share_renderers::quiet` decides and `embed::quiet_neighbours` sends `Tandem.freeze`, a new method in patch 0011 that calls `WebContents::SetPageFrozen` without a DevTools session, so it marks no tab. It runs again on every show, hide, agent hold, close and page load.
- **Exempt from freezing.** Pages an agent holds, pages loading ahead, and pages that held unsent input when they left the screen, on the tandem side. In the patch, as Chrome's freezing policy: a page that is audible, has an audio stream even silent, captures media or is captured, holds a USB, Bluetooth, HID or serial device, holds a web lock, or has a WebRTC connection. IndexedDB is handled by Chromium itself, which lets a frozen page that blocks another give way.

Leads (b) and (c), moving the front tab out or sharing only between hidden tabs, were not built. Freezing removes the lag whatever the order the tabs opened in, and neither of them could: any tabs that share will one day have one in front.

### Results

Release bundle on CEF with the new 0011, built in `/Volumes/cef-build/install-share-quiet`. Display on throughout.

| Bar | Off | On, #418 | On, now |
| --- | --- | --- | --- |
| Key lag in front, same-site hidden tab busy in 50 ms tasks | p50 0, p95 1 ms | p50 27, p95 48 ms | p50 0, p95 1 ms |
| The same, the tab busy before it left the screen | p50 0, p95 0 ms | not measured | p50 0, p95 1 ms |
| Link clicks under 50 ms, B minus A, median of 3 rounds | | -17 pts (-33 to -17) | +0 pts (-17 to +0) |
| Link again under 50 ms | | +33 pts | +0 pts |
| Memory, 20 tabs on 10 sites (`session-same-site.txt`, 2 runs) | 2286 MB, 24 renderers | -251 MB | 2040 MB, -246 MB (-11%), 14 renderers |
| Memory, `just instant-bench` at the end | 904 MB | -133 MB | -16 MB (-70 to +10) |
| Crash of a1 | others answer | a2, a3 go | a2, a3 go, a4 and b1 answer |
| Agent tab on a site with room | +1 renderer | +1 | +1, crashing it leaves the human tab |

Results in `bench/baselines/instant/20261208-share-renderers-quiet.json` and `bench/baselines/memory/20261208-share-renderers-quiet-same-site.json`.

Every other instant-bench row stayed within a few ms. Pooled link clicks under 50 ms were 72% off and 67% on, one click in 18. One round of three read -17 points, the other two 0.

The instant-bench saving was nearly all prerendered pages, which no longer share. Each site has one tab there, so nothing else can share. The same-site session, where tabs of a site share, keeps its saving.

### How it was measured

`scripts/check/renderer-share-check.mjs` now opens the lag tabs from the command bar through `TANDEM_INSTANT_DRIVER`, so tandem shows and hides them as it does the human's. Tabs from `/json/new` skip the chrome, so they are never shown or hidden and never freeze. Each page logs its `freeze` and `resume` events: the busy hidden tab logs `freeze`, then `resume` when it is shown again, and runs at once. A 2 s script in the hidden tab still delays the shown one by 1.8 s, so the two do share a main thread. DevTools' `Runtime.evaluate` runs in a frozen page, which no page's own code can do.

### What freezing costs

- **Notifications.** A frozen page gets no messages until it runs again. It is only frozen while a page of its own site is shown in the same process, and that page usually gets the same mail or chat. Two accounts or two Slack workspaces on one site are the case that loses: the hidden one's notifications wait until the human leaves the shown one. Not measured on real Gmail or Slack.
- **A page already in a long task.** Freezing lands between tasks. A page stuck in one task, as the 6 s probe, still holds the thread, and the hung page sheet still names the tabs that reload with it.
- **Timers.** A frozen page's timers fire when it runs again, as after Chrome's own freezing.
- Memory is unchanged by freezing.

### Recommendation

The four bars hold. Turning `TANDEM_SHARE_RENDERERS` on is the human's call. The open risk is two accounts of one site, where the hidden one's notifications wait while the other is in front. A real Gmail and Slack check would settle it.

## With one live page on

A follow-up, 2026-12-08, after #423. Branch `t3/share-renderers-after-one-live-page`. The question: is sharing still worth turning on, now that quiet background tabs unload after 120 s and take their renderers with them?

Every arm runs main's defaults: picture book, ghost history, one live page and discard keeps history all on. Only `TANDEM_SHARE_RENDERERS` differs. Release bundle on the shared CEF, which has #422's patch 0011. M4 Pro, 24 GB, display on.

### Memory at 20 tabs

`just mem-tabs 20 --pages <session> --hold 30 --idle 3 --runs 2 --fixtures-cacheable`. The 20 tabs mark is 60 s after the first tab opens, so every background tab is still inside its 120 s and live. The idle mark is 3 minutes later, when every background tab but the one left last has unloaded. `--fixtures-cacheable` is needed, or no tab has a picture and none unloads.

| Session | Mark | Off | On | On minus off |
| --- | --- | --- | --- | --- |
| Same site | 20 tabs, inside 120 s | 2306 MB, 24 renderers | 2089 MB, 15 renderers | -217 MB, -9% |
| Same site | idle 3 min, unloaded | 924 MB, 5 renderers | 963 MB, 4 renderers | +39 MB, +4% |
| Own sites | 20 tabs, inside 120 s | 2339 MB, 24 renderers | 2289 MB, 24 renderers | -50 MB, noise |
| Own sites | idle 3 min, unloaded | 924 MB, 5 renderers | 922 MB, 5 renderers | -2 MB |

Ranges over 2 runs: same site off 2289 to 2323 and 921 to 927, on 2082 to 2097 and 959 to 967. Own sites off 2336 to 2341 and 919 to 930, on 2268 to 2309 and 920 to 925. On own sites nothing shares, 24 renderers in both arms, so its -50 MB is not sharing.

Inside the 120 s, the saving is the one #422 measured. Once the tabs unload it turns into a small cost. One renderer fewer, but the shared wiki process that stays holds 110 MB against 67 MB off. A process that hosted three pages keeps some of their heap after two of them go.

### A day

`tandem-membench --day --runs 2 --fixtures-cacheable`, seed 1, 30 times faster.

| | Mean | p95 | Idle unloads | Returns to an unloaded tab | Wait, median / p90 | Back steps missed |
| --- | --- | --- | --- | --- | --- | --- |
| off | 781 MB | 1249 MB | 34.5 | 26 | 172 / 207 ms | 3 of 17 |
| on | 766 MB | 1228 MB | 36 | 26 | 164 / 194 ms | 3 of 17 |

-15 MB mean, -2%. The day keeps only a few tabs open at once and most unload, so little is left to share.

### Speed

`just instant-bench --rounds 3 --ab "" "TANDEM_SHARE_RENDERERS=1"`. Level. Link click under 50 ms +17 pts (+0 to +50), typed p50 -13 ms, every other row within a few ms. Memory at the end +10 MB (+6 to +59), as in #422, since each site has one tab there.

Results in `bench/baselines/memory/20261208-share-renderers-one-live-page-same-site.json`, `-own-sites.json`, `-day.json`, and `bench/baselines/instant/20261208-share-renderers-one-live-page.json`.

### Recommendation

Leave `TANDEM_SHARE_RENDERERS` off. With one live page, its saving only lasts the 120 s a background tab waits, and turns into +39 MB once tabs unload. A day saves 15 MB. That does not pay for the two-account cost: a hidden Gmail or Slack of the same site, frozen while the other is in front, gets its notifications late.

What would change this:

- **One live page off.** A human who turns it off, or a later default change, brings back the full -246 MB.
- **Tabs that never unload.** Pinned tabs, Essentials, calls and pages with unsent input stay live. A human who pins many tabs of one site, such as several docs or project tabs, would save again. Not measured: mem-tabs pins nothing.
- **A smaller Mac.** On 8 GB, memory pressure unloads sooner anyway, so the window where sharing helps likely shrinks further. Not measured.
- **A longer `SOON_AFTER`.** Each minute the hold grows, sharing saves for longer.

The patch and flag cost nothing while off, so keep them for those cases.

## Not done

- **Private windows and profiles in the app.** By the source only.
- **A human tab with DevTools open.** The DevTools window does not go through CEF's controller, so it does not mark the tab. Pausing in the debugger then pauses the tabs that share its process. Chrome behaves the same for its search result tabs.
- **Shipping 0011.** The human's call. With the patch built and the flag off, nothing changes.
