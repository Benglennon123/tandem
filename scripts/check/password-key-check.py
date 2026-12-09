#!/usr/bin/env python3
"""Checks the key behind saved passwords and cookies in a signed build. See ADR 0073.

    scripts/check/password-key-check.py --app SIGNED.app [--control DEV.app] [--import] [--keep]

--app is a build signed with the keychain access group. --control is a build without it,
by default target/bundle/tandem-shell.app. Its cookie must open with Chromium's public
mock key, or a wrong salt would look like a pass.

Run as is, it launches hidden, so an agent may run it. With --import a person clicks
twice: tandem opens in front with only a made-up Zen profile to import, once to add its
logins and once to add none. That needs Firefox in /Applications, for its NSS library.
The steps after it then also check that the logins stay and fill, with the key gone and
after a build on the mock keychain opened the same profile.

Everything is on a temp profile with made-up logins. To make the key unreadable, the
signed app runs in a sandbox that cannot reach securityd, so macOS answers the lookup
with an error (-25291). No keychain is locked, changed or read by this script.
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
    os.makedirs(f"{bundle}/Contents/MacOS")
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


def visit(app, dir_, url, opened=None):
    """Opens `url` in a tab of the human's, waits for the page's report, and quits."""
    path = "/" + url.split("/", 3)[3]
    Site.filled.pop(path, None)
    pid, log, _ = agent_check.launch(app, dir_, False, [url], opened=opened)
    for _ in range(120):
        if path in Site.filled:
            break
        time.sleep(0.25)
    loaded = path in Site.filled
    time.sleep(1)
    check(f"{path}: the page loaded and the app quit cleanly", agent_check.stop(pid) and loaded)
    with open(log) as f:
        return f.read()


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


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--app", required=True)
    p.add_argument("--control", default=f"{REPO}/target/bundle/tandem-shell.app")
    p.add_argument("--import", dest="imports", action="store_true")
    p.add_argument("--keep", action="store_true")
    a = p.parse_args()
    app, control = os.path.abspath(a.app), os.path.abspath(a.control)
    # One port for the whole run: a login belongs to a site, port included.
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    site = f"http://127.0.0.1:{server.server_port}"
    # Short paths: a Unix socket path holds at most 104 bytes.
    dir_, other = (tempfile.mkdtemp(prefix="tandem-key.", dir="/tmp") for _ in range(2))
    try:
        if a.imports:
            import_twice(app, dir_, site)
        saved = logins(dir_)

        print("\nwith the key")
        log = visit(app, dir_, f"{site}/set/kept")
        check("the key is in the Keychain", "real=true" in log)
        before = cookies(dir_)
        blob = before.get(("kept", ""), b"")
        check("the cookie is stored encrypted", blob[:3] in (b"v10", b"v11"), blob[:3])
        check("the public key does not open it", blob and not opens_with_mock_key(blob, value_of("kept")))
        visit(control, other, f"{site}/set/control")
        check("control: the public key opens a cookie of a build without the access group",
              opens_with_mock_key(cookies(other).get(("control", ""), b""), value_of("control")))
        if saved:
            check("a saved login fills", Site.filled.get("/set/kept") is True)

        print("\nwith the key unreadable")
        log = visit(app, dir_, f"{site}/set/lost", opened=wrapper(app, dir_))
        check("the lookup failed", "Keychain lookup failed" in log)
        check("still set to use the Keychain, not the mock", "real=true" in log)
        check("the old cookie is not readable", "kept" not in Site.cookies.get("/set/lost", "kept"))
        check("the new cookie is not stored", not any(n == "lost" for n, _ in cookies(dir_)))
        # Chromium drops a site's cookies when one does not open, so this is a sign-out.
        gone = ("kept", "") not in cookies(dir_)
        print(f"note  the old cookie is {'gone, as ADR 0073 says' if gone else 'still there'}")
        if saved:
            check("every login is untouched", logins(dir_) == saved, f"{len(saved)} logins")
            check("nothing fills", Site.filled.get("/set/lost") is False)

        print("\nwith the key back")
        visit(app, dir_, f"{site}/set/kept")
        visit(app, dir_, f"{site}/again")
        check("a cookie survives a relaunch", value_of("kept") in Site.cookies.get("/again", ""))
        if saved:
            check("a saved login fills again", Site.filled.get("/again") is True)
            print("\nafter a build on the mock keychain opened the profile")
            visit(control, dir_, f"{site}/mock")
            check("every login is untouched by it", logins(dir_) == saved)
            visit(app, dir_, f"{site}/back")
            check("a saved login still fills", Site.filled.get("/back") is True)
        clear = in_the_clear(dir_, SECRETS + [value_of("kept"), value_of("lost")])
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
