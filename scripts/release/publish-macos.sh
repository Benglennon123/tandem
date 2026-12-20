#!/usr/bin/env bash
# Publishes a release made by release-macos.sh on this repo's GitHub Releases. See
# releasing.md in the private tandem-notes repo.
#
# The release goes up as a draft under the tag v<version>, its files are uploaded, the
# launch-check and release-smoke workflows check it on GitHub's macOS runners, and only
# then is it published and marked latest. So the site's /appcast.xml never points
# at a release that is missing a file. Running it again uploads only the files that are
# missing or differ, so a failed run can simply be repeated.
#
# Files, named as the site expects (site/src/lib/releases.ts):
#   tandem.dmg                the disk image, under one name so /download finds it
#   tandem-<version>.zip      the full update
#   tandem<build>-<old>.delta each delta to this build
#   appcast.xml               the feed, listing every version
#   source-*                  the source of FFmpeg, CEF and adblock-rust, see sources.sh
#
# The release text is the notes the appcast carries, tandem-<version>.md in the
# releases folder, copied there from docs/release-notes/ by release-macos.sh.
#
# Usage: scripts/release/publish-macos.sh <version>
#
# Needs:
#   the tag v<version> pushed to this repo, on the release commit.
#   TANDEM_RELEASES_DIR   the same folder release-macos.sh used. Optional.
#   gh, signed in with write access to this repo and Benglennon123/homebrew-tap.
set -euo pipefail

version="${1:?usage: scripts/release/publish-macos.sh <version>}"
repo="$(gh repo view --json nameWithOwner --jq .nameWithOwner)"
releases="${TANDEM_RELEASES_DIR:-$HOME/Library/Application Support/tandem-releases}"
tag="v$version"
dmg="target/release-$version/tandem-$version.dmg"
archive="$releases/tandem-$version.zip"
appcast="$releases/appcast.xml"

for file in "$dmg" "$archive" "$appcast"; do
  if [[ ! -f "$file" ]]; then
    echo "no $file. Make the release first: just release $version" >&2
    exit 1
  fi
done
# Unsigned tries are for this Mac only. Every other Mac refuses them.
if ! xcrun stapler validate -q "$dmg" >/dev/null 2>&1; then
  echo "$dmg is not notarized. Publish only a release made without --unsigned." >&2
  exit 1
fi

# The appcast must be this release's own: its newest entry is this build. Publishing
# an older version would otherwise mark it latest with a feed that names a newer one.
build="$(unzip -p "$archive" tandem.app/Contents/Info.plist | plutil -extract CFBundleVersion raw -o - -)"
newest="$(grep -o '<sparkle:version>[0-9]*</sparkle:version>' "$appcast" | tr -dc '0-9\n' | sort -n | tail -n 1)"
if [[ "$build" != "$newest" ]]; then
  echo "$appcast is newest at build $newest, but $version is build $build. Publish the newest release." >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -c "$dmg" "$work/tandem.dmg" 2>/dev/null || cp "$dmg" "$work/tandem.dmg"
files=("$work/tandem.dmg" "$archive")
# The source of the copyleft code in the app goes up with it, from the CEF it was built
# with. The app's source.html names these files. See docs/licenses.md.
cef="$(unzip -p "$archive" "tandem.app/Contents/Frameworks/Chromium Embedded Framework.framework/Resources/Info.plist" |
  plutil -extract CFBundleShortVersionString raw -o - -)"
cef_root="${CEF_CODECS_INSTALL:-$HOME/.local/share/cef-codecs}"
scripts/release/sources.sh "$work/sources" "$cef_root/${cef%.0}/cef_macos_aarch64"
files+=("$work/sources"/*)
shopt -s nullglob
files+=("$releases/tandem$build-"*.delta)
shopt -u nullglob

# The same notes as the update window, then how to install.
body="$work/notes.md"
if [[ -s "$releases/tandem-$version.md" ]]; then
  cat "$releases/tandem-$version.md" >"$body"
  printf '\n' >>"$body"
fi
echo "tandem $version for macOS. New installs: download tandem.dmg." >>"$body"

# The tag is the release commit, pushed by hand. Never let gh make one.
if ! gh release view "$tag" --repo "$repo" >/dev/null 2>&1; then
  gh release create "$tag" --repo "$repo" --draft --title "tandem $version" \
    --notes-file "$body" --verify-tag
fi

# Uploads the files not already there at the same size. $@: paths.
upload_missing() {
  local present file name size
  present="$(gh release view "$tag" --repo "$repo" --json assets --jq '.assets[] | "\(.name) \(.size)"')"
  for file in "$@"; do
    name="$(basename "$file")"
    size="$(stat -f %z "$file")"
    if grep -qxF "$name $size" <<<"$present"; then
      echo "$name is already up" >&2
    else
      gh release upload "$tag" --repo "$repo" --clobber "$file"
    fi
  done
}

# The feed goes up with the rest: release-smoke checks it in the draft. A draft is never
# latest, and the site serves the feed from latest, so no copy sees it before publishing.
upload_missing "${files[@]}" "$appcast"

# The draft's tandem must launch on macOS 15 and the newest, and pass every release
# check a machine can do, before anyone gets it. launch-check and release-smoke run on
# GitHub's runners side by side, in about 10 minutes. A failure leaves the release a
# draft. See "Launch check" in docs/performance.md and docs/smoke-test.md.

# Starts workflow $1 on the tag and prints its run ID.
start_workflow() {
  local workflow=$1 started run_url run_id
  started="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  run_url="$(gh workflow run "$workflow" --repo "$repo" --ref main -f tag="$tag" 2>&1 |
    grep -Eo 'https://[^ ]+/actions/runs/[0-9]+' | tail -n 1 || true)"
  run_id="${run_url##*/}"
  # An older gh prints no URL, so find the run it started.
  for _ in $(seq 1 30); do
    [[ -n "$run_id" ]] && break
    sleep 2
    run_id="$(gh run list --repo "$repo" --workflow "$workflow" --event workflow_dispatch \
      --created ">=$started" --limit 1 --json databaseId --jq '.[0].databaseId // empty')"
  done
  echo "$run_id"
}

echo "checking $tag on GitHub's macOS runners" >&2
launch_run="$(start_workflow launch-check.yml)"
smoke_run="$(start_workflow release-smoke.yml)"
if [[ -z "$launch_run" || -z "$smoke_run" ]]; then
  echo "the launch check or release smoke did not start. $tag stays a draft." >&2
  exit 1
fi
failed=0
for run_id in "$launch_run" "$smoke_run"; do
  if ! gh run watch "$run_id" --repo "$repo" --exit-status >/dev/null; then
    echo "$tag failed a check on the runners, so it stays a draft:" >&2
    gh run view "$run_id" --repo "$repo" --json url --jq .url >&2
    failed=1
  fi
done
[[ $failed == 0 ]] || exit 1
echo "$tag launched and passed release-smoke on every runner" >&2

gh release edit "$tag" --repo "$repo" --notes-file "$body" --draft=false --latest >/dev/null
echo "published $tag on $repo" >&2

# Now the site's update URLs lead to this release, so a second release-smoke run follows
# them too. Nothing waits on it. Look at it before you announce the release.
smoke_live="$(start_workflow release-smoke.yml)"
echo "release-smoke checks the published release and its site URLs in run $smoke_live" >&2

# Last, so Homebrew never names a disk image that is not up yet. If this fails, run
# scripts/release/bump-cask.sh "$version" "$dmg" by hand.
scripts/release/bump-cask.sh "$version" "$work/tandem.dmg"
gh release view "$tag" --repo "$repo" --json url --jq .url
