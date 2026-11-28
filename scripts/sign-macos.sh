#!/usr/bin/env bash
# Signs a release bundle with a Developer ID and the hardened runtime, ready for
# notarization. See ADR 0021.
#
# Signs inside out, as codesign requires: Sparkle's helpers, the frameworks, the CEF
# helpers, tandem-mcp, then the app. Every piece gets a secure timestamp.
#
# Usage: scripts/sign-macos.sh <app>
# Needs TANDEM_SIGN_IDENTITY, such as "Developer ID Application: Name (TEAMID)".
# TANDEM_PASSKEYS_ENTITLED=1 adds the passkey entitlement and the provisioning profile.
set -euo pipefail

app="${1:?usage: scripts/sign-macos.sh <app>}"
: "${TANDEM_SIGN_IDENTITY:?set TANDEM_SIGN_IDENTITY to a Developer ID Application identity}"

entitlements="apps/tandem-shell/release.entitlements"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

sign() {
  codesign --force --timestamp --options runtime --sign "$TANDEM_SIGN_IDENTITY" "$@"
}

# The app also carries the passkey entitlement when Apple granted it. See ADR 0011.
app_entitlements="$entitlements"
if [[ "${TANDEM_PASSKEYS_ENTITLED:-}" == 1 ]]; then
  : "${TANDEM_PROVISIONING_PROFILE:?set TANDEM_PROVISIONING_PROFILE to the profile path}"
  cp "$TANDEM_PROVISIONING_PROFILE" "$app/Contents/embedded.provisionprofile"
  app_entitlements="$work/app.entitlements"
  cp "$entitlements" "$app_entitlements"
  /usr/libexec/PlistBuddy -c \
    'Add :com.apple.developer.web-browser.public-key-credential bool true' "$app_entitlements"
fi

frameworks="$app/Contents/Frameworks"

# Sparkle's own order, from its documentation. The downloader keeps its entitlements.
sparkle="$frameworks/Sparkle.framework"
if [[ -d "$sparkle" ]]; then
  for xpc in "$sparkle/Versions/B/XPCServices/"*.xpc; do
    [[ -e "$xpc" ]] || continue
    if [[ "$(basename "$xpc")" == Downloader.xpc ]]; then
      sign --preserve-metadata=entitlements "$xpc"
    else
      sign "$xpc"
    fi
  done
  sign "$sparkle/Versions/B/Autoupdate"
  sign "$sparkle/Versions/B/Updater.app"
  sign "$sparkle"
fi

cef="$frameworks/Chromium Embedded Framework.framework"
for lib in "$cef/Libraries/"*.dylib; do
  [[ -e "$lib" ]] && sign "$lib"
done
sign "$cef"

for helper_app in "$frameworks/"*Helper*.app; do
  sign --entitlements "$entitlements" "$helper_app"
done
sign "$app/Contents/MacOS/tandem-mcp"
sign --entitlements "$app_entitlements" "$app"

codesign --verify --deep --strict "$app"
echo "signed $app" >&2
