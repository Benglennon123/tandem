# 0041. Scripts say what they did

- Status: proposed
- Date: 2026-11-30

Amends [0033](0033-agent-tabs-show-their-trail.md). The replay in [0034](0034-agent-tabs-keep-a-replay.md) uses the same words.

## Context

Every `tandem.evaluate` call read as "ran a script on the page". In a real run on a signed-in YouTube Watch Later list, half the trail said that, while the scripts read the titles, lengths and progress of 115 videos. The human could not tell what happened.

Agents write these scripts. We could ask them to say what each one does, with a label argument. But agent cost is the product's main goal, and an argument costs tokens in the tool's description on every task, and more on every call that uses it. An optional label would be skipped by the agents that matter most, and a required one is a tax. Either way the line would be the agent's claim, not what happened.

## Decision

The broker watches each script and says what it did. Agents write nothing new.

### How it watches

- The broker runs a small watcher before the agent's script, in the same DevTools call and the same task. It notes the page's field values, the URL and the scroll, and listens for clicks, input, change and submit, all in the capture phase. A mutation observer counts changes until the script's synchronous part ends: a microtask queued before the script takes the records then. Later changes may be the page's own, so they do not count.
- A second call, after the answer, reads what the watcher saw and stops it: who was clicked, which fields changed value, forms sent, the scroll, the URL, and whether anything else changed. It sends roles and names only, never a value. If the watcher is gone, the script loaded a new page.
- The answer adds what the script read, by shape alone: a list and its length, the field names of its first item, an object's field names, text by its lines, a number, true or false. Values are never kept. When an object carries a list under a plural key, such as `videos`, that key names the items.
- The cost is one extra DevTools round trip per script, a few milliseconds. Agents see the same tool, the same answer and the same tokens.

### How it reads

What it changed comes first, then what it read, joined as one line:

```text
read the length, progress and title of 115 videos
clicked Load more and read 40 rows
went to shop.test/cart, filled Quantity and sent a form
scrolled down and read 3 lines of text
changed the page
waited
checked the page
```

- Field names are the agent's keys made plain, `durationText` as `duration text`, in key order. A key that does not read as a short name is counted, not named. More than three fields read as "5 details".
- Clicks name their target as a snapshot would, or count them: "clicked Next 3 times", "clicked 4 items".
- "changed the page" shows only when nothing else explains a change.
- A script that did and returned nothing reads as "waited" when it ran a second or more, else "checked the page".

### The other vague steps

- A snapshot of part of the page says which part, or what it looked for: "read Results", `looked for "price" in Results`.
- A screenshot of a node or the whole page says so: "took a screenshot of Chart".
- A click at a point names what the commit guard found under it, when it looked: "clicked Save" rather than "clicked at 340, 210".
- "clicked an item" for a ref the broker never saw stays. It is rare and honest.

## Consequences

- No step reads "ran a script". The trail says what scripts did for every agent, with no change to the agent API and no tokens added.
- The watcher runs in the page's world, so a page could see it for the length of a script. It is a non-enumerable symbol property, it changes nothing, and it keeps no values once the script ends.
- Changes after a script's first `await` do not count as "changed the page". Clicks, field changes, sends, scrolling and moves still count, wherever they happen.
- Field names follow JSON key order, which is alphabetical today, not the order the agent wrote them.
- If agents later want to label their scripts, the label can join these words. That is an API change and needs a `just bench-size` and `just bench-gap` run first.
