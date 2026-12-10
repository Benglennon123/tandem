#!/usr/bin/env python3
"""Checks that every space keeps its own sign-ins across a quit. See ADR 0018.

    scripts/check/space-profile-check.py [--app PATH] [--before PATH] [--keep]

Launches the app hidden on a temp profile whose saved session has three windows, one
per space: the first on the Default profile, two on profiles of their own. Each shows a
page of a local server, which reports the cookies and local storage it finds and then
leaves some. The app quits with SIGTERM and launches again. Each space must find what it
left, and nothing another space left. Default is the control. Then the last space's
window is taken out of the session, as closing it does, and a third launch must delete
that profile's folder and leave the others alone.

--before runs an older app on the profile first, such as release 0.1.0, to check what
an update keeps. Only Default is known to keep its sign-ins from one.
"""

import argparse
import http.server
import importlib.util
import json
import os
import shutil
import sqlite3
import sys
import tempfile
import threading
import time
import uuid

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("agent_check", f"{HERE}/agent-check.py")
agent_check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agent_check)

PAGE = """<!doctype html><title>made up</title><script>
const space = location.pathname.slice(1);
fetch("/report", {method: "POST", body: JSON.stringify(
  {space, cookie: document.cookie, stored: localStorage.getItem("made-up")})}).then(() => {
  document.cookie = `signed-in=${space}; max-age=86400; path=/`;
  localStorage.setItem("made-up", space);
});</script>"""

SPACES = {"default": None, "work": str(uuid.uuid4()), "play": str(uuid.uuid4())}
failures = []


def check(what, ok, detail=""):
    print(f"{'pass' if ok else 'FAIL'}  {what}" + (f"  ({detail})" if detail != "" else ""))
    if not ok:
        failures.append(what)


class Site(http.server.BaseHTTPRequestHandler):
    """Serves the page at any path, and keeps each space's latest report."""

    reports = {}

    def do_GET(self):
        self.answer(PAGE.encode())

    def do_POST(self):
        report = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        Site.reports[report.pop("space")] = report
        self.answer(b"")

    def answer(self, body):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def window(space, profile, port):
    """A saved window showing one space with one tab."""
    tab = {"url": f"http://127.0.0.1:{port}/{space}", "title": space}
    saved = {"version": 8, "spaces": [{"name": space, "tabs": [tab], "active": 0}]}
    if profile:
        saved["spaces"][0]["profile"] = profile
        saved["profiles"] = [{"session": profile, "name": space}]
    return saved


def visit(app, dir_, spaces=len(SPACES)):
    """Launches, waits for the pages of so many spaces to report, and quits."""
    Site.reports = {}
    pid, log, _ = agent_check.launch(app, dir_, False)
    for _ in range(120):
        if len(Site.reports) == spaces:
            break
        time.sleep(0.25)
    # Chromium writes local storage a moment after the page does.
    time.sleep(2)
    check("the app quit", agent_check.stop(pid))
    with open(log) as f:
        for line in f:
            if "Cannot create profile" in line:
                print("      " + line.strip())
    return Site.reports


def left_by(space):
    """What a page finds once it has been shown in `space` before."""
    return {"cookie": f"signed-in={space}", "stored": space}


def folder(dir_, space):
    return f"{dir_}/cef/space-{SPACES[space]}"


def urls(dir_, space):
    """How many pages Chromium's own history holds for a space."""
    db = sqlite3.connect(f"file:{folder(dir_, space)}/History?mode=ro", uri=True)
    return db.execute("select count(*) from urls").fetchone()[0]


def close_window(dir_, space):
    """Takes a space's window out of the saved session, as closing it does."""
    path = f"{dir_}/profile/session.json"
    with open(path) as f:
        session = json.load(f)
    session["windows"] = [w for w in session["windows"] if w["spaces"][0]["name"] != space]
    session["dropped_profiles"] = [SPACES[space]]
    with open(path, "w") as f:
        json.dump(session, f)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--app", default="target/bundle/tandem-shell.app")
    parser.add_argument("--before", help="an older app to run on the profile first")
    parser.add_argument("--keep", action="store_true", help="keep the temp profile")
    args = parser.parse_args()
    app = os.path.abspath(args.app)

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    # A short path: a Unix socket path holds at most 104 bytes.
    dir_ = tempfile.mkdtemp(prefix="tandem-spaces.", dir="/tmp")
    try:
        os.mkdir(f"{dir_}/profile")
        first, *rest = [window(s, p, server.server_port) for s, p in SPACES.items()]
        with open(f"{dir_}/profile/session.json", "w") as f:
            json.dump({**first, "windows": rest}, f)

        nothing = {"cookie": "", "stored": None}
        if args.before:
            print("older app")
            visit(os.path.abspath(args.before), dir_)
        print("first launch")
        found = visit(app, dir_)
        for space in SPACES:
            if args.before and space == "default":
                check("default is still signed in after the update",
                      found.get(space) == left_by(space), found.get(space))
            else:
                check(f"{space} starts signed out", found.get(space) == nothing, found.get(space))
        print("second launch")
        found = visit(app, dir_)
        for space in SPACES:
            check(f"{space} finds its own cookie and storage, and no other's",
                  found.get(space) == left_by(space), found.get(space))
        for space in ("work", "play"):
            check(f"Chromium keeps no history in {space}", urls(dir_, space) == 0)
        print("third launch, with play's window closed")
        close_window(dir_, "play")
        check("play has a folder to delete", os.path.exists(folder(dir_, "play")))
        found = visit(app, dir_, spaces=2)
        check("play's folder is gone", not os.path.exists(folder(dir_, "play"))
              and not [n for n in os.listdir(f"{dir_}/cef") if n.startswith("deleted-")])
        for space in ("default", "work"):
            check(f"{space} is still signed in", found.get(space) == left_by(space), found.get(space))
    finally:
        if args.keep:
            print(f"kept {dir_}")
        else:
            shutil.rmtree(dir_, ignore_errors=True)
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
