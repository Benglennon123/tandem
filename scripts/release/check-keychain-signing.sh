#!/usr/bin/env bash
# Fails unless a release can keep Chromium's key in the Keychain. Without the keychain
# access group, or the provisioning profile that grants it, the app runs on Chromium's
# mock keychain, or macOS refuses to launch it.
#
# Usage: scripts/release/check-keychain-signing.sh <profile | app>
#   profile  the provisioning profile, checked before a build: a Developer ID profile
#            for this team and tandem's bundle ID that has not expired, and that allows
#            both keychain access groups.
#   app      the signed app, checked before it is notarized: it holds the access groups,
#            its own first, and the profile inside it passes the same check.
# Needs TANDEM_SIGN_IDENTITY, for the team ID at its end.
set -euo pipefail

target="${1:?usage: scripts/release/check-keychain-signing.sh <profile | app>}"
: "${TANDEM_SIGN_IDENTITY:?set TANDEM_SIGN_IDENTITY to a Developer ID Application identity}"

fail() {
  echo "$1" >&2
  exit 1
}

# Prints one value of a plist, or nothing when it is not there.
value() {
  /usr/libexec/PlistBuddy -c "Print $2" "$1" 2>/dev/null || true
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

team="$(sed -n 's/.*(\([A-Z0-9]\{10\}\))$/\1/p' <<<"$TANDEM_SIGN_IDENTITY")"
[[ -n "$team" ]] || fail "no team ID at the end of TANDEM_SIGN_IDENTITY"
# A release always carries the default bundle ID. make-dmg-macos.sh unsets any other.
bundle_script="$(dirname "${BASH_SOURCE[0]}")/bundle-shell-macos.sh"
bundle_id="$(sed -n 's/^bundle_id="${TANDEM_BUNDLE_ID:-\(.*\)}"$/\1/p' "$bundle_script")"
[[ -n "$bundle_id" ]] || fail "no default bundle ID in $bundle_script"
app_id="$team.$bundle_id"

profile="$target"
if [[ "$target" == *.app ]]; then
  codesign -d --entitlements - --xml "$target" >"$work/entitlements.plist" 2>/dev/null \
    || fail "$target is not signed"
  group="$(value "$work/entitlements.plist" :keychain-access-groups:0)"
  [[ "$group" == "$app_id" ]] \
    || fail "$target is signed with the keychain access group '${group:-none}', not $app_id."
  group="$(value "$work/entitlements.plist" :keychain-access-groups:1)"
  [[ "$group" == "$app_id.webauthn" ]] \
    || fail "$target is signed with the passkey group '${group:-none}', not $app_id.webauthn."
  profile="$target/Contents/embedded.provisionprofile"
fi

[[ -f "$profile" && -r "$profile" ]] || fail "no readable provisioning profile at $profile"
# Not `security cms -D`, which adds the signer's certificates to the login keychain. This
# only reads the profile. macOS checks Apple's signature on it at launch.
/usr/bin/openssl smime -verify -noverify -inform DER -in "$profile" \
  -out "$work/profile.plist" 2>/dev/null \
  && plutil -lint -s "$work/profile.plist" >/dev/null 2>&1 \
  || fail "$profile is not a provisioning profile"

profile_id="$(value "$work/profile.plist" :Entitlements:com.apple.application-identifier)"
[[ "$profile_id" == "$app_id" ]] \
  || fail "$profile is for '${profile_id:-no Mac app}', not $app_id. macOS would refuse to launch the app."
# Developer ID profiles allow every group of the team, as TEAM.*. One that lists groups
# by name must list both, or macOS refuses to launch the app.
allowed=()
while group="$(value "$work/profile.plist" ":Entitlements:keychain-access-groups:${#allowed[@]}")" \
  && [[ -n "$group" ]]; do
  allowed+=("$group")
done
for group in "$app_id" "$app_id.webauthn"; do
  found=0
  for pattern in ${allowed[@]+"${allowed[@]}"}; do
    if [[ "$pattern" == "$group" ]] \
      || { [[ "$pattern" == *'*' ]] && [[ "$group" == "${pattern%'*'}"* ]]; }; then
      found=1
    fi
  done
  [[ "$found" == 1 ]] \
    || fail "$profile does not allow the keychain access group $group. macOS would refuse to launch the app."
done
# A development profile names its Macs, so the app would launch here and nowhere else.
[[ "$(value "$work/profile.plist" :ProvisionsAllDevices)" == true ]] \
  || fail "$profile is not a Developer ID profile. The app would launch only on the Macs it names."
# Both are UTC in the same form, so they compare as text.
expires="$(plutil -extract ExpirationDate raw -o - "$work/profile.plist" 2>/dev/null)" \
  || fail "$profile has no expiry date"
[[ "$expires" > "$(date -u +%Y-%m-%dT%H:%M:%SZ)" ]] \
  || fail "$profile expired on $expires. macOS would refuse to launch the app."
