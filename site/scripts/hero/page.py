# Puts an article page into the page area of a `just snapshot --demo site` PNG.
import sys
from PIL import Image, ImageDraw, ImageFont
src, mode, out = sys.argv[1:4]
dark = mode == 'dark'
C = dict(page=(43,42,38) if dark else (251,250,246), ink='#F2EEE6' if dark else '#22201C',
         ink2='#B4AFA5' if dark else '#6B665D', ink3='#7E786F' if dark else '#857F74', rule='#3A3833' if dark else '#E2DDD2')
SUP='/System/Library/Fonts/Supplemental/'
serif=lambda s: ImageFont.truetype(SUP+'Georgia.ttf', s)
serifb=lambda s: ImageFont.truetype(SUP+'Georgia Bold.ttf', s)
sans=lambda s: ImageFont.truetype('/System/Library/Fonts/SFNS.ttf', s)
im = Image.open(src).convert('RGB'); d = ImageDraw.Draw(im)
L, R, T, B = 480, 2543, 16, 1623
d.rectangle((L+40, T+40, R-40, B-40), fill=C['page'])
# Masthead.
d.text((L+96, T+96), 'Field notes', font=serifb(44), fill=C['ink'], anchor='ls')
x = R-96
for item in reversed(['Travel', 'Food', 'Notes', 'Subscribe']):
    f = sans(28); d.text((x, T+92), item, font=f, fill=C['ink2'], anchor='rs'); x -= d.textlength(item, font=f) + 44
d.line((L+96, T+140, R-96, T+140), fill=C['rule'], width=2)
# Article column.
W = 1240; x0 = L + (R-L-W)//2
d.text((x0, T+250), 'Travel · 6 min read', font=sans(28), fill=C['ink3'], anchor='ls')
d.text((x0, T+350), 'Three slow days in Kyoto', font=serif(84), fill=C['ink'], anchor='ls')
d.text((x0, T+420), 'Mei Tanaka · 12 April', font=sans(28), fill=C['ink2'], anchor='ls')
# Illustration: evening hills and a pagoda.
iw, ih = W, 600; art = Image.new('RGB', (iw, ih), '#F3D9B1'); a = ImageDraw.Draw(art)
a.ellipse((820, 120, 960, 260), fill='#F4A261')
a.polygon([(0,380),(260,250),(520,350),(760,230),(1240,360),(1240,600),(0,600)], fill='#C99A73')
px = 330
for i, (w2, y) in enumerate([(170,330),(140,262),(112,200),(86,146)]):
    a.polygon([(px-w2,y),(px+w2,y),(px+w2*0.7,y-26),(px-w2*0.7,y-26)], fill='#5B3A29')
    a.rectangle((px-w2*0.55, y, px+w2*0.55, y+42), fill='#5B3A29')
a.rectangle((px-4, 80, px+4, 122), fill='#5B3A29')
a.polygon([(0,470),(300,400),(640,460),(980,390),(1240,440),(1240,600),(0,600)], fill='#7A4E33')
a.polygon([(0,540),(420,500),(860,550),(1240,515),(1240,600),(0,600)], fill='#3E2A20')
if dark: art = Image.eval(art, lambda v: int(v*0.82))
mask = Image.new('L', (iw, ih), 0); ImageDraw.Draw(mask).rounded_rectangle((0,0,iw-1,ih-1), 20, fill=255)
im.paste(art, (x0, T+480), mask)
# Body.
text = ('Get up before the city does. By seven the lanes around Higashiyama are empty, the shutters are still down, '
        'and the only sound is someone sweeping a doorstep. Spend the late morning at the market, then walk the canal '
        'north as the light turns. Nothing here rewards hurrying, and the city is kinder to people who stay a while.')
f = sans(34); y = T+1160; line = ''
for word in text.split():
    t = (line + ' ' + word).strip()
    if d.textlength(t, font=f) > W: d.text((x0, y), line, font=f, fill=C['ink2'], anchor='ls'); y += 60; line = word
    else: line = t
d.text((x0, y), line, font=f, fill=C['ink2'], anchor='ls')
# The window's buttons, which the snapshot leaves out.
for x, c in [(40, '#FF5F57'), (80, '#FEBC2E'), (120, '#28C840')]:
    d.ellipse((x-12, 28, x+12, 52), fill=c)
im.save(out)
