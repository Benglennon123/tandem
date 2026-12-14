# Puts the pages in pages/ into the real chrome from `just snapshot --demo site-*`, one
# frame per moment of the hero's tour. Needs Pillow.
# Usage: page.py <snapshot dir> <light|dark> <out dir>
# Reads <snapshot dir>/<step>.png, and writes <out dir>/hero-<step>-<mode>.<hash>.webp for
# you, card and working, the tour's window with its sidebar folded away, and
# hero-<mode>.<hash>.webp from hero.png for the browser section's everyday window.
# The hash of the content is in the name, so a browser never shows a cached old frame.
# It also writes the layers HeroWindow.astro lays over the first frame:
# hero-page-<files|file>-<mode>, your page at the later stops of your review,
# hero-hover-<tab|file>-<mode>, the tab and the file under your pointer,
# hero-scroll-<mode>, the diff taller than its pane, which scrolls under the sticky bar,
# and hero-peek-<asks|working>-<mode>, the sidebar as it peeks over the page.
# The snapshots are 2560 x 1640 pixels. pages/review.json, from review.mjs, says where
# things sit in your page. HeroWindow.astro reads the same file.
import glob
import hashlib
import io
import json
import os
import sys
from PIL import Image, ImageDraw

snaps, mode, out = sys.argv[1:4]
dark = mode == 'dark'
here = os.path.dirname(os.path.abspath(__file__))
page = lambda name: Image.open(os.path.join(here, 'pages', name)).convert('RGB')

# The everyday window: your page fills the sheet beside the sidebar.
SHEET = (480, 16, 2543, 1624)
RADIUS = 28                        # the sheet's corners
# The tour's window, sidebar folded: your page is the whole window. Claude's sits inside
# its 4 px outline, beside its panel. The sidebar peeks over the left 480 px.
WINDOW = (0, 0, 2560, 1640)
CORNER = 20                        # the window's corners
AGENT = (20, 20, 1884, 1620)
PEEK = (0, 0, 480, 1640)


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
    # A frame of the tour. Its window buttons are hidden with the sidebar.
    im = Image.open(os.path.join(snaps, f'{step}.png')).convert('RGB')
    fill(im)
    save(im, f'hero-{step}-{mode}')


# You review the pull request, all of the window. It opens on the conversation.
review = lambda stop: page(f'review-{stop}-{mode}.webp')
marks = json.load(open(os.path.join(here, 'pages', 'review.json')))
px = lambda css: round(css * marks['scale'])
W, H = WINDOW[2], WINDOW[3]
frame('you', lambda im: put(im, review('c'), WINDOW, CORNER))
# Claude's tab: the invite step while it asks in its panel, then the invites sent.
frame('card', lambda im: put(im, page('invite.webp'), AGENT))
frame('working', lambda im: put(im, page('sent.webp'), AGENT))
for stop, name in [('f', 'files'), ('j', 'file')]:
    save(review(stop).crop((0, 0, W, H)), f'hero-page-{name}-{mode}')
for name in ['tab', 'file']:
    save(review(f'hover-{name}'), f'hero-hover-{name}-{mode}')
# The diff scrolls right of the file tree and under the sticky bar.
LEFT, TOP, SCROLL = px(marks['diffs']), px(marks['bar']), px(marks['scroll'])
save(review('tall').crop((LEFT, TOP, W, H + SCROLL)), f'hero-scroll-{mode}')
# The sidebar, peeking: with Claude's row asking, then with Claude at work again.
for name in ['asks', 'working']:
    side = Image.open(os.path.join(snaps, f'peek-{name}.png')).convert('RGB').crop(PEEK)
    lights(side)
    save(side, f'hero-peek-{name}-{mode}')
# The browser section's everyday window: GitHub fills your sheet. Saved as hero-<mode>.
hero = Image.open(os.path.join(snaps, 'hero.png')).convert('RGB')
put(hero, page(f'page-{mode}.webp'), SHEET, RADIUS)
lights(hero)
save(hero, f'hero-{mode}')
