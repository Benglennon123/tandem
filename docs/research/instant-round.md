## Overnight "feels instant" round, 2026-12-06. Shared rules for every worker

Goal of the round: tandem should feel instant (pages on screen within 50 ms of the human's intent: click, Return, back, returning to a tab), while using LESS memory than Chrome. If a change uses more memory than Chrome, it does not win. Today tandem uses about 17% more memory than Chrome (renderers about 0.9 GB larger at 60 tabs, see docs/performance.md and the mem-bench notes), so memory is a hard constraint, not an afterthought.

Read first: AGENTS.md, docs/performance.md (Responsiveness, Pages from the command bar, Memory sections), docs/adr/0054-load-ahead-from-the-command-bar.md.

Branches:
- Integration branch: `nightly/feels-instant-20261206` on origin. Open your PR against it, and merge it there yourself only if it wins on the instant bench AND memory stays at or below the baseline. Never merge or push to `main`.
- A change that doesn't win: still push the branch, close or leave the PR unmerged, and add a short entry (what, numbers, why it lost) to `docs/research/instant-experiments.md` on the nightly branch.

Speed of iteration (the human was explicit):
- Prove things quickly. Long tests are bad tests. A measurement run should take seconds, not minutes. If you find yourself waiting minutes, make the test smaller.
- Compare A against B interleaved in the same session (baseline, variant, baseline, variant), never against a number from hours ago. Other workers build on this Mac, so CPU load shifts all night.
- Before trusting a win, rerun it. Three quick runs beat one long one.

The Mac is shared:
- The human may be at this Mac. Launch browsers only in the background: tandem through `scripts/dev/launch-test.sh` style (`open -g -j`, `TANDEM_LAUNCH_BACKGROUND=1`, temp profile, socket and CEF cache via `--env`). Chrome with `open -g -j`, `--window-position=-32000,-32000 --disable-backgrounding-occluded-windows --disable-renderer-backgrounding --disable-background-timer-throttling`, a fresh temp profile, tabs opened in the background. Never headless for comparisons. Quit with SIGTERM to the main pid (find Chrome's by its Contents/MacOS path). No osascript, no simulated keys or clicks at the OS level, no screencapture, no focusing windows.
- Only one browser measurement at a time on this Mac. Hold the lock for every measured run: `lockf -k ~/Library/Caches/tandem-instant-bench.lock <command>`. Builds don't need the lock.
- Keep each run short so windows are around briefly.

Fairness (see docs and AGENTS.md): same pages, same order, same pace, same input path, same measuring script for tandem and Chrome. Count memory for the whole process tree of each browser the same way (`crates/tandem-memory`). Check `document.visibilityState` is `visible` in both. Never tune the bench to favour tandem.

Code rules: AGENTS.md applies. New behaviour goes behind a new `TANDEM_*` flag in `crates/tandem-core/src/flags.rs` (default off, run `just flags-doc`). Never change an existing flag's default. Pure logic in pure modules with unit tests. Run `just ci` (and `just check-cef` if you touched the engine or shell) before merging into the nightly branch. Docs: short sentences, sentence case, no em dashes.

Reporting: when you finish, end with: what you built, the numbers (tandem vs Chrome, before vs after, ms and MB), the PR URL, and whether it merged into the nightly branch. If you get stuck for more than about 30 minutes on one thing, write down what you found and stop rather than burning the night.
