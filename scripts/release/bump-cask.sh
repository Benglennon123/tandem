#!/usr/bin/env bash
# Points the Homebrew cask at a published release. publish-macos.sh runs it last.
#
# The cask is Casks/tandem-browser.rb in Benglennon123/homebrew-tap, so that
# `brew install --cask benglennon123/tap/tandem-browser` gets the newest disk image.
# It sets the cask's version and the disk image's sha256, then commits through the
# GitHub API, so nothing is cloned. Running it again for the same release changes
# nothing.
#
# Usage: scripts/release/bump-cask.sh <version> <path to the published tandem.dmg>
#
# Needs gh, signed in with write access to the tap.
set -euo pipefail

version="${1:?usage: scripts/release/bump-cask.sh <version> <dmg>}"
dmg="${2:?usage: scripts/release/bump-cask.sh <version> <dmg>}"
tap="Benglennon123/homebrew-tap"
path="Casks/tandem-browser.rb"

sha="$(shasum -a 256 "$dmg" | cut -d ' ' -f 1)"
file="$(gh api "repos/$tap/contents/$path")"
old="$(jq -r .content <<<"$file" | base64 -D)"
new="$(sed -E \
  -e "s/^  version \"[^\"]*\"/  version \"$version\"/" \
  -e "s/^  sha256 \"[^\"]*\"/  sha256 \"$sha\"/" <<<"$old")"

if [[ "$new" == "$old" ]]; then
  echo "the cask already names $version" >&2
  exit 0
fi
if ! grep -qx "  version \"$version\"" <<<"$new" || ! grep -qx "  sha256 \"$sha\"" <<<"$new"; then
  echo "could not find the version and sha256 lines in $tap/$path" >&2
  exit 1
fi

gh api --method PUT "repos/$tap/contents/$path" \
  -f message="Update tandem-browser to $version" \
  -f content="$(base64 <<<"$new")" \
  -f sha="$(jq -r .sha <<<"$file")" >/dev/null
echo "cask points at $version" >&2
