# Page transitions

2026-12-12. Branch `t3/native-feeling-page-transitions`, local. Behind `TANDEM_PAGE_TRANSITIONS`, off.

## The idea

A native app is not faster than the web between screens. It hides the wait under a push that runs 250 to 350 ms, and the old screen never leaves before the new one arrives. On the web the old page holds still, then cuts. The cut is what reads as loading.

Chromium has cross-document View Transitions. When both pages of a same-origin navigation opt in with `@view-transition { navigation: auto; }`, Chromium keeps the old page until the new one can render, then animates between the two. tandem opts every page in for the human.

## What it does

`crates/tandem-engine-cef/src/page_transitions/`. The human's tabs get `transitions.js` in each main frame of an `http` or `https` page, before the page's scripts run, as `page_timing` does.

- It adopts a constructed style sheet, `transitions.css`, which turns on View Transitions. A constructed sheet is not blocked by the page's Content Security Policy.
- On `pagereveal` it names the direction, from `navigation.activation`: `tandem-back` for a history step back, `tandem-forward` for anything else.
- Forward: the old page fades out over 120 ms, ease-in. The new one slides in 24 px from the right and fades in over 240 ms, ease-out. Back mirrors it from the left. Reduce Motion: a 120 ms fade. The rule is in `docs/brand.md` under Motion.
- A page that names its own transition types keeps its own.

Chromium never runs one across origins, on reload, or on a load the browser started, such as a typed address. Those still cut.

## Three things the first build got wrong

1. **A hidden page's transition never ends.** It draws no frames. Its overlay takes every click until it does. The script now skips the transition when the page is not visible, and ends any transition after 600 ms.
2. **Every click during a transition goes to the root.** Chromium hit tests the overlay, not the page. `::view-transition { pointer-events: none }` does not change that. Checked with a real DevTools mouse click: the click was lost. A press during the move now ends it at once, so the next click lands. The press itself is still lost, about 240 ms after a page shows.
3. **instant-bench clicked during it.** Its untimed `settle` clicks 150 ms after load. It now also waits for `document.activeViewTransition` to end, as a person waits for motion to stop. Timed numbers are unchanged by this.

## Checks

- Headless Chrome on two local pages, with the script added through DevTools: `pagereveal` has a transition on forward and back, with `tandem-forward` and `tandem-back`. Without the script, neither.
- tandem, background launch, flag on and off, the same two pages: the same result. Live MDN, flag on: back holds the page for 200 to 800 ms, then clicks land.

## Numbers

`just instant-bench --rounds 3 --ab "TANDEM_PAGE_TRANSITIONS=0" "TANDEM_PAGE_TRANSITIONS=1"`, release bundle, six sites, replayed, arms interleaved. Results in `bench/baselines/instant/20261212-page-transitions.json`.

| B minus A, median over 3 rounds (range) | p50 | under 50 ms |
| --- | --- | --- |
| link click | +4 ms (-5 to +15) | +0 pts (-17 to +0) |
| back | +4 ms (+4 to +8) | +0 pts |
| forward | +6 ms (+4 to +7) | +0 pts |
| link again | +0 ms (-4 to +2) | +0 pts |
| typed | -12 ms (-20 to +1) | +0 pts |

Memory at the end +27 MB (+23 to +54), peak +90 MB (+87 to +99), nearly all GPU: the two page captures each transition holds. CPU +2.1 s over a run, 1.5 s of it in the GPU process.

The bench times the new page's first paint, which a transition moves by about one frame, the old page's capture. It cannot see what the transition is for: no cut and no white frame. That needs a human eye.

## Kept or not

Not decided. By the round's rule, under 50 ms did not go up and memory went up, so it does not win on numbers. It is a feel change, and the human decides it. Branch stays local until then.

## To try

```sh
just bundle-shell --release
TANDEM_PAGE_TRANSITIONS=1 just shell
```

Click around inside one site: MDN, Wikipedia, docs.rs, the Rust book, a news site. Then go back and forward. Look for:

- Does the page move in, from the right forward and from the left back, with no white frame?
- Does it feel calmer, or slower? The move is 240 ms.
- A quick click just after a page appears is lost. Is that noticeable?
- Sites with fixed headers: the header slides with the page. Does that look wrong?
- Back to a page the back/forward cache let go: ghost history's picture covers the step. Any double motion?
- With Reduce Motion on, only a short fade.

## Round 2: smoother

The human, after trying it: better, but could be smoother. Three causes in the first motion:

- The old page faded out in 120 ms while the new one faded in over 240 ms, so halfway both were half see-through and the page dipped.
- Chromium blends the two captures with `plus-lighter`, which brightens the middle of a cross-fade.
- The two pages ran different durations and curves, so they did not move as one.

Now it is a push. The old page stays solid, with `mix-blend-mode: normal`, and drifts 12 px the other way. The new page slides 32 px over it and is opaque by 60% of the way. Both share 320 ms and `ease-out`. Reduce Motion is unchanged.

## Round 3: the site comes first, agents get none

- A site's own `@view-transition` rule wins. If it turns transitions off, the script skips the transition on the page leaving (`pageswap`) or arriving (`pagereveal`). If it has its own rule, tandem adds no type, so the site's own design runs and tandem's motion does not. Rules inside `@media` and `@supports` count when they apply. A sheet from another origin cannot be read, so a rule in one goes unseen.
- While an agent holds the tab, a new page gets no script, so no transition runs into it. The held state comes from `link_ahead::renderer::held`, which every human tab hears.
- Checked in headless Chrome on three page pairs: a site rule of `none` gives no transition, a site's own `auto` rule runs with no tandem type, and a plain page gets `tandem-forward`.
- Not checked end to end: an agent holding a visible tab. A new document in a new renderer process could start before that process hears it is held.

## Open questions

- Keep the header still. A shared `view-transition-name` on a site's header would hold it in place, but tandem cannot know a site's header in general.
- The press that ends a transition is lost. Replaying it as a click after `skipTransition` would save it, at the risk of clicking what the human did not mean.
- Cross-origin links and SPA routes get nothing. The chrome could fade the page's last picture over the cut, as ghost history covers back steps.
