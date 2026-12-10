"""Rebuild a room from assets/ alone. This is the reference for tinting, tile origins and draw order:
when the Rust renderer looks different from its output, the Rust renderer is wrong.

  python3 tools/compose_reference.py   # writes design/previews/reference-3d.png and reference-pixel.png
"""
import pathlib
ROOT=str(pathlib.Path(__file__).resolve().parent.parent)+'/'
import json,numpy as np
from PIL import Image,ImageDraw
A=ROOT+'assets/'; M=json.load(open(A+'manifest.json'))
hx=lambda h:tuple(int(h[i:i+2],16) for i in(1,3,5))
def tint(b,masks):
    a=np.asarray(Image.open(b).convert('RGBA')).astype(float); al=a[...,3:4]/255; pm=a[...,:3]*al
    for m,c in masks: pm=pm+np.asarray(Image.open(m).convert('L')).astype(float)[...,None]/255*np.array(hx(c))
    rgb=np.where(al>0,pm/np.maximum(al,1e-3),0); return Image.fromarray(np.clip(np.rint(np.dstack([rgb,a[...,3]])),0,255).astype(np.uint8),'RGBA')
def spr(st,n,f,t): 
    w,h=M['sprites'][st]['cell']; return tint(A+f'sprites/{st}/{n}.png',[(A+f'sprites/{st}/{n}_tint.png',t)]).crop((f*w,0,f*w+w,h))
UX,UY,UZ,P=48.5,28,56,3.2; S=2
def at(x,y,z=0): return ((x-y)*UX,(x+y)*UY-z*UZ)
W=Image.new('RGBA',(1800,1300),'#F4F1F8'); D=ImageDraw.Draw(W); ox,oy=800,330
pt=lambda l:[(ox+at(*q)[0]*S*.8,oy+at(*q)[1]*S*.8) for q in l]
nx,ny=3*P+.6,2*P+.6
for l,c in (([(0,ny),(nx,ny),(nx,ny,-.28),(0,ny,-.28)],'#ADA8B8'),([(nx,0),(nx,ny),(nx,ny,-.28),(nx,0,-.28)],'#C7C1D3'),([(0,0),(nx,0),(nx,ny),(0,ny)],'#E2F3EF'),([(0,0),(0,ny),(0,ny,2.2),(0,0,2.2)],'#F3EEFA'),([(0,0),(nx,0),(nx,0,2.2),(0,0,2.2)],'#FBF8FF')): D.polygon(pt(l),fill=c)
k=.8
def put(im,o,x,y): im=im.resize((round(im.width*k),round(im.height*k)),Image.LANCZOS); W.alpha_composite(im,(round(ox+x*S*k-o[0]*S*k),round(oy+y*S*k-o[1]*S*k)))
T=M['tiles']['3d']['items']; t3=A+'tiles/3d/'
for n in ('window','wave_screen','sticky_notes','coffee_corner'): put(Image.open(t3+n+'.png'),T[n]['origin'],0,0)
ds=[(1,0,'cat_cwork_working','#FFC93C','#A9CBFF','#4E90FF'),(2,0,'robot_claude_needs','#FF8CC0','#FFC48A','#FFA04D'),(0,1,'owl_cwork_done','#FFA04D','#C5EB92','#B7E86A'),(1,1,'robot_cwork_idle','#2DC4CA','#A6DFD3','#B9AEDB')]
for i,(c,r,a,tr,fl,sc) in enumerate(ds):
    x,y=.4+c*P,.4+r*P; D.polygon(pt([(x+.1,y+.1),(x+2.75,y+.1),(x+2.75,y+2.75),(x+.1,y+2.75)]),fill=fl)
    put(tint(t3+f'desk{i%3}.png',[(t3+'desk_chair_tint.png',tr),(t3+'desk_screen_tint.png',sc)]),T['desk']['origin'],*at(x,y))
for i,(c,r,a,tr,fl,sc) in enumerate(ds):
    x,y=.4+c*P,.4+r*P; fx,fy=at(x+.95,y+1.78); im=spr('3d',a,4,tr); q=100*S*k/200; im=im.resize((round(200*q),round(250*q)),Image.LANCZOS)
    cx,cy=ox+fx*S*k,oy+fy*S*k; W.alpha_composite(im,(round(cx-100*q),round(cy-240*q)))
W.convert('RGB').resize((1080,780)).save(ROOT+'design/previews/reference-3d.png')
X=Image.new('RGBA',(216,136),'#DDF1EC'); p=A+'tiles/pixel/'; d=ImageDraw.Draw(X); d.rectangle((0,0,216,35),fill='#DCD2F2'); d.rectangle((0,30,216,34),fill='#B9ABDD')
for i,n in enumerate(('wall_window','wall_screen')): X.alpha_composite(Image.open(p+n+'.png'),((i+1)*72,0))
X.alpha_composite(Image.open(p+'coffee_corner.png'),(0,0))
for i,(c,r,a,tr,fl,sc) in enumerate(ds):
    c,r=(i+1)%3,(i+1)//3; x,y=c*72,37+r*50; d.rectangle((x+4,y+7,x+67,y+44),fill=fl)
    X.alpha_composite(tint(p+f'desk{i%3}.png',[(p+'desk_chair_tint.png',tr),(p+'desk_screen_tint.png',sc)]),(x,y)); X.alpha_composite(spr('pixel',a,1,tr),(x+10,y-3))
X.convert('RGB').resize((1080,680),0).save(ROOT+'design/previews/reference-pixel.png')
