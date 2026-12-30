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
INK_3 = "#857F74"
RULE = "#E2DDD2"
ACCENT = "#3A5BB8"  # ink blue: tandem

GAP_TANDEM = "gap/tandem.json"
GAP_BROWSER_USE = "gap/browser-use.json"

# The release benchmark behind every claim.
RELEASE = "release/20261228T134405Z.json"
TOOLS = ["tandem", "browser-use", "playwright", "chrome-devtools"]
NAMES = {
    "tandem": "tandem",
    "browser-use": "browser-use",
    "playwright": "Playwright MCP",
    "chrome-devtools": "Chrome DevTools MCP",
}


def color(tool: str) -> str:
    return ACCENT if tool == "tandem" else INK_3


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


def release_runs(base: Path) -> tuple[dict, dict[tuple[str, str], list[dict]]]:
    """The release run, as {(tool, task): its costed runs}."""
    data = json.loads((base / RELEASE).read_text())
    by: dict[tuple[str, str], list[dict]] = {}
    for run in data["runs"]:
        if run["cost_usd"]:
            by.setdefault((run["harness"], run["task"]), []).append(run)
    return data, by


def source(meta: dict) -> str:
    return f"Source: bench/baselines/{RELEASE}. {meta['model']}, 34 tasks, 3 runs each."


def cost_parts(base: Path, out: Path) -> None:
    """Mean cost per run by tool, split by kind of token."""
    data, _ = release_runs(base)
    parts = [("cache_write", "new context"), ("output", "output"), ("cache_read", "re-read context")]
    fig, ax = figure(3.4)
    for i, tool in enumerate(TOOLS):
        runs = [r for r in data["runs"] if r["harness"] == tool and r["cost_usd"]]
        left = 0.0
        for (key, label), alpha in zip(parts, (1.0, 0.6, 0.3)):
            value = sum(r["cost_split"][key] for r in runs) / len(runs)
            ax.barh(i, value, left=left, height=0.56, color=color(tool), alpha=alpha, edgecolor=PAPER)
            if i == 0:
                ax.text(left, -0.42, label, color=INK_2, fontsize=7.5, va="bottom")
            left += value
        ax.text(left + 0.001, i, f"${left:.3f}", va="center", color=INK, fontsize=8.5)
    ax.set_yticks(range(len(TOOLS)), [NAMES[t] for t in TOOLS])
    ax.set_ylim(len(TOOLS) - 0.5, -0.8)
    ax.set_xlim(0, 0.085)
    ax.xaxis.set_major_formatter(lambda x, _: f"${x:.2f}")
    style(ax, "Where the money goes, per run", "Mean cost of a run. Output costs about the same. Context does not.")
    footnote(fig, source(data) + " Two stalled Chrome DevTools MCP runs have no cost and are left out.")
    fig.tight_layout(rect=(0, 0.07, 1, 1))
    fig.savefig(out / "cost-by-part.png", facecolor=PAPER)
    plt.close(fig)


def per_task_vs_cheapest(base: Path, out: Path) -> None:
    """Each task's mean tandem cost against the cheapest other tool."""
    data, by = release_runs(base)

    def mean(tool: str, task: str) -> float:
        runs = by[tool, task]
        return sum(r["cost_usd"] for r in runs) / len(runs)

    rows = []
    for task in data["protocol"]["tasks"]:
        cost, tool = min((mean(tool, task), tool) for tool in TOOLS[1:])
        own = mean("tandem", task)
        rows.append((own / cost, task, own, cost, tool))
    rows.sort()
    fig, ax = figure(0.26 * len(rows) + 1.6)
    for i, (ratio, task, tv, ov, tool) in enumerate(rows):
        ax.plot([tv, ov], [i, i], color=RULE, linewidth=2, zorder=1)
        ax.scatter([ov], [i], s=34, color=INK_3, zorder=2, edgecolors=PAPER, linewidths=1.2)
        ax.scatter([tv], [i], s=34, color=ACCENT, zorder=3, edgecolors=PAPER, linewidths=1.2)
        word = "cheaper" if ratio < 1 else "dearer"
        text = f"{abs(ratio - 1) * 100:.0f}% {word} than {NAMES[tool]}"
        ink = INK if ratio < 1 else INK_2
        ax.text(max(tv, ov) + 0.004, i, text, va="center", color=ink, fontsize=7.5)
    ax.set_yticks(range(len(rows)), [r[1] for r in rows], fontsize=8)
    ax.set_ylim(len(rows) - 0.4, -0.6)
    ax.set_xlim(0, max(max(r[2], r[3]) for r in rows) * 1.6)
    ax.xaxis.set_major_formatter(lambda x, _: f"${x:.2f}")
    wins = sum(1 for r in rows if r[0] < 1)
    style(
        ax,
        "tandem against the cheapest other tool, per task",
        f"Blue: tandem. Grey: the cheapest other tool. tandem is cheaper on {wins} of {len(rows)}.",
    )
    footnote(fig, source(data) + " Means of recorded costs, not adjusted for the prompt cache.")
    fig.tight_layout(rect=(0, 0.025, 1, 1))
    fig.savefig(out / "per-task-vs-cheapest.png", facecolor=PAPER)
    plt.close(fig)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baselines", type=Path, default=HERE.parent / "baselines")
    parser.add_argument("--out", type=Path, default=HERE)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    gap_check(args.baselines, args.out)
    cost_parts(args.baselines, args.out)
    per_task_vs_cheapest(args.baselines, args.out)


if __name__ == "__main__":
    main()
