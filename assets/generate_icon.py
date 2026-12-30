"""Render the native LiteLauncher icon. Requires Pillow only for asset regeneration."""
from pathlib import Path
from PIL import Image, ImageDraw

out = Path(__file__).resolve().parent
S = 4
def px(v): return round(v * S)
def box(a): return tuple(px(v) for v in a)
im = Image.new("RGBA", (256*S, 256*S))
mask = Image.new("L", im.size)
ImageDraw.Draw(mask).rounded_rectangle(box((10,10,246,246)), radius=px(54), fill=255)
grad = Image.new("RGBA", im.size)
d = ImageDraw.Draw(grad)
for y in range(im.height):
    t = min(1, max(0,(y/S - 10)/236))
    c = tuple(round(a+(b-a)*t) for a,b in zip((60,89,124),(25,43,70)))
    d.line((0,y,im.width,y), fill=(*c,255))
im.paste(grad,(0,0),mask)
d = ImageDraw.Draw(im)
d.rounded_rectangle(box((10,10,246,246)),radius=px(54),outline="#4d6785",width=px(2))
d.line([box((146,146)),box((195,195))],fill="#77dfd2",width=px(29))
for x,y in [(146,146),(195,195)]:
    d.ellipse(box((x-14.5,y-14.5,x+14.5,y+14.5)),fill="#77dfd2")
d.ellipse(box((42,42,170,170)),outline="#f8fafc",width=px(24))
im = im.resize((256,256),Image.Resampling.LANCZOS)
im.save(out / "litelauncher.png")
im.save(out / "litelauncher.ico",sizes=[(s,s) for s in (16,20,24,32,40,48,64,128,256)])
