# The page is already here

Overnight round, 2026-12-08. The human wants a step change: the web feeling as if it all lives on the Mac. No spinners, no blank pages, and less memory, not more.

The rules of `docs/research/instant-round.md` still hold: the measurement lock, quick tests only, background launches only, fair comparisons with Chrome.

## The idea

Today a browser keeps pages alive to make them fast, and pays in memory. This round splits the two.

- **What you see** comes from a picture. Every page tandem has shown keeps a picture of its screen on disk, compressed, a few hundred KB, no RAM. Any intent to go there (typed, clicked, back, forward, tab return) puts the picture on screen within one frame.
- **What you use** is the live page, built underneath and swapped in when it paints. Prediction starts it early enough that the swap is rarely seen.
- **Memory** pays only for the page in front and one page predicted next. Everything else is a picture plus Chromium's disk cache.

Two new things make it work:

1. **Pointer intent.** Browsers load ahead on hover or press. tandem reads where the pointer is heading, a few hundred ms earlier, from its speed and direction, and the same for the back button and the start of a swipe.
2. **Pictures on disk.** The human agreed on 2026-12-08 that seen frames may be kept on disk. This replaces ADR 0061's memory-only rule for seen frames. A new ADR records it.

## Targets

- Revisit, typed or clicked: on screen within 50 ms at p75 (picture), live within 150 ms at p75.
- Link inside a site: on screen within 50 ms at p75 where the pointer gave a prediction.
- Deep back and forward: on screen within 50 ms at every depth, for far less memory than a back/forward cache of 6 (+313 MB). The human called that cost too high. A mix is fine if it costs much less.
- Background tabs: under 5 MB each once unloaded.
- Memory end and peak in `just instant-bench` and `just mem-tabs 20`: no worse than main, and always below Chrome.

## Branches and pull requests

- Integration branch: `nightly/instant-everything-20261208`. Never main. The human reviews in the morning.
- Workers open pull requests, ready for review, and do not merge them.
- Stack:
  1. `t3/instant-picture-book` into the nightly branch. Pictures on disk, shown on intent.
  2. `t3/instant-ghost-history` into `t3/instant-picture-book`. Deep back and forward.
  3. `t3/instant-one-live-page` into `t3/instant-picture-book`. Background tabs as pictures.
  4. `t3/instant-pointer-intent` into the nightly branch. Pointer intent, the predictor, warm connections.
- The picture book worker pushes its store and the call to show a picture early, so the stacked workers can rebase on it.
- Every new behaviour sits behind a flag in `crates/tandem-core/src/flags.rs`, off. Defaults are the human's call.
- A measured loss stays on a local branch, never pushed, with a line in the findings.

## Spin-offs

The four workers take about 1.5 to 3 hours each. The planning thread checks them every 45 minutes until 06:00 UTC and starts spin-off workers from what they find, so the Mac works all night.

- At most 4 workers run at once. `instant-bench` takes a lock, so more only queue.
- A spin-off branches from the worker branch it builds on, and its PR stacks on that branch. One that needs nothing new branches from the nightly branch.
- Each spin-off gets one idea, the same rules, and its own findings file.
- No new spin-off starts after 05:00 UTC, so each has time to measure and write up.

Backlog, in rough order. Workers' own leads come first when they are stronger.

1. Pictures that read the page they show. The picture's first paint is checked against the live page's. When they differ much, the swap is a short fade, not a jump, and the address stops showing a picture for it next time.
2. Scrollable pictures. Keep a few screens of the page, not just the top, so a scroll before the live page arrives still shows the page.
3. Pictures for pages inside an app. GitHub and YouTube change pages without a new document. Keep a picture per route and show it on the click.
4. A readable page before the live one. Keep a script-free copy of a visited page's DOM and styles on disk and show it, selectable, while the live page loads. Measure the cost against a picture.
5. Wake and launch. Warm the top sites' connections and decode their pictures when the Mac wakes or tandem launches.
6. Memory of the pictures themselves. GPU and IOSurface memory while a picture is on screen, and releasing it at once after the swap.
7. One renderer for a site's background tabs, so a site with three tabs costs one process.

## CEF patches

Allowed this round. A patch goes in `scripts/release/cef-patches/`, numbered after the last, small and behind a switch where possible. Build it on the APFS image as the CEF build notes say. If the build cannot finish overnight, leave the patch and say so in the pull request. Shipping a patch is the human's call.

## Each round

1. Measure the case you work on with `just instant-bench --ab`, release bundle, 3 rounds, in one session.
2. Change one thing.
3. Keep it only if the share under 50 ms goes up and memory stays within the target.
4. Write the numbers in your findings file under `docs/research/instant-everything/`.

## Stop rules

- Stop after about 6 rounds, or when two rounds in a row gain nothing.
- No desktop controls, nothing that takes focus. No full agentbench runs.
- Run `just ci`, plus `just check-cef` for engine or shell changes, before asking for review.
