#!/usr/bin/env python3
"""Calls tandem's agent tools against a background-launched app, for quick checks.

    scripts/check/agent-check.py [--app PATH] [--keep] [--early] [--url URL] CALL...

Before the calls it opens one tab with `tandem.openTab()`. Each CALL is `js:CODE`, which
runs CODE with `execute` and that tab as `tab`, or `tool:{json args}` for any tool, such
as `screenshot`. In both, `$tab` becomes that tab, `$new` the last tab named in a
result's `new_tabs`, `$dl` the last download named in a result's `downloads` and
`$file` its file name, `$profile` the app's temp profile, and `${role name}` the ref of
the first node in the latest snapshot text with that role whose name starts with
`name`, such as `${button Accept}`. Snapshot text is what a call returns as a string,
such as `return tandem.snapshot(tab).text`, plus the `snapshot.text` of an action's
result. Example:

    scripts/check/agent-check.py 'js:tandem.navigate(tab, "http://127.0.0.1:8765/read/table.html");
        return tandem.snapshot(tab).text' 'screenshot:{"tab":"$tab"}'

The app runs on a temp profile, socket and CEF cache, launched hidden with `open -g -j` and
TANDEM_LAUNCH_BACKGROUND=1 as scripts/dev/launch-test.sh does, so it never takes focus.
Calls start once CEF is up, or with --early as soon as the socket exists, as the
benchmark runner does. A CALL written `!js:` or `!tool` must fail, and the run fails if
it doesn't. --url opens a tab of the human's at launch, as a link from another app
would. TANDEM_UPLOAD_DIRS, TANDEM_CHROMIUM_SWITCHES and TANDEM_PASSWORDS pass through
to the app. It
quits with SIGTERM. Each call prints its time, and its result cut to 2,000 characters.
The app log is printed when a call fails or times out.
"""

import argparse
import json
import os
import re
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import time

CALL_TIMEOUT = 30


def launch(app, dir_, early, urls=(), extra=None, opened=None, front=False, held=False):
    """Launches `app` on `dir_` and waits for it. `extra` adds to its environment.
    `opened` is a bundle that starts `app` itself. `front` is for a human's own run.
    `held` waits only for the process, for a launch that never starts Chromium."""
    shell = os.path.join(app, "Contents/MacOS/tandem-shell")
    log = os.path.join(dir_, "app.log")
    env = {
        "TANDEM_PROFILE": f"{dir_}/profile",
        "TANDEM_SOCKET": f"{dir_}/tandem.sock",
        "TANDEM_CEF_CACHE": f"{dir_}/cef",
        "TANDEM_LAUNCH_BACKGROUND": "1",
        "TANDEM_TELEMETRY": "off",
        # No human answers approval cards here. TANDEM_APPROVALS=1 checks them.
        "TANDEM_APPROVALS": os.environ.get("TANDEM_APPROVALS", "0"),
        "NO_COLOR": "1",
        "RUST_LOG": os.environ.get("RUST_LOG", "info"),
    }
    for key in ("TANDEM_UPLOAD_DIRS", "TANDEM_CHROMIUM_SWITCHES", "TANDEM_PASSWORDS"):
        if os.environ.get(key):
            env[key] = os.environ[key]
    env.update(extra or {})
    if front:
        del env["TANDEM_LAUNCH_BACKGROUND"]
    quiet = [] if front else ["-g", "-j"]
    args = ["open", *quiet, "-n", "-a", opened or app, "--stdout", log, "--stderr", log]
    for k, v in env.items():
        args += ["--env", f"{k}={v}"]
    if urls:
        args += ["--args", *urls]
    # `open` appends, and an earlier launch's lines would pass for this one's.
    if os.path.exists(log):
        os.remove(log)
    before = newest_pid(shell)
    subprocess.run(args, check=True)
    pid = None
    for _ in range(60):
        pid = newest_pid(shell)
        if pid and pid != before:
            break
        time.sleep(0.25)
    else:
        sys.exit("the app never started")
    sock = env["TANDEM_SOCKET"]
    if held:
        return pid, log, sock
    for _ in range(240):
        if os.path.exists(sock) and (early or "cef initialized" in open(log).read()):
            return pid, log, sock
        time.sleep(0.25)
    sys.exit("the app never finished launching")


def newest_pid(shell):
    out = subprocess.run(["pgrep", "-n", "-f", f"^{shell}( |$)"], capture_output=True, text=True)
    return out.stdout.strip() or None


def stop(pid):
    try:
        os.kill(int(pid), signal.SIGTERM)
    except ProcessLookupError:
        print("the app had already exited")
        return False
    for _ in range(60):
        try:
            os.kill(int(pid), 0)
        except ProcessLookupError:
            return True
        time.sleep(0.25)
    return False


class Client:
    def __init__(self, mcp, sock):
        env = dict(os.environ, TANDEM_SOCKET=sock)
        self.proc = subprocess.Popen(
            [mcp, "--no-launch"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, env=env, text=True, bufsize=1,
        )
        self.next_id = 1
        self.request("initialize", {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "agent-check", "version": "1"},
        })
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def send(self, msg):
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()

    def request(self, method, params, timeout=CALL_TIMEOUT):
        id_ = self.next_id
        self.next_id += 1
        self.send({"jsonrpc": "2.0", "id": id_, "method": method, "params": params})
        deadline = time.time() + timeout
        while time.time() < deadline:
            ready, _, _ = select.select([self.proc.stdout], [], [], deadline - time.time())
            if not ready:
                break
            line = self.proc.stdout.readline()
            if not line:
                raise RuntimeError("the bridge closed")
            msg = json.loads(line)
            if msg.get("id") == id_:
                return msg
        raise TimeoutError(f"{method} did not answer in {timeout} s")


def find_ref(text, role, name):
    """The ref of the first line in `text` with `role` and a name starting with `name`."""
    for line in text.splitlines():
        m = re.search(r"- " + re.escape(role) + r' "' + re.escape(name) + r'.*\[ref=(\w+)\]', line)
        if m:
            return m[1]
    return f"no-{role}-{name}"


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--app", default="target/bundle/tandem-shell.app")
    p.add_argument("--keep", action="store_true")
    p.add_argument("--early", action="store_true")
    p.add_argument("--url", action="append", default=[])
    p.add_argument("calls", nargs="+")
    a = p.parse_args()
    app = os.path.abspath(a.app)
    dir_ = tempfile.mkdtemp(prefix="tandem-check.", dir="/tmp")
    pid, log, sock = launch(app, dir_, a.early, a.url)
    ok = True
    seen = {}
    last_text = ""
    try:
        client = Client(os.path.join(app, "Contents/MacOS/tandem-mcp"), sock)
        opened = client.request("tools/call", {
            "name": "execute", "arguments": {"code": "return tandem.openTab();"},
        })
        try:
            tab = json.loads(opened["result"]["content"][0]["text"])["result"]
        except (KeyError, IndexError, TypeError, ValueError):
            sys.exit(f"could not open a tab: {opened}")
        for call in a.calls:
            expect_error = call.startswith("!")
            call = call.lstrip("!")
            is_js = call.startswith("js:")
            name, _, raw = ("execute", "", call[3:]) if is_js else call.partition(":")
            raw = raw.replace("$profile", f"{dir_}/profile").replace("$tab", tab)
            for key, value in seen.items():
                raw = raw.replace(key, value)
            raw = re.sub(r"\$\{(\S+) ([^}]*)\}", lambda m: find_ref(last_text, m[1], m[2]), raw)
            if is_js:
                args = {"code": raw, "tab": tab}
            else:
                args = json.loads(raw) if raw else {}
            began = time.time()
            try:
                msg = client.request("tools/call", {"name": name, "arguments": args})
            except TimeoutError as e:
                print(f"{name}: TIMEOUT {e}")
                ok = False
                break
            ms = int((time.time() - began) * 1000)
            result = msg.get("result") or {}
            text = "".join(c.get("text", "") for c in result.get("content", []))
            failed = "error" in msg or result.get("isError")
            if failed:
                text = text or json.dumps(msg.get("error"))
            if failed != expect_error:
                ok = False
                text = ("UNEXPECTED SUCCESS " if expect_error else "") + text
            print(f"{name} ({ms} ms, {len(text)} chars): {text[:2000]}")
            try:
                parsed = json.loads(text)
            except ValueError:
                parsed = None
            if name == "execute" and isinstance(parsed, dict):
                parsed = parsed.get("result")
            if isinstance(parsed, str):
                last_text = parsed
            if isinstance(parsed, dict):
                if isinstance(parsed.get("snapshot"), dict):
                    last_text = parsed["snapshot"].get("text", "") + "\n" + last_text
                if parsed.get("new_tabs"):
                    seen["$new"] = parsed["new_tabs"][-1]
                if parsed.get("downloads"):
                    seen["$dl"] = parsed["downloads"][-1]["id"]
                    seen["$file"] = parsed["downloads"][-1]["name"]
    finally:
        if not stop(pid):
            print("the app did not quit on SIGTERM")
            ok = False
        if not ok:
            with open(log) as f:
                print("--- app log (last 60 lines) ---")
                print("".join(f.readlines()[-60:]))
        if a.keep:
            print(f"kept {dir_}")
        else:
            shutil.rmtree(dir_, ignore_errors=True)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
