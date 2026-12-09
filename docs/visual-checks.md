# Visual checks

`just visual-check` looks for visual bugs with nobody at the Mac: dialogs that should not be open, popups waiting to show, and text that is clipped, overlapping or outside its window.

## How it works

- `scripts/check/visual-check.sh` launches the app bundle once per welcome step, in the background, on a fresh temp profile. It starts each run at a step by writing a welcome left open there into `settings.json`. `--seed DIR` copies a profile folder in first, so the Essentials step has history to suggest from. Set `TANDEM_PASSWORDS=1` to check the import step with its passwords checkbox.
- `TANDEM_PROBE_DIR` arms the probe in `crates/tandem-ui-mac/src/mac/probe.rs`. 2.5 seconds after launch, the app draws each visible window to a PNG and writes every window and view to `probe.json`. It draws its own views, so it needs no screen recording permission and never reads the human's screen. Chromium pages may draw blank.
- `scripts/check/visual-rules.py` checks the probe files and writes `target/visual/report.md`, with the PNGs beside it.

## Rules

- Dialog: a visible window other than the browser window, or an attached sheet.
- Hidden popup: an invisible window of tandem's own at pop-up level or above. A background run is never the active app, so these stay hidden there but show for the human. Hidden windows that macOS frameworks make ahead of time, such as the AutoFill popup, are notes, not failures.
- Clipped: a label smaller than its words need.
- Overlap: two labels whose words cover each other.
- Off window: a label partly outside its window.

Each window in `probe.json` names the framework that owns it, under `owner`, so a stray window can be traced.

## Limits

- Looks and feel still need a person or a model to read the PNGs against `docs/brand.md`.
- A background run never makes tandem active, so anything that shows only for the key window is reported as a hidden popup, not seen.
- System prompts from other processes, such as permission prompts, are not tandem's windows. `scripts/check/visual-check.sh` does not see them yet.
