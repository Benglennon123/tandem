#!/usr/bin/env python3
"""Checks the probe files scripts/check/visual-check.sh collected.

    scripts/check/visual-rules.py DIR

DIR holds one folder per run, each with probe.json and window PNGs. Prints each
problem and a summary to stdout, writes DIR/report.md, and exits 1 on a problem.

Rules:
- dialog: a visible window other than the browser window, or an attached sheet.
- hidden popup: an invisible window of tandem's own at pop-up level or above.
  It shows once tandem is the active app, so a background run would miss it.
  Hidden windows macOS frameworks make ahead of time, such as the AutoFill popup,
  are printed as notes, not problems.
- clipped: a label narrower or shorter than its words need.
- overlap: two labels with words that cover each other.
- off window: a label with words that sits partly outside its window.
"""

import json
import sys
from pathlib import Path

BROWSER = "TandemBrowserWindow"
# AppKit's own helper windows, never shown to the human.
SYSTEM = {"TUINSWindow"}
POPUP_LEVEL = 101
# Points of slack for rounding.
SLACK = 1.0


def base(name):
    return name.removeprefix("NSKVONotifying_")


def labels(window):
    """Labels with words, each once (AppKit's inner label views are skipped)."""
    return [v for v in window["views"] if v.get("text") and v.get("needs") is not None]


def inside(a, b):
    return a[0] >= b[0] and a[1] >= b[1] and a[0] + a[2] <= b[0] + b[2] and a[1] + a[3] <= b[1] + b[3]


def overlap(a, b):
    w = min(a[0] + a[2], b[0] + b[2]) - max(a[0], b[0])
    h = min(a[1] + a[3], b[1] + b[3]) - max(a[1], b[1])
    return w > SLACK and h > SLACK


def check(windows):
    problems = []
    notes = []
    for w in windows:
        cls = base(w["class"])
        if cls in SYSTEM:
            continue
        if w.get("attached_sheet") is not None:
            problems.append(("dialog", f"{cls} has a sheet attached"))
        if cls != BROWSER and w["visible"]:
            problems.append(("dialog", f"{cls} '{w['title']}' is on screen at level {w['level']}"))
        if cls != BROWSER and not w["visible"] and w["level"] >= POPUP_LEVEL:
            f = w["frame"]
            owner = w.get("owner") or ""
            (notes if owner.startswith("com.apple.") else problems).append(("hidden popup", f"{cls} {f[2]:.0f}x{f[3]:.0f} at level {w['level']}, shows when tandem is active, from {owner or 'unknown'}"))
        if cls != BROWSER or not w["visible"]:
            continue
        bounds = [0, 0, w["frame"][2], w["frame"][3]]
        shown = [v for v in labels(w) if inside(v["frame"], bounds) or overlap(v["frame"], bounds)]
        for v in shown:
            f, need = v["frame"], v["needs"]
            if need[1] > f[3] + SLACK or need[0] > f[2] + SLACK:
                problems.append(("clipped", f"'{v['text'][:50]}' is {f[2]:.0f}x{f[3]:.0f}, needs {need[0]:.0f}x{need[1]:.0f}"))
            if not inside(f, bounds):
                problems.append(("off window", f"'{v['text'][:50]}' at {f[0]:.0f},{f[1]:.0f}"))
        for i, a in enumerate(shown):
            for b in shown[i + 1:]:
                # Only the part of each label its words fill.
                ra = a["frame"][:2] + [min(a["frame"][2], a["needs"][0]), min(a["frame"][3], a["needs"][1])]
                rb = b["frame"][:2] + [min(b["frame"][2], b["needs"][0]), min(b["frame"][3], b["needs"][1])]
                if overlap(ra, rb):
                    problems.append(("overlap", f"'{a['text'][:30]}' covers '{b['text'][:30]}'"))
    return problems, notes


def main():
    root = Path(sys.argv[1])
    report = ["# Visual check", ""]
    failed = 0
    for run in sorted(p for p in root.iterdir() if p.is_dir()):
        probe = run / "probe.json"
        if not probe.exists():
            print(f"FAIL {run.name}: no probe written, see {run / 'app.log'}")
            report += [f"## {run.name}", "", "No probe written.", ""]
            failed += 1
            continue
        problems, notes = check(json.loads(probe.read_text()))
        report += [f"## {run.name}", ""]
        report += [f"![{run.name}]({p.relative_to(root)})" for p in sorted(run.glob("*.png"))]
        report.append("")
        for kind, what in problems:
            print(f"FAIL {run.name}: {kind}: {what}")
            report.append(f"- {kind}: {what}")
        for kind, what in notes:
            print(f"note {run.name}: {kind}: {what}")
            report.append(f"- note, {kind}: {what}")
        if not problems:
            print(f"ok   {run.name}")
            report.append("No problems.")
        report.append("")
        failed += bool(problems)
    (root / "report.md").write_text("\n".join(report))
    print(f"{failed} run(s) with problems. Report: {root / 'report.md'}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
