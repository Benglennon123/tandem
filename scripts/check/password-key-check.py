#!/usr/bin/env python3
"""Checks the key behind saved passwords and cookies in a signed build. See ADR 0073.

    scripts/check/password-key-check.py --app SIGNED.app [--control DEV.app] [--import] [--message] [--keep]
    scripts/check/password-key-check.py --app TEST-KEY.app --icloud

--icloud takes a --try build made with TANDEM_KEY_TEST, whose item is `tandem key test`,
never the human's `tandem Safe Storage`. It stages a key from before iCloud, a new Mac
whose key came through iCloud Keychain, and one whose key never came. The app deletes
the test item's copies itself at the start and the end. It cannot show the copy
reaching another Mac.

--app is a build signed with the keychain access group. --control is a build without it,
by default target/bundle/tandem-shell.app. Its cookie must open with Chromium's public
mock key, or a wrong salt would look like a pass.

Run as is, it launches hidden, so an agent may run it. With --import a person clicks
twice: tandem opens in front with only a made-up Zen profile to import, once to add its
logins and once to add none. That needs Firefox in /Applications, for its NSS library.
The steps after it then also check that the logins stay and fill, with the key gone and
after a build on the mock keychain opened the same profile. With --message a person
answers the message a launch without its key shows: Try again, then Quit.

Everything is on a temp profile with made-up logins. To make the key unreadable, the
signed app runs in a sandbox that cannot reach securityd, so macOS answers the lookup
with an error (-25291). tandem must then not start Chromium, which would delete the
cookies. A missing key is not staged, since that means deleting one. No keychain is
locked, changed or read by this script. The signed app itself, as on any launch, adds
the copy of its key that iCloud Keychain carries, if that copy is not there yet.
"""

import argparse
import hashlib
import http.server
import importlib.util
import json
import os
import plistlib
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
spec = importlib.util.spec_from_file_location("agent_check", f"{HERE}/agent-check.py")
agent_check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agent_check)

NSS = f"{REPO}/crates/tandem-import/fixtures/nss/make-with-nss.py"
FIREFOX = "/Applications/Firefox.app/Contents/MacOS"
SECRETS = ["made-up-password", "hunter2", "correct horse battery staple", "pässwörd-✓"]
NO_KEYCHAIN = """(version 1)(allow default)
(deny mach-lookup (global-name "com.apple.securityd.xpc")
    (global-name "com.apple.secd") (global-name "com.apple.SecurityServer"))"""
PAGE = """<!doctype html><title>made up</title><form action=/in method=post>
<input name=u autocomplete=username><input name=p type=password autocomplete=current-password>
<button>Sign in</button></form><script>
let left = 20;
const look = setInterval(() => {
  const filled = !!document.querySelector("input[type=password]:autofill");
  if (filled || !--left) { clearInterval(look); fetch("/filled?" + filled + "&" + location.pathname); }
}, 250);</script>"""

failures = []


def check(what, ok, detail=""):
    print(f"{'pass' if ok else 'FAIL'}  {what}" + (f"  ({detail})" if detail != "" else ""))
    if not ok:
        failures.append(what)
    return ok


class Site(http.server.BaseHTTPRequestHandler):
    """A sign-in page. /set/NAME sets the cookie NAME. Keeps what each path was sent."""

    cookies = {}
    filled = {}

    def do_GET(self):
        path, _, query = self.path.partition("?")
        if path == "/filled":
            answer, _, page = query.partition("&")
            Site.filled[page] = answer == "true"
        elif path != "/favicon.ico":
            Site.cookies[path] = self.headers.get("Cookie", "")
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        if path.startswith("/set/"):
            name = path[5:]
            self.send_header("Set-Cookie", f"{name}={value_of(name)}; Max-Age=86400; Path=/")
        self.end_headers()
        self.wfile.write(PAGE.encode())

    def log_message(self, *_):
        pass


def value_of(name):
    return f"made-up-cookie-{name}"


def wrapper(app, dir_):
    """A bundle that starts `app` in the sandbox, so `open` can launch it hidden."""
    bundle = f"{dir_}/no-keychain.app"
    os.makedirs(f"{bundle}/Contents/MacOS", exist_ok=True)
    with open(f"{dir_}/no-keychain.sb", "w") as f:
        f.write(NO_KEYCHAIN)
    with open(f"{bundle}/Contents/Info.plist", "wb") as f:
        plistlib.dump({"CFBundleExecutable": "run", "CFBundlePackageType": "APPL",
                       "CFBundleIdentifier": "com.tandem-browser.no-keychain-check"}, f)
    run = f"{bundle}/Contents/MacOS/run"
    with open(run, "w") as f:
        f.write(f'#!/bin/sh\nexec /usr/bin/sandbox-exec -f "{dir_}/no-keychain.sb" '
                f'"{app}/Contents/MacOS/tandem-shell" "$@"\n')
    os.chmod(run, 0o755)
    return bundle


def visit(app, dir_, url, opened=None, extra=None, until=None):
    """Opens `url` in a tab of the human's, waits for the page's report, and quits.
    With `until`, also waits up to 15 s for a log line holding it."""
    path = "/" + url.split("/", 3)[3]
    Site.filled.pop(path, None)
    pid, log, _ = agent_check.launch(app, dir_, False, [url], extra=extra, opened=opened)
    for _ in range(120):
        if path in Site.filled:
            break
        time.sleep(0.25)
    loaded = path in Site.filled
    for _ in range(60 if until else 0):
        with open(log) as f:
            if until in f.read():
                break
        time.sleep(0.25)
    time.sleep(1)
    check(f"{path}: the page loaded and the app quit cleanly", agent_check.stop(pid) and loaded)
    with open(log) as f:
        return f.read()


def held(app, dir_, url, front=False):
    """Opens `url` with the key unreadable. Returns the log once the app has quit."""
    pid, log, _ = agent_check.launch(app, dir_, False, [url], opened=wrapper(app, dir_),
                                     front=front, held=True)
    gone = False
    for _ in range(1200 if front else 80):
        gone = subprocess.run(["kill", "-0", pid], capture_output=True).returncode != 0
        if gone:
            break
        time.sleep(0.25)
    if not check("the app quit without being told to", gone):
        agent_check.stop(pid)
    with open(log) as f:
        return f.read()


def files(dir_):
    """A checksum of every file in Chromium's Default profile."""
    found = {}
    for folder, _, names in os.walk(f"{dir_}/cef/Default"):
        for path in (os.path.join(folder, n) for n in names):
            if os.path.isfile(path):
                with open(path, "rb") as f:
                    found[os.path.relpath(path, dir_)] = hashlib.sha256(f.read()).hexdigest()
    return found


def marked(dir_):
    """Whether tandem remembers that the profile is under the Keychain's key."""
    return os.path.exists(f"{dir_}/cef/tandem-key.json")


def rows(dir_, file, sql):
    path = f"{dir_}/cef/Default/{file}"
    if not os.path.exists(path):
        return {}
    db = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
    try:
        return {tuple(r[:-1]): r[-1] for r in db.execute(sql)}
    finally:
        db.close()


def cookies(dir_):
    return rows(dir_, "Cookies", "select name, value, encrypted_value from cookies")


def logins(dir_):
    return rows(dir_, "Login Data", "select origin_url, username_value, password_value from logins")


def opens_with_mock_key(blob, plain):
    """Whether Chromium's public mock key decrypts `blob` to something with `plain`."""
    for salt in (b"saltysalt", b"pepper"):
        key = hashlib.pbkdf2_hmac("sha1", b"mock_password", salt, 1003, 16)
        out = subprocess.run(
            ["/usr/bin/openssl", "enc", "-d", "-aes-128-cbc", "-nopad",
             "-K", key.hex(), "-iv", "20" * 16], input=blob[3:], capture_output=True).stdout
        if plain.encode() in out:
            return True
    return False


def in_the_clear(dir_, texts):
    """Files under the profile that hold one of `texts` unencrypted."""
    found = []
    for base in ("cef", "profile"):
        for folder, _, names in os.walk(f"{dir_}/{base}"):
            for name in names:
                path = os.path.join(folder, name)
                if os.path.isfile(path):
                    with open(path, "rb") as f:
                        data = f.read()
                    found += [f"{os.path.relpath(path, dir_)}: {t}" for t in texts if t.encode() in data]
    return found


def import_twice(app, dir_, site):
    """A person imports a made-up Zen profile, twice."""
    home = f"{dir_}/home"
    profile = f"{home}/Library/Application Support/zen/Profiles/made-up"
    os.makedirs(os.path.dirname(profile))
    subprocess.run([sys.executable, NSS, FIREFOX, profile, "", "aes", site],
                   check=True, stdout=subprocess.DEVNULL)
    os.makedirs(f"{dir_}/profile", exist_ok=True)
    first = None
    for turn, want in (("first", "added=4 skipped=0"), ("second", "added=0 skipped=4")):
        # Bookmarks and history count as done, so the row offers Add passwords.
        with open(f"{dir_}/profile/settings.json", "w") as f:
            json.dump({"welcome": {"shown": True, "resume": {"step": "import", "essentials": []}},
                       "import": {"zen": {"at_unix": 1, "bookmarks": 0, "history": 0}}}, f)
        print(f"\n{turn} import. In the tandem window that opens: click Add passwords next "
              "to Zen, then Allow in the folder panel. Nothing else. It closes itself.\n")
        pid, log, _ = agent_check.launch(app, dir_, False, extra={"HOME": home, "TANDEM_PASSWORDS": "1"}, front=True)
        line = ""
        for _ in range(1200):
            with open(log) as f:
                line = next((l for l in f if "passwords imported" in l or "passwords not imported" in l), "")
            if line:
                break
            time.sleep(0.25)
        time.sleep(2)
        agent_check.stop(pid)
        check(f"{turn} import: {want}", want in line, line.strip()[-80:] or "nobody clicked")
        if turn == "first":
            first = logins(dir_)
    check("the second import left every row as it was", first and first == logins(dir_))
    check("no login opens with the public key", first and not any(
        opens_with_mock_key(blob, s) for blob in first.values() for s in SECRETS))
    shutil.rmtree(home)


def icloud(app, site):
    """Stages a key from before this change, a new Mac whose key came through iCloud
    Keychain, and one whose key never came, on the test item of a build made with
    TANDEM_KEY_TEST. The app deletes the test item's copies itself, as
    TANDEM_KEY_TEST_DROP says. No other item is touched."""
    dir_ = tempfile.mkdtemp(prefix="tandem-icloud.", dir="/tmp")
    drop = lambda which: {"TANDEM_KEY_TEST_DROP": which}
    try:
        print("\na new key, made for this Mac and copied for iCloud")
        log = visit(app, dir_, f"{site}/set/synced", extra=drop("all"),
                    until="copied chromium's key")
        check("the build uses the test item", "real=true" in log and "dropped test key copies" in log)
        check("chromium made the key and the profile is marked", marked(dir_))
        check("tandem copied it for iCloud, and the copy reads back the same",
              "copied chromium's key at=ICloud same=true" in log)

        print("\nthe next launch")
        log = visit(app, dir_, f"{site}/next", until="chromium's key copies")
        check("both copies are there with one value", "this_mac=\"held\" icloud=\"held\"" in log
              or "this_mac=held icloud=held" in log)
        check("still signed in", value_of("synced") in Site.cookies.get("/next", ""))

        print("\na new Mac: only the copy from iCloud")
        log = visit(app, dir_, f"{site}/moved", extra=drop("this-mac"),
                    until="copied chromium's key")
        check("this Mac's copy was dropped", "which=\"this-mac\" status=0" in log
              or "which=this-mac status=0" in log)
        check("it opens with no message", "must not start" not in log and "chromium's key checked" in log)
        check("still signed in, under the key from iCloud",
              value_of("synced") in Site.cookies.get("/moved", ""))
        check("it keeps that key on this Mac too", "copied chromium's key at=ThisMac same=true" in log)

        print("\na new Mac whose key never came")
        was = files(dir_)
        pid, log_path, _ = agent_check.launch(app, dir_, False, [f"{site}/gone"],
                                              extra=drop("all"), held=True)
        gone = False
        for _ in range(80):
            gone = subprocess.run(["kill", "-0", pid], capture_output=True).returncode != 0
            if gone:
                break
            time.sleep(0.25)
        if not check("the app quit without being told to", gone):
            agent_check.stop(pid)
        with open(log_path) as f:
            log = f.read()
        check("tandem saw the key is lost", "problem=Lost" in log)
        check("chromium never started, so no new key", "cef initialized" not in log
              and "/gone" not in Site.cookies)
        check("no file in the profile changed", was and files(dir_) == was, f"{len(was)} files")
    finally:
        shutil.rmtree(dir_, ignore_errors=True)
        forget_test_key(app)


def forget_test_key(app):
    """Has the app delete both copies of the test item, here and in iCloud. The profile
    holds only the marker, so the launch stops at the lost key and Chromium never makes
    another."""
    dir_ = tempfile.mkdtemp(prefix="tandem-forget.", dir="/tmp")
    try:
        os.makedirs(f"{dir_}/cef")
        with open(f"{dir_}/cef/tandem-key.json", "w") as f:
            f.write('{"key":"keychain"}\n')
        pid, log_path, _ = agent_check.launch(app, dir_, False, extra={"TANDEM_KEY_TEST_DROP": "all"},
                                              held=True)
        for _ in range(80):
            if subprocess.run(["kill", "-0", pid], capture_output=True).returncode != 0:
                break
            time.sleep(0.25)
        else:
            agent_check.stop(pid)
        with open(log_path) as f:
            log = f.read()
        check("the test item's copies are deleted", "dropped test key copies" in log
              and "cef initialized" not in log)
    finally:
        shutil.rmtree(dir_, ignore_errors=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--app", required=True)
    p.add_argument("--control", default=f"{REPO}/target/bundle/tandem-shell.app")
    p.add_argument("--import", dest="imports", action="store_true")
    p.add_argument("--message", action="store_true")
    p.add_argument("--keep", action="store_true")
    p.add_argument("--icloud", action="store_true")
    a = p.parse_args()
    app, control = os.path.abspath(a.app), os.path.abspath(a.control)
    # One port for the whole run: a login belongs to a site, port included.
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    site = f"http://127.0.0.1:{server.server_port}"
    # Short paths: a Unix socket path holds at most 104 bytes.
    dir_, other = (tempfile.mkdtemp(prefix="tandem-key.", dir="/tmp") for _ in range(2))
    if a.icloud:
        try:
            icloud(app, site)
        finally:
            server.shutdown()
        print(f"\n{len(failures)} failed" if failures else "\nall passed")
        sys.exit(1 if failures else 0)
    try:
        if a.imports:
            import_twice(app, dir_, site)
        saved = logins(dir_)

        print("\nwith the key")
        log = visit(app, dir_, f"{site}/set/kept")
        check("the key is in the Keychain", "real=true" in log)
        check("the profile is marked as under it", marked(dir_))
        check("the key has its copy for iCloud Keychain, or the copy was made now",
              "chromium's key copies as they should be" in log
              or ("copied chromium's key" in log and "same=true" in log)
              or "another mac's key is in icloud keychain" in log,
              "could not copy" if "could not copy chromium's key" in log else "")
        before = cookies(dir_)
        blob = before.get(("kept", ""), b"")
        check("the cookie is stored encrypted", blob[:3] in (b"v10", b"v11"), blob[:3])
        check("the public key does not open it", blob and not opens_with_mock_key(blob, value_of("kept")))
        visit(control, other, f"{site}/set/control")
        check("control: the public key opens a cookie of a build without the access group",
              opens_with_mock_key(cookies(other).get(("control", ""), b""), value_of("control")))
        if saved:
            check("a saved login fills", Site.filled.get("/set/kept") is True)

        print("\na profile from a build on the mock keychain, such as 0.1.0")
        check("it is not marked", not marked(other))
        log = visit(app, other, f"{site}/updated")
        check("it opens with no message", "must not start" not in log)
        check("it is marked from then on", marked(other))

        print("\nwith the key unreadable")
        was = files(dir_)
        log = held(app, dir_, f"{site}/lost")
        check("still set to use the Keychain, not the mock", "real=true" in log)
        check("tandem saw that the lookup failed", "problem=Unreachable" in log)
        check("chromium never started", "the profile was not opened" in log
              and "cef initialized" not in log and "/lost" not in Site.cookies)
        check("no file in the profile changed", was and files(dir_) == was, f"{len(was)} files")
        if a.message:
            print("\nIn the message that opens: click Try again, and once it is back, Quit.\n")
            log = held(app, dir_, f"{site}/lost", front=True)
            check("Try again looked again", "answer=TryAgain" in log)
            check("Quit left the profile as it was", "answer=Quit" in log and files(dir_) == was)

        print("\nwith the key back")
        visit(app, dir_, f"{site}/again")
        check("the human is still signed in", value_of("kept") in Site.cookies.get("/again", ""))
        if saved:
            check("a saved login fills again", Site.filled.get("/again") is True)
            print("\nafter a build on the mock keychain opened the profile")
            visit(control, dir_, f"{site}/mock")
            check("every login is untouched by it", logins(dir_) == saved)
            visit(app, dir_, f"{site}/back")
            check("a saved login still fills", Site.filled.get("/back") is True)
        clear = in_the_clear(dir_, SECRETS + [value_of("kept")])
        check("nothing secret is on disk in the clear", not clear, clear or "")
    finally:
        server.shutdown()
        for d in (dir_, other):
            if a.keep:
                print(f"kept {d}")
            else:
                shutil.rmtree(d, ignore_errors=True)
    print(f"\n{len(failures)} failed" if failures else "\nall passed")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
