# 0033. Agent tabs show their trail

- Status: proposed
- Date: 2026-11-30

Builds on [0027](0027-agent-actions-and-snapshots-on-chromium.md) and [0031](0031-code-mode-is-the-only-way-in.md). Not to be confused with [0029](0029-recipes-replay-a-task-without-the-model.md): recipes replay a task, the trail only tells it.

## Context

When you switch to an agent's tab you see where it is now, not how it got there. To learn that you have to ask the agent.

The broker already sees every step. Each code mode call (`navigate`, `click`, `typeText`, `fillForm`, `scroll`, `snapshot` and the rest) reaches `Broker::act`, `snapshot`, `screenshot` or `evaluate`. Its `ActionLog` keeps them, but as raw actions: a click is `e12`, not "History". A ref means nothing to a human, and the log keeps typed text whole, passwords included.

To say "clicked History" the broker has to know what `e12` was when the agent clicked it. Every ref the agent holds came from a snapshot or an action result the broker passed along, so the broker can know.

## Decision

Each agent tab keeps a trail: the steps taken in it, in order, worded for a human. "Replay" means reading back, never running again.

### What a step reads like

One line per step, in mono, the agent's voice. The page the agent landed on heads the steps taken on it.

```text
claude opened this tab
went to en.wikipedia.org/wiki/Main_Page
  Wikipedia, the free encyclopedia
typed "tandem bicycle" into Search and pressed Enter
  Tandem bicycle - Wikipedia
clicked History
read the page
```

- A target is named by its accessible name, cut to 40 characters, or by its role when it has none: "clicked a button".
- A URL shows its host and path only. Never the user, password, query or fragment.
- Reading the page, a screenshot and a script say so once, however many times in a row. A script says what it did, see [0041](0041-scripts-say-what-they-did.md).
- Control changes join the trail: "asked for you: sign in", "you took over", "you handed back".

### Secrets

Typed text shows only when the broker is sure the field is not secret. It never shows when:

- the field's name speaks of a password, passcode, PIN, one-time code, card number, CVC or security code,
- the field's value reads as dots, as Chromium shows a password field,
- the broker never saw the field in a snapshot.

Then the line says `typed into Password`, with no text. `fillForm` names its fields and never their values. `pressKey` names named keys, such as Enter, and says "pressed a key" for a single character, which could be a password typed one key at a time. A dialog's answer text is never shown.

### Where things live

- `tandem-core::trail` holds `Step` and `Target`, plain data. The broker makes them and the chrome reads them.
- `tandem-broker::trail` keeps, per tab, the role and name of each ref it has passed to the agent, learned from snapshots and action results. It words nothing. It turns each action that worked into a `Step`, applies the secret rules, and hands it to a `TrailHook`, as control changes go to the `ControlHook`. A failed action makes no step.
- The shell posts each step to the window that holds the tab.
- `tandem-ui-mac::model::trail` keeps the steps on the agent tab and words them. It adds the steps the broker does not see: the tab opening, a take, and control changes.
- `mac/controller/trail.rs` draws it.

### How much is kept, and for how long

- The chrome keeps the last 200 steps per tab. Older steps are dropped and counted, and the trail starts with "12 earlier steps".
- The broker keeps up to 4,000 refs per tab. Past that it starts over, and later steps on refs it no longer knows read as "clicked an item".
- Everything is in memory. It goes when the tab closes, when a taken tab goes back to the human, and when tandem quits. Agent tabs are never restored (ADR 0007), so neither is their trail.
- `ActionLog` stays as it is. The trail is a separate, worded record for the human.

### Where it shows

The control pill gains a quiet "Steps" word, in `ink-2`, between its message and its action. The trail card hangs under the pill, a `sheet` with the panel radius and the one shadow, `trail-width` wide. It shows the latest steps and scrolls back to the first. It is open when you switch to an agent tab, and stays as you leave it: "Steps" closes it for every agent tab until you open it again.

Steps are mono in `ink-2`. While the agent works, its latest step is in the accent. Page titles are in the interface face, `ink`. Your own steps are in the interface face, `ink-2`. The card fades in and out over `fast`. Nothing moves.

## Consequences

- You can see what an agent did in a tab without asking it.
- Every action now costs a ref lookup and a hook call. Both are small next to a DevTools round trip.
- Refs from a script that never read the page, such as a recipe run with stale refs, read as "an item". That is honest.
- The secret rules are a guess from the accessible tree, which does not mark password fields. They err toward hiding. If a field is named oddly, its text may still show. A later change can let the engine mark password inputs in snapshots.
- Steps the broker cannot see, such as what a page does on its own, are not in the trail.
