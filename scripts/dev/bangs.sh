#!/usr/bin/env bash
# Fetches DuckDuckGo's bang list again into crates/tandem-ui-mac/bangs/, as one
# tab-separated line per bang (trigger with its !, name, domain, URL template), with its
# source and date at the top, gzipped so it stays small in the repository.
# The command bar reads it, so `!npm serde` goes straight to npm without
# a round trip through DuckDuckGo.
set -euo pipefail

cd "$(dirname "$0")/../.."
out=crates/tandem-ui-mac/bangs/ddg-bangs.tsv.gz
url=https://duckduckgo.com/bang.js
today=$(date -u +%Y-%m-%d)
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT

curl --fail --silent --show-error --location --max-time 60 "$url" -o "$tmp"
count=$(jq 'length' "$tmp")
if [ "$count" -lt 1000 ]; then
    echo "bangs: $url returned only $count bangs" >&2
    exit 1
fi
{
    echo "# Source: $url"
    echo "# Fetched: $today"
    jq -r '.[] | select(.u | contains("{{{s}}}")) | [("!" + (.t | ascii_downcase)), .s, .d, .u] | map(gsub("[\t\n\r]"; " ")) | @tsv' "$tmp"
} | gzip -9 -n > "$out"
echo "bangs: $(basename "$out"), $count bangs" >&2
