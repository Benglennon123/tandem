#!/usr/bin/env python3
"""Checks that only the page the human is looking at may start a passkey request.

    scripts/check/passkey-check.py [--app PATH] [--keep]

Launches the app hidden on a temp profile and serves pages on localhost that ask for a
passkey as they load. tandem is not the active app, so nothing here may raise
Chromium's dialog or a Touch ID prompt: every page must get a NotAllowedError at once.
Passkey autofill shows nothing, so it may wait in the human's tab, and must end when an
agent takes that tab. Needs a CEF with patch 0030.

What it cannot check: that the focused page may ask, and Touch ID itself. Those need a
person. See Passkey in docs/smoke-test.md.
"""

import argparse
import http.server
import importlib.util
import json
import os
import shutil
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("agent_check", f"{HERE}/agent-check.py")
agent_check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agent_check)

# A refusal takes a few milliseconds. A dialog no one answers takes minutes.
AT_ONCE_MS = 3000

ASK = """
const bytes = () => crypto.getRandomValues(new Uint8Array(32));
const requests = {
  get: () => navigator.credentials.get({publicKey: {challenge: bytes(), rpId: "localhost"}}),
  quiet: () => navigator.credentials.get({mediation: "conditional",
    publicKey: {challenge: bytes(), rpId: "localhost"}}),
  create: () => navigator.credentials.create({publicKey: {challenge: bytes(),
    rp: {id: "localhost", name: "made up"}, pubKeyCredParams: [{type: "public-key", alg: -7}],
    user: {id: bytes(), name: "made-up", displayName: "made up"}}}),
};
const ask = async (kind) => {
  const start = performance.now();
  const name = await requests[kind]().then(() => "signed in", (e) => e.name);
  return {name, ms: Math.round(performance.now() - start)};
};
"""

PAGE = """<!doctype html><title>made up</title>
<input autocomplete="username webauthn"><script>""" + ASK + """
const kind = location.pathname.slice(1);
const report = (what) => fetch("/report", {method: "POST", body: JSON.stringify({kind, ...what})});
if (requests[kind]) {
  report({name: "asked", ms: 0}).then(() => ask(kind)).then(report);
}</script>"""

failures = []


def check(what, ok, detail=""):
    print(f"{'pass' if ok else 'FAIL'}  {what}" + (f"  ({detail})" if detail != "" else ""))
    if not ok:
        failures.append(what)


class Site(http.server.BaseHTTPRequestHandler):
    """Serves the page at any path, and keeps each kind's latest report."""

    reports = {}

    def do_GET(self):
        self.answer(PAGE.encode())

    def do_POST(self):
        report = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        Site.reports[report["kind"]] = (report["name"], report["ms"])
        self.answer(b"")

    def answer(self, body):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def wait_for(kind, name, seconds):
    """Waits until the page for `kind` reports `name`. Returns its latest report."""
    end = time.time() + seconds
    while time.time() < end and Site.reports.get(kind, ("",))[0] != name:
        time.sleep(0.1)
    return Site.reports.get(kind, ("no report", 0))


def in_log(path, line, seconds):
    """Waits until the app's log has `line`. The first tab writes it."""
    end = time.time() + seconds
    while time.time() < end:
        with open(path) as f:
            if line in f.read():
                return True
        time.sleep(0.1)
    return False


def refused(report):
    return report[0] == "NotAllowedError" and report[1] < AT_ONCE_MS


def execute(client, code):
    answer = client.request("tools/call", {"name": "execute", "arguments": {"code": code}}, timeout=60)
    text = " ".join(c.get("text", "") for c in answer.get("result", {}).get("content", []))
    return text or json.dumps(answer)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--app", default="target/bundle/tandem-shell.app")
    parser.add_argument("--keep", action="store_true", help="keep the temp profile")
    args = parser.parse_args()
    app = os.path.abspath(args.app)

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    site = f"http://localhost:{server.server_port}"
    # A short path: a Unix socket path holds at most 104 bytes.
    dir_ = tempfile.mkdtemp(prefix="tandem-passkey.", dir="/tmp")
    pid = None
    try:
        kinds = ("get", "create", "quiet")
        pid, log, sock = agent_check.launch(app, dir_, False, urls=[f"{site}/{k}" for k in kinds])
        asks = in_log(log, "chromium passkeys ask first patched=true", 20)
        check("the engine asks before a passkey request", asks)
        # Without the patch these pages would raise Chromium's dialog, and its search for a
        # phone can raise a Bluetooth prompt.
        if not asks:
            sys.exit(1)
        for kind in ("get", "create"):
            report = wait_for(kind, "NotAllowedError", 20)
            check(f"{kind}() in a tab the human is not looking at is refused at once", refused(report), report)
        report = wait_for("quiet", "asked", 20)
        time.sleep(2)
        report = Site.reports.get("quiet", ("no report", 0))
        check("passkey autofill waits in the human's tab", report[0] == "asked", report)

        client = agent_check.Client(f"{app}/Contents/MacOS/tandem-mcp", sock)
        taken = execute(client, f"""
const tab = tandem.listHumanTabs().find((t) => t.url === {f"{site}/quiet"!r});
tandem.takeTab(tab.id);
return "taken";""")
        report = wait_for("quiet", "NotAllowedError", 10)
        check("it ends when an agent takes the tab", report[0] == "NotAllowedError", f"{report} {taken[:200]}")
        for kind in kinds:
            js = f"(async () => {{ {ASK} return JSON.stringify(await ask({kind!r})); }})()"
            text = execute(client, f"""
const tab = tandem.openTab();
tandem.navigate(tab, {f"{site}/agent"!r});
return tandem.evaluate(tab, {js!r});""")
            check(f"{kind} in an agent's own tab is refused at once", "NotAllowedError" in text, text[:200])
        with open(log) as f:
            broken = [line.strip() for line in f if "Check failed" in line]
        check("Chromium logged no failed check", not broken, broken[0][:200] if broken else "")
        check("the app quit", agent_check.stop(pid))
        pid = None
    finally:
        if pid:
            agent_check.stop(pid)
        if args.keep:
            print(f"kept {dir_}")
        else:
            shutil.rmtree(dir_, ignore_errors=True)
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
