# 0016. Dev builds have their own icon, releases ship as a disk image

- Status: accepted
- Date: 2026-11-26

## Context

The human keeps the everyday tandem and whatever they are building on one Mac. `dev-env.sh` already gave each checkout its own profile, socket, bundle id and Dock name, so the two never share cookies or overwrite each other. The icon was still the same, so the Dock and Cmd+Tab showed two identical marks and the only clue was a name in small type.

Separately, there was no way to hand the app to another Mac. The setup doc said to build a release bundle and copy it by hand, which is not something you can send to someone.

## Decision

- `TANDEM_APP_ICON` picks the icon source for the bundle, and the bundle script compiles that `.icon` with `actool` and writes its name into `Info.plist`. `dev-env.sh` sets it to `AppIconDev`, so every dev build is badged without anyone opting in.
- The dev icon is the mark, a fifth smaller, over a rounded ink bar on a `wash` tile. It stays ink on paper like the everyday icon. The accent stays reserved for agent activity. `docs/brand.md` records it.
- The release display name is `tandem`, not `tandem-shell`. The executable and bundle folder keep their names, so helpers and tooling do not move.
- `scripts/release/make-dmg-macos.sh` and `just dmg` build the release app into `target/bundle/dmg-app`, apart from the dev bundle, and always with the everyday name, icon and bundle id. They write a compressed disk image with an `/Applications` shortcut. The file name carries the version and the commit.
- The image opens on a sheet of `paper`: the app and Applications side by side, a hairline arrow between them, one serif line and the version in mono. `scripts/release/dmg/background.swift` draws it at 1x and 2x.
- `dmgbuild` writes the image and its Finder layout directly, so no Finder window opens and the build works headless. It is pinned and installed into a venv under `~/Library/Caches/tandem` on first use.
- `TANDEM_VERSION` stamps `Info.plist` and the image name. It defaults to `0.0.0`.
- Without a Developer ID the app gets an ad hoc signature over the whole bundle, so a copy never reads as damaged. Developer ID signing and notarization need a hardened runtime that CEF has not been tested with, so they stay out until someone needs them.

## Consequences

Easier:

- A dev build is recognisable at a glance, even with both apps running and the Dock crowded.
- A release app goes to another Mac as one file, with the usual drag to Applications.
- Two images of the same version can sit on disk because the commit is in the name.

Harder:

- Two icon sources must be kept in step. Change the mark in one and the other looks old.
- A downloaded image is quarantined. The first open needs Open Anyway in System Settings, Privacy & Security, until the app is notarized.
- The first `just dmg` needs the network and `python3` to install `dmgbuild`.
- The version is manual. Nothing derives it from tags, and the default stays 0.0.0 until someone sets it.
