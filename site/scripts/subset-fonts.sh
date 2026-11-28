#!/usr/bin/env bash
# Subsets the brand fonts to the characters this site uses and writes them to src/fonts.
# Run it after `pnpm install` when copy gains a character outside the set below.
# Needs uv (https://docs.astral.sh/uv/). The output is committed, so builds do not.
set -euo pipefail
cd "$(dirname "$0")/.."

# Basic Latin, no-break space, middle dot, curly quotes, ellipsis, arrow, ⌘ ⌃ ⇧.
UNICODES="U+0020-007E,U+00A0,U+00B7,U+2018-201D,U+2026,U+2192,U+2303,U+2318,U+21E7"
FILES=node_modules/@fontsource

# $3 is the OpenType features to keep. Mono drops its coding ligatures, which the site never shows.
subset() {
  uvx --quiet --from 'fonttools[woff]' pyftsubset "$FILES/$1/files/$1-latin-$2-normal.woff2" \
    --unicodes="$UNICODES" --layout-features="$3" \
    --flavor=woff2 --no-hinting --desubroutinize \
    --output-file="src/fonts/$1-$2.woff2"
}

subset google-sans-flex 400 kern,liga
subset google-sans-flex 500 kern,liga
subset newsreader 400 kern,liga
subset jetbrains-mono 400 ''
subset jetbrains-mono 500 ''
wc -c src/fonts/*.woff2
