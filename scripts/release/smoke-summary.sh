#!/usr/bin/env bash
# Turns release-smoke's PASS, FAIL, SKIP and INFO lines into a Markdown table for the
# job summary.
#
#   scripts/release/smoke-summary.sh <title> <results file> >> "$GITHUB_STEP_SUMMARY"
set -euo pipefail

title="${1:?usage: smoke-summary.sh <title> <results file>}"
file="${2:?usage: smoke-summary.sh <title> <results file>}"
echo "### release-smoke: $title"
echo
if [[ ! -s "$file" ]]; then
  echo "No results. See the step logs."
  exit 0
fi
pass=$(grep -c '^PASS' "$file" || true)
fail=$(grep -c '^FAIL' "$file" || true)
echo "$pass passed, $fail failed."
echo
echo "| Result | Check |"
echo "| --- | --- |"
grep -E '^(PASS|FAIL|SKIP|INFO) ' "$file" | sed -E 's/\|/\\|/g; s/^(PASS|FAIL|SKIP|INFO) +(.*)$/| \1 | \2 |/'
