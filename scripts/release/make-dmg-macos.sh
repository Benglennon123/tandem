#!/usr/bin/env bash
# Builds the visible shell and packages it as a disk image for another Mac.
#
# The window is a sheet of paper that retells the mark: the app in a solid circle on
# the left, Applications in an open ring on the right, an arrow through the lens where
# they meet, one line in the serif and the agent's reply in mono. dmgbuild writes the Finder
# data directly, so no Finder window opens and the build works headless.
#
# Usage: scripts/release/make-dmg-macos.sh [--debug] [output-dir]
#   --debug     a debug build, for trying the packaging without a release build
#   output-dir  where the image lands. Default target/bundle
#
# TANDEM_VERSION sets the version in Info.plist and the image name. Use digits and dots.
# TANDEM_TELEMETRY_KEY is the PostHog project key a release sends usage and crash
# reports with. Without it the build sends nothing. See docs/telemetry.md.
# TANDEM_FEEDBACK_SURVEY is the PostHog survey Send feedback answers. Without it the
# feedback form says this build can't send.
# TANDEM_WORKOS_CLIENT_ID is the WorkOS client the account signs in with. Without it
# the build uses the staging client.
set -euo pipefail

profile=release
if [[ "${1:-}" == "--debug" ]]; then
  profile=debug
  shift
fi
out_dir="${1:-target/bundle}"
if [[ "$profile" == release && -z "${TANDEM_TELEMETRY_KEY:-}" ]]; then
  echo "TANDEM_TELEMETRY_KEY is not set. This build will send no usage or crash reports." >&2
fi
if [[ "$profile" == release && -z "${TANDEM_FEEDBACK_SURVEY:-}" ]]; then
  echo "TANDEM_FEEDBACK_SURVEY is not set. This build can't send feedback." >&2
fi
if [[ "$profile" == release && -z "${TANDEM_WORKOS_CLIENT_ID:-}" ]]; then
  echo "TANDEM_WORKOS_CLIENT_ID is not set. The tandem account in this build signs in with the staging client." >&2
fi

version="${TANDEM_VERSION:-0.0.0}"
# The commit keeps two images of the same version apart on disk.
label="$version"
commit=""
if git rev-parse --git-dir >/dev/null 2>&1; then
  commit="$(git rev-parse --short HEAD)"
  label="$version-$commit"
fi

bundle_args=()
if [[ "$profile" == release ]]; then
  bundle_args+=(--release)
fi

# The image always carries the everyday identity, even from a shell that sourced
# dev-env.sh. It bundles into its own folder, so it never replaces a dev build that
# `just shell` left running in target/bundle.
unset TANDEM_APP_NAME TANDEM_APP_ICON TANDEM_BUNDLE_ID TANDEM_DEV_DIR
app_dir="$out_dir/dmg-app"
# Prints its progress on stderr, so stdout is only the app path.
app="$(TANDEM_VERSION="$version" scripts/release/bundle-shell-macos.sh \
  ${bundle_args[@]+"${bundle_args[@]}"} "$app_dir")"

# With a Developer ID, sign for notarization. Without one, seal the
# whole bundle with an ad hoc signature. A copied app with a broken seal reads as
# damaged; a sealed one only asks to be allowed once.
if [[ -n "${TANDEM_SIGN_IDENTITY:-}" && "${TANDEM_RELEASE_SIGN:-}" == 1 ]]; then
  scripts/release/sign-macos.sh "$app"
elif [[ "${TANDEM_PASSKEYS_ENTITLED:-}" != 1 ]]; then
  codesign --force --deep --sign - "$app"
fi
codesign --verify --deep --strict "$app"
icon_name="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIconFile' "$app/Contents/Info.plist")"

# dmgbuild is the one tool that can place icons and draw a background without Finder.
# It is pure Python, so keep a pinned copy in the cache instead of installing it wide.
tool_version=2.0.0
py_version="$(python3 -c 'import sys; print(f"{sys.version_info.major}.{sys.version_info.minor}")')"
tool_dir="${TANDEM_DMG_TOOLS:-$HOME/Library/Caches/tandem/dmgbuild-$tool_version-py$py_version}"
if [[ ! -x "$tool_dir/bin/dmgbuild" ]]; then
  echo "installing dmgbuild $tool_version into $tool_dir" >&2
  python3 -m venv "$tool_dir"
  if ! "$tool_dir/bin/pip" install --quiet --disable-pip-version-check \
    "dmgbuild==$tool_version" "ds_store==1.3.4" "mac_alias==2.2.4"; then
    echo "could not install dmgbuild. Check the network, then run just dmg again." >&2
    exit 1
  fi
fi

work="$out_dir/dmg-work"
rm -rf "$work"
mkdir -p "$work"

# Draw the background at 1x and 2x, so it stays sharp on Retina displays.
bg_bin="$out_dir/dmg-tools/background"
mkdir -p "$out_dir/dmg-tools"
if [[ ! -x "$bg_bin" || scripts/release/dmg/background.swift -nt "$bg_bin" ]]; then
  swiftc -O scripts/release/dmg/background.swift -o "$bg_bin"
fi
"$bg_bin" 1 "$work/background.png" "$version" "$commit"
"$bg_bin" 2 "$work/background@2x.png" "$version" "$commit"

# 660x420 of paper, plus the 32 pt title bar the Finder adds above it. The icon centers
# match the circles in background.swift. The app icon doubles as the volume icon, so
# the mounted disk on the desktop is the tandem mark too.
settings="$work/settings.json"
"$tool_dir/bin/python" - "$settings" "$app" "$work/background.png" \
  "$app/Contents/Resources/$icon_name.icns" <<'PY'
import json
import sys

settings, app, background, icon = sys.argv[1:5]
spec = {
    "title": "tandem",
    "icon": icon,
    "background": background,
    # LZMA. A quarter smaller than zlib's UDZO, and every macOS we support opens it.
    "format": "ULMO",
    "filesystem": "HFS+",
    "icon-size": 128,
    "text-size": 13,
    "window": {"position": {"x": 200, "y": 140}, "size": {"width": 660, "height": 452}},
    "contents": [
        {"x": 210, "y": 168, "type": "file", "path": app, "name": "tandem.app",
         "hide_extension": True},
        {"x": 450, "y": 168, "type": "link", "path": "/Applications"},
    ],
}
with open(settings, "w") as f:
    json.dump(spec, f, indent=2)
    f.write("\n")
PY

dmg="$out_dir/tandem-$label.dmg"
rm -f "$dmg"
"$tool_dir/bin/dmgbuild" -s "$settings" tandem "$dmg"
hdiutil verify -quiet "$dmg"
rm -rf "$work"

echo "$dmg"
