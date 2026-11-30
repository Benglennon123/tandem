#!/usr/bin/env bash
# Fetches the pinned Sparkle release into the cache and prints its folder. See ADR 0023.
#
# The folder holds Sparkle.framework, which release bundles embed, and bin/ with
# generate_keys, sign_update and generate_appcast. The download is checked against a
# pinned hash, so a changed file never reaches a build.
#
# Usage: scripts/release/sparkle.sh
set -euo pipefail

version=2.10.1
sha256=1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27
dir="${TANDEM_SPARKLE_DIR:-$HOME/Library/Caches/tandem/sparkle-$version}"

if [[ ! -d "$dir/Sparkle.framework" || ! -x "$dir/bin/generate_appcast" ]]; then
  echo "downloading Sparkle $version into $dir" >&2
  work="$(mktemp -d)"
  trap 'rm -rf "$work"' EXIT
  archive="$work/Sparkle-$version.tar.xz"
  if ! curl -fsSL -o "$archive" \
    "https://github.com/sparkle-project/Sparkle/releases/download/$version/Sparkle-$version.tar.xz"; then
    echo "could not download Sparkle. Check the network and try again." >&2
    exit 1
  fi
  actual="$(shasum -a 256 "$archive" | cut -d ' ' -f 1)"
  if [[ "$actual" != "$sha256" ]]; then
    echo "Sparkle $version does not match its pinned hash. Got $actual." >&2
    exit 1
  fi
  mkdir -p "$work/out"
  tar -xf "$archive" -C "$work/out"
  rm -rf "$dir"
  mkdir -p "$(dirname "$dir")"
  mv "$work/out" "$dir"
fi

echo "$dir"
