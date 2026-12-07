# Experiments

A log of agent tool ideas we tried and did not ship, so nobody tries them again blind. Read it before you start work that changes what agents see or do.

One file per experiment, named `YYYY-MM-DD-short-name.md`. Write one when a change is measured and not merged. A change that ships needs no entry, since its PR and ADR record it.

## What an entry holds

- **Idea.** What changed and why we thought it would help.
- **Branch.** Where the code lives. Keep it local in the main checkout and never push it. So the branches named in these entries are on the maintainer's Mac, not on GitHub. The entry is the record.
- **Conditions.** Model, harness, tasks, runs, results files, and the baseline compared against.
- **Result.** Pass rate, turns and dollars, before and after.
- **Why it didn't win.** What the agent did, read from the streams.
- **Caveats.** What the measurement can't rule out, such as noise from one run.
- **Try again if.** The changes that would make the idea worth another run.

## Log

| Date | Experiment | Outcome |
|---|---|---|
| 2026-11-29 | [Action diffs on every action](2026-11-29-action-diffs.md) | More turns. A leaner version later shipped |
| 2026-11-30 | [fillForm `unfilled` and a wizard loop example](2026-11-30-fillform-unfilled.md) | No change in how the agent worked |
| 2026-11-30 | [Fold snapshot lines the agent already read](2026-11-30-seen-line-folding.md) | Fewer result bytes, more turns. An opt-out got used on every call |
| 2026-11-30 | [A page map as the first look](2026-11-30-page-map.md) | Won on main, not on top of #180. Only the wizard win held up, and shipped as #182 |
| 2026-11-30 | [Short text in the default snapshot, then one view](2026-11-30-snapshot-text.md) | Agents kept asking for the whole page, then read `innerText` instead |
| 2026-11-30 | [API functions as globals](2026-11-30-globals.md) | Prefix gone, but no saving above run noise. Lost a pass to an agent mistake |
