#!/usr/bin/env bash
# Pushes screenshots for a pull request to their own branch, pr-assets/<name>, and prints
# a Markdown image line for each. The branch shares no history with main, so the images
# never land there.
#
# Vercel tries to deploy every branch and fails on one with no site/ folder. So the branch
# carries a site/vercel.json that turns its deploys off.
#
# Usage: scripts/dev/pr-assets.sh <name> <image>...
set -euo pipefail

if [ $# -lt 2 ]; then
  echo "usage: $0 <name> <image>..." >&2
  exit 2
fi
branch="pr-assets/$1"
shift

config=$(printf '{ "git": { "deploymentEnabled": false } }\n' | git hash-object -w --stdin)
site=$(printf '100644 blob %s\tvercel.json\n' "$config" | git mktree)
entries=$(printf '040000 tree %s\tsite' "$site")
for image in "$@"; do
  blob=$(git hash-object -w --no-filters -- "$image")
  entries+=$(printf '\n100644 blob %s\t%s' "$blob" "$(basename "$image")")
done
tree=$(printf '%s\n' "$entries" | git mktree)
commit=$(git commit-tree "$tree" -m "Screenshots for ${branch#pr-assets/}")

git push --quiet origin "$commit:refs/heads/$branch"

repo=$(gh repo view --json url --jq .url)
for image in "$@"; do
  file=$(basename "$image")
  echo "![${file%.*}]($repo/raw/$commit/${file// /%20})"
done
