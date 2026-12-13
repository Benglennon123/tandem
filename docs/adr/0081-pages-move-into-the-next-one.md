# 0081. Pages move into the next one

- Status: accepted
- Date: 2026-12-13

## Context

A native app is not faster than the web between screens. It hides the wait under a push, and the old screen never leaves before the new one arrives. On the web the old page holds still, then cuts to the new one. The cut is what reads as loading, even at 120 ms.

Chromium has cross-document View Transitions. When both pages of a same-origin navigation opt in with `@view-transition { navigation: auto; }`, Chromium keeps the old page until the new one can render, then animates between captures of the two. Few sites opt in.

It ran behind `TANDEM_PAGE_TRANSITIONS` while it was built and tried. The findings are in [page transitions](../research/instant-everything/page-transitions.md). On `instant-bench` it moved first paint by a few ms, one frame for the old page's capture, and added about 27 MB at the end and 90 MB at peak, mostly GPU captures during a move. The bench cannot see a cut. The human tried it and turned it on for everyone on 2026-12-13.

## Decision

tandem opts every page in the human's tabs into View Transitions, from `tandem_engine_cef::page_transitions`. The flag is gone.

- A script in each main frame of an `http` or `https` page, before the page's scripts, adopts a constructed style sheet. Its Content Security Policy cannot block it.
- The move is a push: the new page slides 32 px over the old one, opaque by 60% of the way, over 320 ms with `ease-out`. The old page stays solid and drifts 12 px the other way. From the right going forward, from the left going back. Reduce Motion gets a 120 ms fade. The rule is in `docs/brand.md`.
- The site comes first. Its own rule turning transitions off keeps them off. Its own rule, or its own transition types, keep its own design, with no tandem motion.
- While a transition runs, Chromium sends every click to the root. A press ends the move at once, so the next click lands. A hidden page skips the move, since it draws no frames and its overlay would never leave, and no move lasts past 600 ms.
- No move into a page made while an agent holds the tab, so an agent's click is never swallowed.

## Consequences

- Moving within a site never cuts or flashes white. Across origins, on reload, on a typed address and in apps that route their own links, Chromium runs no transition, so those still cut. Covering them would be the chrome's job, from the page's last picture, as ghost history covers back steps.
- A click in the 320 ms after a page shows is lost, as during a native push.
- A site's fixed header slides with its page.
- A rule in a style sheet from another origin cannot be read, so such a site's own opt-out goes unseen.
- Each move holds two captures on the GPU for its length.
