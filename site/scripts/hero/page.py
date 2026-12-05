# Puts the real pages in pages/ into the real chrome from `just snapshot --demo site-*`,
# one frame per moment of the hero's tour. Needs Pillow.
# Usage: page.py <snapshot dir> <light|dark> <out dir>
# Reads <snapshot dir>/<step>.png for each step, and writes <out dir>/hero-<step>-<mode>.<hash>.webp.
# The hash of the content is in the name, so a browser never shows a cached old frame.
# With light, it also writes hero-news.<hash>.webp, Hacker News taller than its pane, which
# HeroWindow.astro scrolls over the frames. Every position is in the snapshots'
# 2560 x 1640 pixels. HeroWindow.astro uses the same numbers, so change both together.
import glob
import hashlib
import io
import os
import sys
from PIL import Image, ImageDraw, ImageFilter

snaps, mode, out = sys.argv[1:4]
dark = mode == 'dark'
here = os.path.dirname(os.path.abspath(__file__))
page = lambda name: Image.open(os.path.join(here, 'pages', name)).convert('RGB')

# Your page fills the sheet. Claude's sits inside its 4 px outline, beside its panel.
SHEET = (480, 16, 2543, 1624)
AGENT = (484, 20, 1884, 1620)
CARD = (764, 40, 1604, 370)       # the approval card, as the snapshot draws it
RADIUS = 28                        # the sheet's and the card's corners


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


def card_over(im, snap):
    # The snapshot draws the card flat on an empty page. Over a real page it lifts on
    # the one shadow, or a rule hairline in dark mode, as docs/brand.md says.
    x0, y0, x1, y1 = CARD
    w, h = x1 - x0, y1 - y0
    if dark:
        ImageDraw.Draw(im).rounded_rectangle((x0 - 2, y0 - 2, x1 + 1, y1 + 1), RADIUS + 2, outline='#3A3833', width=2)
    else:
        pad = 96
        shadow = Image.new('L', (w + 2 * pad, h + 2 * pad), 0)
        ImageDraw.Draw(shadow).rounded_rectangle((pad, pad + 16, pad + w, pad + h + 16), RADIUS, fill=int(255 * 0.08))
        shadow = shadow.filter(ImageFilter.GaussianBlur(24))
        im.paste(Image.new('RGB', shadow.size, (34, 32, 28)), (x0 - pad, y0 - pad), shadow)
    im.paste(snap.crop(CARD), (x0, y0), rounded((w, h), RADIUS))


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
frame('card', lambda im, snap: (put(im, page('table.webp'), AGENT), card_over(im, snap)))
frame('working', lambda im, snap: put(im, page('table.webp'), AGENT))
if not dark:
    news = page('news.webp')
    # Its last scroll stop is 640 px down, so keep no more than that and one pane.
    save(news.crop((0, 0, SHEET[2] - SHEET[0], min(news.height, 640 + SHEET[3] - SHEET[1]))), 'hero-news')
