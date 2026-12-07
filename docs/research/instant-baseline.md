# Instant navigations: first baseline

`just instant-bench --browser tandem --browser chrome --rounds 3 --sites 12`, 2026-12-06. Release bundle from the nightly branch at the start of the feels-instant round, Chrome as installed. M4 Pro MacBook Pro (Mac16,8), 24 GB, macOS 27.2.1, on power. 12 sites replayed with a 50 ms round trip, 3 runs each, tandem and Chrome interleaved, 25 s a run. Every page was `visible`. The results are in `bench/baselines/instant/20261206-baseline.json`.

| | Source | n | Under 50 ms | Under 100 ms | p50 | p95 | Served |
| --- | --- | --- | --- | --- | --- | --- | --- |
| tandem | link click | 36 | 8% | 19% | 114 ms | 238 ms | warm 36 |
| tandem | back | 36 | 100% | 100% | 12 ms | 22 ms | bfcache 36 |
| tandem | forward | 36 | 100% | 100% | 14 ms | 18 ms | bfcache 36 |
| chrome | link click | 36 | 6% | 11% | 141 ms | 229 ms | warm 36 |
| chrome | back | 36 | 100% | 100% | 6 ms | 10 ms | bfcache 36 |
| chrome | forward | 36 | 100% | 100% | 7 ms | 13 ms | bfcache 36 |

Memory of the whole process tree, median over runs (range):

| | End | Peak |
| --- | --- | --- |
| tandem | 681 MB (669 to 685) | 824 MB (807 to 829) |
| chrome | 981 MB (980 to 990) | 1195 MB (1173 to 1206) |

## Where the waits are

- **Link clicks are the wait.** Only 8% are under 50 ms. Every one was served warm: the connection was open, nothing was loaded ahead. With a 50 ms round trip the document alone needs one round trip, then its CSS and scripts block the first paint for more. Per site the median ranges from 38 ms (lobste.rs) to 238 ms (go.dev). Heavy pages are the slowest: go.dev, news.ycombinator.com's item page, kubernetes.io, docs.rs, wikipedia and MDN are all 170 to 240 ms.
- **The input gives warning.** The pointer hovers 120 ms and holds the button 100 ms before letting go, as a person does. Nothing uses that today in either browser. A page fetched on mouse down starts 100 ms early, and on hover about 220 ms early, which is more than the median wait. That is the biggest lever.
- **tandem measured a little quicker than Chrome on clicks overall in this run**, 114 ms against 141 ms at the median, mostly on lighter pages (bbc, postgresql, the Rust and Python docs). On the heavy pages it is level or up to 20 ms slower (news.ycombinator.com 207 against 184, docs.rs 182 against 167). Treat differences under 15 ms per site as noise until rerun. One run on fixture pages is a baseline for this work, not a claim.
- **Back and forward are all from the back/forward cache, and all under 50 ms**, but tandem takes about one 120 Hz frame longer than Chrome: 12 to 14 ms against 6 to 7. Worth a look in how tandem's view shows a restored page. It is not a felt wait.
- The command bar's Return and returning to tabs are measured in the tab phase below.

## Memory

With one tab and twelve sites, tandem's process tree ends 300 MB below Chrome's and peaks 370 MB below it. That is the opposite of the 60 tab memory benchmark, where tandem is about 17% above Chrome. Here, each back/forward cache entry and each recent renderer counts, so a change that loads pages ahead must be checked on both benchmarks. This one alone does not show the cost at many tabs.

## Method notes

- The time runs from the input (mouse up, or the history call) to the new document's first contentful paint, or for a back/forward cache restore to the first animation frame callback after `pageshow`. Both are read in the page and converted to the benchmark's clock. Clock offsets were within 2 ms.
- A first draft stamped restores with the frame's own timestamp. That is when the frame began, which can be before a fast restore, so 15 of Chrome's restores never counted. The probe now stamps the time the callback runs.
- 12 sites, 3 runs: n is 36 per source. Medians move 10 ms between single runs. Use `--ab` with 3 or more rounds for any claim.

## The tab phase: the command bar and returning to tabs

`just instant-bench --browser tandem --browser chrome --phases tabs --sites 5 --rounds 3`, 2026-12-06, same Mac and bundle as above plus the instant driver. Four sites, each in its own tab, 3 runs each, interleaved, about 45 s a run. Every page was `visible`. Results: `bench/baselines/instant/20261206-tabs-baseline.json`.

| | Source | n | Under 50 ms | Under 100 ms | p50 | p95 | Served |
| --- | --- | --- | --- | --- | --- | --- | --- |
| tandem | typed | 12 | 0% | 0% | 443 ms | 607 ms | cold 12 |
| tandem | typed again | 12 | 75% | 100% | 25 ms | 74 ms | ahead 12 |
| tandem | tab return | 12 | 100% | 100% | 2 ms | 5 ms | live 12 |
| tandem | unloaded return | 12 | 0% | 42% | 103 ms | 125 ms | cache 6, warm 6 |
| chrome | typed | 12 | 0% | 0% | 425 ms | 583 ms | cold 12 |
| chrome | typed again | 12 | 0% | 50% | 93 ms | 161 ms | cache 6, warm 6 |
| chrome | tab return | 12 | 100% | 100% | 4 ms | 7 ms | live 12 |
| chrome | unloaded return | 12 | 0% | 42% | 101 ms | 123 ms | cache 6, warm 6 |

Memory, median over runs (range): tandem ends at 469 MB (467 to 474) and peaks at 732 MB (723 to 737). Chrome ends at 614 MB (609 to 618) and peaks at 824 MB (814 to 834).

- **Returning to an unloaded tab is the wait.** No return is under 50 ms in either browser. The page loads again from the HTTP cache or over an open connection, about 100 ms at the median. tandem unloads a tab after 10 minutes off screen, so this is the wait after any long break.
- **A first visit typed in a new tab** takes about 430 ms in both: a cold connection with a 50 ms round trip, then the page. Nothing in either browser knows the site yet.
- **Typed again, load-ahead wins.** On the third visit tandem opens the page it loaded while the address was typed: 75% under 50 ms, 25 ms at the median. Chrome's omnibox cannot be driven over DevTools, so Chrome gets no preconnect or prerender from typing here. This row shows tandem's load-ahead, not a fair race with Chrome's omnibox.
- **Returning to a tab still loaded** is a frame or two in both: 2 ms in tandem, 4 ms in Chrome.

### Where tandem and Chrome take different paths

DevTools cannot reach tandem's chrome, so tandem is worked through its instant driver, `TANDEM_INSTANT_DRIVER`, a socket into the chrome. Each act runs through the same model path as the human's shortcut or click. Chrome is driven over DevTools, the closest it allows. The input time is taken by the benchmark just before each act is sent, in both.

- **Typed.** tandem: the command bar opens for a new tab, the address is typed one character every 50 ms without its scheme or `www.`, then 300 ms later Return. Chrome: a new blank tab in front, the same wait, then a navigation marked typed. Chrome's omnibox does not see the typing.
- **Tab return.** tandem: the tab comes to the front as clicking its row does. Chrome: DevTools activates the tab.
- **Unloaded return.** tandem unloads the tab as idle unloading does, then the tab comes to the front and loads again. Chrome cannot discard a tab over DevTools, so its tab is closed and returning opens the address in a new tab in front. Both load in a new renderer from the HTTP cache. This is close to a discarded tab in Chrome, not the same path.
- **The frame that shows the page.** The probe notes a new document's first paint, or the first animation frame after a hidden page turns visible. A page tandem loaded ahead painted while hidden, and stays visible to itself, so it cannot tell when it came on screen. For those the driver reports the chrome's first frame after Return, from the display link that times chrome actions.
