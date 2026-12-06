"""Writes the open source licenses pages the app bundle carries.

Called by scripts/release/licenses.sh, which runs cargo-about first. Reads one
cargo-about JSON report per shipped binary, merges them, and writes:

  rust.html    every Rust crate linked into the app, grouped by license text
  source.html  where the source of tandem, CEF, Chromium, FFmpeg and adblock-rust is,
               when --source names a JSON file of the versions shipped
  index.html   one link per file in the folder, the page Settings opens

Usage: licenses_page.py OUT_DIR [--source SOURCE.json] [REPORT.json ...]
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
code { font: 12px/18px ui-monospace, monospace; color: var(--ink); }
pre { white-space: pre-wrap; font: 11px/14px ui-monospace, monospace; color: var(--ink-2);
  border-top: 1px solid var(--rule); padding-top: 12px; }
"""

# Each entry: file, title, line. Written to the index only when its file is there.
ENTRIES = [
    ("source.html", "Source code",
     "Where to get the source of tandem and of what it ships, for this build."),
    ("LICENSE.txt", "tandem", "tandem itself, under the Apache License 2.0."),
    ("NOTICE.txt", "Notice", "The notice that goes with tandem's license."),
    ("chromium.html", "Chromium",
     "The web engine, and the projects Chromium includes, each with its license."),
    ("cef.txt", "Chromium Embedded Framework",
     "How tandem embeds Chromium, under a BSD 3-clause license."),
    ("rust.html", "Rust crates",
     "The libraries tandem is built from, each with its license."),
    ("lgpl-2.1.txt", "GNU Lesser General Public License 2.1",
     "The license of FFmpeg, which Chromium uses for audio and video."),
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


REPO = "https://github.com/Benglennon123/tandem"


def link(url, text=None):
    """An escaped link."""
    return f'<a href="{html.escape(url)}">{html.escape(text or url)}</a>'


def source_page(src):
    """The source page: where the source of each part of this build is.

    src holds cef_version, cef_commit, chromium_version, adblock_version and cef_build,
    one of official, macos or ffmpeg (see licenses.sh).
    """
    chromium = src["chromium_version"]
    cef = src["cef_version"]
    commit = src["cef_commit"]
    adblock = src["adblock_version"]
    ffmpeg_file = f"source-ffmpeg-chromium-{chromium}.tar.gz"
    cef_file = f"source-cef-{cef.split('+')[0]}.tar.gz"
    adblock_file = f"source-adblock-{adblock}.crate"
    releases = f"{REPO}/releases"
    cef_build = src["cef_build"]
    patches_file = f"source-cef-patches-{cef.split('+')[0]}.tar.gz"
    if cef_build == "official":
        built = "the official build"
    else:
        built = ("built from that commit by scripts/release/build-cef-codecs.sh, with "
                 "tandem's small Chromium patches. Each tandem release carries the script "
                 f"and the patches as {patches_file}")
    if cef_build == "ffmpeg":
        decoders = ("This build uses Chrome's FFmpeg settings, with H.264 and AAC. It is a "
                    "development build, made with scripts/release/build-cef-codecs.sh.")
    elif cef_build == "macos":
        decoders = ("This build uses Chromium's FFmpeg settings: FLAC, MP3, Opus, Vorbis and "
                    "PCM audio. H.264 and AAC are decoded by macOS, through VideoToolbox and "
                    "AudioToolbox, not by FFmpeg.")
    else:
        decoders = ("This build uses Chromium's FFmpeg settings: FLAC, MP3, Opus, Vorbis and "
                    "PCM audio, with no H.264 or AAC.")
    parts = [
        "<h1>Source code</h1>",
        "<p>tandem and the open source projects it ships are yours to read, change and "
        "build again. This is where the source of each one is, for this build.</p>",
        "<h2>tandem</h2>",
        f"<p>Apache License 2.0. {link(REPO)}. Each release has a tag, such as v0.2.0.</p>",
        "<h2>Chromium Embedded Framework</h2>",
        f"<p>CEF {html.escape(cef)}, {built}. BSD 3-clause. "
        f"{link(f'https://github.com/chromiumembedded/cef/tree/{commit}', 'Its source')} "
        f"is at commit {html.escape(commit)}. Each tandem release on "
        f"{link(releases, 'GitHub')} carries it too, as {html.escape(cef_file)}.</p>",
        "<h2>Chromium</h2>",
        f"<p>Chromium {html.escape(chromium)}, inside CEF. "
        f"{link(f'https://chromium.googlesource.com/chromium/src/+/refs/tags/{chromium}', 'Its source')} "
        "is the tag of that version. Its DEPS file pins every project it includes. Their "
        "licenses are in the Chromium page.</p>",
        "<h2>FFmpeg</h2>",
        "<p>tandem uses libraries from the FFmpeg project under the LGPL 2.1 or later. "
        "Chromium's copy of FFmpeg is built into the CEF framework. Each tandem release on "
        f"{link(releases, 'GitHub')} carries its source as {html.escape(ffmpeg_file)}, at the "
        f"revision Chromium {html.escape(chromium)} pins. {html.escape(decoders)}</p>",
        "<p>The framework is a separate library, at Contents/Frameworks/Chromium Embedded "
        "Framework.framework. You may build it again from the source above with a changed "
        "FFmpeg, and put it in place of the one shipped. macOS then needs the app signed "
        "again on your Mac, for example with <code>codesign --force --deep --sign - "
        "tandem.app</code>. It then runs as a development build does, without the features "
        "that need tandem's own signature, such as passkeys.</p>",
        "<h2>adblock-rust</h2>",
        f"<p>Brave's filter engine, version {html.escape(adblock)}, unchanged. Mozilla Public "
        f"License 2.0. {link(f'https://crates.io/crates/adblock/{adblock}', 'Its source')} "
        f"is on crates.io and {link('https://github.com/brave/adblock-rust')}. Each tandem "
        f"release carries it too, as {html.escape(adblock_file)}.</p>",
    ]
    return page("Source code", "\n".join(parts))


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
    args = sys.argv[2:]
    if args[:1] == ["--source"]:
        if len(args) < 2:
            sys.exit(__doc__)
        with open(args[1], encoding="utf-8") as f:
            src = json.load(f)
        with open(os.path.join(out_dir, "source.html"), "w", encoding="utf-8") as f:
            f.write(source_page(src))
        args = args[2:]
    reports = []
    for path in args:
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
