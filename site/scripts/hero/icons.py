# Draws the made-up site icons the hero's tabs use. Needs Pillow. Usage: icons.py <out dir>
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
im,d=base('#E7733A'); d.pieslice((24,30,104,110),0,180,fill=W); d.line((50,28,58,52),fill=W,width=6); d.line((70,24,74,52),fill=W,width=6); save(im,'kitchen.example.com')
im,d=base('#22201C'); f=ImageFont.truetype('/System/Library/Fonts/Supplemental/Georgia Bold.ttf',86); d.text((N/2,N/2+4),'F',font=f,fill='#F4F1EA',anchor='mm'); save(im,'fieldnotes.blog')
im,d=base('#5AA9E6'); d.ellipse((24,24,64,64),fill='#FFD45A'); d.ellipse((40,54,80,94),fill=W); d.ellipse((62,46,104,88),fill=W); d.rounded_rectangle((36,70,108,96),13,fill=W); save(im,'weather.example.com')
im,d=base('#3E9B5F'); d.ellipse((40,22,88,70),fill=W); d.polygon([(44,56),(84,56),(64,104)],fill=W); d.ellipse((56,38,72,54),fill='#3E9B5F'); save(im,'maps.example.com')
im,d=base('#2C8C8C'); d.polygon([(64,24),(108,62),(20,62)],fill=W); d.rectangle((32,60,96,104),fill=W); d.rectangle((56,78,72,104),fill='#2C8C8C'); save(im,'stays.example.com')
im,d=base('#4A4FB8'); d.rounded_rectangle((34,22,94,94),14,fill=W); d.rectangle((42,32,86,58),fill='#4A4FB8'); d.ellipse((42,70,54,82),fill='#4A4FB8'); d.ellipse((74,70,86,82),fill='#4A4FB8'); d.line((44,96,34,112),fill=W,width=6); d.line((84,96,94,112),fill=W,width=6); save(im,'rail.example.com')
