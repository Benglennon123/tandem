#!/usr/bin/env python3
"""Checks that every process that handles web content runs in Chromium's sandbox.

    scripts/check/sandbox-check.py [--app PATH] [--keep]

Asks macOS about the running processes. The command line alone proves nothing.

1. Runs the helper by hand in ways it must refuse: with no policy, with a policy it
   cannot read, and in a hardened build with --no-sandbox. Runs the app as a helper,
   which it must refuse too.
2. Launches the app bundle hidden on its own temp profile, never the human's tandem. A
   build with a keychain access group gets --no-sandbox on its command line and in
   TANDEM_CHROMIUM_SWITCHES, which it must ignore. A dev build obeys it, so it gets none.
3. Opens a page that uses script, WebGL and silent Web Audio, so the renderer, GPU,
   network and audio processes all run.
4. Asks the kernel, with `sandbox_check`, whether each helper is sandboxed, and whether
   it may read and write files in the home folder or run a program.
5. Without the hardened runtime, also loads a probe into each helper, which tries to
   read a file, make one, connect to a local port and run a program. See
   sandbox-check/probe.c. Only the network process may connect.

A helper without a sandbox fails the check unless UNSANDBOXED names its service. Prints
a line per process. Exits 1 if any check failed. See ADR 0075.
"""

import argparse
import ctypes
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))

# The status sandbox.c ends a process with, rather than run it unsandboxed.
REFUSED = 78

# Services Chromium runs without a sandbox on macOS, in Chrome too. Each needs a reason.
UNSANDBOXED = {
    "video_capture.mojom.VideoCaptureService": "opens the camera through AVFoundation",
    "mac_notifications.mojom.MacNotificationProvider": "posts notifications as an app",
}

# Processes the page below must start. The check means nothing if one never ran.
EXPECTED = ["renderer", "gpu-process", "network.mojom.NetworkService", "audio.mojom.AudioService"]

# What sandbox-check/probe.c tries in each process.
ATTEMPTS = {"read", "write", "connect", "spawn"}

PAGE = "data:text/html,<title>sandbox</title><canvas id=c></canvas><p>sandbox check"
USE = """
(async () => {
  const gl = document.getElementById("c").getContext("webgl");
  gl.clearColor(1, 0, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  const px = new Uint8Array(4);
  gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
  const audio = window.sound = new AudioContext();
  const tone = audio.createOscillator(), mute = audio.createGain();
  mute.gain.value = 0;
  tone.connect(mute).connect(audio.destination);
  tone.start();
  audio.resume();
  await new Promise(r => setTimeout(r, 1500));
  return { red: px[0], audio: audio.state, clock: audio.currentTime > 0 };
})()
"""

failures = []


def fail(message):
    print(f"  FAIL {message}", flush=True)
    failures.append(message)


# int sandbox_check(pid_t pid, const char *operation, int filter_type, ...)
_check = ctypes.CDLL("/usr/lib/libSystem.B.dylib").sandbox_check
_check.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int]
FILTER_PATH = 1
NO_REPORT = 0x40000000


def sandboxed(pid):
    """True if the kernel says the process is sandboxed."""
    return _check(pid, None, 0) == 1


def may(pid, operation, path):
    """True if the process may do this to the path, which must exist: the kernel says no
    for a missing one whatever the process may do."""
    answer = _check(pid, operation.encode(), FILTER_PATH | NO_REPORT, ctypes.c_char_p(str(path).encode()))
    if answer not in (0, 1):
        fail(f"the kernel would not say whether {pid} may {operation} {path}")
    return answer == 0


def signature(path):
    """What codesign says of the bundle: its flags line and its entitlements."""
    run = lambda *a: subprocess.run(["codesign", "-d", *a, str(path)], capture_output=True, text=True)
    return run("-v").stderr, run("--entitlements", "-", "--xml").stdout


def helper_exe(app, suffix=""):
    name = f"tandem-shell Helper{suffix}"
    return app / f"Contents/Frameworks/{name}.app/Contents/MacOS/{name}"


def check_app_is_no_helper(app, dir_):
    """The app itself, which holds the keychain access, must not run as a helper."""
    env = dict(os.environ, TANDEM_PROFILE=f"{dir_}/helper", TANDEM_CEF_CACHE=f"{dir_}/helper-cef",
               TANDEM_SOCKET=f"{dir_}/helper.sock", TANDEM_LAUNCH_BACKGROUND="1",
               TANDEM_TELEMETRY="off", NO_COLOR="1")
    command = [app / "Contents/MacOS/tandem-shell", "--type=utility",
               "--service-sandbox-type=none", "--no-sandbox"]
    try:
        run = subprocess.run(command, env=env, capture_output=True, text=True, timeout=20)
        refused = run.returncode != 0 and "does not run as a Chromium helper" in run.stderr
    except subprocess.TimeoutExpired:
        refused = False
    if refused:
        print("  ok   the app refuses to run as a helper")
    else:
        fail("the app ran as a Chromium helper, outside the sandbox")


def check_refusals(app, hardened):
    """The helper must end itself when it has no usable sandbox."""
    print("refusals")
    empty, write = os.pipe()
    os.close(write)
    cases = [
        ("no policy", ["--type=renderer"]),
        ("a service that is not a utility", ["--type=renderer", "--service-sandbox-type=none"]),
        ("a policy on a closed pipe", ["--type=renderer", "--seatbelt-client=250"]),
        ("an empty policy", ["--type=renderer", f"--seatbelt-client={empty}"]),
    ]
    if hardened:
        cases.append(("--no-sandbox in a hardened build", ["--type=renderer", "--no-sandbox"]))
    for what, args in cases:
        try:
            run = subprocess.run([helper_exe(app, " (Renderer)"), *args], pass_fds=[empty],
                                 capture_output=True, text=True, timeout=10)
            code = run.returncode
        except subprocess.TimeoutExpired:
            code = "none, it was still running after 10 s"
        if code == REFUSED:
            print(f"  ok   refuses {what}")
        else:
            fail(f"the helper ran with {what}. Exit status {code}")
    os.close(empty)


def helpers(app):
    """Each helper process of this bundle, as (pid, name, command line)."""
    out = subprocess.run(["ps", "-axwwo", "pid=,command="], capture_output=True, text=True).stdout
    found = []
    for line in out.splitlines():
        pid, _, command = line.strip().partition(" ")
        if not command.startswith(f"{app}/Contents/Frameworks/tandem-shell Helper"):
            continue
        kind = re.search(r"--type=(\S+)", command)
        service = re.search(r"--utility-sub-type=(\S+)", command)
        found.append((int(pid), (service or kind).group(1) if kind else "unknown", command))
    return found


def build_probe(dir_):
    out = dir_ / "probe.dylib"
    subprocess.run(["xcrun", "clang", "-dynamiclib", "-Wall", "-Werror", "-o", out,
                    HERE / "sandbox-check/probe.c"], check=True)
    return out


def read_report(dir_):
    """What the probe managed in each process: {pid: {attempt: result}}."""
    tried = {}
    for line in (dir_ / "report").read_text().splitlines():
        pid, what, result = line.split(" ", 2)
        tried.setdefault(int(pid), {})[what] = result
    return tried


def check_process(pid, name, command, home_file, tried):
    """Prints and judges one helper. `home_file` is a file in the home folder. `tried` is
    the helper's probe report, or None without one."""
    on = sandboxed(pid)
    allowed = [what for what, operation, path in [
        ("read home", "file-read-data", home_file),
        ("write home", "file-write-data", home_file),
        ("run programs", "process-exec*", "/bin/sh"),
    ] if may(pid, operation, path)]
    done = [what for what, result in (tried or {}).items() if result == "done"]
    note = f"may {', '.join(allowed)}" if allowed else "may not read or write home, or run programs"
    if tried is not None:
        note += f". probe: {', '.join(f'{k} {v}' for k, v in tried.items()) or 'no report'}"
    print(f"  {pid} {name}: {'sandboxed' if on else 'NOT SANDBOXED'}, {note}", flush=True)

    if not on and name in UNSANDBOXED:
        print(f"       expected, as in Chrome: {UNSANDBOXED[name]}")
        return
    if not on:
        fail(f"{name} ({pid}) is not sandboxed")
    if "--no-sandbox" in command.split():
        fail(f"{name} ({pid}) was started with --no-sandbox")
    if allowed:
        fail(f"{name} ({pid}) may {', '.join(allowed)}")
    if tried is not None:
        if set(tried) != ATTEMPTS:
            fail(f"the probe did not finish in {name} ({pid})")
        if name == "network.mojom.NetworkService":
            done = [what for what in done if what != "connect"]
        if done:
            fail(f"the probe in {name} ({pid}) could {', '.join(done)}")


def launch(app, dir_, env, args):
    log = dir_ / "app.log"
    log.write_text("")
    command = ["open", "-g", "-j", "-n", "-a", str(app), "--stdout", str(log), "--stderr", str(log)]
    for key, value in env.items():
        command += ["--env", f"{key}={value}"]
    subprocess.run([*command, "--args", *args], check=True)
    for _ in range(240):
        out = subprocess.run(["pgrep", "-n", "-f", f"^{re.escape(str(app))}/Contents/MacOS/tandem-shell( |$)"],
                             capture_output=True, text=True).stdout.strip()
        if out and "cef initialized" in log.read_text(errors="replace"):
            return int(out)
        time.sleep(0.25)
    sys.exit(f"the app never finished launching:\n{log.read_text(errors='replace')[-2000:]}")


def stop(pid):
    os.kill(pid, signal.SIGTERM)
    for _ in range(80):
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return
        time.sleep(0.25)
    fail("the app did not quit within 20 s of SIGTERM")


def use_every_process(app, sock):
    """Runs the page in an agent's tab, over the app's own MCP bridge."""
    from importlib import import_module
    client = import_module("agent-check").Client(str(app / "Contents/MacOS/tandem-mcp"), sock)
    code = f"""
const tab = tandem.openTab();
tandem.navigate(tab, {PAGE!r});
return tandem.evaluate(tab, {USE!r});
"""
    answer = client.request("tools/call", {"name": "execute", "arguments": {"code": code}}, timeout=60)
    text = " ".join(c.get("text", "") for c in answer.get("result", {}).get("content", []))
    print(f"page: {text}")
    # The oscillator plays for as long as its tab is open, which keeps audio running.
    if not re.search(r'"red":\s*255', text) or not re.search(r'"clock":\s*true', text):
        fail("the page could not use WebGL and Web Audio")
    return client


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--app", default=ROOT / "target/bundle/tandem-shell.app", type=Path)
    ap.add_argument("--keep", action="store_true", help="keep the temp profile and log")
    args = ap.parse_args()
    app = args.app.resolve()
    if not (app / "Contents/MacOS/tandem-shell").exists():
        sys.exit(f"no app at {app}. Build it with: just bundle-shell")

    flags, _ = signature(app / "Contents/Frameworks/tandem-shell Helper (Renderer).app")
    hardened = bool(re.search(r"flags=\S*runtime", flags))
    real_key = "keychain-access-groups" in signature(app)[1]
    print(f"{app}\n  hardened runtime: {hardened}, keychain access group: {real_key}")
    check_refusals(app, hardened)
    # A short path: a Unix socket path holds at most 104 bytes. Resolved, since the
    # sandbox sees /private/tmp.
    dir_ = Path(tempfile.mkdtemp(prefix="tandem-sandbox.", dir="/tmp")).resolve()
    check_app_is_no_helper(app, dir_)
    home_file = Path.home() / f"Library/Caches/{dir_.name}"
    home_file.write_text("secret")
    pid = None
    try:
        sock = f"{dir_}/tandem.sock"
        env = {
            "TANDEM_PROFILE": f"{dir_}/profile", "TANDEM_SOCKET": sock,
            "TANDEM_CEF_CACHE": f"{dir_}/cef", "TANDEM_LAUNCH_BACKGROUND": "1",
            "TANDEM_TELEMETRY": "off", "TANDEM_APPROVALS": "0", "NO_COLOR": "1", "RUST_LOG": "info",
        }
        extra = []
        if real_key:
            env["TANDEM_CHROMIUM_SWITCHES"] = "--no-sandbox"
            extra = ["--no-sandbox"]
        listener = socket.create_server(("127.0.0.1", 0))
        if not hardened:
            (dir_ / "canary").write_text("secret")
            (dir_ / "report").write_text("")
            env |= {"DYLD_INSERT_LIBRARIES": build_probe(dir_), "SANDBOX_PROBE_DIR": dir_,
                    "SANDBOX_PROBE_PORT": listener.getsockname()[1]}
        pid = launch(app, dir_, env, [*extra, PAGE])
        client = use_every_process(app, sock)

        print("processes")
        found = helpers(app)
        tried = None if hardened else {}
        # The probe waits up to 2 s for a sandbox that never comes.
        for _ in range(0 if hardened else 20):
            tried = read_report(dir_)
            if all(len(tried.get(helper, {})) == len(ATTEMPTS) for helper, _, _ in found):
                break
            time.sleep(0.25)
        for helper, name, command in found:
            check_process(helper, name, command, home_file, None if tried is None else tried.get(helper, {}))
        names = [name for _, name, _ in found]
        for name in EXPECTED:
            if name not in names:
                fail(f"no {name} process ran, so nothing was checked for it")
        client.proc.kill()
    finally:
        if pid:
            stop(pid)
        home_file.unlink()
        if args.keep:
            print(f"kept {dir_}")
        else:
            shutil.rmtree(dir_, ignore_errors=True)

    print("FAILED" if failures else "every check passed")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
