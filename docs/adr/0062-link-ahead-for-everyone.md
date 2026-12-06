# 0062. Link ahead for everyone

- Status: accepted
- Date: 2026-12-06

## Context

Link ahead prefetches a link in the human's tab before the click lands. It starts on the mouse press, and also after an 80 ms hover when the page's own document took 100 ms or more to its first byte. It ran behind `TANDEM_LINK_AHEAD` while it was measured. With a person's pointer it put 25% of link clicks under 50 ms, against Chrome's 4%, for 0.07 more wasted prefetches a click on a fast network. See [the instant experiments](../research/instant-experiments.md).

The human approved it for everyone on 2026-12-06, once it is safe. A prefetch is a real GET with the human's cookies, sent before they commit to the click. This record lists what can go wrong and what tandem does about each.

What Chromium already does for a speculation rule prefetch: the request carries `Sec-Purpose: prefetch`, so a server can refuse it or not count it. No script of the prefetched page runs until the click. A fetch the click does not use is dropped. A cross-site prefetch is refused when the human has cookies for that site. `Clear-Site-Data` cancels a site's prefetches. Chrome also stops prefetching with "Preload pages" off, in Energy Saver and with Save-Data. Chrome and WordPress tell sites that a GET must not change state, and WordPress 6.8 turned speculative loading on across WordPress sites in 2025. So sites already see this traffic. tandem still adds its own rules, since a wrong prefetch is the human's cost, not the site's.

## Decision

Link ahead is on in every human tab. The flag and its other modes (`1`, `hover:N`, `intent:N`, `press`) are gone. The rules are plain data in `tandem_core::acting` and `tandem_engine_cef::link_ahead::rules`, with unit tests. The page's script, `link_ahead/ahead.js`, mirrors the link rules.

Threats and decisions:

1. **A link that acts on GET.** Logout, delete, unsubscribe, confirm, magic and one-time links, mark as read, votes, payment and approval links. A link is never loaded ahead when:
   - its path or query holds an action word or pair (`tandem_core::acting`). The list now also has votes, likes, follows, subscribes, hides, flags, archives, joins, invites, redeems, toggles, downloads, exports, OAuth and sign-in steps, and pairs such as `mark read` and `opt out`.
   - a query key is or contains a secret word: `token`, `code`, `otp`, `nonce`, `key`, `sig`, `signature`, `auth`, `csrf`, `xsrf`, `secret`, `session`, `state`, `expires` and others. `access_token`, `authenticity_token`, `_wpnonce` and `X-Amz-Signature` all match.
   - its path or query carries something shaped like a secret: a run of 16 or more letters and digits mixing both, or a UUID. One-time links, signed links and capability links almost always carry one. Some plain pages do too, such as a commit by its hash. They load at click speed, as before.
   - the link says it acts: `data-method` or `data-turbo-method` other than `get`, `data-confirm` or `data-turbo-confirm`, an `onclick` attribute, or `role="button"`. Rails and Turbo mark state changing links this way, and a link with its own click handler may never navigate at all.
   - the site asks: `rel="nofollow"`, or the class `no-prefetch` or `no-prerender`, the opt-out WordPress uses.
   Hover counts only on a slow network. On a fast one, only the press does, and a pressed link is nearly always the one clicked. Then the prefetch fetches what the click would fetch, a few ms early.
   tandem does not skip every link with a query, as WordPress does. `item?id=` and search pages are common, plain, and among the biggest wins. The key and shape rules catch the secrets queries carry.
   What is left: a plain looking GET that acts, on a slow network, hovered but not clicked. Chrome and WordPress send the same request to such a link today.
2. **Cookies or intent sent to a third party.** Only same-origin links, which is stricter than Chrome's same-site rule. The site learns which link the pointer rests on, which its own scripts can already see. No other site learns anything. A same-origin link that redirects to another site is Chromium's to judge, and it refuses a cross-site hop with cookies.
3. **Sites that opt out.** `Sec-Purpose: prefetch` is on every request, from the speculation rule and from the `<link rel=prefetch>` fallback, so a server can refuse with any error status or not count the hit. `Clear-Site-Data` works as in Chrome. `Supports-Loading-Mode` is an opt-in for cross-origin prerendering and does not apply. There is no standard opt-out inside a page, so tandem honours the WordPress classes and `rel="nofollow"`. A page whose Content-Security-Policy refuses tandem's inline rule still gets the fallback. Its policy allows fetching its own origin, which is all link ahead asks.
4. **Agent tabs.** Off while an agent holds the tab, opened or taken. An agent's click lands a few ms after its press, so there is no wait to hide. A prefetch would also add a request to the journal agents read (ADR 0058). The browser process tells the renderer when an agent takes or gives back a tab, and again on each new document, and the script stops or starts. A tab given back gets link ahead again.
5. **Private windows.** Off, as before. A private window asks for less trace, and a prefetch is one more request.
6. **Local networks.** Off on pages at `localhost`, loopback, private, link-local and shared IPv4 addresses, unique local IPv6, single label hosts, and `.local`, `.lan`, `.internal` and `.home.arpa`. Routers, printers, NAS boxes and dev servers often act on GET, and their round trip is too short for link ahead to help.
7. **Downloads.** Never a link with `download`, or one whose path ends in a file type that is not a page, such as `.zip`, `.dmg`, `.pdf` or `.mp4`. A prefetch of a large file would hold it in memory for nothing.
8. **Other schemes and targets.** Only `http` and `https` pages and links. Never a link that opens elsewhere, by its `target` or the page's `<base target>`. Never a press with a modifier key, which opens a new tab or window.
9. **Waste and cost.** One link at a time, dropped when the page hides. No prefetched script runs. Save-Data turns the hover off, so only presses load ahead.
10. **The page sees the rule.** The speculation rule is a script element in the page's head, so a page that looks can tell tandem is loading a link ahead. It learns nothing it could not see from the pointer. The rule is removed as soon as it is replaced or dropped.

No kill switch is kept. The rules lean to skipping a link, and a skipped link costs only the speed tandem had before. A site that breaks gets a new rule here, not a switch. A setting like Chrome's "Preload pages" can come later if the human wants one.

## Consequences

- Every human tab gets link ahead, with the speed measured in the instant round.
- More links are skipped than before: secret shaped addresses, links with click handlers and nofollow links. Those load at click speed.
- The JavaScript mirrors the Rust rules by hand. A change to one must change the other, and the tests in `link_ahead` check that the script holds every list.
- Low Power Mode does not stop link ahead. A press prefetch is the click's own request made early. A wasted hover prefetch happens only on a slow network.
- The command bar (ADR 0054) shares the action words and secret keys, so it now skips the new words too. It does not use the secret shape rule yet.
