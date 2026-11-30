#!/usr/bin/env bash
# Fails if a Rust source file has more than MAX lines of code before its
# `#[cfg(test)]` module. Tests at the bottom of a file do not count.
# See "File size and modules" in AGENTS.md.
set -euo pipefail

MAX="${MAX_FILE_LINES:-500}"
cd "$(dirname "$0")/../.."

status=0
while IFS= read -r file; do
    lines=$(awk '/^#\[cfg\(test\)\]/ { exit } { n++ } END { print n + 0 }' "$file")
    if [ "$lines" -gt "$MAX" ]; then
        echo "$file: $lines lines of non-test code, limit is $MAX. Split it by responsibility." >&2
        status=1
    fi
done < <(find crates apps bench -name '*.rs' -not -path '*/target/*')

exit "$status"
