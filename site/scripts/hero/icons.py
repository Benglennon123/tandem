# Puts the icons the hero's tabs use in <out dir>, named <host>.png: the made-up sites'
# drawn here, tandem's mark, and the real sites' favicons kept in favicons/. Needs Pillow.
# Usage: icons.py <out dir>
import sys
from PIL import Image, ImageDraw, ImageFont
out=sys.argv[1]; N=128
serif='/System/Library/Fonts/NewYork.ttf'; sans='/System/Library/Fonts/SFNS.ttf'
def base(bg):
    im=Image.new('RGBA',(N,N),(0,0,0,0)); d=ImageDraw.Draw(im)
    d.rounded_rectangle((0,0,N-1,N-1),radius=28,fill=bg); return im,d
def save(im,host): im.save(f'{out}/{host}.png')
W=(255,255,255,255)
im,d=base('#3B6FD8'); d.rounded_rectangle((24,36,104,92),8,outline=W,width=8); d.line((28,42,64,70,100,42),fill=W,width=8,joint='curve'); save(im,'mail.example.com')
im,d=base('#FFFFFF'); d.rounded_rectangle((0,0,N-1,N-1),28,outline='#E2DDD2',width=3); d.rectangle((3,3,N-4,40),fill='#E0533D'); d.rounded_rectangle((0,0,N-1,44),28,fill='#E0533D'); d.rectangle((0,30,N-1,44),fill='#E0533D')
f=ImageFont.truetype(sans,56); d.text((N/2,86),'12',font=f,fill='#22201C',anchor='mm'); save(im,'calendar.example.com')
im,d=base('#E2456B'); d.ellipse((30,72,62,100),fill=W); d.ellipse((70,62,102,90),fill=W); d.rectangle((54,30,62,86),fill=W); d.rectangle((94,22,102,76),fill=W); d.polygon([(54,30),(102,18),(102,34),(54,46)],fill=W); save(im,'music.example.com')
im,d=base('#F2A33A'); d.ellipse((70,24,100,54),fill='#FFE7A8'); d.polygon([(0,110),(40,62),(70,96),(92,74),(128,110),(128,128),(0,128)],fill='#8A4B1F'); 
m=Image.new('L',(N,N),0); ImageDraw.Draw(m).rounded_rectangle((0,0,N-1,N-1),28,fill=255); im.putalpha(m); save(im,'photos.example.com')
im,d=base('#2F5D4A'); d.rounded_rectangle((26,30,62,98),6,fill=W); d.rounded_rectangle((66,30,102,98),6,fill=W); save(im,'reader.example.com')
# tandem's mark, from site/public/mark.svg: the solid circle and the ring, even-odd.
from PIL import ImageChops
S=4*N; k=S/1024
def disk(cx,r):
    m=Image.new('1',(S,S),0); ImageDraw.Draw(m).ellipse((cx*k-r*k,512*k-r*k,cx*k+r*k,512*k+r*k),fill=1); return m
mark=ImageChops.logical_xor(disk(379.4,204),ImageChops.logical_xor(disk(644.6,204),disk(644.6,160.8)))
im,d=base('#F4F1EA'); d.rounded_rectangle((0,0,N-1,N-1),28,outline='#E2DDD2',width=3)
ink=Image.new('RGBA',(N,N),'#22201C'); im.paste(ink,(0,0),mark.convert('L').resize((N,N),Image.LANCZOS)); save(im,'tandem-browser.com')
# The real sites' own favicons.
import os, shutil
here=os.path.dirname(os.path.abspath(__file__))
for f in os.listdir(os.path.join(here,'favicons')): shutil.copy(os.path.join(here,'favicons',f),os.path.join(out,f))
