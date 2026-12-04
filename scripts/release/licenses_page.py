"""Writes the open source licenses pages the app bundle carries.

Called by scripts/release/licenses.sh, which runs cargo-about first. Reads one
cargo-about JSON report per shipped binary, merges them, and writes:

  rust.html    every Rust crate linked into the app, grouped by license text
  index.html   one link per file in the folder, the page Settings opens

Usage: licenses_page.py OUT_DIR REPORT.json [REPORT.json ...]
Stdlib only, run with python3 -I.
"""

import html
import json
import os
import sys

# Brand tokens from docs/brand.md: paper, sheet, rule, ink, ink-2, light then dark.
STYLE = """
:root { color-scheme: light dark; --sheet: #FBFAF6; --rule: #E2DDD2;
  --ink: #22201C; --ink-2: #6B665D; }
@media (prefers-color-scheme: dark) {
  :root { --sheet: #2B2A26; --rule: #3A3833; --ink: #F2EEE6; --ink-2: #B4AFA5; }
}
body { background: var(--sheet); color: var(--ink); margin: 0 auto; max-width: 720px;
  padding: 48px 24px; font: 13px/18px system-ui, -apple-system, sans-serif; }
h1 { font-size: 20px; line-height: 26px; font-weight: 500; margin: 0 0 8px; }
h2 { font-size: 15px; line-height: 20px; font-weight: 500; margin: 32px 0 4px; }
p, li { color: var(--ink-2); }
a { color: var(--ink); }
ul { padding-left: 18px; }
pre { white-space: pre-wrap; font: 11px/14px ui-monospace, monospace; color: var(--ink-2);
  border-top: 1px solid var(--rule); padding-top: 12px; }
"""

# Each entry: file, title, line. Written to the index only when its file is there.
ENTRIES = [
    ("LICENSE.txt", "tandem", "tandem itself, under the Apache License 2.0."),
    ("NOTICE.txt", "Notice", "The notice that goes with tandem's license."),
    ("chromium.html", "Chromium",
     "The web engine, and the projects Chromium includes, each with its license."),
    ("cef.txt", "Chromium Embedded Framework",
     "How tandem embeds Chromium, under a BSD 3-clause license."),
    ("rust.html", "Rust crates",
     "The libraries tandem is built from, each with its license."),
    ("v8.txt", "V8", "The JavaScript engine agents' code runs in."),
    ("easylist.txt", "EasyList and EasyPrivacy",
     "The ad and tracker filter lists, under CC BY-SA 3.0."),
    ("fonts.txt", "Geist and Geist Mono",
     "The interface typefaces, under the SIL Open Font License 1.1."),
    ("sparkle.txt", "Sparkle", "How tandem updates itself, under the MIT license."),
]


def page(title, body):
    """A whole HTML page."""
    return (
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\n"
        f"<title>{html.escape(title)}</title>\n<style>{STYLE}</style></head>\n"
        f"<body>\n{body}\n</body></html>\n"
    )


def merge(reports):
    """Licenses by (id, text), each with the crates that use it, across reports."""
    merged = {}
    for report in reports:
        for lic in report["licenses"]:
            key = (lic["id"], lic["text"])
            entry = merged.setdefault(key, {"name": lic["name"], "crates": set()})
            for use in lic["used_by"]:
                crate = use["crate"]
                entry["crates"].add((crate["name"], crate["version"]))
    return merged


def rust_page(merged):
    """The Rust crates page."""
    crates = {c for entry in merged.values() for c in entry["crates"]}
    parts = [
        "<h1>Rust crates</h1>",
        f"<p>tandem links {len(crates)} crates. Each license text below lists the crates "
        "under it.</p>",
    ]
    for (lic_id, text), entry in sorted(merged.items(), key=lambda kv: (kv[0][0], kv[0][1])):
        names = ", ".join(f"{n} {v}" for n, v in sorted(entry["crates"]))
        parts.append(f"<h2>{html.escape(entry['name'])} ({html.escape(lic_id)})</h2>")
        parts.append(f"<p>{html.escape(names)}</p>")
        parts.append(f"<pre>{html.escape(text)}</pre>")
    return page("Rust crates", "\n".join(parts))


def index_page(out_dir):
    """The index, linking every file present."""
    items = []
    for file, title, line in ENTRIES:
        if os.path.exists(os.path.join(out_dir, file)):
            items.append(
                f'<li><a href="{file}">{html.escape(title)}</a>. {html.escape(line)}</li>'
            )
    body = (
        "<h1>Open source licenses</h1>\n"
        "<p>tandem is built on open source software. These are the licenses it ships "
        "with.</p>\n<ul>\n" + "\n".join(items) + "\n</ul>"
    )
    return page("Open source licenses", body)


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    out_dir = sys.argv[1]
    reports = []
    for path in sys.argv[2:]:
        with open(path, encoding="utf-8") as f:
            reports.append(json.load(f))
    if reports:
        merged = merge(reports)
        if not merged:
            sys.exit("licenses_page: cargo-about listed no licenses")
        with open(os.path.join(out_dir, "rust.html"), "w", encoding="utf-8") as f:
            f.write(rust_page(merged))
    with open(os.path.join(out_dir, "index.html"), "w", encoding="utf-8") as f:
        f.write(index_page(out_dir))


if __name__ == "__main__":
    main()
