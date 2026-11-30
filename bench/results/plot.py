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


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baselines", type=Path, default=HERE.parent / "baselines")
    parser.add_argument("--out", type=Path, default=HERE)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    gap_check(args.baselines, args.out)


if __name__ == "__main__":
    main()
