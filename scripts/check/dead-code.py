#!/usr/bin/env python3
"""Lists workspace functions that nothing reachable from main calls.

    scripts/check/dead-code.py [--all]

The linker already walks the call graph: macOS ld drops every function no root
reaches (`-dead_strip`, on by default in rustc). So this builds three sets of
roots, lists every function compiled into a workspace crate's rlib, and reports
the ones each set of roots dropped:

- dead: no binary keeps it, not even a test. Delete it.
- tests only: only test binaries keep it. Delete it with its tests, unless it
  is a helper other crates' tests need.
- dev only: examples, the bench runner and memstat keep it, the app does not.

Workspace crates build at opt-level 0, so inlining hides no calls. It cannot see
generic or `#[inline]` functions that nothing instantiates, since those are never
compiled. A trait method stays alive while its vtable does, even if never called.
Derives, serde, schemars and CEF wrapper glue are left out, and so is every name in
dead-code-keep.txt, with its reason. Pass --all to show the glue too.
"""

import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FEATURES = ["--features", "tandem-shell/cef"]
KEEP = ROOT / "scripts" / "check" / "dead-code-keep.txt"
APP_BINS = {"tandem-shell", "tandem-shell-helper", "tandem-mcp-stdio"}

NOISE = re.compile(
    r"core::ptr::drop_in_place|as core::fmt::(Debug|Display)>|as core::clone::Clone>|"
    r"as core::cmp::(Partial)?(Eq|Ord)>|as core::hash::Hash>|as core::default::Default>|"
    r"as core::error::Error>|serde_core::|as serde::|as schemars::|thiserror::aserror|"
    r"as cef::"
)


def cargo(args):
    """Runs a cargo build and returns its executables and workspace rlibs."""
    out = subprocess.run(
        ["cargo", *args, "--message-format=json-render-diagnostics"],
        cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True,
    ).stdout
    exes, rlibs = [], []
    for line in out.splitlines():
        msg = json.loads(line)
        if msg.get("reason") != "compiler-artifact":
            continue
        if msg.get("executable"):
            exes.append((msg["target"]["name"], msg["target"]["kind"], msg["executable"]))
        rlibs += [f for f in msg["filenames"] if re.search(r"/libtandem_\w+-\w+\.rlib$", f)]
    return exes, rlibs


def functions(path):
    """Demangled names of the functions a binary or rlib defines."""
    out = subprocess.run(
        ["nm", "--demangle", "--defined-only", path], capture_output=True, text=True
    ).stdout
    for line in out.splitlines():
        parts = line.split(" ", 2)
        if len(parts) == 3 and parts[1] in ("T", "t"):
            yield parts[2]


def strip_generics(name):
    """Drops `::<...>` argument lists, so every instantiation names one function."""
    out, depth, i = [], 0, 0
    while i < len(name):
        if depth == 0 and name.startswith("::<", i):
            depth, i = 1, i + 3
            continue
        if depth == 0:
            out.append(name[i])
        elif name.startswith("->", i):
            i += 1
        elif name[i] == "<":
            depth += 1
        elif name[i] == ">":
            depth -= 1
        i += 1
    return "".join(out)


def normal(name):
    """One name per source function: no generic arguments, closures fold into their fn."""
    name = strip_generics(name)
    return re.sub(r"::\{[^}]*\}.*$", "", name)


def kept(exes):
    names = set()
    for exe in exes:
        names.update(normal(n) for n in functions(exe))
    return names


def locate(crate, name):
    """Best guess at file:line: a `fn` of that name under an `impl` of its type."""
    src = next((d for d in [ROOT / "crates" / crate, ROOT / "apps" / crate, ROOT / "bench" / "runner"]
                if (d / "Cargo.toml").exists() and f'name = "{crate}"' in (d / "Cargo.toml").read_text()),
               None)
    if src is None:
        return ""
    fn = name.rsplit("::", 1)[-1]
    owner = re.match(r"<+([^<> ]+)", name)
    ty = owner.group(1).rsplit("::", 1)[-1] if owner else None
    module = name.lstrip("<").split("::")[1:-1]
    best = None
    for path in sorted((src / "src").rglob("*.rs")):
        lines = path.read_text().split("\n")
        for i, line in enumerate(lines):
            if not re.search(rf"\bfn {re.escape(fn)}\b", line) or line.lstrip().startswith("//"):
                continue
            impl = next((l for l in reversed(lines[:i]) if re.match(r"\s*impl\b", l)), "")
            if ty and not re.search(rf"\b{re.escape(ty)}\b", impl):
                continue
            if not ty and line.startswith(" "):
                continue
            score = sum(part in path.parts or part + ".rs" == path.name for part in module)
            if best is None or score > best[0]:
                best = (score, f"{path.relative_to(ROOT)}:{i + 1}")
    return best[1] if best else ""


def main():
    keep_noise = "--all" in sys.argv
    keep = {line.split("  #")[0].strip() for line in KEEP.read_text().splitlines()
            if line.strip() and not line.startswith("#")}
    print("building the app, dev tools and tests...", file=sys.stderr)
    app, rlibs_a = cargo(["build", "-p", "tandem-shell", "-p", "tandem-mcp-stdio", "--bins", *FEATURES])
    dev, rlibs_d = cargo(["build", "--workspace", "--bins", "--examples", *FEATURES])
    tests, rlibs_t = cargo(["test", "--workspace", "--no-run", *FEATURES])

    app_kept = kept(p for n, _, p in app if n in APP_BINS)
    dev_kept = kept(p for n, _, p in dev if n not in APP_BINS)
    test_kept = kept(p for _, _, p in tests)

    # Crates only dev tools link, such as the bench runner, are dev code throughout.
    app_crates = {m.group(1) for n in app_kept if (m := re.match(r"<*(tandem_\w+?)::", n))}
    found = defaultdict(lambda: defaultdict(set))
    for rlib in set(rlibs_a + rlibs_d + rlibs_t):
        crate = re.search(r"lib(tandem_\w+?)-\w+\.rlib$", rlib).group(1)
        if crate == "tandem_workspace_hack":
            continue
        for raw in functions(rlib):
            if not keep_noise and NOISE.search(raw):
                continue
            name = normal(raw)
            if not re.match(rf"<*{crate}::", name) or name in app_kept or name in keep:
                continue
            if name in dev_kept and crate not in app_crates:
                continue
            group = "dev only" if name in dev_kept else "tests only" if name in test_kept else "dead"
            found[group][crate].add(name)

    total = 0
    for group in ("dead", "tests only", "dev only"):
        crates = found[group]
        count = sum(len(v) for v in crates.values())
        total += count
        print(f"\n# {group} ({count})")
        for crate in sorted(crates):
            print(f"\n## {crate}")
            for name in sorted(crates[crate]):
                where = locate(crate.replace("_", "-"), name)
                print(f"  {name}" + (f"  {where}" if where else ""))
    print(f"\n{total} functions the app never reaches", file=sys.stderr)


if __name__ == "__main__":
    main()
