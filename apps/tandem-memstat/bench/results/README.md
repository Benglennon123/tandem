# Kept memory results

Each file is the full output of one `just mem-bench` session: the machine, the pages, the schedule, every run and every sample. The website's performance section is drawn from the newest one. Older files stay, so anyone can see how the numbers moved.

How the benchmark works, and what it does to stay fair, is in [`docs/performance.md`](../../../../docs/performance.md#comparing-browsers).

## When to run it

- Before a release, and before the website's numbers change.
- After a CEF upgrade, or a change to tabs, caches or memory.
- When a new version of a compared browser ships, if the site will quote it.

Keep a run only if it used a release bundle, 3 runs per browser, on a quiet Mac, and the summary shows no failed runs.

## Keep a run

```sh
just bundle-shell --release
just mem-bench --browser tandem --browser chrome --idle 0
cp target/membench/<time>.json apps/tandem-memstat/bench/results/<date>-<browsers>.json
cd site && pnpm bench:import ../apps/tandem-memstat/bench/results/<date>-<browsers>.json
```

Then add a row below, with the command and anything that went wrong or differed. Commit the result, the row and `site/src/data/membench.json` together.

## Results

Physical footprint of the whole process tree, median of 3 runs, in GB of 1024 MB, as Activity Monitor and the website show it. Fixture pages from `fixtures/session.txt`, each tab 5 s in front, 60 s hold at each step.

| Date | File | Command | Machine | tandem 10 / 30 / 60 tabs | Chrome 10 / 30 / 60 tabs |
|---|---|---|---|---|---|
| 2026-12-01 | [2026-12-01-tandem-chrome.json](2026-12-01-tandem-chrome.json) | `--browser tandem --browser chrome --idle 0` | Mac16,8, M4 Pro, 24 GB, macOS 27.2.1 | 1.47 / 3.54 / 6.26 | 2.10 / 5.22 / 9.92 |

### 2026-12-01

- tandem built from branch `t3/site-memory-benchmark-visual`, CEF 156. Chrome 158.0.8127.88.
- Every run's range was within 1% of its median. tandem's worst run was below Chrome's best at every step.
- Pages got 1280 by 820 in tandem and 1280 by 733 in Chrome, whose toolbar takes more of the window. tandem's pages painted about 12% more area.
- Most of the gap is the GPU process: 1.2 GB in tandem against 4.0 GB in Chrome at 60 tabs. Renderers were 4.0 GB against 4.8 GB. Why Chrome's GPU process is larger is not yet known.
- No idle phase. Firefox was not installed, so it is not in this run.
