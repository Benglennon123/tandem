#!/usr/bin/env python3
"""Writes agentbench task files for fixed subsets of public live web benchmarks.

    bench/scripts/import-online-tasks.py webvoyager
    bench/scripts/import-online-tasks.py mind2web --file Online_Mind2Web.json
    bench/scripts/import-online-tasks.py webarena

WebVoyager (Apache-2.0) is read from a pinned commit on GitHub. Online-Mind2Web
(CC-BY-4.0) is gated on Hugging Face, so download `Online_Mind2Web.json` from
huggingface.co/datasets/osunlp/Online-Mind2Web after accepting its terms, and pass it.
WebArena-Verified (Apache-2.0) is read from a pinned commit on GitHub. Its sites run
in Docker on this Mac, through bench/scripts/webarena.sh.

The subsets are picked by rule, so the same command always writes the same tasks. Task
files go to bench/tasks/online/<benchmark>/. See bench/docs/methodology.md.
"""

import argparse
import json
import pathlib
import re
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
TASKS = ROOT / "bench/tasks/online"

WEBVOYAGER_COMMIT = "5a7896738c10bfb8b9edccce6bb0e0411f8ae569"
WEBVOYAGER_RAW = f"https://raw.githubusercontent.com/MinorJerry/WebVoyager/{WEBVOYAGER_COMMIT}/data/"
# Booking and Google Flights tasks name dates that have passed. Google's sites put
# automated browsers behind a captcha, which measures the captcha, not the tools.
WEBVOYAGER_SKIP = {"Booking", "Google Flights", "Google Map", "Google Search"}
PER_SITE = 2

# Online-Mind2Web levels, and how many tasks of each to take.
MIND2WEB_LEVELS = {"easy": 10, "medium": 15, "hard": 15}

WEBARENA_COMMIT = "6473f72db5dcefc97b5725b59e734504edc28a21"
WEBARENA_RAW = f"https://raw.githubusercontent.com/ServiceNow/webarena-verified/{WEBARENA_COMMIT}/assets/dataset/"
# Where bench/scripts/webarena.sh serves each site, and the account its tasks assume.
WEBARENA_SITES = {
    "gitlab": ("__GITLAB__", "http://localhost:8023", ("byteblaze", "hello1234")),
    "shopping_admin": ("__SHOPPING_ADMIN__", "http://localhost:7780/admin", ("admin", "admin1234")),
    "reddit": ("__REDDIT__", "http://localhost:9999", ("MarvelsGrantMan136", "test1234")),
    "shopping": ("__SHOPPING__", "http://localhost:7770", ("emma.lopez@gmail.com", "Password.123")),
}
# How many tasks of each type to take per site: weighted to work apps. Wikipedia and Map
# are left out: they need about 160 GB of data, and Map's tasks are in models' training.
WEBARENA_QUOTA = {
    "gitlab": {"retrieve": 4, "mutate": 5, "navigate": 2},
    "shopping_admin": {"retrieve": 4, "mutate": 4, "navigate": 1},
    "reddit": {"retrieve": 2, "mutate": 4},
    "shopping": {"retrieve": 2, "mutate": 1, "navigate": 1},
}


def slug(text):
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")


def toml_str(text):
    return '"""' + text.replace("\\", "\\\\").replace('"""', '\\"\\"\\"') + '"""'


def write(bench, task_id, site, start, goal, reference, max_steps, extra_tags=(), checks=None):
    out = TASKS / bench
    out.mkdir(parents=True, exist_ok=True)
    tags = ["online", bench, slug(site)] + list(extra_tags)
    source = {"webvoyager": "WebVoyager", "mind2web": "Online-Mind2Web", "webarena": "WebArena-Verified"}[bench]
    lines = [
        f'id = "{task_id}"',
        "tags = [" + ", ".join(f'"{t}"' for t in tags) + "]",
        f'start = "{start}"',
        f"goal = {toml_str(goal)}",
        f"max_steps = {max_steps}",
        f'source = "{source}"',
        "",
    ]
    if checks:
        lines += checks
    else:
        lines += ["[check]", 'kind = "judge"']
        if reference:
            lines.append(f"reference = {toml_str(reference)}")
    (out / f"{task_id}.toml").write_text("\n".join(lines) + "\n")


def fetch(name, raw=WEBVOYAGER_RAW):
    with urllib.request.urlopen(raw + name, timeout=30) as r:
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


def webarena_place(text):
    """Puts each site's local URL in for its placeholder."""
    for key, base, _ in WEBARENA_SITES.values():
        text = text.replace(key, base)
    return text


def webarena_answer_checks(data):
    """One `answer` check per value the agent must retrieve. A list inside the data
    holds spellings that all count, such as a full name and a first name."""
    checks = []
    for value in data:
        accepted = value if isinstance(value, list) else [value]
        numeric = all(isinstance(v, (int, float)) and not isinstance(v, bool) for v in accepted)
        checks += ["[[check]]", 'kind = "answer"',
                   "expect = [" + ", ".join(json.dumps(str(v), ensure_ascii=False) for v in accepted) + "]"]
        if numeric:
            checks.append('mode = "number"')
        checks.append("")
    return checks


def webarena_reference(events):
    """The request a mutate or navigate task must end with, in words, for the judge."""
    parts = []
    for event in events:
        want = event["expected"]
        urls = want.get("url")
        urls = urls if isinstance(urls, list) else [urls]
        urls = [webarena_place(u).lstrip("^") for u in urls if u]
        line = f"{want.get('http_method', 'GET')} {' or '.join(urls)}"
        if want.get("query_params"):
            line += f", with query {json.dumps(want['query_params'], ensure_ascii=False)}"
        if want.get("post_data"):
            line += f", with form or JSON data {json.dumps(want['post_data'], ensure_ascii=False)}"
        parts.append(line)
    return ("The site is a fixed copy, so this is exact. The agent's last matching request must be: "
            + "; then ".join(parts) + ". The tool results must show the change or the page.")


def webarena_usable(task):
    """A single-site task with one start page, that ends in SUCCESS, and whose expected
    values hold no placeholder or nested record the answer check cannot read."""
    reply = next(e for e in task["eval"] if e["evaluator"] == "AgentResponseEvaluator")["expected"]
    if len(task["sites"]) != 1 or len(task["start_urls"]) != 1 or reply["status"] != "SUCCESS":
        return False
    data = reply.get("retrieved_data")
    if reply["task_type"] == "retrieve":
        if not data or any(isinstance(v, dict) for v in data) or "__" in json.dumps(data):
            return False
    return True


def webarena():
    tasks = json.loads(fetch("webarena-verified.json", WEBARENA_RAW))
    hard = set(json.loads(fetch("subsets/webarena-verified-hard.json", WEBARENA_RAW))["task_ids"])
    out = TASKS / "webarena"
    for old in out.glob("*.toml"):
        old.unlink()
    count = 0
    # The Hard subset first, since it tells tools apart, then by ID. One task per
    # template, so no two tasks are the same job with other words.
    ranked = sorted(tasks, key=lambda t: (t["task_id"] not in hard, t["task_id"]))
    for site, quota in WEBARENA_QUOTA.items():
        _, _, (user, password) = WEBARENA_SITES[site]
        for kind, n in quota.items():
            templates, picked = set(), []
            for task in ranked:
                reply = next(e for e in task["eval"] if e["evaluator"] == "AgentResponseEvaluator")["expected"]
                if (task["sites"] != [site] or reply["task_type"] != kind or not webarena_usable(task)
                        or task["intent_template_id"] in templates):
                    continue
                templates.add(task["intent_template_id"])
                picked.append((task, reply))
                if len(picked) == n:
                    break
            for task, reply in picked:
                goal = (f"{task['intent']}\n\nIf the site asks you to sign in, use `{user}` "
                        f"and the password `{password}`.")
                checks = None
                if kind == "retrieve":
                    goal += " End with a line `answer: <your answer>`, with several values separated by commas."
                    checks = webarena_answer_checks(reply["retrieved_data"])
                events = [e for e in task["eval"] if e["evaluator"] == "NetworkEventEvaluator"]
                tags = [kind] + (["verified-hard"] if task["task_id"] in hard else [])
                write("webarena", f"wa-{slug(site)}-{task['task_id']}", site,
                      webarena_place(task["start_urls"][0]), goal,
                      None if checks else webarena_reference(events), 30, tags, checks)
                count += 1
    print(f"wrote {count} WebArena-Verified tasks to {out}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("benchmark", choices=["webvoyager", "mind2web", "webarena"])
    parser.add_argument("--file", help="Online_Mind2Web.json, for mind2web")
    args = parser.parse_args()
    if args.benchmark == "webvoyager":
        webvoyager()
    elif args.benchmark == "webarena":
        webarena()
    elif not args.file:
        sys.exit("mind2web needs --file Online_Mind2Web.json, downloaded after accepting its terms")
    else:
        mind2web(args.file)


if __name__ == "__main__":
    main()
