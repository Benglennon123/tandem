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
- **tandem is a little faster than Chrome on clicks overall**, 114 ms against 141 ms at the median, mostly on lighter pages (bbc, postgresql, the Rust and Python docs). On the heavy pages it is level or up to 20 ms slower (news.ycombinator.com 207 against 184, docs.rs 182 against 167). Treat differences under 15 ms per site as noise until rerun.
- **Back and forward are all from the back/forward cache, and all under 50 ms**, but tandem takes about one 120 Hz frame longer than Chrome: 12 to 14 ms against 6 to 7. Worth a look in how tandem's view shows a restored page. It is not a felt wait.
- Not measured yet: the command bar's Return and returning to an idle or unloaded tab. Both need a driver inside tandem's chrome, since DevTools cannot reach it. `scripts/dev/ahead-test.sh` covers Return on live sites for now.

## Memory

With one tab and twelve sites, tandem's process tree ends 300 MB below Chrome's and peaks 370 MB below it. That is the opposite of the 60 tab memory benchmark, where tandem is about 17% above Chrome. Here, each back/forward cache entry and each recent renderer counts, so a change that loads pages ahead must be checked on both benchmarks. This one alone does not show the cost at many tabs.

## Method notes

- The time runs from the input (mouse up, or the history call) to the new document's first contentful paint, or for a back/forward cache restore to the first animation frame callback after `pageshow`. Both are read in the page and converted to the benchmark's clock. Clock offsets were within 2 ms.
- A first draft stamped restores with the frame's own timestamp. That is when the frame began, which can be before a fast restore, so 15 of Chrome's restores never counted. The probe now stamps the time the callback runs.
- 12 sites, 3 runs: n is 36 per source. Medians move 10 ms between single runs. Use `--ab` with 3 or more rounds for any claim.
