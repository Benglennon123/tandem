#!/usr/bin/env bash
# Fails when a newer stable CEF than the one tandem pins exists for macOS on Apple silicon.
# Each CEF release carries Chromium's security fixes, so falling behind one leaves known
# holes in every tab. Also warns when Chrome stable is a major version ahead of the newest
# CEF, which means fixes are waiting upstream. Needs curl and jq. Run by `just security`
# and the security workflow. See docs/security-checks.md.
set -euo pipefail

cd "$(dirname "$0")/../.."

warn() {
  if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::warning::$1"; else echo "warning: $1"; fi
}
fail() {
  if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::error::$1"; else echo "error: $1"; fi
  exit 1
}

# cef-dll-sys is versioned <crate>+<cef>, such as 158.0.0+158.0.6.
pinned="$(awk '/^name = "cef-dll-sys"$/ { getline; print }' Cargo.lock | sed -E 's/^version = "[^+]*\+([^"]*)"$/\1/')"
[ -n "$pinned" ] || fail "could not read the pinned CEF version from cef-dll-sys in Cargo.lock"

index="$(curl -fsSL --retry 3 https://cef-builds.spotifycdn.com/index.json)"
builds="$(jq -r '.macosarm64.versions[] | select(.channel == "stable") | "\(.cef_version | split("+")[0]) \(.chromium_version)"' <<<"$index")"

pinned_chromium="$(awk -v v="$pinned" '$1 == v { print $2; exit }' <<<"$builds")"
newest="$(sort -V -r <<<"$builds" | head -1)"
newest_cef="${newest%% *}"
newest_chromium="${newest##* }"

chrome="$(curl -fsSL --retry 3 'https://versionhistory.googleapis.com/v1/chrome/platforms/mac/channels/stable/versions?pageSize=1' | jq -r '.versions[0].version')"

echo "pinned CEF ${pinned} (Chromium ${pinned_chromium:-unknown})"
echo "newest stable CEF ${newest_cef} (Chromium ${newest_chromium})"
echo "Chrome stable ${chrome}"

if [ "${chrome%%.*}" -gt "${newest_chromium%%.*}" ]; then
  warn "Chrome stable ${chrome} is ahead of the newest CEF (Chromium ${newest_chromium}). Its security fixes reach tandem once CEF ships them."
fi

if [ "$newest_cef" != "$pinned" ] && [ "$(printf '%s\n%s\n' "$pinned" "$newest_cef" | sort -V | tail -1)" = "$newest_cef" ]; then
  fail "CEF ${newest_cef} (Chromium ${newest_chromium}) is out and tandem pins ${pinned}. Bump CEF to pick up Chromium's security fixes, see docs/cef-codecs.md."
fi
echo "CEF is current"
