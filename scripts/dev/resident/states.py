#!/usr/bin/env python3
"""Footprint of one web app in tandem across states: visible, hidden, frozen,
frozen after a moderate pressure purge, frozen after minutes (compressed), and
unloaded. One background launch per app on a temp profile, driven over the
instant driver socket. Usage: states.py APP_BUNDLE NAME URL MATCH OUTDIR
"""
import base64, json, os, socket, sqlite3, struct, subprocess, sys, tempfile, time, urllib.request

app, name, url, match, outdir = sys.argv[1:6]
FROZEN_MIN = float(os.environ.get("FROZEN_MIN", "8"))
dir_ = tempfile.mkdtemp(prefix=f"tres-{name[:4]}-", dir="/tmp")
profile = os.path.join(dir_, "profile")
os.makedirs(profile)
log = os.path.join(dir_, "browser.log")
drv = os.path.join(dir_, "d.sock")
port = 9300 + (abs(hash(name)) % 500)

# Seed history: the app's site visited often, so resident apps picks it.
db = sqlite3.connect(os.path.join(profile, "history.sqlite"))
db.executescript("""
CREATE TABLE places (id INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE, title TEXT NOT NULL DEFAULT '',
 human_visits INTEGER NOT NULL DEFAULT 0, agent_visits INTEGER NOT NULL DEFAULT 0, last_visit INTEGER NOT NULL, last_agent TEXT);
CREATE INDEX places_last_visit ON places (last_visit);
CREATE TABLE visits (id INTEGER PRIMARY KEY, place INTEGER NOT NULL REFERENCES places (id) ON DELETE CASCADE, visited INTEGER NOT NULL, agent TEXT);
CREATE INDEX visits_place ON visits (place);
CREATE INDEX visits_visited ON visits (visited);
""")
now_ms = int(time.time() * 1000)
db.execute("INSERT INTO places (url, title, human_visits, last_visit) VALUES (?, '', 8, ?)", (url, now_ms - 3600_000))
pid_place = db.execute("SELECT id FROM places").fetchone()[0]
for i in range(8):
    db.execute("INSERT INTO visits (place, visited) VALUES (?, ?)", (pid_place, now_ms - (i + 1) * 3600_000))
db.execute("PRAGMA user_version = 1")
db.commit(); db.close()
open(os.path.join(profile, "settings.json"), "w").write('{"version":1,"welcome":{"shown":true}}')

env = [
    f"TANDEM_PROFILE={profile}", f"TANDEM_CEF_CACHE={dir_}/cef", f"TANDEM_SOCKET={dir_}/t.sock",
    "TANDEM_LAUNCH_BACKGROUND=1", "TANDEM_TELEMETRY=off", "TANDEM_BENCH_FRONT_SECS=100000",
    "TANDEM_BENCH_WINDOW=1280x820", f"TANDEM_INSTANT_DRIVER={drv}", "TANDEM_RESIDENT_APPS=4",
    f"TANDEM_CHROMIUM_SWITCHES=--disable-backgrounding-occluded-windows --remote-debugging-port={port} --remote-allow-origins=*",
    "NO_COLOR=1", "RUST_LOG=info,tandem::perf=debug",
]
before = set(subprocess.run(["pgrep", "-x", "tandem-shell"], capture_output=True, text=True).stdout.split())
args = ["open", "-g", "-j", "-n", "-a", app, "--stdout", log, "--stderr", log]
for e in env:
    args += ["--env", e]
args += ["--args", "https://example.com/"]
subprocess.run(args, check=True)
main = None
def mine():
    # The process whose open files include this run's profile.
    out = subprocess.run(["pgrep", "-x", "tandem-shell"], capture_output=True, text=True).stdout.split()
    for p in set(out) - before:
        lsof = subprocess.run(["lsof", "-p", p, "-Fn"], capture_output=True, text=True).stdout
        if os.path.basename(dir_) in lsof:
            return int(p)
    return None
for _ in range(300):
    main = mine()
    if main:
        break
    time.sleep(0.2)
for _ in range(0):
    now = set(subprocess.run(["pgrep", "-x", "tandem-shell"], capture_output=True, text=True).stdout.split())
    new = now - before
    if new:
        main = int(new.pop()); break
    time.sleep(0.1)
assert main, "did not start"

def tree(root):
    out = subprocess.run(["ps", "-axo", "pid=,ppid="], capture_output=True, text=True).stdout
    kids = {}
    for line in out.splitlines():
        p, pp = map(int, line.split())
        kids.setdefault(pp, []).append(p)
    seen, todo = [], [root]
    while todo:
        p = todo.pop(); seen.append(p); todo += kids.get(p, [])
    return seen

def mb(s):
    s = s.strip().rstrip("+-")
    mult = {"K": 1 / 1024, "M": 1, "G": 1024, "B": 1 / 1048576}
    return float(s[:-1]) * mult[s[-1]] if s[-1] in mult else float(s) / 1048576

def top(pids):
    out = subprocess.run(["top", "-l", "1", "-stats", "pid,mem,cmprs"] + sum([["-pid", str(p)] for p in pids], []),
                         capture_output=True, text=True).stdout
    res = {}
    for line in out.splitlines():
        parts = line.split()
        if len(parts) == 3 and parts[0].isdigit():
            res[int(parts[0])] = (mb(parts[1]), mb(parts[2]))
    return res

class Driver:
    def __init__(self):
        for _ in range(300):
            if os.path.exists(drv):
                break
            time.sleep(0.1)
        self.s = socket.socket(socket.AF_UNIX); self.s.connect(drv); self.f = self.s.makefile("r")
    def act(self, line):
        self.s.sendall((line + "\n").encode()); r = self.f.readline().strip()
        return r

def ws_call(ws_url, method, params=None):
    host, path = ws_url[len("ws://"):].split("/", 1)
    h, p = host.split(":")
    s = socket.create_connection((h, int(p)), timeout=10)
    key = base64.b64encode(os.urandom(16)).decode()
    s.sendall(f"GET /{path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n".encode())
    buf = b""
    while b"\r\n\r\n" not in buf:
        buf += s.recv(4096)
    payload = json.dumps({"id": 1, "method": method, "params": params or {}}).encode()
    mask = os.urandom(4)
    hdr = bytes([0x81])
    n = len(payload)
    hdr += bytes([0x80 | n]) if n < 126 else bytes([0x80 | 126]) + struct.pack(">H", n)
    s.sendall(hdr + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(payload)))
    try:
        data = s.recv(65536)
    except socket.timeout:
        data = b"timeout"
    s.close()
    return data[:200]

result = {"app": name, "url": url, "states": {}}
def measure(state, app_pid):
    pids = tree(main)
    t = top(pids)
    total = sum(v[0] for v in t.values()); cmp = sum(v[1] for v in t.values())
    a = t.get(app_pid) or top([app_pid]).get(app_pid, (None, None))
    renderers = len([p for p in pids if p in t]) - 1
    cpu = subprocess.run(["ps", "-o", "time=", "-p", str(app_pid)], capture_output=True, text=True).stdout.strip()
    result["states"][state] = {"total_mb": round(total), "total_cmprs_mb": round(cmp), "app_mb": a[0] and round(a[0]),
                               "app_cmprs_mb": a[1] and round(a[1]), "procs": renderers, "app_cpu": cpu, "t": round(time.time() - t0)}
    print(name, state, result["states"][state], flush=True)

t0 = time.time()
try:
    d = Driver()
    time.sleep(8)
    d.act("open"); d.act(f"type {url}"); print(name, "return", d.act("return"), flush=True)
    time.sleep(45)
    r = d.act(f"renderer {match}"); print(name, "renderer", r, flush=True)
    app_pid = int(r.split()[-1]) if " pid " in r else -1
    measure("visible", app_pid)
    print(name, "select", d.act("select example.com"), flush=True)
    time.sleep(60)
    measure("hidden", app_pid)
    print(name, "freeze", d.act(f"unload {match}"), flush=True)
    time.sleep(60)
    measure("frozen", app_pid)
    try:
        pages = json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=5))
        front = next(p for p in pages if "example.com" in p.get("url", ""))
        print(name, "pressure", ws_call(front["webSocketDebuggerUrl"], "Memory.simulatePressureNotification", {"level": "moderate"}), flush=True)
    except Exception as e:
        print(name, "pressure failed", e, flush=True)
    time.sleep(30)
    measure("frozen_purged", app_pid)
    end = time.time() + FROZEN_MIN * 60 - 90
    k = 0
    while time.time() < end:
        time.sleep(min(120, max(1, end - time.time())))
        k += 1
        measure(f"frozen_{k}", app_pid)
    measure("frozen_long", app_pid)
    print(name, "unload", d.act(f"unload {match}"), flush=True)
    time.sleep(30)
    measure("unloaded", app_pid)
finally:
    try:
        os.kill(main, 15)
    except ProcessLookupError:
        pass
    for _ in range(100):
        if subprocess.run(["kill", "-0", str(main)], capture_output=True).returncode != 0:
            break
        time.sleep(0.2)
    try:
        result["freeze_log"] = [l.strip()[-160:] for l in open(log) if "resident freeze" in l]
    except OSError:
        pass
    os.makedirs(outdir, exist_ok=True)
    json.dump(result, open(os.path.join(outdir, f"{name}.json"), "w"), indent=1)
    print(name, "done", flush=True)
