# Cost per task: what the kept runs show

Is tandem cheaper per task than other browser tools? There is no kept answer yet. No kept run measures today's tandem against the other three tools. One is being recorded, and its charts will go here.

The runs kept before were recorded before code mode became the only way in ([ADR 0031](../../docs/adr/0031-code-mode-is-the-only-way-in.md)). They measured a tandem that no longer exists, so they were removed.

Every chart here is made from a results file in `bench/baselines/` by `plot.py`. Run `uv run bench/results/plot.py` to make them again.

## The latest gap check

![Gap check: tandem against browser-use](gap-check-vs-browser-use.png)

Sonnet 5.5, one run each, from `bench/baselines/gap/`. tandem was cheaper on `ui-random-ids`, `chore-bulk` and `form-combobox`, and dearer on `spa-virtual`.

What it can tell you:

- Whether tandem has got cheaper or dearer on these four tasks since the last accepted run.
- How tandem compares with browser-use on them, with the same model and driver.

What it cannot tell you:

- How tandem compares across the suite. These four tasks were picked because tandem cost most on them, and tandem was tuned against them. They are not a fair sample.
- Anything about Playwright MCP or Chrome DevTools MCP, which the gap check does not run.
- Anything finer than a large gap. It is one run per task, so differences of a few percent are within run-to-run noise.
- How an Opus run would look. Runs on different models never compare.
