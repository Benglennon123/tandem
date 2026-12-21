"""Measures a bare WebKit host on the `just mem-quick` fixtures, on the schedule of
`just mem-quick --off-screen`: six tabs 1.5 s apart, then a 30 s hold. It adds up the
physical footprint of the host and of the com.apple.WebKit processes that start with it,
by role. Run it through `just mem-webkit`. See docs/performance.md, "Against WebKit".

Usage: python3 -I run.py <WKBench> <fixtures dir> <runs> <out.json>
"""
import ctypes
import http.server
import json
import os
import socketserver
import statistics
import subprocess
import sys
import threading
import time

wk, fixtures, runs, out = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4]
DWELL, HOLD, EVERY = 1.5, 30.0, 3.0

libproc = ctypes.CDLL("libproc.dylib")


class RusageV4(ctypes.Structure):
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [(f"f{i}", ctypes.c_uint64) for i in range(40)]


def footprint_mb(pid):
    """ri_phys_footprint, the number Activity Monitor shows as Memory."""
    ru = RusageV4()
    if libproc.proc_pid_rusage(pid, 4, ctypes.byref(ru)) != 0:
        return None
    return ru.f7 / 1048576


class Handler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a, **k):
        super().__init__(*a, directory=fixtures, **k)

    def log_message(self, *a):
        pass

    def end_headers(self):
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def do_GET(self):
        # The pages report to the benchmark at /__ paths. Nobody reads them here.
        if self.path.startswith("/__"):
            self.send_response(204)
            self.end_headers()
            return
        self.path = self.path.split("?")[0]
        super().do_GET()


class Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True


server = Server(("127.0.0.1", 0), Handler)
port = server.server_address[1]
threading.Thread(target=server.serve_forever, daemon=True).start()
urls = [
    line.strip().replace("{port}", str(port))
    for line in open(os.path.join(fixtures, "pages.txt"))
    if line.strip() and not line.startswith("#")
]


def webkit_processes():
    listing = subprocess.run(["ps", "-axo", "pid=,comm="], capture_output=True, text=True).stdout
    found = {}
    for line in listing.splitlines():
        pid, comm = line.strip().split(None, 1)
        if "com.apple.WebKit." in comm:
            found[int(pid)] = comm.rsplit("com.apple.WebKit.", 1)[1].split(".")[0].split("/")[0]
    return found


results = []
for run in range(runs):
    # Only WebKit processes that start after the host count. Quit Safari, Mail and
    # other apps that show web content first, or their new processes count too.
    before = set(webkit_processes())
    host = subprocess.Popen([wk, str(DWELL)] + urls, stderr=open(f"{out}.log{run}", "w"))
    start = time.time()
    samples = []
    while time.time() - start < len(urls) * DWELL + HOLD + 0.5:
        sample = {"t": round(time.time() - start, 1), "host": footprint_mb(host.pid) or 0, "roles": {}, "count": {}}
        for pid, role in webkit_processes().items():
            if pid in before:
                continue
            mb = footprint_mb(pid)
            if mb is None:
                continue
            sample["roles"][role] = sample["roles"].get(role, 0) + mb
            sample["count"][role] = sample["count"].get(role, 0) + 1
        sample["total"] = sample["host"] + sum(sample["roles"].values())
        samples.append(sample)
        time.sleep(EVERY)
    # The measurement is the median of the last three samples, as in tandem-membench.
    last = samples[-3:]
    mark = {"total": statistics.median(s["total"] for s in last), "host": statistics.median(s["host"] for s in last)}
    for role in set().union(*(s["roles"] for s in last)):
        mark[role] = statistics.median(s["roles"].get(role, 0) for s in last)
    mark["last"] = last[-1]["total"]
    mark["peak"] = max(s["total"] for s in samples)
    mark["processes"] = last[-1]["count"]
    results.append({"run": run, "mark": mark, "samples": samples})
    print(json.dumps({"run": run + 1, **{k: round(v) if isinstance(v, float) else v for k, v in mark.items()}}), flush=True)
    host.terminate()
    host.wait(10)
    time.sleep(5)

json.dump({"urls": urls, "results": results}, open(out, "w"), indent=1)
print(f"Saved {out}")
