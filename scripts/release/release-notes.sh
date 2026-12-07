#!/usr/bin/env bash
# Drafts the release notes for a version in docs/release-notes/<version>.md, from the
# titles of the pull requests merged since the last release tag. See
# docs/release-notes/README.md.
#
# The draft starts with a marker line. release-macos.sh refuses to build a release
# while the marker is there, so a draft of pull request titles never ships as notes.
# If the file already exists, it is left alone and its path is printed.
#
# Usage: scripts/release/release-notes.sh <version>
set -euo pipefail

version="${1:?usage: scripts/release/release-notes.sh <version>}"
if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "use a version such as 0.2.0" >&2
  exit 1
fi
notes="docs/release-notes/$version.md"
marker="<!-- draft:"

if [[ -f "$notes" ]]; then
  echo "$notes already exists. Edit it, or delete it to draft again." >&2
  echo "$notes"
  exit 0
fi

since="$(git describe --tags --abbrev=0 --match 'v[0-9]*' HEAD 2>/dev/null || true)"
range="HEAD"
if [[ -n "$since" ]]; then
  range="$since..HEAD"
fi

{
  echo "$marker rewrite this for people who use tandem, then delete this line. See docs/release-notes/README.md. -->"
  echo
  # Each merge's body starts with the pull request title. Its subject names the number.
  git log "$range" --first-parent --merges --format='%H' | while read -r commit; do
    title="$(git log -1 --format=%b "$commit" | sed -n '/./{p;q;}')"
    number="$(git log -1 --format=%s "$commit" | sed -n 's/^Merge pull request #\([0-9]*\).*/\1/p')"
    [[ -n "$title" ]] || continue
    if [[ -n "$number" ]]; then
      echo "- $title (#$number)"
    else
      echo "- $title"
    fi
  done
} >"$notes"

echo "drafted $notes from the pull requests since ${since:-the first commit}" >&2
echo "$notes"
