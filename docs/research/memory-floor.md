# The memory floor

How low tandem's memory can go in everyday use, how far it sits above that today, and what is left to win. First worked out on December 15 2026.

## The idea

Quiet tabs unload, so memory no longer grows with the tab count. What is left is a fixed cost, the page in front, and the few tabs kept live on purpose:

```text
floor = fixed base + the page in front + tabs kept live
```

- The fixed base is the browser process, the GPU process, Chromium's utility services and an empty renderer.
- Tabs kept live are the tab left last, pinned tabs, Essentials, and tabs with sound, a call or unsent input.
- An unloaded tab costs a few KB. The 4 MB per tab in [one live page](instant-everything/one-live-page.md) was memory left over from loading the tabs, not memory each tab holds.

## The floor

The lowest each role has measured, with one light page loaded. MB of physical footprint, as Activity Monitor shows it.

| Role | Floor | Where it comes from |
| --- | --- | --- |
| Browser | 77 | `just mem-quick` with front relief, December 14 2026 |
| GPU | 115 | ANGLE's base, about 75, plus the front page's tiles, about 40. [Overnight memory round](../performance.md#overnight-memory-round-december-14-2026) |
| Utility | 21 | `just mem-quick`, December 14 2026 |
| Renderer | 73 | An empty renderer, about 13 as in Chrome since the framework links at launch ([instant memory](instant-memory.md)), plus a light page, about 60 |
| Total | 286 | |

The parts come from different runs, so the total is an estimate. Tile memory grows with the window. The fixed base without a page is about 185 MB. Going below it means changing what Chromium runs, not tandem.

The numbers live in `crates/tandem-memory/src/history/floor.rs`. Change them only with a measurement, and change this table with them.

## Where we are

`just mem-history` prints the floor next to the history it reads:

```text
  against the floor, one page loaded, normal pressure (7019 min, quiet is the lowest tenth)
                floor    quiet  typical      gap
  browser       77 MB   149 MB   150 MB   +72 MB
  gpu          115 MB   123 MB    96 MB    +8 MB
  utility       21 MB    61 MB    60 MB   +40 MB
  renderer      73 MB    74 MB   256 MB    +1 MB
  total        286 MB   407 MB   589 MB  +121 MB
```

That is the everyday app, December 4 to 15 2026, release 0.2.x. Only minutes with one page loaded under normal pressure count. More pages add whole pages, and under pressure macOS compresses memory, which lowers every number. Quiet is the median of the lowest tenth of those minutes by total. Typical is the median of all of them. Each column is a median per role, so the roles need not add up to the total.

With two pages loaded, the median total was 784 MB. The tab left last is kept live by design, so a return is instant.

The quiet renderer already sits at the floor. The gap is all fixed cost: the browser process and the utility services.

## What is left to win

Ranked by what each could give back in everyday use. Estimates, from the gaps above and from the everyday history.

### 1. Browser process, 70 to 110 MB

149 MB quiet against 77 MB in the bench once front relief runs. Relief has been on since 0.2.5, yet everyday readings stay at 150 to 195 MB. Either relief does not fire in real use, or the everyday profile holds what fixtures do not: history, passwords, extensions, icons and the session.

Next: log each relief to the memory history with the browser's size before and after. Then compare `vmmap -summary` of the everyday browser process with a fresh profile's.

### 2. The extra renderer, about 40 MB on average

A page renderer beyond the loaded tabs shows in about 30% of minutes, 38 MB on average and up to 197 MB. One lived 24 hours with no site recorded. Same-site duplicates showed for two sites. The likely causes are a hover prerender kept while its tab is hidden, a site worker, or a page whose `tandem.pid?` answer never came.

Next: a background run that names it, then close or share it.

Finding, December 15 2026. Most of it is a closed or unloaded tab's renderer that a shared worker keeps alive.

- In the history, renderers of 20 MB or more with no site recorded made up the extra in nearly every minute it showed. 60% of those minutes were processes that last ran a github.com page: 14 episodes, 129 MB mean, the longest 48 hours. GitHub runs its live updates in a `SharedWorker`. 39% were renderers never seen with a site: 223 episodes, 59 MB mean, mostly short. One has lived 24 hours at 166 to 184 MB and is still running.
- A background run reproduced it with the release app and a fixture: two tabs of one site share a `SharedWorker`, then the tab that started it closes. Its renderer stayed alive with no frames, at 518 MB before the close, 190 MB 10 s after and 92 MB 23 s after (RSS, one run). A tab of the same page without the worker, closed at the same time, ended its renderer within 3 s.
- The process ends only when the site's last tab goes. Ending it sooner would break the worker for the other tabs.
- With a dev bundle and DevTools, the leftover held only the `shared_worker`. Its footprint fell from 376 MB to 30 MB within 20 s by itself, one run. Neither a moderate nor a critical memory pressure notification moved it after that. So the fixture's leftover is cheap, and pressure is not the fix.
- Signed out, github.com starts no shared worker, and a closed GitHub tab's renderer ended at once. The everyday leftovers at about 130 MB come from signed-in GitHub. That run can't be done on a temp profile. What holds the extra 100 MB, the worker's heap or the closed page's leftover, is still open. Measured next in the everyday app through agent tabs, signed in, one run each. GitHub's own worker script was started under a probe name from a GitHub page, with a second GitHub tab connected, and then the first tab was closed. Its renderer stayed alive at 132 MB, then 100 MB after 40 s, and held there. With `github.com/robots.txt` as the creator instead, the same worker left 39 MB. So the worker costs about 25 MB over an empty renderer, and about 60 MB is the closed GitHub page's memory, which never comes back while the worker lives.
- Chromium starts a shared worker in its creator's renderer, through the creator's SiteInstance. CEF patch 0019 adds `--tandem-shared-worker-process`, which gives the worker a SiteInstance of its own, as Chromium already does for a cross-origin-isolated creator. `TANDEM_SHARED_WORKER_PROCESS`, on by default, passes it.
- Fixture A/B on a dev bundle, one run each, footprint. Off: the closed tab's renderer stayed alive at 33 MB with the worker in it. On: the closed tab's renderer ended within 2 s, the worker ran in its own 14 MB renderer and still answered the other tab. While both tabs were open, on cost one more renderer of about 15 MB.
- Signed-in GitHub on a dev bundle with the patch, one run each, footprint: two GitHub tabs, then the first closed. Off: the closed tab's renderer stayed alive, 158 MB falling to 108 MB after 45 s. On: it ended within 2 s, and GitHub's worker ran in its own 15 MB renderer and was still there after the close. Renderers after the close came to 272 MB off and 179 MB on, about 93 MB back per closed GitHub tab, at 15 MB more while both tabs were open.

### 3. Utility services, about 40 MB

61 MB everyday against 21 MB in the bench. Nobody has broken it down yet.

Next: `just mem -p` on the everyday app names each service and its peak. Compare with a fresh profile.

### 4. GPU after heavy pages, 40 to 60 MB on average

The quiet GPU process is near its floor. Its mean is higher, 109 to 156 MB, since peaks of up to 1.2 GB after video take a long time to come back down. This lowers the average, not the floor.

Next: follow the GPU process after a video tab unloads, and see whether a relief or a frame cull gives the peak back sooner.

### 5. The page in front, site by site

This is the part people choose. Everyday renderer medians: 147 MB for a code host, 268 MB for search, about 420 MB for a chat app and 465 MB for a video site. Relief barely moves a renderer, and only unloading frees its script heap and DOM. Any win here is per site, from blocking, video release and decode limits.

## Working target

About 300 MB in quiet use with a light page in front, whatever the tab count, from 407 MB today. The first three items make up nearly all of it. The typical total would fall from about 590 MB toward 450 MB, with the page in front setting the rest.

## Keep in mind

- One person's use. A fresh profile reads lower than a lived-in one, and other people's sites differ. Check any public claim with `just mem-bench`.
- Not yet run: `just mem-quick` on one light page, which measures the fixed base on its own and shows whether relief holds the browser near 77 MB.
