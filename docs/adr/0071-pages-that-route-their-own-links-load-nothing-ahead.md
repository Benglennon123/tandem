# 0071. Pages that route their own links load nothing ahead

- Status: accepted
- Date: 2026-12-07

## Context

Link ahead (ADR 0062) prefetches a link on press, and ADR 0064 prerenders it after a 120 ms rest or on press. Both assume the click loads a new document.

YouTube, GitHub and most web apps route their own links. The page catches the click and shows the next page itself, in the same document. A prefetch or prerender of that link is never used. Worse, a YouTube watch link passes every link rule, so each thumbnail the pointer rests on prerenders a whole second copy of YouTube: its scripts, its player and its requests, right when the human clicks. That competes with the page on screen for CPU, network and the GPU at the one moment the page should have them all. GitHub's tabs and file lists do the same. Chrome does none of this on these sites, since they ship no speculation rules.

The instant bench leaves these sites out, since their clicks paint no new document, so it never saw the cost.

## Decision

`ahead.js` watches the Navigation API's `currententrychange`. A push to a new address in the same document, other than a new fragment, means the page routes its own links. The script then drops what it holds, which cancels a prerender at once, and loads nothing ahead for the rest of that document. A replace does not count, since pages use it to tidy the address.

It tells the browser process, which keeps the site's origin for the session, in memory only (`link_ahead::routes`). The next time a page of that site asks whether a link may be prerendered, the answer is no, and the page stops loading ahead too. So a site's other tabs and later pages stop at their first 120 ms hover, not their first click.

## Consequences

- On a site that routes itself, clicks no longer race a prerender. The first click of a session on such a site still may: its push comes after the click.
- A site that pushes addresses but also has plain links, such as a news page with infinite scroll, loses link ahead for the session. It loads as it would in Chrome.
- The instant bench's app phase (`--phases app --live`) times these clicks. On GitHub and YouTube, before and after this change, settled clicks were within noise of each other and of Chrome at the median. Before, every GitHub click prefetched a document it never used. After, only the first did. The bench saw no prerender start on either site, so the prerender cost above is reasoned from the rules, not measured. See [clicks inside apps](../performance.md#clicks-inside-apps).
