# Safe renderer sharing

A follow-up to one renderer per site (PR #412), 2026-12-08. Branch `t3/safe-renderer-sharing`.

Goal: the memory `--process-per-site` saved, without its two risks. It has no cap, so a crash, an out of memory kill or the hung page sheet's End takes every tab of a site. And one busy tab stalls all the site's other tabs, the one in front included.

## Answer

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

## Not done

- **Private windows and profiles in the app.** By the source only.
- **A human tab with DevTools open.** The DevTools window does not go through CEF's controller, so it does not mark the tab. Pausing in the debugger then pauses the tabs that share its process. Chrome behaves the same for its search result tabs.
- **Choosing a quieter process for the tab in front.** A patch could keep a tab shown at once out of a process whose main thread is busy right then. Left for when the lag shows up in use.
- **Shipping 0011.** The human's call. With the patch built and the flag off, nothing changes.
