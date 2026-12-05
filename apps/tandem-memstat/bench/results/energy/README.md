# Kept energy results

Each file is the full output of one `just energy` run: the machine, the scenarios, the timing, every run with its roles, busiest processes and page reports, and the summaries. How the benchmark works and what it does to stay fair is in [`docs/performance.md`](../../../../../docs/performance.md#energy).

Keep a run only if it used release bundles, 3 runs per browser, on power, and every run passed its visibility check: the front page `visible` and 1 page visible in a shown window, the front page `hidden` and 0 pages visible when minimized.

**Pre-release.** These results are not for public claims. Before any claim, GPU and display energy must be measured for the whole machine, and the scenarios must run on real sites with ad blocking on and off. See [the findings](../../../../../docs/performance.md#energy-findings).

## Results

CPU energy of the whole process tree, median of 3 runs, in milliwatts, with the range. Fixture pages, 2 minutes measured after 45 s to settle. `tandem` is the build with the hang watch fix, `before` the same code without it.

| Date | File | Scenario | tandem | before | Chrome 158 |
|---|---|---|---|---|---|
| 2026-12-05 | [2026-12-05-idle-background.json](2026-12-05-idle-background.json) | idle, 20 tabs | 6.8 (6.6 to 9.4) | 6.4 (6.0 to 8.1) | 44.5 (40.4 to 59.0) |
| 2026-12-05 | [2026-12-05-idle-background.json](2026-12-05-idle-background.json) | background, minimized | 2.2 (0.8 to 3.0) | 1.1 (1.0 to 1.5) | 23.1 (2.1 to 27.9) |
| 2026-12-05 | [2026-12-05-five-scenarios.json](2026-12-05-five-scenarios.json) | video | 67.2 (64.0 to 81.9) | 88.5 (66.3 to 89.3) | 104.7 (102.5 to 109.4) |
| 2026-12-05 | [2026-12-05-five-scenarios.json](2026-12-05-five-scenarios.json) | scroll | 17.5 (17.2 to 18.8) | 15.9 (13.6 to 25.8) | 39.8 (19.6 to 40.5) |
| 2026-12-05 | [2026-12-05-five-scenarios.json](2026-12-05-five-scenarios.json) | news | 2.7 (2.6 to 3.5) | 2.6 (2.6 to 3.1) | 4.6 (4.5 to 4.6) |

### 2026-12-05

- Mac16,8, M4 Pro, 24 GB, macOS 27.2.1, on power. tandem from branch `t3/battery-heat-bench`, CEF 156. Chrome 158.0.8127.108.
- Other agents built and ran browsers on the same Mac throughout, so every number carries some of their load.
- Use `2026-12-05-five-scenarios.json` for video, scroll and news only. Its idle and background runs came before two fixes to the method: the minimized window was off screen, which hides no page, and Chrome then painted all 21 pages at 1.2 W. `2026-12-05-idle-background.json` reran both with the fixes, and every run passed the visibility check.
- In the shown scenarios every browser ran with background timer throttling off, so idle reads higher than a person's 20 tabs would.
