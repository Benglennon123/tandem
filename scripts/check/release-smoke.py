#!/usr/bin/env python3
"""Runs the smoke test items a machine can check, against a release, over MCP only.

    scripts/check/release-smoke.py [--app PATH] [--offline] [--keep]

A published release has no DevTools port, and nothing here sends keys or clicks to the
desktop. So every check goes through the agent tools (`execute`), the app's log and
files on disk. The app runs hidden on a temp profile, socket, CEF cache and home folder,
launched as scripts/check/agent-check.py does, with telemetry off.

A local server has the pages, so most items need no network. Items marked "real site"
load a real site, can't always be reached from a datacenter, and never fail the run.
`--offline` skips them. Prints one PASS, FAIL or SKIP line per item, numbered as in
docs/smoke-test.md, and exits 1 if a required item failed.
"""

import argparse
import http.server
import importlib.util
import json
import os
import re
import secrets
import shutil
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("agent_check", HERE / "agent-check.py")
agent_check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agent_check)

TOKEN = secrets.token_hex(8)
TEXT = "tandem release smoke " + TOKEN
# The smallest PDF Chromium's viewer opens: one blank page.
PDF = (b"%PDF-1.1\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n"
       b"2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n"
       b"3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\n"
       b"trailer<</Root 1 0 R>>\n%%EOF\n")
# Blocked by EasyList and EasyPrivacy, which tandem ships on by default.
ADS = ["https://www.googletagmanager.com/gtag/js?id=G-SMOKE",
       "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js"]
# Checked-in clips from the media test, with the codecs a release ships.
MEDIA = HERE / "media-test/fixtures"
CLIPS = [["vp9-opus.webm", "video"], ["av1.mp4", "video"], ["aac.m4a", "audio"], ["mp3.mp3", "audio"]]
# H.264 never plays in GitHub's macOS VM, though the same build plays it on a Mac,
# most likely because the VM has no hardware video decoder. So it never fails the run.
H264 = [["h264-aac.mp4", "video"]]
YOUTUBE = "https://www.youtube.com/watch?v=aqz-KE-bpKQ"
# The item's site first, then ones that may show a banner outside the EU too.
BANNER_SITES = ["https://www.lemonde.fr/", "https://www.bbc.com/", "https://www.cookiebot.com/"]
# Google's consent dialog, shown in the EU and UK before a video.
DISMISS_CONSENT = ('const c = tandem.find(tandem.snapshot(), {role: "button", name: "Reject the use of cookies"});'
                   ' if (c.length) { tandem.click(c[0].ref); tandem.waitFor({gone: "Before you continue"}) }')
W3_PDF = "https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf"

seen_cookies = []
results = []


class Pages(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def send(self, body, ctype="text/html", headers=()):
        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        for k, v in headers:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        path = self.path.split("?")[0]
        if path == "/set":
            self.send(b"<title>signed in</title><p>signed in", headers=[
                ("Set-Cookie", f"smoke={TOKEN}; Path=/; Max-Age=86400; HttpOnly")])
        elif path == "/cookie":
            seen_cookies.append(self.headers.get("Cookie", ""))
            self.send(b"<title>cookie</title><p>checked")
        elif path == "/file.txt":
            self.send(TEXT.encode(), "text/plain",
                      [("Content-Disposition", 'attachment; filename="smoke.txt"')])
        elif path == "/doc.pdf":
            self.send(PDF, "application/pdf")
        elif path.startswith("/media/") and (MEDIA / path[7:]).is_file():
            types = {".mp4": "video/mp4", ".webm": "video/webm", ".m4a": "audio/mp4", ".mp3": "audio/mpeg"}
            file = MEDIA / path[7:]
            self.send(file.read_bytes(), types.get(file.suffix, "application/octet-stream"))
        else:
            rows = "".join(f"<p>{TEXT} line {i}</p>" for i in range(200))
            self.send(f"<title>smoke page</title><h1>smoke</h1>{rows}".encode())


def report(item, what, ok, detail="", required=True):
    word = {True: "PASS", False: "FAIL", None: "SKIP"}[ok]
    note = "" if required or ok is not False else " (not required)"
    results.append((ok, required))
    print(f"{word} {item:<6} {what}{note}{': ' + detail if detail else ''}", flush=True)


class Session:
    """One MCP client on the running app."""

    def __init__(self, app, sock):
        self.client = agent_check.Client(os.path.join(app, "Contents/MacOS/tandem-mcp"), sock)

    def run(self, code, timeout=45):
        msg = self.client.request("tools/call", {"name": "execute", "arguments": {"code": code}}, timeout)
        result = msg.get("result") or {}
        text = "".join(c.get("text", "") for c in result.get("content", []))
        if "error" in msg or result.get("isError"):
            raise RuntimeError(text or json.dumps(msg.get("error")))
        parsed = json.loads(text)
        if "error" in parsed:
            raise RuntimeError(parsed["error"])
        return parsed.get("result")

    def close(self):
        self.client.proc.stdin.close()
        self.client.proc.terminate()
        self.client.proc.wait(10)


def item(name, what, required=True):
    """Runs a check that returns (ok, detail). An exception is a failure."""
    def wrap(fn):
        def run(*args):
            try:
                ok, detail = fn(*args)
            except Exception as e:  # noqa: BLE001 - any failure is the item's failure
                ok, detail = False, str(e)[:300]
            report(name, what, ok, detail, required)
        return run
    return wrap


def log_has(log, text, wait=0.0):
    deadline = time.time() + wait
    while True:
        if text in Path(log).read_text(errors="replace"):
            return True
        if time.time() >= deadline:
            return False
        time.sleep(0.25)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--app", default="target/bundle/tandem-shell.app")
    p.add_argument("--offline", action="store_true", help="skip the real-site items")
    p.add_argument("--keep", action="store_true")
    a = p.parse_args()
    app = os.path.abspath(a.app)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}"

    dir_ = tempfile.mkdtemp(prefix="tandem-smoke.", dir="/tmp")
    home = Path(dir_) / "home"
    (home / "Downloads").mkdir(parents=True)
    extra = {"HOME": str(home)}
    human_urls = [f"{base}/set", f"{base}/page?human", "chrome://crash", f"{base}/file.txt"]
    pid, log, sock = agent_check.launch(app, dir_, False, human_urls, extra)
    s = None
    ok_quit = True
    try:
        s = Session(app, sock)
        tab = {}

        @item("17", "agent tab opens in the agent group and the human's tab stays shown")
        def agent_tab():
            before = [t["id"] for t in s.run("return tandem.listHumanTabs()") if t["active"]]
            tab["a"] = s.run(f'const t = tandem.openTab(); tandem.navigate(t, "{base}/page?agent"); return t')
            tabs = s.run("return tandem.listTabs()")
            after = [t["id"] for t in s.run("return tandem.listHumanTabs()") if t["active"]]
            state = next((t["control"]["state"] for t in tabs if t["id"] == tab["a"]), None)
            ok = state == "agent" and before == after and log_has(log, "agent tab opened in the chrome")
            return ok, f"state {state}, human's shown tab {'kept' if before == after else 'changed'}"
        agent_tab()

        @item("13", "PDF shows in the tab, not as a download")
        def pdf():
            r = s.run(f'const r = tandem.navigate("{base}/doc.pdf"); return {{r, ct: tandem.evaluate("document.contentType")}}')
            ok = r["ct"] == "application/pdf" and not r["r"].get("downloads")
            return ok, f"content type {r['ct']}"
        pdf()

        @item("5", "VP9, AV1, AAC and MP3 clips play, muted")
        def media():
            return play_clips(s, base, CLIPS)
        media()

        @item("5h", "an H.264 clip plays, muted (never in GitHub's VM)", required=False)
        def media_h264():
            return play_clips(s, base, H264)
        media_h264()

        @item("12", "download lands in Downloads with no dialog")
        def download():
            path = home / "Downloads/smoke.txt"
            for _ in range(40):
                if path.exists() and path.read_text(errors="replace") == TEXT:
                    break
                time.sleep(0.25)
            else:
                return False, f"no {path.name} in Downloads"
            return log_has(log, "download started"), "human's download saved"
        download()

        @item("12a", "agent download is readable by the agent")
        def agent_download():
            r = s.run(f'const r = tandem.navigate("{base}/file.txt"); '
                      'return tandem.readDownload(r.downloads[0].id)')
            return r["text"] == TEXT, f"{len(r['text'])} chars"
        agent_download()

        @item("16d", "ads and trackers blocked by default (Ads and trackers)")
        def ads():
            r = s.run(f'tandem.navigate("{base}/page?ads"); return tandem.evaluate(async (urls, own) => {{'
                      ' const out = []; for (const u of [...urls, own]) {'
                      '  try { await fetch(u, {mode: "no-cors", cache: "no-store"}); out.push("ok") }'
                      '  catch (e) { out.push("blocked") } } return out }, '
                      f'{json.dumps(ADS)}, "{base}/page?own")')
            # The blocker cancels a request before it leaves. One that failed on the
            # network, such as with no DNS, logs "failed" instead.
            logs = " ".join(s.run("return tandem.logs({all: true}).network"))
            canceled = [u for u in ADS if f"canceled GET {u.split('//')[1]}" in logs]
            ok = r[:-1] == ["blocked"] * len(ADS) and r[-1] == "ok" and len(canceled) == len(ADS)
            return ok, f"trackers {r[:-1]}, {len(canceled)} canceled by the blocker, own page {r[-1]}"
        ads()

        @item("19", "agent tab shares the human's sign-in cookies")
        def shared_cookie():
            s.run(f'tandem.navigate("{base}/cookie")')
            ok = any(f"smoke={TOKEN}" in c for c in seen_cookies)
            return ok, "cookie sent" if ok else f"cookies seen {seen_cookies}"
        shared_cookie()

        @item("18", "requestHuman puts the tab in the needs-you state with the reason")
        def request_human():
            t = s.run(f'const t = tandem.openTab(); tandem.navigate(t, "{base}/page?ask"); '
                      'tandem.requestHuman(t, "release smoke"); return t')
            tabs = s.run("return tandem.listTabs()")
            c = next((x["control"] for x in tabs if x["id"] == t), {})
            ok = c.get("state") == "awaiting_human" and c.get("reason") == "release smoke"
            return ok and log_has(log, "human requested"), f"control {c}"
        request_human()

        @item("20", "agent takes the human's tab, scrolls it and gives it back")
        def take_tab():
            r = s.run('const h = tandem.listHumanTabs().find(x => x.url.endsWith("/page?human"));'
                      ' tandem.takeTab(h.id); tandem.scroll(h.id, {to: "down"});'
                      ' const y = tandem.evaluate(h.id, "scrollY"); const taken = tandem.listTabs().find(x => x.id === h.id);'
                      ' tandem.releaseTab(h.id); return {y, taken, id: h.id}')
            r["back"] = False
            for _ in range(20):
                if any(t["id"] == r["id"] for t in s.run("return tandem.listHumanTabs()")):
                    r["back"] = True
                    break
                time.sleep(0.25)
            ok = r["y"] > 0 and r["taken"] and r["taken"].get("taken") and r["back"]
            return ok, f"scrolled to {r['y']}, back in the human's tabs: {r['back']}"
        take_tab()

        @item("21", "chrome://crash shows the problem page and tandem lives on")
        def crash():
            shown = log_has(log, "title=This page stopped working", 5)
            alive = agent_check.newest_pid(os.path.join(app, "Contents/MacOS/tandem-shell")) == pid
            works = s.run(f'return tandem.navigate("{base}/page?after-crash").title') == "smoke page"
            return shown and alive and works, f"problem page {shown}, app alive {alive}, tabs work {works}"
        crash()

        if a.offline:
            for name, what in (("5y", "YouTube plays"), ("9", "cookie banner draws"), ("13w", "w3.org PDF")):
                report(name, what, None, "--offline", required=False)
        else:
            real_sites(s)

        @item("20e", "a finished agent's tabs go to the human, and a new session can take one up and close its own")
        def agent_done():
            s.close()
            log_has(log, "its tabs went to the human", 5)
            s2 = Session(app, sock)
            try:
                back = s2.run('return tandem.listHumanTabs().filter(t => t.left).map(t => t.id)')
                taken = s2.run(f'tandem.takeTab("{tab["a"]}"); return tandem.listTabs().map(t => t.id)'
                               ) if tab["a"] in back else []
                s2.run(f'tandem.releaseTab("{tab["a"]}")') if taken else None
                closed = s2.run(f'const t = tandem.openTab(); tandem.navigate(t, "{base}/page?close");'
                                ' tandem.closeTab(t); return tandem.listTabs().length')
            finally:
                s2.close()
            text = Path(log).read_text(errors="replace")
            gone = re.search(r"its tabs went to the human .*tabs=(\d+)", text)
            moved = int(gone[1]) if gone else 0
            # The finished tab stays in the agent group, shown as done. It must not
            # have closed.
            after = text[gone.end():] if gone else ""
            still_open = not any("tab closed" in line and f"tab={tab['a']}" in line
                                 for line in after.splitlines())
            ok = moved >= 1 and still_open and taken == [tab["a"]] and closed == 0
            return ok, f"{moved} tabs went to the human, first tab open {still_open}, taken up again {bool(taken)}, new session's tabs left {closed}"
        agent_done()
        s = None

        ok_quit = agent_check.stop(pid) and log_has(log, "exited cleanly")
        report("quit", "SIGTERM quits cleanly and saves the session", ok_quit)

        @item("22", "relaunch restores the human's tabs, sign-in kept, agent tabs gone")
        def relaunch():
            nonlocal pid, log
            os.rename(log, log + ".first")
            pid, log, _ = agent_check.launch(app, dir_, False, (), extra)
            s3 = Session(app, sock)
            try:
                urls = s3.run('return tandem.listHumanTabs().map(t => t.url)')
                seen_cookies.clear()
                s3.run(f'tandem.navigate("{base}/cookie")')
            finally:
                s3.close()
            want = [f"{base}/set", f"{base}/page?human"]
            missing = [u for u in want if u not in urls]
            agent = [u for u in urls if u.endswith(("?ask", "?close"))]
            signed_in = any(f"smoke={TOKEN}" in c for c in seen_cookies)
            ok = not missing and not agent and signed_in
            return ok, f"{len(urls)} tabs, missing {missing}, agent tabs {agent}, cookie kept {signed_in}"
        relaunch()
    finally:
        if s is not None:
            s.close()
        stopped = agent_check.stop(pid)
        if not stopped or not all(ok for ok, req in results if req and ok is not None):
            print("--- app log (last 40 lines) ---")
            print("".join(Path(log).read_text(errors="replace").splitlines(True)[-40:]))
        if a.keep:
            print(f"kept {dir_}")
        else:
            shutil.rmtree(dir_, ignore_errors=True)
        server.shutdown()

    failed = [1 for ok, req in results if ok is False and req]
    print(json.dumps({
        "passed": sum(1 for ok, _ in results if ok),
        "failed": len(failed),
        "flaky_failed": sum(1 for ok, req in results if ok is False and not req),
        "skipped": sum(1 for ok, _ in results if ok is None),
    }))
    sys.exit(1 if failed else 0)


def play_clips(s, base, clips):
    """Plays each clip muted from the local server. Returns (all played, detail)."""
    r = s.run(f'tandem.navigate("{base}/page?media"); return tandem.evaluate(async (clips) => {{'
              ' const out = {}; for (const [f, kind] of clips) {'
              '  const el = document.createElement(kind); el.muted = true; el.src = "/media/" + f;'
              '  document.body.append(el);'
              '  try { await el.play(); const t0 = el.currentTime;'
              '   await new Promise(r => setTimeout(r, 1000));'
              '   out[f] = el.currentTime > t0 || el.ended ? "plays" : "stuck at " + el.currentTime }'
              '  catch (e) { out[f] = String(e).slice(0, 80) } el.remove() } return out }, '
              f'{json.dumps(clips)})', 60)
    ok = all(v == "plays" for v in r.values()) and len(r) == len(clips)
    return ok, ", ".join(f"{k} {v}" for k, v in r.items())


def real_sites(s):
    @item("13w", "a real PDF shows in the tab (real site)", required=False)
    def w3_pdf():
        r = s.run(f'const r = tandem.navigate("{W3_PDF}"); return {{r, ct: tandem.evaluate("document.contentType")}}')
        return r["ct"] == "application/pdf" and not r["r"].get("downloads"), f"content type {r['ct']}"
    w3_pdf()

    @item("5y", "a YouTube video plays (real site)", required=False)
    def youtube():
        r = s.run(f'tandem.navigate("{YOUTUBE}");'
                  ' try { tandem.waitFor({text: "Big Buck Bunny", timeout_ms: 10000}) } catch (e) {}'
                  f' {DISMISS_CONSENT}'
                  ' tandem.evaluate(() => { const p = document.getElementById("movie_player"); p && p.mute && p.mute() });'
                  ' const play = tandem.find(tandem.snapshot(), {role: "button", name: "Play (k)"});'
                  ' if (play.length) tandem.click(play[0].ref);'
                  ' return tandem.evaluate(async () => {'
                  '  const bot = /not a bot|unusual traffic/i.test(document.body.innerText);'
                  '  const v = document.querySelector("video"); if (!v) return {bot, video: false};'
                  '  v.muted = true; const t0 = v.currentTime; await new Promise(r => setTimeout(r, 3000));'
                  '  return {bot, video: true, advanced: v.currentTime - t0, width: v.videoWidth} })', 60)
        if r["bot"]:
            return None, "YouTube asks this address to sign in first, as it does datacenters"
        ok = r.get("video") and r.get("advanced", 0) > 1 and r.get("width", 0) > 0
        return ok, json.dumps(r)
    youtube()

    @item("9", "cookie banner draws, accepts and stays gone on reload (real site)", required=False)
    def banner():
        # Banners follow the visitor's country. A runner in the US may see none on Le Monde.
        tried = {}
        for url in BANNER_SITES:
            r = s.run(f'tandem.navigate("{url}"); try {{ tandem.waitFor({{text: "ookie", timeout_ms: 8000}}) }} catch (e) {{}}'
                      ' const find = () => tandem.find(tandem.snapshot(), {role: "button", name: "Accept"});'
                      ' const b = find(); if (!b.length) return {banner: false};'
                      ' tandem.click(b[0].ref); tandem.navigate({to: "reload"});'
                      ' return {banner: true, after_reload: find().length}', 60)
            tried[url] = r
            if r["banner"]:
                return r.get("after_reload") == 0, json.dumps(tried)
        return None, "no site showed this address a banner"
    banner()


if __name__ == "__main__":
    main()
