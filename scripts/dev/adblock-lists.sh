#!/usr/bin/env bash
# Fetches EasyList and EasyPrivacy again into crates/tandem-adblock/lists/, each with
# its source URL and the date at the top, gzipped so they stay small in the repository.
# The next build compiles them into the app.
# See docs/adr/0045-built-in-ad-and-tracker-blocking.md.
set -euo pipefail

cd "$(dirname "$0")/../.."
dir=crates/tandem-adblock/lists
today=$(date -u +%Y-%m-%d)

fetch() {
    local name=$1 url=$2 tmp
    tmp=$(mktemp)
    curl --fail --silent --show-error --location --max-time 60 "$url" -o "$tmp"
    if ! head -c 200 "$tmp" | grep -q '^\[Adblock Plus'; then
        echo "adblock-lists: $url did not return a filter list" >&2
        rm -f "$tmp"
        exit 1
    fi
    {
        echo "! Source: $url"
        echo "! Fetched: $today"
        echo "! License: CC BY-SA 3.0, https://easylist.to/pages/licence.html"
        cat "$tmp"
    } | gzip -9 -n > "$dir/$name.gz"
    echo "adblock-lists: $name.gz, $(wc -l < "$tmp" | tr -d ' ') lines" >&2
    rm -f "$tmp"
}

fetch easylist.txt https://easylist.to/easylist/easylist.txt
fetch easyprivacy.txt https://easylist.to/easylist/easyprivacy.txt
