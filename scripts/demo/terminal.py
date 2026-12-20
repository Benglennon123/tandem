#!/usr/bin/env python3
"""Runs a real Claude Code for the README demo and records its terminal.

    scripts/demo/terminal.py <terminal.jsonl> [--app PATH] [--cols 112] [--rows 13]

Starts `claude` in a pseudo-terminal in /tmp/my-app, with only tandem's MCP server.
Once /tmp/tandem-demo/go exists it types the prompt at a typing pace and presses
Return. Then Claude works on its own: nothing it does is scripted. When it is back
at the prompt it writes /tmp/tandem-demo/agent-done, waits a few seconds and quits.

Each line of <terminal.jsonl> is `[epoch ms, base64 bytes]`, all the terminal got.
The first line is `{"cols", "rows", "go"}`. scripts/demo/compose.py renders it.
Needs `pyte` to tell when Claude is busy: run it with the venv record.sh makes.
"""

import argparse
import base64
import fcntl
import json
import os
import pathlib
import pty
import random
import select
import struct
import termios
import time

import pyte

DIR = "/tmp/tandem-demo"
PROJECT = "/tmp/my-app"
PROMPT = "Check that sign-up on localhost:3000 works. Use tandem."
BUSY = "esc to interrupt"


def main():
    root = pathlib.Path(__file__).resolve().parents[2]
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("out")
    p.add_argument("--app", default=str(root / "target/bundle/tandem-shell.app"))
    p.add_argument("--cols", type=int, default=112)
    p.add_argument("--rows", type=int, default=13)
    args = p.parse_args()

    os.makedirs(PROJECT, exist_ok=True)
    mcp = {
        "mcpServers": {
            "tandem": {
                "command": f"{args.app}/Contents/MacOS/tandem-mcp",
                "args": ["--no-launch"],
                "env": {"TANDEM_SOCKET": f"{DIR}/tandem.sock"},
            }
        }
    }
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(PROJECT)
        keep = ("HOME", "USER", "LOGNAME", "PATH", "SHELL")
        env = {k: os.environ[k] for k in keep if k in os.environ}
        env.update(TERM="xterm-256color", COLORTERM="truecolor", LANG="en_US.UTF-8", DISABLE_AUTOUPDATER="1")
        os.execvpe(
            "claude",
            [
                "claude",
                "--strict-mcp-config",
                "--mcp-config",
                json.dumps(mcp),
                "--allowedTools",
                "mcp__tandem__execute mcp__tandem__screenshot",
            ],
            env,
        )
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", args.rows, args.cols, 0, 0))

    screen = pyte.Screen(args.cols, args.rows)
    stream = pyte.ByteStream(screen)
    log = open(args.out, "w")
    chunks = []

    def pump(seconds):
        end = time.time() + seconds
        while True:
            left = end - time.time()
            if left <= 0:
                return
            ready, _, _ = select.select([fd], [], [], min(left, 0.05))
            if ready:
                try:
                    data = os.read(fd, 65536)
                except OSError:
                    return
                if not data:
                    return
                stream.feed(data)
                chunks.append([int(time.time() * 1000), base64.b64encode(data).decode()])

    def text():
        return "\n".join(screen.display)

    # Trust the folder once, then wait for the prompt and for the go.
    for _ in range(300):
        pump(0.1)
        if "trust this folder" in text():
            os.write(fd, b"\x1b[B")
            pump(0.3)
            os.write(fd, b"\r")
        if "❯" in text() and "trust this folder" not in text() and os.path.exists(f"{DIR}/go"):
            break
    go = int(time.time() * 1000)
    log.write(json.dumps({"cols": args.cols, "rows": args.rows, "go": go}) + "\n")
    for c in chunks:
        log.write(json.dumps(c) + "\n")
    chunks.clear()

    pump(0.8)
    rng = random.Random(7)
    for ch in PROMPT:
        os.write(fd, ch.encode())
        pump(0.045 + rng.random() * 0.05 + (0.12 if ch in " ." else 0))
    pump(0.5)
    os.write(fd, b"\r")

    # Claude works. Done once it has been busy and then idle for a while.
    seen_busy, idle_since = False, None
    end = time.time() + 240
    while time.time() < end:
        pump(0.2)
        if BUSY in text():
            seen_busy, idle_since = True, None
        elif seen_busy:
            idle_since = idle_since or time.time()
            if time.time() - idle_since > 2.0:
                break
    pathlib.Path(f"{DIR}/agent-done").write_text(str(int(time.time() * 1000)))
    pump(3.5)
    for c in chunks:
        log.write(json.dumps(c) + "\n")
    log.close()
    os.write(fd, b"\x03")
    pump(0.3)
    os.write(fd, b"\x03")
    pump(1.0)
    try:
        os.kill(pid, 9)
    except ProcessLookupError:
        pass


if __name__ == "__main__":
    main()
