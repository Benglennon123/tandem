# Puts the real pages in pages/ into the real chrome from `just snapshot --demo site-*`,
# one frame per moment of the hero's tour. Needs Pillow.
# Usage: page.py <snapshot dir> <light|dark> <out dir>
# Reads <snapshot dir>/<step>.png for each step, and writes <out dir>/hero-<step>-<mode>.<hash>.webp,
# and hero-<mode>.<hash>.webp from hero.png for the browser section's everyday window.
# The hash of the content is in the name, so a browser never shows a cached old frame.
# With light, it also writes hero-news.<hash>.webp, Hacker News taller than its pane, which
# HeroWindow.astro scrolls over the frames. Every position is in the snapshots'
# 2560 x 1640 pixels. HeroWindow.astro uses the same numbers, so change both together.
import glob
import hashlib
import io
import os
import sys
from PIL import Image, ImageDraw

snaps, mode, out = sys.argv[1:4]
dark = mode == 'dark'
here = os.path.dirname(os.path.abspath(__file__))
page = lambda name: Image.open(os.path.join(here, 'pages', name)).convert('RGB')

# Your page fills the sheet. Claude's sits inside its 4 px outline, beside its panel.
SHEET = (480, 16, 2543, 1624)
AGENT = (484, 20, 1884, 1620)
RADIUS = 28                        # the sheet's corners


def rounded(size, r):
    m = Image.new('L', size, 0)
    ImageDraw.Draw(m).rounded_rectangle((0, 0, size[0] - 1, size[1] - 1), r, fill=255)
    return m


def put(im, src, box, r=0):
    w, h = box[2] - box[0], box[3] - box[1]
    src = src.crop((0, 0, w, h))
    im.paste(src, box[:2], rounded((w, h), r) if r else None)


def lights(im):
    # The window's buttons, which the snapshot leaves out.
    d = ImageDraw.Draw(im)
    for x, c in [(40, '#FF5F57'), (80, '#FEBC2E'), (120, '#28C840')]:
        d.ellipse((x - 12, 28, x + 12, 52), fill=c)


def save(im, name):
    # Replaces any older copy, under a name that changes with the content.
    buf = io.BytesIO()
    im.save(buf, 'WEBP', quality=88)
    for old in glob.glob(os.path.join(out, f'{name}.*.webp')):
        os.remove(old)
    digest = hashlib.sha256(buf.getvalue()).hexdigest()[:8]
    with open(os.path.join(out, f'{name}.{digest}.webp'), 'wb') as f:
        f.write(buf.getvalue())


def frame(step, fill):
    snap = Image.open(os.path.join(snaps, f'{step}.png')).convert('RGB')
    im = snap.copy()
    fill(im, snap)
    lights(im)
    save(im, f'hero-{step}-{mode}')


blank = lambda im, snap: None
frame('you', lambda im, snap: put(im, page(f'tandem-{mode}.webp'), SHEET, RADIUS))
frame('news', blank)   # Hacker News scrolls over these two as its own layer.
frame('asks', blank)
frame('card', lambda im, snap: put(im, page('table.webp'), AGENT))   # It asks in its panel.
frame('working', lambda im, snap: put(im, page('table.webp'), AGENT))
# The browser section's everyday window: GitHub fills your sheet. Saved as hero-<mode>.
hero = Image.open(os.path.join(snaps, 'hero.png')).convert('RGB')
put(hero, page(f'page-{mode}.webp'), SHEET, RADIUS)
lights(hero)
save(hero, f'hero-{mode}')
if not dark:
    news = page('news.webp')
    # Its last scroll stop is 640 px down, so keep no more than that and one pane.
    save(news.crop((0, 0, SHEET[2] - SHEET[0], min(news.height, 640 + SHEET[3] - SHEET[1]))), 'hero-news')
