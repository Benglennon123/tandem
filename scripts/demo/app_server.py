#!/usr/bin/env python3
"""The README demo's "my app": the bench sign-up fixture served like a dev server.

    scripts/demo/app_server.py [--port 3000]

Serves bench/fixtures/forms/signup.html at /signup on 127.0.0.1, so the agent tests
a local app at a plain URL. A sent form lands on /welcome. Each sent form is logged
to stderr. Standard library only.
"""

import argparse
import http.server
import pathlib
import sys
import urllib.parse

FIXTURES = pathlib.Path(__file__).resolve().parents[2] / "bench/fixtures"
PAGES = {"/signup": "forms/signup.html", "/welcome": "forms/thanks.html"}
TYPES = {".css": "text/css", ".js": "text/javascript", ".html": "text/html; charset=utf-8"}


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        path = urllib.parse.urlsplit(self.path).path
        if path == "/":
            return self.redirect("/signup")
        rel = PAGES.get(path) or (path.lstrip("/") if path.startswith("/_shared/") else None)
        file = (FIXTURES / rel).resolve() if rel else None
        if not file or FIXTURES not in file.parents or not file.is_file():
            self.send_error(404)
            return
        body = file.read_bytes().replace(b"{{BASE}}", b"")
        self.send_response(200)
        self.send_header("Content-Type", TYPES.get(file.suffix, "application/octet-stream"))
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        length = int(self.headers.get("Content-Length") or 0)
        form = urllib.parse.parse_qs(self.rfile.read(length).decode())
        fields = {k: v[0] for k, v in form.items() if not k.startswith("_")}
        print(f"sent {self.path}: {fields}", file=sys.stderr, flush=True)
        self.redirect("/welcome")

    def redirect(self, to):
        self.send_response(303)
        self.send_header("Location", to)
        self.end_headers()

    def log_message(self, *args):
        pass


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--port", type=int, default=3000)
    args = p.parse_args()
    http.server.ThreadingHTTPServer(("127.0.0.1", args.port), Handler).serve_forever()


if __name__ == "__main__":
    main()
