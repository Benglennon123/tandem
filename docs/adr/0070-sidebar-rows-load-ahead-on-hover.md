# 0070. Sidebar rows load ahead on hover

- Status: accepted
- Date: 2026-12-07

## Context

A tab that unloaded loads again when the human returns to it. Its last frame shows within a frame or two, but the live page paints about 100 ms after the press. Links on a page already get ready under a resting pointer (ADR 0064). Rows in the sidebar did not.

The [tab switch round](../research/instant-nav-round.md) tried loading an unloaded tab again once the pointer rests on its row for 120 ms, behind `TANDEM_TAB_AHEAD`. The unloaded return's live page went from p50 105 ms to 15 ms and p95 128 ms to 45 ms, 0% to 100% under 50 ms. Memory ended 7 MB higher, 29 MB at peak. `just mem-tabs 20` stayed level.

The human decided on 2026-12-07 that hovering anything in the sidebar should get its page ready, the way hovering a link does.

## Decision

Every sidebar row gets its page ready after the pointer rests on it for 120 ms, the rest a link takes. There is no flag.

1. **Tabs, pinned tabs and Essentials.** An unloaded tab loads again hidden, so the press shows a page already painted. One at a time per window. One never opened unloads again 10 s after the pointer leaves, or as soon as another row loads ahead. A loaded tab is left as it is.
2. **Closed tabs.** A row of the Closed panel has no tab to load, since its tab closed and the engine forgot it. After the same rest its site's connection warms in its space's profile, so the reopen skips the lookup and the handshake. Each row warms once while the pointer stays near it.
3. **Not everywhere.** Agents' tabs and the private window stay as they are. Nothing loads ahead under memory pressure or in Low Power Mode.

A tab loaded ahead keeps its last frame and its scroll place until it shows live, since it may unload again unopened.

## Consequences

- The pointer gets a live page in under 50 ms on an unloaded tab. Keyboard switching still shows the last frame first.
- A pass that stops on a row reloads that page once, and its scripts run. A site may count the view. The trials will show how much is wasted. Raise `REST` in `model/tab_ahead.rs` if it is too much.
- A closed row's warmed connection costs a lookup and a handshake, and nothing if the human reopens nothing.
