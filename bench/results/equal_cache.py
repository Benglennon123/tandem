"""Prices every run's first turn as if each tool had the same luck with the prompt cache.

Usage: python3 bench/results/equal_cache.py RESULTS.json equal|cold > OUT.json
Then:  just bench-release --from OUT.json

`equal` charges the first 700 tokens of the first turn, the part that changes every run,
as a one hour cache write and the rest as a cache read. `cold` charges all of it as a
write, as in a first run with nothing cached. Later turns keep their recorded cost.
The protocol does not name this analysis. It was written after seeing the run.
"""

import json
import sys

WRITE, READ = 4e-6, 0.1e-6  # Dollars per token on Sonnet 5.6.
PER_RUN = 700

path, mode = sys.argv[1], sys.argv[2]
if mode not in ("equal", "cold"):
    sys.exit("the mode is equal or cold")
with open(path) as f:
    data = json.load(f)
if data["model"] != "claude-sonnet-5-6":
    sys.exit("the prices here are for claude-sonnet-5-6")
for run in data["runs"]:
    if not run["cost_usd"]:
        continue
    usage = run["turn_usage"][0]["usage"]
    size = usage["cache_read"] + usage["cache_write"]
    paid = usage["cache_read"] * READ + usage["cache_write"] * WRITE
    written = size if mode == "cold" else min(size, PER_RUN)
    run["cost_usd"] += written * WRITE + (size - written) * READ - paid
json.dump(data, sys.stdout)
