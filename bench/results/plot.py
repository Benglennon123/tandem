# /// script
# requires-python = ">=3.11"
# dependencies = ["matplotlib==3.9.2"]
# ///
"""Plots cost per task from the kept benchmark baselines.

Run with `uv run bench/results/plot.py`. Reads the results files in `bench/baselines/`
and writes PNGs beside this script. Every number comes from a kept results file, so
the plots can be made again and checked.
"""

from __future__ import annotations

import argparse
import json
import statistics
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
ACCENT = "#3A5BB8"  # ink blue: tandem, and "tandem cheaper"
CLAY = "#B05F3E"  # "tandem dearer"

FOUR_TOOLS = "20261129T171815Z.json"
FULL_SUITE = "20261129T040043Z.json"
GAP_TANDEM = "gap/tandem.json"
GAP_BROWSER_USE = "gap/browser-use.json"

NAMES = {
    "tandem": "tandem",
    "playwright": "Playwright MCP",
    "chrome-devtools": "Chrome DevTools MCP",
    "browser-use": "browser-use",
}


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


def median_by_tool(base: Path, out: Path) -> None:
    """Median dollars per task, four tools, the 22 harder tasks."""
    res = load(base / FOUR_TOOLS)
    meta = res["meta"]
    rows = sorted(
        ((h, statistics.median(r["cost_usd"] for r in t.values())) for h, t in res["by"].items()),
        key=lambda x: x[1],
    )
    fig, ax = figure(3.2)
    labels = [NAMES[h] for h, _ in rows][::-1]
    vals = [v for _, v in rows][::-1]
    colors = [ACCENT if h == "tandem" else INK_3 for h, _ in rows][::-1]
    bars = ax.barh(labels, vals, color=colors, height=0.55)
    for bar, v in zip(bars, vals):
        ax.text(v + 0.0015, bar.get_y() + bar.get_height() / 2, f"${v:.3f}", va="center", color=INK, fontsize=9)
    ax.set_xlim(0, max(vals) * 1.18)
    ax.xaxis.set_major_formatter(lambda x, _: f"${x:.2f}")
    style(
        ax,
        "Median cost per task, lower is cheaper",
        f"22 harder tasks, all passed by every tool. {meta['model']}, 1 run per task, build {meta['build']}.",
    )
    footnote(fig, "Source: bench/baselines/20261129T171815Z.json. tandem before code mode was the only way in (24 tools). One run per task.")
    fig.tight_layout(rect=(0, 0.05, 1, 1))
    fig.savefig(out / "median-cost-four-tools.png", facecolor=PAPER)
    plt.close(fig)


def per_task_ratio(base: Path, out: Path) -> None:
    """tandem's cost over the cheapest other tool's, per task."""
    res = load(base / FOUR_TOOLS)
    by = res["by"]
    rows = []
    for task, run in by["tandem"].items():
        others = [(h, by[h][task]["cost_usd"]) for h in by if h != "tandem" and task in by[h]]
        best_h, best = min(others, key=lambda x: x[1])
        rows.append((task, run["cost_usd"] / best, best_h))
    rows.sort(key=lambda x: x[1], reverse=True)
    fig, ax = figure(6.4)
    labels = [r[0] for r in rows]
    pct = [(r[1] - 1) * 100 for r in rows]
    colors = [ACCENT if p < 0 else CLAY for p in pct]
    ax.barh(labels, pct, color=colors, height=0.6)
    ax.axvline(0, color=INK_2, linewidth=1)
    for i, (p, r) in enumerate(zip(pct, rows)):
        right = p >= 0 or not round(p)
        ax.text(
            p + (3 if right else -3), i,
            f"{round(p):+d}% vs {NAMES[r[2]]}" if round(p) else f"even with {NAMES[r[2]]}",
            va="center", ha="left" if right else "right", color=INK_2, fontsize=7.5,
        )
    ax.set_xlim(min(pct) - 45, max(pct) + 55)
    ax.xaxis.set_major_formatter(lambda x, _: f"{x:+.0f}%")
    ax.tick_params(axis="y", labelsize=8)
    wins = sum(p < 0 for p in pct)
    style(
        ax,
        "tandem's cost against the cheapest other tool, per task",
        f"Blue: tandem cheapest or even ({wins} of {len(rows)}). Clay: another tool was cheaper. Same run as the chart above.",
    )
    footnote(fig, "Source: bench/baselines/20261129T171815Z.json. tandem before code mode was the only way in (24 tools). One run per task.")
    fig.tight_layout(rect=(0, 0.03, 1, 1))
    fig.savefig(out / "per-task-vs-cheapest.png", facecolor=PAPER)
    plt.close(fig)


def full_suite_scatter(base: Path, out: Path) -> None:
    """tandem against Playwright MCP on every local task."""
    res = load(base / FULL_SUITE)
    meta, by = res["meta"], res["by"]
    tasks = sorted(set(by["tandem"]) & set(by["playwright"]))
    xs = [by["playwright"][t]["cost_usd"] for t in tasks]
    ys = [by["tandem"][t]["cost_usd"] for t in tasks]
    wins = sum(y < x for x, y in zip(xs, ys))
    fig, ax = figure(6.0)
    top = max(xs + ys) * 1.08
    ax.plot([0, top], [0, top], color=INK_3, linewidth=1, linestyle="--")
    ax.text(top * 0.97, top * 0.99, "same cost", color=INK_2, fontsize=8, ha="right", va="top")
    ax.scatter(xs, ys, s=34, color=ACCENT, edgecolor=PAPER, linewidth=1.2, zorder=3)
    # Label the tasks far from the line, where one tool cost much more than the other.
    for t, x, y in zip(tasks, xs, ys):
        if max(x, y) > 0.17 or abs(y - x) > 0.06:
            left = 0.06 < x < 0.08
            below = x <= 0.06
            ax.annotate(
                t, (x, y), xytext=(-6 if left else 6, -12 if below else 2), textcoords="offset points",
                color=INK_2, fontsize=7.5, ha="right" if left else "left",
            )
    ax.set_xlim(0, top)
    ax.set_ylim(0, top)
    ax.set_aspect("equal")
    ax.grid(axis="y", color=RULE, linewidth=0.8)
    ax.spines["left"].set_visible(True)
    ax.spines["left"].set_color(RULE)
    ax.xaxis.set_major_formatter(lambda x, _: f"${x:.2f}")
    ax.yaxis.set_major_formatter(lambda x, _: f"${x:.2f}")
    ax.set_xlabel("Playwright MCP, dollars per task", color=INK_2, fontsize=9)
    ax.set_ylabel("tandem, dollars per task", color=INK_2, fontsize=9)
    tm, pm = statistics.median(ys), statistics.median(xs)
    style(
        ax,
        "tandem against Playwright MCP, every local task",
        f"Below the line, tandem is cheaper: {wins} of {len(tasks)} tasks. Median \\${tm:.3f} vs \\${pm:.3f}. "
        f"Total \\${sum(ys):.2f} vs \\${sum(xs):.2f}.",
    )
    footnote(fig, f"Source: bench/baselines/20261129T040043Z.json. {meta['model']}, 1 run per task, build {meta['build']}, before code mode was the only way in.")
    fig.tight_layout(rect=(0, 0.03, 1, 1))
    fig.savefig(out / "full-suite-vs-playwright.png", facecolor=PAPER)
    plt.close(fig)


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
        "Not a fair sample: read with the four-tool chart.",
    )
    fig.tight_layout(rect=(0, 0.06, 1, 1))
    fig.savefig(out / "gap-check-vs-browser-use.png", facecolor=PAPER)
    plt.close(fig)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baselines", type=Path, default=HERE.parent / "baselines")
    parser.add_argument("--out", type=Path, default=HERE)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    median_by_tool(args.baselines, args.out)
    per_task_ratio(args.baselines, args.out)
    full_suite_scatter(args.baselines, args.out)
    gap_check(args.baselines, args.out)


if __name__ == "__main__":
    main()
