"""Render agent sprite sheets from design/prototype/project/{Agent,PixelAgent}.dc.html.

  pip install playwright pillow numpy && playwright install chromium
  python3 tools/export_sprites.py            # every avatar
  python3 tools/export_sprites.py cat frog   # only these
  python3 tools/export_sprites.py --root design/other cat   # draw from another copy of the prototype
  python3 tools/export_sprites.py --moods rest            # only these moods (after --root, before avatars)

To add an avatar: draw it in both .dc.html files (same moods; 'rest' is idle without the mug,
'walk' and 'sip' are rest and idle with open eyes, 3D only), add it here to AV
and to Avatar in crates/model, then run this.
"""
import sys,json,io,pathlib,threading,functools,http.server
ROOT=pathlib.Path(__file__).resolve().parent.parent
args=sys.argv[1:]; SRC='design/prototype'
if args[:1]==['--root']: SRC=args[1]; args=args[2:]
ONLY=None
if args[:1]==['--moods']: ONLY=tuple(args[1].split(',')); args=args[2:]
h=functools.partial(http.server.SimpleHTTPRequestHandler,directory=str(ROOT/SRC)); h.log_message=lambda *a:None
srv=http.server.ThreadingHTTPServer(('127.0.0.1',0),h); threading.Thread(target=srv.serve_forever,daemon=True).start()
from playwright.sync_api import sync_playwright
from PIL import Image
import numpy as np
OUT=str(ROOT/'assets')+'/'
def rgba(b): return np.asarray(Image.open(io.BytesIO(b)).convert('RGBA')).astype(np.float32)
def premul(a): o=a.copy(); o[...,:3]*=a[...,3:4]/255; return o
def unpre(a):
    o=a.copy(); al=np.maximum(a[...,3:4],1e-3); o[...,:3]=np.where(a[...,3:4]>0,a[...,:3]*255/al,0); return np.clip(np.rint(o),0,255).astype(np.uint8)
def split(k,w):
    """k,w: same picture with the tint black / white -> base, mask (grey = how much tint colour to add, premultiplied)"""
    k,w=premul(k),premul(w); m=np.clip((w-k)[...,:3].mean(-1),0,255); return k,m
MOODS=ONLY or ('idle','working','needs','done','rest','walk','sip'); AV=tuple(args) or ('robot','cat','owl','opencode','chick'); ACC=('claude','cwork')
man=json.load(open(OUT+'manifest.json')); man3=man['sprites']['3d']['animations']; manp=man['sprites']['pixel']['animations']
CONT=dict(idle=(3.2,24),rest=(3.2,24),walk=(3.2,24),sip=(3.2,24),working=(1.2,18),needs=(1.4,21),done=(1.3,20))
DUR={'idle':{'3.4s':3.2,'2.6s':1.6,'2.4s':3.2},'walk':{'3.4s':3.2,'2.6s':1.6,'2.4s':3.2},'sip':{'3.4s':3.2,'2.6s':1.6,'2.4s':3.2},'rest':{'3.4s':3.2,'2.6s':1.6,'2.4s':3.2},'working':{'0.6s':.6,'1.1s':1.2,'0.3s':.3,'2.4s':1.2},'needs':{'3.4s':1.4,'0.7s':.7,'2.4s':1.4},'done':{'0.65s':.65,'1.3s':1.3,'1.5s':1.3,'1.1s':1.3,'2.4s':1.3}}
with sync_playwright() as p:
    b=p.chromium.launch(); g=b.new_page(viewport={'width':400,'height':400}); g.on('pageerror',lambda e:print('ERR',e))
    g.goto('http://127.0.0.1:%d/view.html?f=Agent'%srv.server_port+''); g.wait_for_timeout(500)
    g.evaluate("""async()=>{await load('PixelAgent');document.body.style.margin=0;document.getElementById('r').remove();const d=document.createElement('div');d.id='s';d.style.cssText='position:absolute;left:0;top:0';document.body.appendChild(d);window.root2=ReactDOM.createRoot(d);}""")
    def mount(n,pr,pad):
        g.evaluate("""([n,pr,pad])=>{const d=document.getElementById('s');d.style.padding=pad;ReactDOM.flushSync(()=>window.root2.render(React.createElement(cache[n],{...pr,key:Math.random()})))}""",[n,pr,pad])
    # 3D: 240x260 art in a 240x300 cell (36 px headroom for the jump), rendered at 200 px wide
    W,H=200,250; S=W/240
    for av in AV:
        for ac in ACC:
            for m in MOODS:
                T,N=CONT[m]; layers=[]
                for tint in ('#000000','#FFFFFF'):
                    mount('Agent',dict(avatar=av,account=ac,mood=m,trim=tint,size=W),'33px 0 0 0')
                    g.evaluate("(d)=>{const s=document.querySelector('#s svg');s.pauseAnimations();s.querySelectorAll('animate,animateTransform').forEach(a=>{const v=d[a.getAttribute('dur')];if(v)a.setAttribute('dur',v+'s');else console.log('?'+a.getAttribute('dur'))})}",DUR[m])
                    fr=[]
                    for i in range(N):
                        g.evaluate("t=>document.querySelector('#s svg').setCurrentTime(t)",10*T+i*T/N)
                        fr.append(rgba(g.screenshot(clip=dict(x=0,y=0,width=W,height=H),omit_background=True)))
                    layers.append(fr)
                base=Image.new('RGBA',(W*N,H)); mask=Image.new('L',(W*N,H))
                for i in range(N):
                    k,mm=split(layers[0][i],layers[1][i]); base.paste(Image.fromarray(unpre(k),'RGBA'),(i*W,0)); mask.paste(Image.fromarray(np.rint(mm).astype(np.uint8),'L'),(i*W,0))
                f=f'{av}_{ac}_{m}'
                base.save(OUT+f'sprites/3d/{f}.png',optimize=True)
                mask.save(OUT+f'sprites/3d/{f}_tint.png',optimize=True)
                man3[f]=dict(frames=N,fps=round(N/T,3),loop_seconds=T)
        print(av)
    # pixel: 28x34, two frames, exact pixels
    PD={'idle':1.8,'rest':1.8,'working':.36,'needs':.6,'done':.56}
    for av in AV:
        for ac in ACC:
            for m in MOODS:
                if m not in PD: continue  # walk, sip: 3D only
                la=[]
                for tint in ('#000000','#FFFFFF'):
                    mount('PixelAgent',dict(avatar=av,account=ac,mood=m,trim=tint,size=28),'0')
                    g.evaluate("document.querySelector('#s svg').pauseAnimations()")
                    fr=[]
                    for q in (.25,.75):
                        g.evaluate("t=>document.querySelector('#s svg').setCurrentTime(t)",PD[m]*(10+q)); fr.append(rgba(g.screenshot(clip=dict(x=0,y=0,width=28,height=34),omit_background=True)))
                    la.append(fr)
                base=Image.new('RGBA',(56,34)); mask=Image.new('L',(56,34))
                for i in range(2):
                    k,mm=split(la[0][i],la[1][i]); base.paste(Image.fromarray(unpre(k),'RGBA'),(i*28,0)); mask.paste(Image.fromarray(np.rint(mm).astype(np.uint8),'L'),(i*28,0))
                f=f'{av}_{ac}_{m}'; base.save(OUT+f'sprites/pixel/{f}.png'); mask.save(OUT+f'sprites/pixel/{f}_tint.png')
                manp[f]=dict(frames=2,fps=round(2/PD[m],3),loop_seconds=PD[m])
json.dump(man,open(OUT+'manifest.json','w'),indent=1)
print('done')
