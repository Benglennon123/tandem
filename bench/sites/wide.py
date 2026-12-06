"""Writes bench/sites/wide.toml, the wide pass's list, from the Tranco top sites.

    python3 -I bench/sites/wide.py [N]

Takes the first N sites (400 by default) of tranco-top1000.csv, Tranco list Q2Z24 of
2026-12-04 (https://tranco-list.eu/list/Q2Z24), and skips adult sites, the
machine-made host names some devices call home to, and sites sites.toml already visits,
so the wide pass never adds visits to the sites that bot check. Many of the rest are CDNs and APIs
with no page for a person. The wide pass judges tandem against Chrome, so those cancel
out. See docs/site-compat.md.
"""

import csv
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ADULT = re.compile(r"porn|xvid|xnxx|xham|sex|onlyfans|chatur|stripchat|bonga|jasmin|spank|"
                   r"redtube|youporn|cam4|eporner|hentai|rule34|xxx|camsoda|myfreecams|nsfw")
MACHINE = re.compile(r"^[a-z0-9]{12,}-[a-z]\.com$")


def listed():
    """The domains sites.toml visits, and every parent domain of them."""
    out = set()
    with open(os.path.join(HERE, "sites.toml"), encoding="utf-8") as f:
        for host in re.findall(r'^url = "https://([^/"]+)', f.read(), re.M):
            parts = host.split(".")
            out.update(".".join(parts[i:]) for i in range(len(parts) - 1))
    return out


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 400
    skip = listed()
    with open(os.path.join(HERE, "tranco-top1000.csv"), encoding="utf-8") as f:
        domains = [row[1].strip() for row in csv.reader(f) if len(row) == 2]
    out = [
        "# The wide pass: the Tranco top sites, checked only for crashes, hangs, error pages,",
        "# bot checks and blank pages, in tandem against Chrome. Written by wide.py. Do not",
        "# edit by hand. Run it with `just site-wide`. See docs/site-compat.md.",
    ]
    for domain in domains[:n]:
        if ADULT.search(domain) or MACHINE.match(domain) or domain in skip:
            continue
        out += ["", "[[site]]", f'name = "{domain}"', 'kind = "wide"',
                f'url = "https://{domain}/"', "shallow = true"]
    with open(os.path.join(HERE, "wide.toml"), "w", encoding="utf-8") as f:
        f.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
