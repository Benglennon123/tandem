# /// script
# requires-python = ">=3.11"
# dependencies = ["matplotlib==3.9.2"]
# ///
"""Plots cost per task from the kept benchmark results.

Run with `uv run bench/results/plot.py`. Reads the results files in `bench/baselines/`
and writes PNGs beside this script. Every number comes from a kept results file, so
the plots can be made again and checked.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402

HERE = Path(__file__).resolve().parent

# Colors from docs/brand.md. tandem gets the agent accent, every other tool is ink-3.
PAPER = "#FBFAF6"
INK = "#22201C"
INK_2 = "#6B665D"
INK_3 = "#A09A8E"
RULE = "#E2DDD2"
ACCENT = "#3A5BB8"  # ink blue: tandem

GAP_TANDEM = "gap/tandem.json"
GAP_BROWSER_USE = "gap/browser-use.json"

# The first baseline of tandem with code mode as the only way in.
BASELINE = "20261130T213001Z.json"
TOOLS = ["tandem", "browser-use", "playwright", "chrome-devtools"]
NAMES = {
    "tandem": "tandem",
    "browser-use": "browser-use",
    "playwright": "Playwright MCP",
    "chrome-devtools": "Chrome DevTools MCP",
}
TIERS = [("harder", "22 harder tasks"), ("hard", "Hard tier, 6"), ("holdout", "Holdout tier, 6")]


def color(tool: str) -> str:
    return ACCENT if tool == "tandem" else INK_3


def median(values: list[float]) -> float:
    """The lower middle, as the runner's report takes it."""
    values = sorted(values)
    return values[(len(values) - 1) // 2] if values else 0.0


def tier(run: dict) -> str:
    tags = run.get("tags") or []
    return "hard" if "hard" in tags else "holdout" if "holdout" in tags else "harder"


def baseline_source(meta: dict) -> str:
    return (
        f"Source: bench/baselines/{BASELINE}. {meta['model']}, build {meta['build']}, "
        "1 run per task, 34 tasks."
    )


def load(path: Path) -> dict:
    """Reads a results file into {harness: {task: run}}, leaving out skipped runs."""
    data = json.loads(path.read_text())
    by: dict[str, dict[str, dict]] = {}
    for run in data["runs"]:
        if run.get("skipped"):
            continue
        by.setdefault(run["harness"], {})[run["task"]] = run
    return {"meta": data, "by": by}


def style(ax, title: str, subtitle: str) -> None:
    ax.set_facecolor(PAPER)
    for side in ("top", "right", "left"):
        ax.spines[side].set_visible(False)
    ax.spines["bottom"].set_color(RULE)
    ax.tick_params(colors=INK_2, length=0, labelsize=9)
    ax.grid(axis="x", color=RULE, linewidth=0.8)
    ax.set_axisbelow(True)
    ax.set_title(title, loc="left", color=INK, fontsize=12, pad=26, fontweight="semibold")
    ax.text(0, 1.02, subtitle, transform=ax.transAxes, color=INK_2, fontsize=8.5, va="bottom")


def figure(height: float):
    fig, ax = plt.subplots(figsize=(8, height), dpi=160)
    fig.patch.set_facecolor(PAPER)
    return fig, ax


def footnote(fig, text: str) -> None:
    fig.text(0.01, 0.01, text, color=INK_2, fontsize=7.5, ha="left", va="bottom", wrap=True)


def gap_check(base: Path, out: Path) -> None:
    """The latest accepted gap check: tandem against browser-use on four tasks."""
    t = load(base / GAP_TANDEM)
    b = load(base / GAP_BROWSER_USE)
    tasks = list(t["by"]["tandem"])
    fig, ax = figure(3.6)
    h = 0.36
    for i, task in enumerate(tasks):
        tv = t["by"]["tandem"][task]["cost_usd"]
        bv = b["by"]["browser-use"][task]["cost_usd"]
        ax.barh(i - h / 2 - 0.02, tv, height=h, color=ACCENT)
        ax.barh(i + h / 2 + 0.02, bv, height=h, color=INK_3)
        ax.text(tv + 0.001, i - h / 2 - 0.02, f"tandem ${tv:.3f}", va="center", color=INK, fontsize=8)
        ax.text(bv + 0.001, i + h / 2 + 0.02, f"browser-use ${bv:.3f}", va="center", color=INK_2, fontsize=8)
    ax.set_yticks(range(len(tasks)), tasks)
    ax.invert_yaxis()
    top = max(
        max(r["cost_usd"] for r in t["by"]["tandem"].values()),
        max(r["cost_usd"] for r in b["by"]["browser-use"].values()),
    )
    ax.set_xlim(0, top * 1.45)
    ax.xaxis.set_major_formatter(lambda x, _: f"${x:.2f}")
    style(
        ax,
        "Latest gap check: tandem against browser-use",
        f"{t['meta']['model']}, 1 run each. Four tasks picked because tandem cost most there, then tuned against.",
    )
    footnote(
        fig,
        f"Source: bench/baselines/gap/. tandem build {t['meta']['build']}, browser-use run on {b['meta']['build']}. "
        "Not a fair sample of tasks.",
    )
    fig.tight_layout(rect=(0, 0.06, 1, 1))
    fig.savefig(out / "gap-check-vs-browser-use.png", facecolor=PAPER)
    plt.close(fig)


def median_cost(base: Path, out: Path) -> None:
    """Median cost per task by tool, with each tool's passes."""
    b = load(base / BASELINE)
    fig, ax = figure(3.0)
    top = 0.0
    for i, tool in enumerate(TOOLS):
        runs = list(b["by"][tool].values())
        cost = median([r["cost_usd"] for r in runs])
        passed = sum(1 for r in runs if r["passed"])
        top = max(top, cost)
        ax.barh(i, cost, height=0.56, color=color(tool))
        ink = INK if tool == "tandem" else INK_2
        ax.text(cost + 0.0006, i, f"${cost:.3f}   {passed}/{len(runs)} passed", va="center", color=ink, fontsize=8.5)
    ax.set_yticks(range(len(TOOLS)), [NAMES[t] for t in TOOLS])
    ax.invert_yaxis()
    ax.set_xlim(0, top * 1.55)
    ax.xaxis.set_major_formatter(lambda x, _: f"${x:.2f}")
    style(ax, "Median cost per task by tool", "The same 34 tasks on each tool. Lower is cheaper.")
    footnote(
        fig,
        baseline_source(b["meta"]) + " Chrome DevTools' two stalled runs record no cost and count as $0.",
    )
    fig.tight_layout(rect=(0, 0.08, 1, 1))
    fig.savefig(out / "median-cost-by-tool.png", facecolor=PAPER)
    plt.close(fig)


def per_task_vs_cheapest(base: Path, out: Path) -> None:
    """Each task's tandem cost against the cheapest other tool that passed it."""
    b = load(base / BASELINE)
    rows = []
    for task, t in b["by"]["tandem"].items():
        others = [
            (b["by"][tool][task]["cost_usd"], tool)
            for tool in TOOLS[1:]
            if task in b["by"][tool] and b["by"][tool][task]["passed"]
        ]
        cost, tool = min(others)
        rows.append((t["cost_usd"] / cost, task, t["cost_usd"], cost, tool))
    rows.sort()
    fig, ax = figure(0.26 * len(rows) + 1.6)
    for i, (_, task, tv, ov, tool) in enumerate(rows):
        ax.plot([tv, ov], [i, i], color=RULE, linewidth=2, zorder=1)
        ax.scatter([ov], [i], s=34, color=INK_3, zorder=2, edgecolors=PAPER, linewidths=1.2)
        ax.scatter([tv], [i], s=34, color=ACCENT, zorder=3, edgecolors=PAPER, linewidths=1.2)
        pct = (tv / ov - 1) * 100
        word = "cheaper" if pct < 0 else "dearer"
        ax.text(
            max(tv, ov) + 0.004,
            i,
            f"{abs(pct):.0f}% {word} than {NAMES[tool]}",
            va="center",
            color=INK if pct < 0 else INK_2,
            fontsize=7.5,
        )
    ax.set_yticks(range(len(rows)), [r[1] for r in rows], fontsize=8)
    ax.invert_yaxis()
    ax.set_ylim(len(rows) - 0.4, -0.6)
    top = max(max(r[2], r[3]) for r in rows)
    ax.set_xlim(0, top * 1.75)
    ax.xaxis.set_major_formatter(lambda x, _: f"${x:.2f}")
    wins = sum(1 for r in rows if r[0] < 1)
    style(
        ax,
        "tandem against the cheapest other tool, per task",
        f"Blue: tandem. Grey: the cheapest other tool that passed. tandem is cheaper on {wins} of {len(rows)}.",
    )
    footnote(fig, baseline_source(b["meta"]) + " One run each, so a gap under 10% can be noise.")
    fig.tight_layout(rect=(0, 0.025, 1, 1))
    fig.savefig(out / "per-task-vs-cheapest.png", facecolor=PAPER)
    plt.close(fig)


def pass_rate_by_tier(base: Path, out: Path) -> None:
    """Pass rate by tool on each tier of tasks."""
    b = load(base / BASELINE)
    fig, ax = figure(3.6)
    h = 0.19
    for j, (key, label) in enumerate(TIERS):
        for k, tool in enumerate(TOOLS):
            runs = [r for r in b["by"][tool].values() if tier(r) == key]
            passed = sum(1 for r in runs if r["passed"])
            y = j + (k - 1.5) * (h + 0.02)
            ax.barh(y, passed / len(runs) * 100, height=h, color=color(tool))
            ax.text(
                passed / len(runs) * 100 + 1,
                y,
                f"{NAMES[tool]} {passed}/{len(runs)}",
                va="center",
                color=INK if tool == "tandem" else INK_2,
                fontsize=7.5,
            )
    ax.set_yticks(range(len(TIERS)), [t[1] for t in TIERS])
    ax.invert_yaxis()
    ax.set_xlim(0, 145)
    ax.set_xticks([0, 25, 50, 75, 100])
    ax.xaxis.set_major_formatter(lambda x, _: f"{x:.0f}%")
    style(ax, "Pass rate by tool and tier", "Hard tasks have pages too big to read whole. Holdout tasks were kept out of tuning.")
    footnote(fig, baseline_source(b["meta"]))
    fig.tight_layout(rect=(0, 0.06, 1, 1))
    fig.savefig(out / "pass-rate-by-tier.png", facecolor=PAPER)
    plt.close(fig)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baselines", type=Path, default=HERE.parent / "baselines")
    parser.add_argument("--out", type=Path, default=HERE)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    gap_check(args.baselines, args.out)
    median_cost(args.baselines, args.out)
    per_task_vs_cheapest(args.baselines, args.out)
    pass_rate_by_tier(args.baselines, args.out)


if __name__ == "__main__":
    main()
