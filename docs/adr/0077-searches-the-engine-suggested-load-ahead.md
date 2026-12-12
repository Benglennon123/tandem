# 0077. Searches the engine suggested load ahead

- Status: accepted
- Date: 2026-12-12

## Context

Google search felt slow. Timed from the command bar, a search took a median of 165 ms from Return to commit and 680 ms to load. Warming the connection changed nothing: the socket was already open, and the 145 to 185 ms is Google's server time. Loading ahead (ADR 0054) never covered searches, since a new query has no visits.

Chrome loads the results page for the omnibox's top search before Return when Google's suggestions point at it. The same can work here. The bar already fetches the engine's suggestions for every key, so the engine already sees each prefix typed.

## Decision

A search may load ahead in a hidden page, with every rule of ADR 0054 but one: it needs no visits. Instead the highlighted row must search the default engine for a query the engine suggested, either a suggestion row or the typed search matching a suggestion exactly. A bang search opens another site and never counts. Its words are a search, so they are not read for action words.

It loads after the same 250 ms hold, only from a new tab, never in a private window or an agent's tab, and Return moves the live page into the tab. Its main request sends `Sec-Purpose: prefetch;prerender`.

## Consequences

- On 8 live searches, 2 runs each, 15 of 16 opens used the page loaded ahead, already committed at Return. Commit went from a median of 76 to 181 ms to 0 ms. Loaded went from 455 to 903 ms to 526 to 626 ms, within noise: with 400 ms before Return, the page starts about 150 ms ahead and Google's later requests still run after it. Peak memory did not rise beyond noise, 675 and 698 MB on against 720 and 1093 MB off.
- About one load ahead per search was never opened: a pause at a word end, such as "weather" on the way to "weather london", which Google also suggests. Each was dropped within about 20 ms, at the next key.
- Google receives result page requests for queries the human never opened. They are labelled as prerenders, but Google may still keep them in the account's search activity. The human tried it, found search much quicker, and turned it on for everyone on 2026-12-12. It has no flag of its own. `TANDEM_LOAD_AHEAD=0` turns all loading ahead off.
- `scripts/dev/ahead-test.sh` times it, and `--modes "warm on"` compares it with loading nothing ahead.
