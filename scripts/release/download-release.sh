#!/usr/bin/env bash
# Downloads a release's files from this repo's GitHub Releases, draft or published.
#
#   scripts/release/download-release.sh <tag> <dir>
#   scripts/release/download-release.sh --previous <tag> <dir>
#
# The first form gets tandem-<version>.zip, tandem.dmg, appcast.xml and the deltas, and
# prints RELEASE_IS_LATEST=1 or 0 for $GITHUB_ENV. --previous gets only the zip of the
# newest published release older than <tag>, and prints PREVIOUS_VERSION. Needs gh and
# GH_TOKEN, with write access for a draft. Used by .github/workflows/release-smoke.yml.
set -euo pipefail

previous=0
if [[ "${1:-}" == --previous ]]; then previous=1; shift; fi
tag="${1:?usage: download-release.sh [--previous] <tag> <dir>}"
dir="${2:?usage: download-release.sh [--previous] <tag> <dir>}"
repo="${GITHUB_REPOSITORY:-$(gh repo view --json nameWithOwner --jq .nameWithOwner)}"
mkdir -p "$dir"

# Every release, newest first, drafts too, as "tag draft id".
releases="$(gh api "repos/$repo/releases" --paginate --jq '.[] | "\(.tag_name) \(.draft) \(.id)"')"

if [[ $previous == 1 ]]; then
  # The newest published release listed after <tag>. A draft is listed too, newest
  # first. A tag with no release at all gets the newest published one.
  listed="$(awk -v tag="$tag" '$1 == tag { print "1"; exit }' <<<"$releases")"
  pick="$(awk -v tag="$tag" -v listed="${listed:-0}" '
    $2 == "false" && $1 != tag && (seen || listed == 0) { print; exit }
    $1 == tag { seen = 1 }' <<<"$releases")"
  [[ -n "$pick" ]] || { echo "no published release before $tag" >&2; exit 1; }
  tag="${pick%% *}"
  names='^tandem-.*[.]zip$'
else
  # Brackets, not backslashes: the pattern goes inside a jq string.
  names='^(tandem-.*[.]zip|tandem[.]dmg|appcast[.]xml|tandem[0-9]+-[0-9]+[.]delta)$'
fi

id="$(awk -v tag="$tag" '$1 == tag { print $3; exit }' <<<"$releases")"
[[ -n "$id" ]] || { echo "no release $tag" >&2; exit 1; }
count=0
while read -r asset name; do
  [[ -n "$asset" ]] || continue
  gh api -H 'Accept: application/octet-stream' "repos/$repo/releases/assets/$asset" > "$dir/$name"
  count=$((count + 1))
done < <(gh api "repos/$repo/releases/$id/assets" --paginate \
  --jq ".[] | select(.name | test(\"$names\")) | \"\(.id) \(.name)\"")
echo "downloaded $count files of $tag into $dir" >&2
[[ $count -gt 0 ]] || { echo "$tag has no tandem files" >&2; exit 1; }

if [[ $previous == 1 ]]; then
  echo "PREVIOUS_VERSION=${tag#v}"
else
  latest="$(gh api "repos/$repo/releases/latest" --jq .tag_name 2>/dev/null || true)"
  echo "RELEASE_IS_LATEST=$([[ "$latest" == "$tag" ]] && echo 1 || echo 0)"
fi
