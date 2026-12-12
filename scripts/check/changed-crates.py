#!/usr/bin/env python3
"""Print the cargo package arguments for the crates a change can affect.

A crate is affected when a file in it changed, or when it depends, directly or not, on a
crate that did. Tests that read files outside their crate are listed in EXTRA below.
Changes that can move every crate, such as the lockfile or the toolchain, select them all.

Prints one line: `--workspace`, `-p a -p b ...`, or nothing when no crate is affected.
With `--has NAME ...`, prints `yes` if any named crate is affected, else `no`.
With `--mac`, prints only the affected crates in MAC, the same way. CI tests these on macOS.

The base defaults to the merge base with origin/main. Uncommitted and untracked files
count too, so `just ci` checks work in progress. CI passes `--base HEAD^1` on the merge
commit a pull request checks out. Reads Cargo.toml files directly, so it needs no cargo.
"""

import argparse
import fnmatch
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# Changes that can alter how every crate builds or behaves.
EVERYTHING = [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo/*",
    "crates/tandem-workspace-hack/*",
    ".github/workflows/ci.yml",
    "scripts/check/changed-crates.py",
]

# Crates with code under cfg(target_os = "macos"), or a cfg! on it. Linux checks every crate,
# so macOS checks only these. Keep this list in step with them.
MAC = {
    "tandem-access",
    "tandem-account",
    "tandem-core",
    "tandem-energy",
    "tandem-engine-cef",
    "tandem-import",
    "tandem-mcp-stdio",
    "tandem-memory",
    "tandem-passkeys",
    "tandem-shell",
    "tandem-ui-mac",
}

# Files outside a crate that the crate's own tests read. Only the crate itself is
# selected, not its dependents, since their code did not change.
EXTRA = {
    # flags.rs scans these for TANDEM_* variables and checks docs/flags.md and the ADRs.
    "tandem-core": [
        "apps/*",
        "crates/*",
        "bench/runner/*",
        "scripts/*",
        "justfile",
        "docs/flags.md",
        "docs/adr/*",
    ],
    # bundle_plist.rs reads the release scripts.
    "tandem-shell": ["scripts/release/*"],
    # The allowlist test checks every event has a row in docs/telemetry.md.
    "tandem-telemetry": ["docs/telemetry.md"],
    # The benchmark reads its tasks, fixtures and budgets from bench/.
    "tandem-agentbench": ["bench/*"],
}


def git(*args):
    out = subprocess.run(
        ["git", *args], cwd=ROOT, check=True, capture_output=True, text=True
    )
    return out.stdout


def default_base():
    for ref in ("origin/main", "main"):
        try:
            return git("merge-base", "HEAD", ref).strip()
        except subprocess.CalledProcessError:
            continue
    sys.exit("changed-crates: no origin/main or main to compare with; pass --base")


def changed_files(base, committed_only):
    files = set(git("diff", "--name-only", base, "HEAD").split())
    if not committed_only:
        files |= set(git("diff", "--name-only", "HEAD").split())
        files |= set(git("ls-files", "--others", "--exclude-standard").split())
    return files


def matches(path, patterns):
    return any(fnmatch.fnmatchcase(path, p) for p in patterns)


def members():
    """Each workspace crate's name, its folder, and the workspace crates it depends on."""
    root = tomllib.loads((ROOT / "Cargo.toml").read_text())
    dirs = []
    for pattern in root["workspace"]["members"]:
        dirs += [p for p in sorted(ROOT.glob(pattern)) if (p / "Cargo.toml").is_file()]
    crates = {}
    for d in dirs:
        manifest = tomllib.loads((d / "Cargo.toml").read_text())
        tables = [manifest.get(k, {}) for k in DEP_TABLES]
        for target in manifest.get("target", {}).values():
            tables += [target.get(k, {}) for k in DEP_TABLES]
        deps = {name for table in tables for name in table}
        crates[manifest["package"]["name"]] = (d.relative_to(ROOT).as_posix(), deps)
    return crates


DEP_TABLES = ("dependencies", "dev-dependencies", "build-dependencies")


def affected(files):
    """The affected crate names, or None for all of them."""
    if any(matches(f, EVERYTHING) for f in files):
        return None
    crates = members()
    names = set(crates)
    direct = set()
    for f in files:
        for name, (folder, _) in crates.items():
            if f.startswith(folder + "/"):
                direct.add(name)
    # Walk up from each changed crate to every crate that depends on it.
    selected = set(direct)
    frontier = list(direct)
    while frontier:
        changed = frontier.pop()
        for name, (_, deps) in crates.items():
            if changed in deps and name not in selected:
                selected.add(name)
                frontier.append(name)
    for name, patterns in EXTRA.items():
        if name in names and any(matches(f, patterns) for f in files):
            selected.add(name)
    return selected


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--base", help="git ref to compare with")
    parser.add_argument(
        "--committed-only",
        action="store_true",
        help="ignore uncommitted and untracked files",
    )
    parser.add_argument("--has", nargs="+", metavar="NAME")
    parser.add_argument("--mac", action="store_true", help="only crates with macOS code")
    args = parser.parse_args()

    files = changed_files(args.base or default_base(), args.committed_only)
    selected = affected(files)
    if args.mac:
        selected = MAC if selected is None else selected & MAC
    if args.has:
        print("yes" if selected is None or selected & set(args.has) else "no")
    elif selected is None:
        print("--workspace")
    else:
        print(" ".join(f"-p {name}" for name in sorted(selected)))


if __name__ == "__main__":
    main()
