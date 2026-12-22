#!/usr/bin/env python3
"""Checks a release's files the way a Mac that downloads them would, without running it.

    scripts/release/release-check.py <dir> <tag> [--site URL] [--live]

<dir> holds the release's files as GitHub serves them: tandem-<version>.zip, tandem.dmg,
appcast.xml and its .delta files. The release-smoke workflow downloads them, published
or draft. Prints one PASS, FAIL or SKIP line per check and exits 1 if any failed.

The checks: the code signature and Gatekeeper on the app and the disk image, the staple,
that the disk image holds the same app as the update, the team and hardened runtime on
every signed part, each process's entitlements against apps/tandem-shell/bundle, the
version and update key in Info.plist, the open source licenses page, and the appcast:
its newest entry is this build, each archive and delta is there at its length and its
EdDSA signature holds. --live also follows the site's update URLs to their files, which
works only once the release is published and latest.
"""

import argparse
import json
import os
import plistlib
import re
import subprocess
import sys
import tempfile
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BUNDLE = ROOT / "apps/tandem-shell/bundle"
SPARKLE = "{http://www.andymatuschak.org/xml-namespaces/sparkle}"
# Names the licenses page must carry. See docs/licenses.md and smoke test 16f.
PASSKEY = "com.apple.developer.web-browser.public-key-credential"
LICENSE_NAMES = ["tandem", "Chromium", "Chromium Embedded Framework", "V8", "EasyList",
                 "EasyPrivacy", "Geist", "Sparkle"]

results = []


def report(check, ok, detail=""):
    word = {True: "PASS", False: "FAIL", None: "SKIP"}[ok]
    results.append(ok)
    print(f"{word} {check}{': ' + detail if detail else ''}", flush=True)


def run(*args):
    """Runs a command. Returns (exit code, stdout and stderr together)."""
    p = subprocess.run(args, capture_output=True, text=True)
    return p.returncode, (p.stdout + p.stderr).strip()


def plist(path):
    with open(path, "rb") as f:
        return plistlib.load(f)


def entitlements(code):
    _, out = run("codesign", "-d", "--entitlements", "-", "--xml", str(code))
    start = out.find("<?xml")
    if start < 0:
        return {}
    return plistlib.loads(out[start:out.rfind("</plist>") + 8].encode())


def signing_info(code):
    _, out = run("codesign", "-dv", "--verbose=2", str(code))
    team = re.search(r"^TeamIdentifier=(\S+)", out, re.M)
    flags = re.search(r"flags=0x[0-9a-f]+\(([^)]*)\)", out)
    cdhash = re.search(r"^CDHash=(\S+)", out, re.M)
    return {
        "team": team[1] if team else None,
        "flags": flags[1].split(",") if flags else [],
        "cdhash": cdhash[1] if cdhash else None,
    }


def signed_parts(app):
    """Every separately signed part of the bundle: nested bundles, dylibs, executables."""
    parts = [app]
    for path in sorted(app.rglob("*")):
        if path.is_symlink():
            continue
        if path.suffix in (".app", ".xpc", ".framework") and path.is_dir():
            parts.append(path)
        elif path.suffix == ".dylib" and path.is_file():
            parts.append(path)
        elif path.is_file() and path.parent == app / "Contents/MacOS":
            parts.append(path)
    autoupdate = app / "Contents/Frameworks/Sparkle.framework/Versions/B/Autoupdate"
    if autoupdate.exists():
        parts.append(autoupdate)
    return parts


def expected_entitlements(app, part):
    """What sign-macos.sh gives `part`, or None when it keeps its own."""
    name = part.name
    if part == app:
        want = plist(BUNDLE / "tandem-shell.entitlements")
        want["com.apple.security.cs.allow-jit"] = True
        # Only with Apple's grant, TANDEM_PASSKEYS_ENTITLED=1, and a profile. Either passes.
        want.pop(PASSKEY, None)
        return want
    if name.endswith("Helper.app") or name.endswith("Helper (Plugin).app"):
        return plist(BUNDLE / "helper.entitlements")
    if name.endswith("Helper (Renderer).app") or name.endswith("Helper (GPU).app"):
        return plist(BUNDLE / "helper-renderer.entitlements")
    if name == "Downloader.xpc":
        return None
    return {}


def check_app(app, version, team_expected):
    code, out = run("codesign", "--verify", "--deep", "--strict", "--verbose=2", str(app))
    report("signature: codesign --verify --deep --strict", code == 0, "" if code == 0 else out[-300:])
    code, out = run("spctl", "-a", "-vvv", "-t", "exec", str(app))
    ok = code == 0 and "Notarized Developer ID" in out
    report("gatekeeper: app accepted as notarized Developer ID", ok, out.splitlines()[-2] if ok else out[-300:])
    code, out = run("xcrun", "stapler", "validate", str(app))
    report("notarization: app ticket stapled", code == 0, "" if code == 0 else out[-200:])

    bad_team, no_runtime = [], []
    team = team_expected or signing_info(app)["team"]
    for part in signed_parts(app):
        info = signing_info(part)
        rel = str(part.relative_to(app.parent))
        if info["team"] != team:
            bad_team.append(f"{rel} ({info['team']})")
        if "runtime" not in info["flags"]:
            no_runtime.append(rel)
    report(f"signature: every part signed by team {team}", not bad_team, ", ".join(bad_team[:5]))
    report("signature: hardened runtime on every part", not no_runtime, ", ".join(no_runtime[:5]))

    wrong = []
    for part in signed_parts(app):
        want = expected_entitlements(app, part)
        if want is None or part.suffix not in (".app", ".xpc") and part != app:
            continue
        got = entitlements(part)
        if part == app and (app / "Contents/embedded.provisionprofile").exists():
            # The keychain group, added only with a provisioning profile.
            for key in (PASSKEY, "com.apple.application-identifier", "com.apple.developer.team-identifier",
                        "keychain-access-groups"):
                if key in got:
                    want[key] = got[key]
            # New keychain items go to the first group, so the app's own must stay first.
            app_id = got.get("com.apple.application-identifier")
            want["keychain-access-groups"] = [app_id, f"{app_id}.webauthn"]
        if got != want:
            extra = sorted(set(got) - set(want))
            missing = sorted(set(want) - set(got))
            wrong.append(f"{part.name}: extra {extra} missing {missing}")
    report("entitlements: each process as sign-macos.sh gives it", not wrong, "; ".join(wrong))

    info = plist(app / "Contents/Info.plist")
    key = (ROOT / "apps/tandem-shell/sparkle-public-key").read_text().strip()
    problems = []
    if info.get("CFBundleShortVersionString") != version:
        problems.append(f"version {info.get('CFBundleShortVersionString')}, not {version}")
    if info.get("SUFeedURL") != "https://tandem-browser.com/appcast.xml":
        problems.append(f"feed {info.get('SUFeedURL')}")
    if info.get("SUPublicEDKey") != key:
        problems.append("update key differs from apps/tandem-shell/sparkle-public-key")
    report("Info.plist: version, feed and update key", not problems, "; ".join(problems))

    page = app / "Contents/Resources/licenses/index.html"
    if page.exists():
        text = page.read_text(errors="replace")
        missing = [n for n in LICENSE_NAMES if n not in text]
        report("licenses: the page names every part (16f)", not missing, f"missing {missing}" if missing else "")
    else:
        report("licenses: the page names every part (16f)", False, "no Contents/Resources/licenses/index.html")
    return info


def check_dmg(dmg, app):
    code, out = run("xcrun", "stapler", "validate", str(dmg))
    report("notarization: disk image ticket stapled", code == 0, "" if code == 0 else out[-200:])
    code, out = run("spctl", "-a", "-vvv", "-t", "open", "--context", "context:primary-signature", str(dmg))
    report("gatekeeper: disk image accepted", code == 0 and "accepted" in out, out.splitlines()[-1] if out else "")
    mount = tempfile.mkdtemp(prefix="tandem-dmg.")
    code, out = run("hdiutil", "attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint", mount, str(dmg))
    if code != 0:
        report("disk image: holds the same app as the update", False, out[-200:])
        return
    try:
        apps = list(Path(mount).glob("*.app"))
        same = len(apps) == 1 and signing_info(apps[0])["cdhash"] == signing_info(app)["cdhash"]
        report("disk image: holds the same app as the update", same,
               "" if same else f"apps {[a.name for a in apps]}")
    finally:
        run("hdiutil", "detach", mount, "-force")


def check_appcast(dir_, appcast, info, version):
    build = info.get("CFBundleVersion")
    key = info.get("SUPublicEDKey", "")
    root = ET.parse(appcast).getroot()
    items = root.findall("./channel/item")
    newest = max(items, key=lambda i: int(i.findtext(f"{SPARKLE}version") or 0))
    ok = newest.findtext(f"{SPARKLE}version") == build and newest.findtext(f"{SPARKLE}shortVersionString") == version
    report("appcast: newest entry is this build", ok,
           f"build {build}" if ok else f"newest is {newest.findtext(f'{SPARKLE}shortVersionString')}")

    enclosures = [newest.find("enclosure")] + newest.findall(f"{SPARKLE}deltas/enclosure")
    bad = []
    signed = []
    for enc in enclosures:
        if enc is None:
            bad.append("no enclosure")
            continue
        url = enc.get("url", "")
        name = url.rsplit("/", 1)[-1]
        if not url.startswith("https://tandem-browser.com/updates/"):
            bad.append(f"{name}: url {url}")
        frm = enc.get(f"{SPARKLE}deltaFrom")
        if frm is not None and not (frm.isdigit() and int(frm) < int(build or 0)):
            bad.append(f"{name}: delta from build {frm}, not older than {build}")
        path = dir_ / name
        if not path.exists():
            bad.append(f"{name}: not in the release")
            continue
        if str(path.stat().st_size) != enc.get("length"):
            bad.append(f"{name}: {path.stat().st_size} bytes, appcast says {enc.get('length')}")
        signed.append((path, enc.get(f"{SPARKLE}edSignature", "")))
    report("appcast: archive and deltas in the release at their length", not bad, "; ".join(bad))

    verify = ROOT / "scripts/release/ed25519-verify.swift"
    bad_sigs = []
    for path, sig in signed:
        code, out = run("swift", str(verify), key, str(path), sig)
        if code != 0 or out.strip() != "ok":
            bad_sigs.append(path.name)
    report(f"appcast: EdDSA signature holds for {len(signed)} files", bool(signed) and not bad_sigs,
           ", ".join(bad_sigs))
    return enclosures


def fetch_status(url):
    """Follows redirects and asks for one byte. Returns (status, final url)."""
    req = urllib.request.Request(url, headers={"Range": "bytes=0-0", "User-Agent": "tandem-release-check"})
    try:
        with urllib.request.urlopen(req, timeout=30) as r:
            return r.status, r.geturl()
    except Exception as e:  # noqa: BLE001 - any failure is a failed check
        return getattr(e, "code", None) or str(e), url


def check_live(site, appcast, enclosures):
    urls = [f"{site}/appcast.xml", f"{site}/download/tandem.dmg"] + [e.get("url") for e in enclosures if e is not None]
    bad = []
    for url in urls:
        status, final = fetch_status(url)
        if status not in (200, 206):
            bad.append(f"{url} -> {status}")
    report(f"site: {len(urls)} update and download URLs reach their files", not bad, "; ".join(bad))
    try:
        req = urllib.request.Request(f"{site}/appcast.xml", headers={"User-Agent": "tandem-release-check"})
        with urllib.request.urlopen(req, timeout=30) as r:
            served = r.read()
        report("site: /appcast.xml is this release's appcast", served == appcast.read_bytes())
    except Exception as e:  # noqa: BLE001
        report("site: /appcast.xml is this release's appcast", False, str(e))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("dir")
    p.add_argument("tag")
    p.add_argument("--site", default="https://tandem-browser.com")
    p.add_argument("--live", action="store_true", help="follow the site's URLs too")
    p.add_argument("--team", default="T48MUZ75F3")
    a = p.parse_args()
    dir_ = Path(a.dir).resolve()
    version = a.tag.removeprefix("v")
    zip_ = dir_ / f"tandem-{version}.zip"
    if not zip_.exists():
        sys.exit(f"no {zip_}")
    unpacked = Path(tempfile.mkdtemp(prefix="tandem-release."))
    subprocess.run(["ditto", "-x", "-k", str(zip_), str(unpacked)], check=True)
    app = unpacked / "tandem.app"

    info = check_app(app, version, a.team)
    dmg = dir_ / "tandem.dmg"
    if dmg.exists():
        check_dmg(dmg, app)
    else:
        report("disk image: present", False, "no tandem.dmg in the release")
    appcast = dir_ / "appcast.xml"
    if appcast.exists():
        enclosures = check_appcast(dir_, appcast, info, version)
        if a.live:
            check_live(a.site.rstrip("/"), appcast, enclosures)
        else:
            report("site: update and download URLs", None, "the release is not published and latest yet")
    else:
        report("appcast: present", False, "no appcast.xml in the release")

    failed = results.count(False)
    print(json.dumps({"passed": results.count(True), "failed": failed, "skipped": results.count(None)}))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
