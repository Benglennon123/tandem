#!/usr/bin/env python3
"""Hangs the GPU process's compositor thread and checks that tandem recovers.

    scripts/check/gpu-hang-check.py [--app PATH] [--off] [--keep]

Chromium only watches the GPU process's main thread. CEF patch 0024 also watches
VizCompositorThread, where every page's frames are put together. This runs a dev
bundle in the background on its own temp profile, as scripts/check/crash-test.py
does, with a small library inserted that suspends that thread in the first GPU
process. A signed release refuses the library, so it needs a dev bundle.

The GPU process must be replaced within 45 seconds: 25 to 37.5 for the watchdog to be
sure, and a moment to start again. The app must live on, load a page, and not lose
the new GPU process in turn.

--off turns the watchdog off, and then passes only if the hung process stays, which
shows that the check tests the patch. Exits 1 if any check failed.
"""

import argparse
import importlib.util
import json
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
HANG_AFTER_S = 10
RECOVER_S = 45
SETTLE_S = 45

spec = importlib.util.spec_from_file_location("crash_test", HERE / "crash-test.py")
crash = importlib.util.module_from_spec(spec)
spec.loader.exec_module(crash)


def gpu(app):
    return [pid for pid, command in app.children() if "--type=gpu-process" in command]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--app", default=str(ROOT / "target/bundle/tandem-shell.app"))
    ap.add_argument("--off", action="store_true")
    ap.add_argument("--keep", action="store_true")
    args = ap.parse_args()
    bundle = Path(args.app).resolve()
    if not (bundle / "Contents/MacOS/tandem-shell").exists():
        sys.exit(f"no app at {bundle}. Build it with: just bundle-shell")

    # A short path: a Unix socket path holds at most 104 bytes.
    dir = Path(tempfile.mkdtemp(prefix="tandem-gpu-hang.", dir="/tmp"))
    library = dir / "gpu-hang.dylib"
    subprocess.run(["clang", "-arch", "arm64", "-dynamiclib", str(HERE / "gpu-hang.c"), "-o", str(library)], check=True)
    (dir / "profile").mkdir()
    (dir / "profile/settings.json").write_text(json.dumps({"version": 1, "welcome": {"shown": True}}))
    app = crash.App(bundle, dir)
    app.env += [
        f"DYLD_INSERT_LIBRARIES={library}",
        f"GPU_HANG_ONCE={dir}/hung",
        f"GPU_HANG_AFTER={HANG_AFTER_S}",
    ]
    if args.off:
        app.env.append("TANDEM_CHROMIUM_SWITCHES=--disable-features=VizCompositorHangWatchdog")
    log = dir / "tandem.log"
    failures = crash.failures
    try:
        if not app.launch(log) or not app.wait_log(log, "gpu-hang: hung", HANG_AFTER_S + 40):
            sys.exit(f"the compositor thread was never hung. See {log}")
        began = time.time()
        hung = gpu(app)
        print(f"hung the compositor thread of GPU process {hung}", flush=True)
        while time.time() - began < RECOVER_S and set(gpu(app)) & set(hung):
            time.sleep(0.25)
        took = time.time() - began
        stayed = bool(set(gpu(app)) & set(hung))
        if args.off:
            print(f"  watchdog off: the hung process {'stayed' if stayed else 'went'} for {took:.0f} s")
            if not stayed:
                crash.fail("the hung process went with the watchdog off, so this checks nothing")
        elif stayed:
            crash.fail(f"the hung GPU process was still there after {took:.0f} s")
        else:
            time.sleep(2)
            fresh = gpu(app)
            print(f"  replaced after {took:.1f} s by {fresh}", flush=True)
            if not fresh:
                crash.fail("no new GPU process started")
            loaded = app.execute(crash.FRESH, {"mark": crash.MARK}, 30)
            if not loaded or "done" not in loaded:
                crash.fail(f"a new tab did not load after the restart: {loaded}")
            time.sleep(SETTLE_S)
            if gpu(app) != fresh:
                crash.fail(f"the new GPU process did not last: {fresh} then {gpu(app)}")
        if not app.alive():
            crash.fail("tandem died")
        elif not app.stop():
            crash.fail("did not quit within 15 s of SIGTERM")
    finally:
        if app.alive():
            app.kill()
        if args.keep or failures:
            print(f"kept {dir}")
        else:
            shutil.rmtree(dir, ignore_errors=True)
    print("ok" if not failures else f"{len(failures)} failed")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
