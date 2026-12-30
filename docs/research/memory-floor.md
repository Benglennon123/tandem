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

149 MB quiet against 77 MB in the bench once front relief runs. Relief has been on since 0.2.5, yet everyday readings stay at 150 to 195 MB. Relief does fire in real use. It frees only blobs, which the fixtures make and real pages mostly do not. See [what a relief frees](../performance.md#what-a-relief-frees-december-21-2026).

Each relief, front or background, now leaves a note in the memory history with the browser's and the total size just before and 5 s after. `just mem-history` prints their medians under "cache reliefs".

What we found on December 15 2026, 1 run per variant, the shipped 0.2.5 app in the background on a temp profile with one data: page:

| Profile | Browser before relief | 5 s after the background relief |
| --- | --- | --- |
| Fresh | 60 MB | 55 MB |
| Lived-in, without the session | 96 MB | 90 MB |
| Only the everyday Chromium folder | 95 MB | 88 MB |

- Relief freed about 5 MB of the browser process here. In the everyday history the browser almost never drops between minutes: one drop of 20 MB or more in about 5,200 minutes, December 12 to 15. Whether or not relief fires there, it cannot close a 70 MB gap.
- The lived-in profile adds about 35 MB, all of it in PartitionAlloc (`vmmap` region "App-Specific Tag 14"). Chromium's malloc shim sends Rust allocations there too, so `vmmap` cannot tell them apart. The bisect can: the everyday Chromium folder on its own adds 33 MB, and tandem's own files (history, icons, site rules, extensions) about 2 MB.
- That folder holds 235 MB of service worker data, 41 MB of shared dictionaries, 41 MB of blob storage, 35 MB of IndexedDB, a 106 KB `Preferences` and Chromium's own `History`, next to tandem's. Which of them the browser process keeps in memory is not yet known.
- The rest of the everyday gap, about 55 MB over the lived-in run's 90 MB, is the session and the pages people use.

#### The bisect, December 21 2026

A release dev bundle of main (0f8c5592, CEF 158) in the background, one data: page, a clone of the everyday Chromium folder (`cp -c`, the source never opened for writing). One run per variant. The browser process at the background relief, two minutes in:

| Variant | Browser |
| --- | --- |
| Fresh profile | 93 to 94 MB |
| Everyday Chromium folder | 95 MB |
| The same without service workers, shared dictionaries, blob storage, IndexedDB, Chromium's history or `Preferences`, one at a time | 94 to 98 MB |
| The same with tandem's own profile, no session | 84 MB |
| The same with the session, 10 tabs and 4 Essentials | 89 to 91 MB |
| Fresh profile, `--disable-component-update` | 64 MB |
| Everyday Chromium folder, `--disable-component-update` | 68 MB |
| Everyday Chromium folder, downloads blocked, without `CertificateRevocation` | 69 MB |

- Site data costs the browser process nothing. Service workers, shared dictionaries, blob storage, IndexedDB and Chromium's history sit on disk until a page asks.
- The fresh profile no longer reads 60 MB, as it did on 0.2.5. It grows to the same 94 MB within two minutes, as the component updater downloads Chromium's components. December 15's 35 MB gap was a fresh profile measured before that.
- The cost is the CRLSet, the certificate revocation list. With downloads blocked (`--component-updater=url-source=` a dead address), removing one component folder at a time moved nothing but `CertificateRevocation`: 94 to 69 MB. Total memory fell by the same 26 MB, so only the browser process holds it.
- The CRLSet is 8.9 MB on disk, 457 issuers and 477,467 revoked serials. Chrome's own profile on this Mac has a 9.6 MB one, so Chrome pays the same. Chromium parses it into `std::unordered_map<std::string, std::vector<std::vector<uint8_t>>>`: a 24 byte vector and a heap block for every serial, about 56 bytes each, about 26 MB.
- Chromium already has the fix behind `CRLSetCompactSerials` (`net/base/features.cc`, off by default): sorted fixed width entries of 21 bytes, about 10 MB. CEF 158 predates it. A backport as a CEF patch should give back about 16 MB of the browser process with no change to revocation. Dropping the CRLSet would give back 25 MB but stops revocation checks, so it is not an option.
- Every other component is noise: the omnibox model, zxcvbn, the optimization guide, segmentation, Widevine, speech, the subresource filter, PKI metadata and the rest moved the browser by under 5 MB.
- The session adds about 5 MB. Idle, the browser holds flat from minute 2 to minute 6.
- tandem's own Rust heap, counted by a counting global allocator in a local build, holds 6.9 MB live in 3,440 allocations, 8 MB at peak, with or without the session. V8 for code mode starts only at an agent's first script and drops its isolate after each one. The broker, history, icons and the snapshot store are not where the gap is.

The everyday gap is use, not the profile. The everyday history, December 16 to 21, median browser size by time since launch:

| Since launch | Browser |
| --- | --- |
| Under 10 minutes | 98 to 120 MB |
| 10 to 30 minutes | 114 MB |
| 30 minutes to 2 hours | 145 MB |
| 2 to 8 hours | 160 MB |
| Over a day | 192 MB |

The everyday browser at 140 MB was 113 MB PartitionAlloc (`footprint`, App-Specific Tag 14).

A walk through 30 real sites in one tab, 15 s each, reproduces that growth. Footprint of the browser process, with memory-infra dumps (`Tracing.requestMemoryDump` over `--remote-debugging-port` on the dev bundle) before and after:

| Profile | Before the walk | After the walk |
| --- | --- | --- |
| Fresh | 66 MB | 141 MB |
| Lived-in, no session | 85 MB | 169 MB |

- On the fresh run, the malloc partition grew from 42 to 75 MB committed, with live objects from 37 to 62 MB. About 14 MB of it is free but still committed. Relief did not give it back.
- A 32 MB shared memory region also appears, but it is the tracing buffer the dump itself makes. Leave it out when reading such a dump.
- tandem's Rust heap grew by about 1 MB over the walk. It peaked once at 22 MB, a transient of about 15 MB at the same point in both runs. A transient that size can leave the free but committed pages above.
- The dump names nothing else in the browser process: sqlite holds under 1 MB. The CEF build has no heap profiler (`--memlog`), so the rest cannot be attributed without one.

#### The compact CRLSet and the site walk, named, December 21 2026

On CEF 158, patch 0021 backported `CRLSetCompactSerials`, turned on. Chromium 160 has it, and `switches.rs` turns it on. One release bundle, fresh profile, the everyday CRLSet component copied in, component downloads blocked, one data: page, 150 s in, alternating:

| CRLSet storage | Browser process, 3 runs | Mean |
| --- | --- | --- |
| Old form, `--disable-features=CRLSetCompactSerials` | 90, 89, 90 MB | 90 MB |
| Compact form | 73, 73, 76 MB | 74 MB |

- About 16 MB back, 18% of the quiet browser process.
- Revocation is unchanged. Chromium's CRLSet tests pass in both forms. A one-off test read the real component by itself, 457 issuers and 477,467 serials, and asked the compact form about each: every one is revoked. The same serial with one bit changed got the right answer every time. 1 in 200 were also asked of the old form, with the same answers.

CEF 158 does have a heap profiler, so no diagnostic build was needed. `--memlog` is gone from Chromium, but `--enable-features=HeapProfilerReporting:stable-probability/1.0/nonstable-probability/1.0/browser-sampling-rate-bytes/32768` starts the sampling one, and `Memory.getBrowserSamplingProfile` on any tab's DevTools returns its stacks. The unstripped framework in `symbols/` names them.

The walk through 30 real sites in one tab, 15 s each, three laps, compact CRLSet loaded from the start, one run:

| When | Browser | Live heap, sampled | PartitionAlloc, dirty |
| --- | --- | --- | --- |
| Start | 80 MB | 42 MB | 60 MB |
| Lap 1 | 107 MB | 54 MB | 85 MB |
| Lap 2 | 111 MB | 54 MB | |
| Lap 3 | 112 MB | 54 MB | 87 MB |

- The growth is warm-up, not a leak per page. Live heap adds 12 MB on the first lap and nothing on the next 60 pages.
- No owner is large. Of the first lap's 12 MB: Safety Tips, crowd deny and file type lists read from disk about 1.4 MB, ad blocking's compiled filters 1.3, storage and service workers 1.3, network state 1.2, IPC pipes 1.1, text to speech voices 0.9, histograms 0.7, autofill's patterns 0.5, graphics 0.5, certificates 0.5. Sampled every 32 KB on average, so a figure under 0.5 MB is rough.
- Most of the rest is allocator overhead. The process grew 32 MB for 12 MB of live heap, and PartitionAlloc held 87 MB dirty for 54 MB live. Freed pages still committed and size class slack are the likely parts. They were not split.
- The earlier walk's fresh profile started before the CRLSet had downloaded, so part of its 25 MB of new live objects was probably the CRLSet itself.

The same 30 sites in new tabs, five open at a time and then closed, four laps, one run on December 22 2026. Each figure is with one tab left, 60 s after the last close:

| When | Browser | Live heap, sampled |
| --- | --- | --- |
| Start | 84 MB | 45.9 MB |
| Lap 1 | 113 MB | 53.8 MB |
| Lap 2 | 112 MB | 54.4 MB |
| Lap 3 | 113 MB | 54.9 MB |
| Lap 4 | 113 MB | 55.9 MB |

- Closed tabs give their memory back. With five tabs open the browser read 116 to 120 MB, and 3 to 7 MB of that went on closing them.
- Live heap still rose 2.1 MB over the last 90 tabs, while the footprint stayed level. The two parts big enough to name are LevelDB's block cache, 0.7 MB, and ad blocking filters compiled on first use, 0.4 MB. The rest is in pieces of 0.2 MB or less, too small for this sampling to name.
- On the first lap the clear owners are script code cache entries on their way to disk, about 1.1 MB, and ad blocking filters, about 1.0 MB.
- What makes the everyday browser process grow over days is still unknown. Both walks lasted under half an hour, on fresh profiles, with the same 30 sites and no sign-ins. If the slow rise is real and steady, it is about 2 MB per 90 tabs. One run can't tell that from caches still filling.

The Rust transient: the favicon finder is the likely cause. `IconLinkVisitor` (`embed/favicon_fetch.rs`) takes the whole HTML of a page that reported no icon yet as one string, and `favicon::candidates` lowercases a second copy to look for `<link>`. A counting allocator that logs every allocation over 1 MB saw only two sources in a walk: this one, up to 2 x 1.5 MB on the largest page, and 1 MB buffers in the memory report. The 15 MB peak did not come back in this run. It would take a page of about 7 MB of HTML. Searching without the second copy would halve it.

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

61 MB everyday against 21 MB in the bench. Broken down on December 15 2026, release 0.2.5.

| Service | Everyday now | Everyday median, Dec 4 to 15 | `just mem-quick` |
| --- | --- | --- | --- |
| Network | 32 MB | 25 MB | 11 to 12 MB |
| Video capture | 12 MB | 11 MB | not running |
| Storage | 10 MB | 8 MB | 6 MB |
| Audio | 9 MB | 11 MB | not running |

The medians come from the `top` list in the memory history, 15,330 samples, with 4 utilities in 99% of them.

- Audio and video capture, about 20 MB, start on the first `enumerateDevices()`, which Google pages call. See "Utilities and fixed per-process cost" in `docs/performance.md`. `TANDEM_RELEASE_VIDEO_CAPTURE` frees video capture only after a `devicechange` listener goes, and a page that only enumerates never starts its timer. CEF patch 0018 with `TANDEM_RELEASE_VIDEO_AFTER_ENUMERATION` starts it on an enumeration too, and frees the 12 MB about 20 s after the page goes, 2 runs. The audio service, about 10 MB, still has no idle exit that keeps playback working.
- Network, about 20 MB, is the size of the real web, not of the profile. In a background test instance on a fresh profile, 12 real sites open in tabs took it to 30 to 33 MB in 4 runs. Utilities came to about 60 MB, as in the everyday app. The extra is PartitionAlloc heap, about 20 MB dirty. The bench's local fixtures never make these connections.

What did not help the network service, one or two runs each:

| Try | Network | Verdict |
| --- | --- | --- |
| The everyday HTTP cache cloned in, 1.5 GB and 60,000 entries, one page | 14 MB against 12 MB, 2 runs each | The cache index is 2 MB |
| The moderate pressure relief, after 12 sites | 33 to 29 MB | Frees 4 MB. The rest is live state |
| `--disable-quic`, 12 sites | 36 then 31 MB, against 33 then 29 MB | Noise. QUIC is not it |
| 12 sites, then every tab but one unloaded within 46 s (`TANDEM_BENCH_TIME_SCALE=6`), 3 reliefs | 32 MB at 46 s, 29 MB at 171 s | Stays. Open connections are not it either |

Network keeps what it grew to after the pages that made it are gone. A critical pressure level, rather than moderate, was not tried, since it needs a build. So the utility floor of 21 MB holds only for local pages. With real sites, about 32 MB of network and 6 to 10 MB of storage is the floor. With the flag on, the default, the gap left is the audio service, about 10 MB.

### 4. GPU after heavy pages, 40 to 60 MB on average

The quiet GPU process is near its floor. Its mean is higher, 109 to 156 MB, since peaks of up to 1.2 GB after video take a long time to come back down. This lowers the average, not the floor.

Next: follow the GPU process after a video tab unloads, and see whether a relief or a frame cull gives the peak back sooner.

### 5. The page in front, site by site

This is the part people choose. Everyday renderer medians: 147 MB for a code host, 268 MB for search, about 420 MB for a chat app and 465 MB for a video site. Relief barely moves a renderer, and only unloading frees its script heap and DOM. Any win here is per site, from blocking, video release and decode limits.

While the human is away, the page in front need not stay loaded. It unloads after 30 minutes away. A replay of real use puts the saving near 126 MB off the mean total at 30 minutes, at most. See [unloading the page in front while away](../performance.md#unloading-the-page-in-front-while-away-december-22-2026).

## Working target

About 300 MB in quiet use with a light page in front, whatever the tab count, from 407 MB today. The first three items make up nearly all of it. The typical total would fall from about 590 MB toward 450 MB, with the page in front setting the rest.

## Keep in mind

- One person's use. A fresh profile reads lower than a lived-in one, and other people's sites differ. Check any public claim with `just mem-bench`.
- Not yet run: `just mem-quick` on one light page, which measures the fixed base on its own and shows whether relief holds the browser near 77 MB.
