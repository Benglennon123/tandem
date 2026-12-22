#!/usr/bin/env python3
"""Quits a running app with SIGTERM and tells a clean exit from a crash.

    scripts/check/quit_app.py PID [--timeout SECONDS] [--watch]

The checks launch tandem with `open`, so it is not their child and they cannot wait on
it. A pid that is gone looks the same after a clean quit and after a SIGSEGV on the way
out. macOS hands the exit status of any process of the same user to a kqueue, which is
what this reads. Exits 0 after a clean exit. Otherwise prints what happened and exits 1.
Never kills: an app that is still running after the timeout is left to the caller.
--watch prints "watching" and leaves the SIGTERM to the caller, for a check that must quit
at an exact moment.

Python checks import `quit_app(pid, timeout)`, which returns the problem, or "" if none.
"""
import argparse
import os
import select
import signal
import sys

# From <sys/event.h>. Python has no name for it.
NOTE_EXITSTATUS = 0x04000000
# Chromium's RESULT_CODE_HUNG, which its shutdown watchdog exits with.
HUNG = 2


def problem_of(status):
    """What a wait status says went wrong, or "" for a clean exit."""
    code = os.waitstatus_to_exitcode(status)
    if code == 0:
        return ""
    if code == HUNG:
        return "was ended by Chromium's 10 s teardown watchdog, as on a busy disk. See docs/performance.md"
    if code > 0:
        return f"exited with status {code}"
    try:
        name = signal.Signals(-code).name
    except ValueError:
        name = f"signal {-code}"
    return f"died on {name} while quitting"


def terminate(pid):
    """Quits tandem the way Cmd+Q does."""
    os.kill(pid, signal.SIGTERM)


def quit_app(pid, timeout=15, begin=terminate):
    """Runs `begin` on the pid, by default a SIGTERM, and waits for the exit. Returns the
    problem, or "" if none."""
    pid = int(pid)
    queue = select.kqueue()
    try:
        # Watch first, so an exit right after the signal is not missed.
        queue.control([select.kevent(
            pid, select.KQ_FILTER_PROC, select.KQ_EV_ADD | select.KQ_EV_ONESHOT,
            select.KQ_NOTE_EXIT | NOTE_EXITSTATUS,
        )], 0)
        begin(pid)
        events = queue.control([], 1, timeout)
    except ProcessLookupError:
        return "had already exited before SIGTERM"
    finally:
        queue.close()
    if not events:
        return f"did not quit within {timeout:g} s of SIGTERM"
    return problem_of(events[0].data & 0xFFFF)


def main():
    p = argparse.ArgumentParser(description="Quit an app with SIGTERM and check how it exited.")
    p.add_argument("pid", type=int)
    p.add_argument("--timeout", type=float, default=15)
    p.add_argument("--watch", action="store_true")
    a = p.parse_args()
    begin = (lambda _: print("watching", flush=True)) if a.watch else terminate
    problem = quit_app(a.pid, a.timeout, begin)
    if problem:
        print(problem)
    sys.exit(1 if problem else 0)


if __name__ == "__main__":
    main()
