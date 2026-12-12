#!/usr/bin/env bash
# Builds tandem-shell with CEF and lays it out as a macOS app bundle.
#
# Layout, as CEF requires on macOS:
#   tandem-shell.app/Contents/MacOS/tandem-shell        the browser, broker and MCP server
#   tandem-shell.app/Contents/MacOS/tandem-mcp          the command agents run (stdio bridge)
#   tandem-shell.app/Contents/Resources/Assets.car      the app icon, light and dark
#   tandem-shell.app/Contents/Resources/Fonts/          Geist and Geist Mono, the brand faces
#   tandem-shell.app/Contents/Resources/licenses/       open source licenses, see licenses.sh
#   tandem-shell.app/Contents/Frameworks/Chromium Embedded Framework.framework
#   tandem-shell.app/Contents/Frameworks/libtandem_sandbox.dylib     starts each helper's sandbox
#   tandem-shell.app/Contents/Frameworks/tandem-shell Helper*.app   (one per process type)
#   tandem-shell.app/Contents/Frameworks/Sparkle.framework           (with TANDEM_UPDATES=1)
#
# TANDEM_UPDATES=1 makes a build that updates itself (ADR 0023). It embeds Sparkle and
# writes the feed and signing key into Info.plist. It needs TANDEM_SITE_URL and the
# public key in apps/tandem-shell/sparkle-public-key, which `just update-keys` writes.
#
# Usage: scripts/release/bundle-shell-macos.sh [--release] [output-dir]
# Needs CEF_PATH. The justfile points it at our codec build (docs/cef-codecs.md).
set -euo pipefail

profile=debug
cargo_flags=()
if [[ "${1:-}" == "--release" ]]; then
  profile=release
  cargo_flags+=(--release)
  shift
fi
out_dir="${1:-target/bundle}"

: "${CEF_PATH:?set CEF_PATH, for example to \$HOME/.local/share/cef-codecs}"
# The CEF version the binaries are built against, from the cef-dll-sys version.
cef_version="$(awk '/^name = "cef-dll-sys"$/ { getline; sub(/.*\+/, ""); sub(/"$/, ""); print; exit }' Cargo.lock)"

# cef-dll-sys downloads the official CEF into CEF_PATH when it holds no build of this
# version, and that build has no H.264 or AAC. Our build carries tandem-codecs.txt.
# Only the official path, ~/.local/share/cef, may hold a build without it. A codec
# build of an older version does not count: after a CEF bump it sits beside the
# official download, which would ship without codecs.
if [[ "$CEF_PATH" != "$HOME/.local/share/cef" ]] \
  && [[ -z "$(find "$CEF_PATH/$cef_version" -maxdepth 2 -name tandem-codecs.txt 2>/dev/null)" ]]; then
  echo "no CEF $cef_version build in $CEF_PATH. Run just build-cef-codecs (about 3 hours, see" >&2
  echo "docs/cef-codecs.md), or set CEF_PATH=\$HOME/.local/share/cef for the official" >&2
  echo "download without H.264 and AAC." >&2
  exit 1
fi

name="tandem-shell"
helper_bin="tandem-shell-helper"
# Dev builds set these, so each worktree shows under its own name and icon. See dev-env.sh.
bundle_id="${TANDEM_BUNDLE_ID:-com.tandem-browser.tandem}"
display_name="${TANDEM_APP_NAME:-tandem}"
icon_name="${TANDEM_APP_ICON:-AppIcon}"
version="${TANDEM_VERSION:-0.0.0}"
# Sparkle compares CFBundleVersion, so it must rise with every release. The commit
# count on main does.
build="${TANDEM_BUILD:-$(git rev-list --count HEAD 2>/dev/null || echo 0)}"

sparkle_dir=""
if [[ "${TANDEM_UPDATES:-}" == 1 ]]; then
  : "${TANDEM_SITE_URL:?set TANDEM_SITE_URL to the site, such as https://example.com}"
  # TANDEM_UPDATE_PUBLIC_KEY_FILE swaps in a throwaway key for trying updates. See releasing.md in the private tandem-notes repo.
  key_file="${TANDEM_UPDATE_PUBLIC_KEY_FILE:-apps/tandem-shell/sparkle-public-key}"
  if [[ ! -s "$key_file" ]]; then
    echo "no $key_file. Run just update-keys once to make the signing key." >&2
    exit 1
  fi
  sparkle_dir="$(scripts/release/sparkle.sh)"
fi

cargo build ${cargo_flags[@]+"${cargo_flags[@]}"} -p tandem-shell --features cef --bins
cargo build ${cargo_flags[@]+"${cargo_flags[@]}"} -p tandem-mcp-stdio

target_dir="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
bin_dir="$target_dir/$profile"

# The app and helper must link the framework at launch (apps/tandem-shell/build.rs,
# ADR 0042). If the framework was not under CEF_PATH when the build script ran, as when
# cef-dll-sys downloads it in the same build, they fall back to dlopen and every
# process holds 12.5 MB more. The build script reruns once the framework is there, so
# build once more, then refuse to bundle a helper that still does not link it.
links_framework() {
  otool -L "$bin_dir/tandem-shell-helper" | grep -qF "Chromium Embedded Framework.framework"
}
if ! links_framework; then
  echo "the helper does not link the CEF framework at launch yet, building again" >&2
  cargo build ${cargo_flags[@]+"${cargo_flags[@]}"} -p tandem-shell --features cef --bins
fi
if ! links_framework; then
  echo "the helper still loads the CEF framework with dlopen, which costs 12.5 MB in" >&2
  echo "every process. Check that CEF_PATH holds the framework. See ADR 0042." >&2
  exit 1
fi

# The helper must load the library that starts the sandbox before every other one, or
# their initializers run with the human's full rights (ADR 0075).
sandbox_lib="libtandem_sandbox.dylib"
first_library="$(otool -L "$bin_dir/tandem-shell-helper" | awk 'NR == 2 { print $1 }')"
if [[ "$first_library" != "@executable_path/../../../$sandbox_lib" ]]; then
  echo "the helper loads $first_library before $sandbox_lib, so it would run code" >&2
  echo "outside the sandbox. See apps/tandem-shell/src/bin/helper.rs." >&2
  exit 1
fi

# cef-dll-sys puts the distribution at $CEF_PATH/<cef version>/cef_macos_<arch>, or uses
# $CEF_PATH directly if it already holds one. Take the version the binaries were built
# against: after a CEF bump both versions sit side by side, and a framework of the other
# version would not match the binaries.
framework="$(find "$CEF_PATH/$cef_version" "$CEF_PATH" -maxdepth 2 -type d -name 'Chromium Embedded Framework.framework' 2>/dev/null | head -n 1)"
if [[ -z "$cef_version" || -z "$framework" ]]; then
  echo "no CEF $cef_version framework under $CEF_PATH. Build once with --features cef to download it." >&2
  exit 1
fi

# Copies as APFS clones where the disk allows, so every worktree's bundle shares
# the CEF framework's blocks instead of holding its own copy.
clone() {
  cp -c "$@" 2>/dev/null || cp "$@"
}

app="$out_dir/$name.app"

# A debug bundle whose inputs have not changed since the last one is left as it is,
# which saves a few seconds on every benchmark and check that bundles first. The stamp
# covers this script, the settings above, the binaries cargo just built, the CEF
# framework and the files copied in. Release, update and signed builds always bundle,
# and so does a bundle made elsewhere than target/bundle, such as the image's, which
# is signed after.
stamp=""
if [[ "$profile" == debug && "$out_dir" == target/bundle && -z "$sparkle_dir" \
  && "${TANDEM_PASSKEYS_ENTITLED:-}" != 1 ]]; then
  stamp="$(
    {
      printf '%s\n' "$bundle_id" "$display_name" "$icon_name" "$version" "$build" \
        "${TANDEM_LICENSES_RUST:-}" "$framework" "$bin_dir"
      stat -f '%N %m %z' "$bin_dir/$name" "$bin_dir/$helper_bin" "$bin_dir/tandem-mcp-stdio" \
        "$bin_dir/$sandbox_lib" "$framework" "$0" scripts/release/licenses.sh
      find apps/tandem-shell/bundle "apps/tandem-shell/$icon_name.icon" -type f -exec stat -f '%N %m %z' {} + | sort
    } | shasum -a 256 | cut -d' ' -f1
  )"
  if [[ -f "$app.stamp" && "$(cat "$app.stamp")" == "$stamp" ]]; then
    echo "$app"
    exit 0
  fi
fi

rm -f "$app.stamp"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks" "$app/Contents/Resources"

# Fills in the main app's Info.plist from its checked-in template, which also holds the
# privacy usage strings. $1: plist path.
write_app_plist() {
  # Escapes a value for XML, then for the sed replacement.
  esc() {
    printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g' -e 's/[&|\\]/\\&/g'
  }
  sed -e "s|@DISPLAY_NAME@|$(esc "$display_name")|g" \
    -e "s|@EXECUTABLE@|$(esc "$name")|g" \
    -e "s|@BUNDLE_ID@|$(esc "$bundle_id")|g" \
    -e "s|@VERSION@|$(esc "$version")|g" \
    -e "s|@BUILD@|$(esc "$build")|g" \
    -e "s|@ICON_NAME@|$(esc "$icon_name")|g" \
    apps/tandem-shell/bundle/Info.plist > "$1"
  if grep -q '@[A-Z_]*@' "$1"; then
    echo "unfilled placeholder in $1" >&2
    exit 1
  fi
  if [[ -n "$sparkle_dir" ]]; then
    # Checks every hour, the shortest Sparkle allows, so a release reaches people the
    # day it ships. Downloads in the background and installs on quit. The human's
    # setting can turn the checks off. See crates/tandem-ui-mac/src/mac/updater/mod.rs.
    local plist=/usr/libexec/PlistBuddy
    "$plist" -c "Add :SUFeedURL string ${TANDEM_SITE_URL%/}/appcast.xml" "$1"
    "$plist" -c "Add :SUPublicEDKey string $(tr -d '[:space:]' < "$key_file")" "$1"
    "$plist" -c "Add :SUEnableAutomaticChecks bool true" "$1"
    "$plist" -c "Add :SUScheduledCheckInterval integer 3600" "$1"
    "$plist" -c "Add :SUAllowsAutomaticUpdates bool true" "$1"
    "$plist" -c "Add :SUAutomaticallyUpdate bool true" "$1"
  fi
  # A dev build's own profile goes in its plist. macOS reopens an app by itself, as
  # after a screen recording grant, without the --env values it was opened with, and
  # the build would then open the everyday profile. `open --env` still wins.
  if [[ -n "${TANDEM_DEV_DIR:-}" ]]; then
    local var
    for var in TANDEM_PROFILE TANDEM_CEF_CACHE TANDEM_SOCKET; do
      if [[ -n "${!var:-}" ]]; then
        plutil -insert "LSEnvironment.$var" -string "${!var}" "$1"
      fi
    done
  fi
}

# Writes a helper's Info.plist. $1: plist path, $2: executable name, $3: bundle id.
write_helper_plist() {
  cat > "$1" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>$2</string>
  <key>CFBundleExecutable</key><string>$2</string>
  <key>CFBundleIdentifier</key><string>$3</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>$2</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$build</string>
  <key>LSEnvironment</key><dict><key>MallocNanoZone</key><string>0</string></dict>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>LSUIElement</key><string>1</string>
</dict>
</plist>
PLIST
}

clone "$bin_dir/$name" "$app/Contents/MacOS/$name"
write_app_plist "$app/Contents/Info.plist"
# The icon source is an Icon Composer file. actool turns it into Assets.car, which holds
# the light and dark icons for macOS 26 and later, and AppIcon.icns for older systems.
# Paths are absolute: actool can run in a shared daemon that resolves relative paths
# against another checkout's directory.
if xcrun --find actool >/dev/null 2>&1; then
  abs_app="$(cd "$app" && pwd)"
  abs_out="$(cd "$out_dir" && pwd)"
  xcrun actool "$PWD/apps/tandem-shell/$icon_name.icon" --compile "$abs_app/Contents/Resources" \
    --platform macosx --minimum-deployment-target 11.0 --app-icon "$icon_name" \
    --output-partial-info-plist "$abs_out/icon-partial.plist" >/dev/null
  rm -f "$abs_out/icon-partial.plist"
else
  echo "actool not found, so the app has no icon. Install Xcode to add it." >&2
fi

# The brand faces. Info.plist names this folder in ATSApplicationFontsPath, so macOS
# loads them for the app alone, before the first window draws.
mkdir -p "$app/Contents/Resources/Fonts"
clone apps/tandem-shell/bundle/Fonts/*.ttf apps/tandem-shell/bundle/Fonts/OFL-geist.txt "$app/Contents/Resources/Fonts/"

# Agents run this. It finds the app it sits in and starts it when needed.
clone "$bin_dir/tandem-mcp-stdio" "$app/Contents/MacOS/tandem-mcp"

clone -R "$framework" "$app/Contents/Frameworks/"
# tandem is in English only, so the other 200 or so locale files are 50 MB of nothing.
# Each language's folder stays, holding a link to the English strings, so Chromium can
# take the macOS language as its locale and pages format dates and numbers in it. The
# gendered variants go. The engine picks the locale and languages (languages.rs).
resources="$app/Contents/Frameworks/Chromium Embedded Framework.framework/Resources"
rm -rf "$resources"/*_FEMININE.lproj "$resources"/*_MASCULINE.lproj "$resources"/*_NEUTER.lproj
for dir in "$resources"/*.lproj; do
  [[ "$dir" == "$resources/en.lproj" ]] && continue
  rm -rf "$dir"
  mkdir "$dir"
  ln -s ../en.lproj/locale.pak "$dir/locale.pak"
done
clone "$bin_dir/$sandbox_lib" "$app/Contents/Frameworks/$sandbox_lib"
if [[ -n "$sparkle_dir" ]]; then
  # ditto keeps the framework's symlinks, which its signature covers.
  ditto "$sparkle_dir/Sparkle.framework" "$app/Contents/Frameworks/Sparkle.framework"
fi

# The open source licenses the app ships with, which Settings, Updates opens. A release
# fails here if a crate's license is not accepted in about.toml. Debug bundles skip the
# Rust crates, which take cargo-about about 30 seconds, unless TANDEM_LICENSES_RUST=1.
# See docs/licenses.md.
if [[ "$profile" == debug ]]; then
  export TANDEM_LICENSES_RUST="${TANDEM_LICENSES_RUST:-0}"
else
  export TANDEM_LICENSES_RUST=1
fi
scripts/release/licenses.sh "$app/Contents/Resources/licenses" "$(dirname "$framework")" \
  ${sparkle_dir:+"$sparkle_dir"}

# The helper links the framework at launch (apps/tandem-shell/build.rs), by its install
# name, which is relative to the main app. Helpers sit three levels deeper, so the copy
# they get points there. Changing the path voids the linker's signature, so it is signed
# again, ad hoc.
cef_install_name="@executable_path/../Frameworks/Chromium Embedded Framework.framework/Chromium Embedded Framework"
helper_exe="$out_dir/$helper_bin"
cp "$bin_dir/$helper_bin" "$helper_exe"
if otool -L "$helper_exe" | grep -qF "$cef_install_name"; then
  install_name_tool -change "$cef_install_name" \
    "@executable_path/../../../Chromium Embedded Framework.framework/Chromium Embedded Framework" \
    "$helper_exe" 2>/dev/null
  codesign --force --sign - "$helper_exe"
fi
# CEF looks for these exact names next to the framework.
for suffix in "" " (GPU)" " (Renderer)" " (Plugin)" " (Alerts)"; do
  helper="$name Helper$suffix"
  helper_app="$app/Contents/Frameworks/$helper.app"
  mkdir -p "$helper_app/Contents/MacOS"
  clone "$helper_exe" "$helper_app/Contents/MacOS/$helper"
  id_suffix="$(echo "$suffix" | tr -d ' ()' | tr '[:upper:]' '[:lower:]')"
  write_helper_plist "$helper_app/Contents/Info.plist" "$helper" "$bundle_id.helper${id_suffix:+.$id_suffix}"
done
rm -f "$helper_exe"

# Signing for passkeys, opt in. Needs an identity, and a provisioning profile with the
# Web Browser Public Key Credential capability Apple granted the team. See ADR 0011.
# Without these the bundle stays unsigned and passkeys stay off.
if [[ "${TANDEM_PASSKEYS_ENTITLED:-}" == 1 ]]; then
  : "${TANDEM_SIGN_IDENTITY:?set TANDEM_SIGN_IDENTITY to sign with the passkey entitlement}"
  : "${TANDEM_PROVISIONING_PROFILE:?set TANDEM_PROVISIONING_PROFILE to the profile path}"
  cp "$TANDEM_PROVISIONING_PROFILE" "$app/Contents/embedded.provisionprofile"
  codesign --force --sign "$TANDEM_SIGN_IDENTITY" "$app/Contents/Frameworks/$sandbox_lib"
  for helper_app in "$app/Contents/Frameworks/"*Helper*.app; do
    codesign --force --sign "$TANDEM_SIGN_IDENTITY" "$helper_app"
  done
  codesign --force --sign "$TANDEM_SIGN_IDENTITY" \
    "$app/Contents/Frameworks/Chromium Embedded Framework.framework"
  codesign --force --sign "$TANDEM_SIGN_IDENTITY" "$app/Contents/MacOS/tandem-mcp"
  codesign --force --sign "$TANDEM_SIGN_IDENTITY" \
    --entitlements apps/tandem-shell/bundle/tandem-shell.entitlements "$app"
fi

# Written last, so a bundle cut short is never taken as current.
if [[ -n "$stamp" ]]; then
  echo "$stamp" > "$app.stamp"
fi

echo "$app"
