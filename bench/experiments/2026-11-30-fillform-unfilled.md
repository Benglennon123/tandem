# fillForm `unfilled` and a wizard loop example

Tried 2026-11-30. Not merged.

## Idea

On form-wizard the agent spent 7 `execute` calls, one per wizard step, and never used `fillForm`. A probe without the model showed `fillForm` can already fill a whole step in one call. Two things stopped a single run from looping through the whole wizard. The agent can't guess later steps' labels, such as "Most recent claim". And a blind Next loop keeps clicking after a validation alert.

So the change had two parts:

1. `fillForm` also returns `unfilled`: the visible fields still empty after the fill, with their refs and options. The fields are text boxes with no text, dropdowns still on a placeholder such as "Choose", and radio groups with nothing picked. When the page marks any field required, only required fields count.
2. The `execute` code argument shows a wizard loop. It fills what it knows, clicks Next, and stops on `unfilled` or an alert.

## Branch

`t3/agent-wizard-fillform`, commit `a701817`. It holds `crates/tandem-mcp/src/code/unfilled.rs` with unit tests, the loop example, and a size script `bench/size/form-wizard-loop.js` with a 116 byte budget. `just ci` and `just check-v8` passed.

## Conditions

- Claude Sonnet 5.5, the tandem harness only, one run per task.
- Tasks: form-wizard, flow-settings-save and work-list.
- After: `20261130T221935Z.json`. Before: `20261130T220548Z.json`, run on main at the same commit. Also compared with `bench/baselines/20261130T213001Z.json`.
- Measured before #180, which made `tab` optional and let actions target by role and name. Shorter scripts may change how the agent works through a wizard.
- Results files stay in `target/agentbench/` of the checkout that ran them. They are not kept in the repo.

## Result

All tasks passed before and after.

| Task | Before | After |
|---|---|---|
| form-wizard | 8 steps, $0.0435 | 7 steps, $0.0429 |
| flow-settings-save | 9 steps, $0.0606 | 11 steps, $0.0838 |
| work-list | 11 steps, $0.0956 | 10 steps, $0.0974 |

Without the model, the loop worked. One run filled two steps, then stopped on "Most recent claim" and returned its options. A second run finished the wizard. An age of 150 stopped the loop on the page's alert.

## Why it didn't win

With the model, the agent did use `fillForm` by label instead of hard-coded refs, which saved one turn. But it still did one step per run and read each new step with a full snapshot. It never wrote the loop, so it never saw `unfilled`. An example in the tool description did not change how the agent plans. It wants to see a step before it answers, and it won't guess labels it hasn't seen.

## Caveats

- One run per task, so a turn or two either way is noise. flow-settings-save never called `fillForm`. Its loss came from a `waitFor` timeout and a mistyped reload, not from this change.
- Only Sonnet was measured. A stronger model might write the loop.
- The `execute` description sits right at Claude Code's 4096 character cut. The return type of `fillForm` was left out of `api.d.ts` to fit, so the model learned about `unfilled` only from the comment and the loop example.
- A first run was stopped and thrown away. Its description was over the cut, which hid the end of the API from the model.

## Try again if

- An action's result shows the next step's fields, for example a Next click that returns the new step's fields and options. Then the agent can answer a step without a snapshot, and `unfilled` gives it the same thing in a loop.
- The description gets room under the 4096 character cut, so `fillForm` can declare `unfilled` in its return type.
- Benchmarks move to a model, or a harness prompt, that writes loops across page changes unprompted.
- A task's goal states every answer and its labels match the page. Then a loop needs no guessing.
