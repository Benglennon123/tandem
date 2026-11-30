# Agent context

How tandem plans to give agents only the page content they need. This is a first explainer and a bet, not a result. The [agent benchmark](../bench/docs/methodology.md) decides if it holds.

![Playwright MCP and tandem side by side on one task, with the model's context as it runs](diagrams/agent-context.png)

The diagram source is [`diagrams/agent-context.excalidraw`](diagrams/agent-context.excalidraw). Open it at excalidraw.com with Open. The page in it is a mock, and its token counts are estimates.

## The goal

Two numbers, measured on the local benchmark against every baseline harness in [benchmarks](../bench/docs/methodology.md#baselines), such as Playwright MCP, Chrome DevTools MCP and browser-use, with the same model and tasks:

- Fewer tokens per task.
- More tasks completed.

If the numbers do not move, we change the idea, not the bar.

## The problem

Common harnesses, such as Playwright MCP, send the whole accessibility tree on every snapshot and after every action. The model then does three jobs on its own:

- **Searching.** It reads every row to find one button.
- **Comparing.** It keeps old pages in context to spot what changed.
- **Re-finding.** It looks things up again after each step.

Each job costs tokens and is a chance for a wrong turn, such as clicking the Cancel button on the wrong order.

## The idea

The engine stays Chromium. The work moves into the MCP layer, which keeps the page and hands the model answers.

1. **Parser.** No model, the same rules on every site. It builds an outline from Chromium's accessibility tree. It drops decoration, ads and hidden content, keeps what can be acted on or read, folds repeated rows into a count, and gives each element a steady ref. A table, a form or a dialog looks the same on every site.
2. **Lookup.** The agent asks for what it needs, such as `find(t7, "Cancel for #4821")`. Plain matching on the outline comes first: role, name and the text around it.
3. **Small model, only when unsure.** For a fuzzy ask, or when matching finds none or several equal matches. It runs on the Mac, reads the short list of candidates from the outline, never the raw page, and picks one or says it cannot.
4. **Changes only.** After an action, tandem compares the outline before and after and sends the difference.

Every answer says what it left out, such as "1 match, also on page: Cancel [e51] for #4822". An agent can always ask for more, so nothing is hidden by mistake.

## Example

Cancel order #4821 on a shop page. The diagram compares with Playwright MCP, the common default. The other baselines get the same treatment once the runner records them. On the mock page in the diagram:

| Step | Playwright MCP sends | tandem sends |
| --- | --- | --- |
| Find the Cancel button | The whole page, about 1,000 tokens | One line, about 23 tokens |
| Click Cancel | The whole page again | The new dialog, about 25 tokens |
| Confirm | The whole page again | The changed row, about 21 tokens |

That is about 3,060 tokens against 69, roughly 44 times less. The counts are characters divided by 4 of page text only. They leave out the prompt, tool definitions and the model's own thinking. Real pages are usually larger than the mock. None of this is measured with a model yet.

## Code mode

With `execute`, the agent writes a short script against the same actions, and only what the script returns reaches the model. The script does the searching itself. So a snapshot there carries every node in full for code to filter, and the compact outline as `text` for a first look. Long lists fold into a count only in the text. Each action waits for the page to settle, so a loop over pages or rows needs no sleeps. `scroll` can jump to a percentage, so finding a row in a virtual list of thousands takes a few jumps instead of a wheel turn per page. When a script fails, its error quotes the failing line and counts the calls that ran first, so the agent knows what already changed on the page.

## Status

- Being built: the parser, steady refs and changes-only answers, as part of the agent tooling on Chromium.
- Proposed: `find`.
- Later experiment, behind a flag: the small model. Judge each layer on its own by tokens, pass rate and the failures where the agent never saw what it needed.
