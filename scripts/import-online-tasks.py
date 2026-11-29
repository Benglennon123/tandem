#!/usr/bin/env python3
"""Writes agentbench task files for fixed subsets of public live web benchmarks.

    scripts/import-online-tasks.py webvoyager
    scripts/import-online-tasks.py mind2web --file Online_Mind2Web.json

WebVoyager (Apache-2.0) is read from a pinned commit on GitHub. Online-Mind2Web
(CC-BY-4.0) is gated on Hugging Face, so download `Online_Mind2Web.json` from
huggingface.co/datasets/osunlp/Online-Mind2Web after accepting its terms, and pass it.

The subsets are picked by rule, so the same command always writes the same tasks. Task
files go to apps/tandem-agentbench/tasks/online/<benchmark>/. See docs/benchmarks.md.
"""

import argparse
import json
import pathlib
import re
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
TASKS = ROOT / "apps/tandem-agentbench/tasks/online"

WEBVOYAGER_COMMIT = "5a7896738c10bfb8b9edccce6bb0e0411f8ae569"
WEBVOYAGER_RAW = f"https://raw.githubusercontent.com/MinorJerry/WebVoyager/{WEBVOYAGER_COMMIT}/data/"
# Booking and Google Flights tasks name dates that have passed. Google's sites put
# automated browsers behind a captcha, which measures the captcha, not the tools.
WEBVOYAGER_SKIP = {"Booking", "Google Flights", "Google Map", "Google Search"}
PER_SITE = 2

# Online-Mind2Web levels, and how many tasks of each to take.
MIND2WEB_LEVELS = {"easy": 10, "medium": 15, "hard": 15}


def slug(text):
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")


def toml_str(text):
    return '"""' + text.replace("\\", "\\\\").replace('"""', '\\"\\"\\"') + '"""'


def write(bench, task_id, site, start, goal, reference, max_steps, extra_tags=()):
    out = TASKS / bench
    out.mkdir(parents=True, exist_ok=True)
    tags = ["online", bench, slug(site)] + list(extra_tags)
    lines = [
        f'id = "{task_id}"',
        "tags = [" + ", ".join(f'"{t}"' for t in tags) + "]",
        f'start = "{start}"',
        f"goal = {toml_str(goal)}",
        f"max_steps = {max_steps}",
        f'source = "{ {"webvoyager": "WebVoyager", "mind2web": "Online-Mind2Web"}[bench] }"',
        "",
        "[check]",
        'kind = "judge"',
    ]
    if reference:
        lines.append(f"reference = {toml_str(reference)}")
    (out / f"{task_id}.toml").write_text("\n".join(lines) + "\n")


def fetch(name):
    with urllib.request.urlopen(WEBVOYAGER_RAW + name, timeout=30) as r:
        return r.read().decode("utf-8")


def webvoyager():
    rows = [json.loads(line) for line in fetch("WebVoyager_data.jsonl").splitlines() if line.strip()]
    refs = json.loads(fetch("reference_answer.json"))
    by_site = {}
    for row in rows:
        by_site.setdefault(row["web_name"], []).append(row)
    count = 0
    for site, site_rows in by_site.items():
        if site in WEBVOYAGER_SKIP:
            continue
        answers = {a["id"]: a for a in refs.get(site, {}).get("answers", [])}
        number = lambda row: int(row["id"].split("--")[1])
        # Tasks with a golden answer first: their answer does not depend on the day.
        ranked = sorted(site_rows, key=lambda r: (answers.get(number(r), {}).get("type") != "golden", number(r)))
        for row in ranked[:PER_SITE]:
            ans = answers.get(number(row), {})
            task_id = f"wv-{slug(site)}-{number(row)}"
            write("webvoyager", task_id, site, row["web"], row["ques"], ans.get("ans"), 30,
                  [] if ans.get("type") == "golden" else ["possible"])
            count += 1
    print(f"wrote {count} WebVoyager tasks to {TASKS / 'webvoyager'}")


def mind2web(path):
    rows = json.loads(pathlib.Path(path).read_text())
    count = 0
    for level, n in MIND2WEB_LEVELS.items():
        picked = sorted((r for r in rows if r.get("level") == level), key=lambda r: r["task_id"])[:n]
        for row in picked:
            site = re.sub(r"^https?://(www\.)?", "", row["website"]).split("/")[0]
            task_id = f"m2w-{level}-{row['task_id'][:8]}"
            write("mind2web", task_id, site, row["website"], row["confirmed_task"], None, 40, [level])
            count += 1
    print(f"wrote {count} Online-Mind2Web tasks to {TASKS / 'mind2web'}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("benchmark", choices=["webvoyager", "mind2web"])
    parser.add_argument("--file", help="Online_Mind2Web.json, for mind2web")
    args = parser.parse_args()
    if args.benchmark == "webvoyager":
        webvoyager()
    elif not args.file:
        sys.exit("mind2web needs --file Online_Mind2Web.json, downloaded after accepting its terms")
    else:
        mind2web(args.file)


if __name__ == "__main__":
    main()
