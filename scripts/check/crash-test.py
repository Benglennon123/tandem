#!/usr/bin/env python3
"""Kills tandem at random moments and checks it never loses the human's session.

    scripts/check/crash-test.py [--app PATH] [--rounds N] [--seed N] [--keep]

Runs the app bundle in the background on its own temp profile, never the human's
tandem, the way scripts/dev/launch-test.sh does: `open -g`, with
TANDEM_LAUNCH_BACKGROUND=1 and a temp profile, socket and CEF cache. It never
uses desktop controls and never takes focus.

1. Seeds the profile with the richest fixture profile: two windows, spaces,
   pinned tabs, Essentials, folders and closed tabs, every page a data: URL so
   nothing needs the network. One launch, quit with SIGTERM, gives the baseline.
2. Each round launches the app and, over MCP, takes one of the human's tabs and
   navigates it again and again. Each URL holds the time it was asked for. At a
   random moment, from mid launch to mid save, the app gets SIGKILL. The session
   file must then read, with every window, space, pinned tab, Essential, folder
   and closed tab of the baseline, and the driven tab's URL must be no older
   than the loss window. A damaged file set aside counts as a failure.
3. Kills every renderer, then the GPU process, and checks the app lives on with
   every tab, that a new tab still loads, and that a SIGTERM quit saves it all.

Prints the worst loss seen, in ms. Exits 1 if any check failed.
"""

import argparse
import json
import os
import plistlib
import random
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from quit_app import quit_app  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = ROOT / "crates/tandem-ui-mac/tests/fixtures/profiles/0002-2026-12-04-every-window"

# The store writes at most this long after a change (store::MAX_DELAY), plus room
# for the write itself and for the page to report its URL.
MAX_DELAY_MS = 1000
SLACK_MS = 1000
MARK = "data:text/html,<title>crash</title>t="

failures = []


def fail(msg):
    print(f"  FAIL {msg}", flush=True)
    failures.append(msg)


def data_urls(session, counter):
    """Rewrites every page in a session to a data: URL, so no launch needs the network."""
    if isinstance(session, dict):
        for key in ("url", "pinned_url"):
            if isinstance(session.get(key), str):
                counter[0] += 1
                session[key] = f"data:text/html,<title>page {counter[0]}</title>"
        for value in session.values():
            data_urls(value, counter)
    elif isinstance(session, list):
        for value in session:
            data_urls(value, counter)


def shape(session):
    """What must survive any crash: windows, spaces, sections, folders, closed tabs."""
    windows = [session] + session.get("windows", [])
    return [
        {
            "spaces": [
                (
                    s["name"],
                    len(s.get("pinned", [])),
                    len(s.get("tabs", [])),
                    [f["name"] for f in s.get("folders", [])],
                )
                for s in w["spaces"]
            ],
            "essentials": len(w.get("essentials", [])),
            "closed": sum(len(b) for b in w.get("closed", [])),
        }
        for w in windows
    ]


def all_urls(session):
    out = []
    for w in [session] + session.get("windows", []):
        out += [t["url"] for t in w.get("essentials", [])]
        for s in w["spaces"]:
            out += [t["url"] for t in s.get("pinned", []) + s.get("tabs", [])]
    return out


def read_session(profile):
    """Reads the session as tandem_durable::read does: the file, else its backup."""
    for name in ("session.json", "session.json.bak"):
        path = profile / name
        try:
            return json.loads(path.read_bytes()), name
        except FileNotFoundError:
            continue
        except ValueError as e:
            fail(f"{name} does not parse: {e}")
    return None, None


class App:
    def __init__(self, app, dir):
        self.app = app
        self.dir = dir
        self.shell = app / "Contents/MacOS/tandem-shell"
        self.mcp = app / "Contents/MacOS/tandem-mcp"
        self.env = [
            f"TANDEM_PROFILE={dir}/profile",
            f"TANDEM_SOCKET={dir}/tandem.sock",
            f"TANDEM_CEF_CACHE={dir}/cef",
            "TANDEM_LAUNCH_BACKGROUND=1",
            "TANDEM_TELEMETRY=off",
            "NO_COLOR=1",
            "RUST_LOG=info",
        ]
        self.pid = None

    def launch(self, log):
        args = ["open", "-g", "-n", "-a", str(self.app), "--stdout", str(log), "--stderr", str(log)]
        for e in self.env:
            args += ["--env", e]
        log.write_text("")
        subprocess.run(args, check=True)
        for _ in range(80):
            out = subprocess.run(
                ["pgrep", "-n", "-f", f"^{self.shell}( |$)"], capture_output=True, text=True
            ).stdout.strip()
            if out:
                self.pid = int(out)
                return True
            time.sleep(0.25)
        return False

    def wait_log(self, log, text, limit):
        end = time.time() + limit
        while time.time() < end:
            if text in log.read_text(errors="replace"):
                return True
            if not self.alive():
                return False
            time.sleep(0.1)
        return False

    def alive(self):
        if self.pid is None:
            return False
        try:
            os.kill(self.pid, 0)
            return True
        except ProcessLookupError:
            return False

    def children(self):
        out = subprocess.run(["ps", "-axo", "pid=,ppid=,command="], capture_output=True, text=True).stdout
        kids = []
        for line in out.splitlines():
            parts = line.strip().split(None, 2)
            if len(parts) == 3 and parts[1] == str(self.pid):
                kids.append((int(parts[0]), parts[2]))
        return kids

    def kill(self):
        """SIGKILL, as a crash or a forced quit. Helpers left behind go too."""
        kids = self.children()
        try:
            os.kill(self.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass  # It went on its own just now.
        for _ in range(40):
            if not self.alive():
                break
            time.sleep(0.05)
        time.sleep(0.5)
        for kid, _ in kids:
            try:
                os.kill(kid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        self.pid = None
        self.leftovers()

    def leftovers(self):
        # Helpers of this bundle that outlived the browser, from this run only.
        out = subprocess.run(["pgrep", "-f", str(self.dir)], capture_output=True, text=True).stdout
        for pid in out.split():
            try:
                os.kill(int(pid), signal.SIGKILL)
            except ProcessLookupError:
                pass

    def stop(self):
        """SIGTERM, the way Cmd+Q quits. True if it exited cleanly within 15 s."""
        if not self.alive():
            return True
        problem = quit_app(self.pid)
        if problem:
            print(f"  the app {problem}", flush=True)
        if self.alive():
            self.kill()
        self.pid = None
        return not problem

    def execute(self, code, params=None, timeout=60):
        """Runs code mode JavaScript over the stdio bridge. Returns the tool result text."""
        env = dict(os.environ, TANDEM_SOCKET=f"{self.dir}/tandem.sock")
        proc = subprocess.Popen(
            [str(self.mcp), "--no-launch"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env=env,
            text=True,
        )
        msgs = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "crash-test", "version": "1"}}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/call",
             "params": {"name": "execute", "arguments": {"code": code, "params": params or {}}}},
        ]
        result = [None]

        def read():
            for line in proc.stdout:
                try:
                    msg = json.loads(line)
                except ValueError:
                    continue
                if msg.get("id") == 2:
                    result[0] = msg
                    return

        reader = threading.Thread(target=read, daemon=True)
        reader.start()
        for m in msgs:
            proc.stdin.write(json.dumps(m) + "\n")
            proc.stdin.flush()
        reader.join(timeout)
        try:
            proc.stdin.close()
        except BrokenPipeError:
            pass
        proc.kill()
        msg = result[0]
        if not msg:
            return None
        content = msg.get("result", {}).get("content", [])
        return "\n".join(c.get("text", "") for c in content)


DRIVE = """
const mark = params.mark;
let tab = tandem.listHumanTabs().find(t => t.url.startsWith(mark))
  || tandem.listHumanTabs().find(t => t.active) || tandem.listHumanTabs()[0];
tandem.takeTab(tab.id);
for (let i = 0; i < params.steps; i++) {
  tandem.navigate(mark + Date.now());
}
return "done";
"""


FRESH = """
tandem.openTab();
const r = tandem.navigate(params.mark + "fresh");
tandem.closeTab();
return r.title === "crash" ? "done" : JSON.stringify(r);
"""


def drive(app, steps, timeout=60):
    return app.execute(DRIVE, {"mark": MARK, "steps": steps}, timeout)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--app", default=str(ROOT / "target/bundle/tandem-shell.app"))
    ap.add_argument("--rounds", type=int, default=20)
    ap.add_argument("--seed", type=int, default=int(time.time()))
    ap.add_argument("--keep", action="store_true")
    args = ap.parse_args()
    app_path = Path(args.app).resolve()
    if not (app_path / "Contents/MacOS/tandem-shell").exists():
        sys.exit(f"no app at {app_path}. Build it with: just bundle-shell")
    rng = random.Random(args.seed)
    print(f"seed {args.seed}", flush=True)

    # A short path: a Unix socket path holds at most 104 bytes.
    dir = Path(tempfile.mkdtemp(prefix="tandem-crash.", dir="/tmp"))
    profile = dir / "profile"
    logs = dir / "logs"
    logs.mkdir(parents=True)
    shutil.copytree(FIXTURE, profile)
    (profile / "formats.json").unlink()
    session = json.loads((profile / "session.json").read_text())
    data_urls(session, [0])
    (profile / "session.json").write_text(json.dumps(session, indent=2))
    settings = json.loads((profile / "settings.json").read_text())
    settings.setdefault("welcome", {})["shown"] = True
    (profile / "settings.json").write_text(json.dumps(settings, indent=2))

    app = App(app_path, dir)
    worst = 0
    try:
        print("baseline launch", flush=True)
        log = logs / "baseline.log"
        if not app.launch(log) or not app.wait_log(log, "launch done", 60):
            sys.exit(f"the baseline launch never finished. See {log}")
        time.sleep(2)
        if not app.stop():
            fail("the baseline launch did not quit cleanly on SIGTERM")
        base, _ = read_session(profile)
        if base is None:
            sys.exit("no session after the baseline launch")
        want = shape(base)
        print(f"  {len(want)} windows, {len(all_urls(base))} tabs", flush=True)

        for r in range(1, args.rounds + 1):
            log = logs / f"round-{r}.log"
            # Some rounds die mid launch, before any agent, the rest mid drive.
            early = rng.random() < 0.25
            if not app.launch(log):
                fail(f"round {r}: did not launch")
                continue
            if early:
                time.sleep(rng.uniform(0.2, 3.0))
                killed_at = time.time() * 1000
                app.kill()
                what = "mid launch"
            else:
                if not app.wait_log(log, "launch done", 60):
                    fail(f"round {r}: no launch summary. See {log}")
                    app.kill()
                    continue
                # One navigation first, so this round has a change to lose. Changes
                # made before this round count as saved: the round before checked them.
                round_began = time.time() * 1000
                primed = drive(app, 1)
                if not primed or "done" not in primed:
                    fail(f"round {r}: could not drive a tab: {primed}")
                    app.kill()
                    continue
                driver = threading.Thread(target=drive, args=(app, 400, 90), daemon=True)
                driver.start()
                time.sleep(rng.uniform(0.3, 5.0))
                killed_at = time.time() * 1000
                app.kill()
                driver.join(5)
                what = "mid save"
            got, source = read_session(profile)
            if got is None:
                fail(f"round {r} ({what}): no session left")
                continue
            bad = sorted(p.name for p in profile.glob("session.json*.bad*"))
            if bad:
                fail(f"round {r}: a damaged session was set aside: {bad}")
            if shape(got) != want:
                fail(f"round {r} ({what}): the session changed shape\n    want {want}\n    got  {shape(got)}")
            driven = [u for u in all_urls(got) if u.startswith(MARK)]
            loss = None
            if what == "mid save" and driven:
                # The newest driven URL: a drive may take another tab while the
                # one before is still being handed back.
                saved_at = max(int(u[len(MARK):]) for u in driven)
                # Loss runs from the first change the file does not hold to the kill.
                loss = killed_at - max(saved_at, round_began)
                worst = max(worst, loss)
                if loss > MAX_DELAY_MS + SLACK_MS:
                    fail(f"round {r}: lost {loss:.0f} ms of changes")
            print(f"round {r}: killed {what}, read {source}, "
                  f"loss {'-' if loss is None else f'{loss:.0f} ms'}", flush=True)

        print("renderer and GPU kills", flush=True)
        log = logs / "helpers.log"
        if not app.launch(log) or not app.wait_log(log, "launch done", 60):
            fail("the helper round did not launch")
        else:
            drive(app, 3)
            # The driving agent is gone, so its tab is the human's again.
            time.sleep(1.5)
            count = "return JSON.stringify(tandem.listHumanTabs().length)"
            before = app.execute(count)
            for role, flag in (("Renderer", "--type=renderer"), ("GPU", "--type=gpu-process")):
                victims = [p for p, cmd in app.children() if flag in cmd]
                if not victims:
                    fail(f"no {role} process to kill")
                    continue
                for p in victims:
                    os.kill(p, signal.SIGKILL)
                time.sleep(3)
                if not app.alive():
                    fail(f"tandem died with its {role} process")
                    break
                after = app.execute(count)
                if after != before:
                    fail(f"tabs changed after a {role} kill: {before} then {after}")
                # A new page must load: Chromium brought up a new process.
                began = time.time()
                fresh = app.execute(FRESH, {"mark": MARK}, 30)
                took = time.time() - began
                if not fresh or "done" not in fresh:
                    fail(f"a new tab did not load after a {role} kill: {fresh}")
                print(f"  {role}: killed {len(victims)}, app alive, tabs {after}, "
                      f"a new tab loaded in {took:.1f} s", flush=True)
            if "page process ended" not in log.read_text(errors="replace"):
                fail("the renderer kill was not seen as a page process ending")
            if not app.stop():
                fail("did not quit cleanly on SIGTERM after the helper kills")
            got, _ = read_session(profile)
            if got is None or shape(got) != want:
                fail("the session changed after the helper kills")
            if "exited cleanly" not in log.read_text(errors="replace"):
                fail("did not log a clean exit after the helper kills")
    finally:
        if app.alive():
            app.kill()
        app.leftovers()
        if args.keep or failures:
            print(f"kept {dir}")
        else:
            shutil.rmtree(dir, ignore_errors=True)

    print(f"\nworst loss {worst:.0f} ms, bound {MAX_DELAY_MS + SLACK_MS} ms")
    if failures:
        print(f"{len(failures)} failed")
        sys.exit(1)
    print("all passed")


if __name__ == "__main__":
    main()
