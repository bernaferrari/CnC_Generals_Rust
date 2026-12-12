"""Run from promo/ after score.py. Requires macOS fonts and FFmpeg."""
from pathlib import Path
from functools import lru_cache
from PIL import Image,ImageFont,ImageDraw
import cv2 as cv, numpy as np, subprocess,sys
cv.setNumThreads(3)
W,H=1920,1080
white=(221,239,245)
orange=(42,95,255)
ink=(18,15,11)
rng=np.random.default_rng(41)
menu=cv.imread('inputs/coast.webp')
base=cv.imread('inputs/eagle.webp')
def sat(x):return min(1,max(0,x))
def ease(x):return 1-(1-sat(x))**4
def blend(a,b,x):return cv.addWeighted(a,1-sat(x),b,sat(x),0)
def crop(im,x,y,w):
    s=W/w
    return cv.warpAffine(im,np.float32([[s,0,W/2-x*s],[0,s,H/2-y*s]]),(W,H),flags=cv.INTER_LINEAR)
@lru_cache(None)
def glyph(s,h,spacing,mono):
    f=ImageFont.truetype('/System/Library/Fonts/'+('Menlo.ttc' if mono else 'Supplemental/Impact.ttf'),h)
    im=Image.new('L',(int(f.getlength(s)+len(s)*spacing+60),h*2))
    d=ImageDraw.Draw(im)
    x=10
    for c in s:
        d.text((x,0),c,255,font=f)
        x+=f.getlength(c)+spacing
    return np.array(im.crop(im.getbbox()))
def title(a,s,h,x,y,c=white,gap=0,mono=False,center=False,k=1,alpha=1):
    if k<=0:return
    m=glyph(s,h,gap,mono)
    if k!=1:m=cv.resize(m,None,fx=k,fy=k)
    x=int(x-m.shape[1]/2) if center else int(x)
    y=int(y)
    x1,y1=max(x,0),max(y,0)
    x2,y2=min(W,x+m.shape[1]),min(H,y+m.shape[0])
    if x2<=x1 or y2<=y1:return
    dst=a[y1:y2,x1:x2]
    mask=m[y1-y:y2-y,x1-x:x2-x]
    weight=cv.cvtColor(mask,cv.COLOR_GRAY2BGR)
    if alpha<1: weight=cv.convertScaleAbs(weight,alpha=alpha)
    dst[:]=cv.add(cv.multiply(dst,cv.bitwise_not(weight),scale=1/255),cv.multiply(np.full_like(dst,c),weight,scale=1/255))
def tag(a,s,x,y,c=white):
    title(a,s,27,x,y,c,4,True)
def line(a,x,y,r,b,c=orange,w=2):
    cv.line(a,(int(x),int(y)),(int(r),int(b)),c,w,cv.LINE_AA)
def grid(a,t):
    for i in range(-1,17):
        x=int(i*128+36*t%128)
        line(a,x,0,x,H,(35,31,27),1)
    for y in range(28,H,128):line(a,0,y,W,y,(35,31,27),1)
    for x in range(64,W,256):
        for y in range(28,H,256):
            line(a,x-5,y,x+5,y,(94,86,77),1)
            line(a,x,y-5,x,y+5,(94,86,77),1)
def blank():
    return np.full((H,W,3),ink,np.uint8)
def code(path,start):
    text=Path(path).read_text(errors='ignore').splitlines()[start-1:start+105]
    layer=Image.new('L',(W,4500))
    d=ImageDraw.Draw(layer)
    f=ImageFont.truetype('/System/Library/Fonts/Menlo.ttc',31)
    for i,s in enumerate(text):
        d.text((50,i*42),f'{i+start:04d}    '+s.expandtabs(4),255,font=f)
    return cv.cvtColor(np.array(layer),cv.COLOR_GRAY2BGR)
cpp=code('../GeneralsMD/Code/GameEngine/Source/Common/GameEngine.cpp',765)
rust=code('../GeneralsRust/Code/Main/src/cnc_game_engine/run_loop.rs',152)
Y,X=np.mgrid[:H,:W].astype('f')
shade=np.clip(1.18-((X-960)/1240)**2-((Y-480)/940)**2,.22,1)
def mask(m):return cv.cvtColor(np.uint8(m*255),cv.COLOR_GRAY2BGR)
vign=mask(shade)
low=mask(np.clip(1.2-Y/1040,.16,1)*shade)
grain=rng.integers(0,21,(H+100,W+100),dtype=np.uint8)
# Project the capture as a cloud. At zero rotation every point lands on its source pixel.
ref=crop(base,642,358,1150)
u,v=X[::4,::4].ravel()-960,Y[::4,::4].ravel()-540
light=cv.cvtColor(ref,cv.COLOR_BGR2GRAY)[::4,::4].ravel()/255.
z=(light-.6)*460+rng.normal(0,38,len(u))
dots=np.uint8(np.array([76,163,255])[None,:]*(1-.7*light[:,None]))
def cloud(p):
    a=blank()
    grid(a,p)
    theta=1.25*(1-p)**2
    cos,sin=np.cos(theta),np.sin(theta)
    depth=1900+z*cos-u*sin
    scale=(1900+z)/depth
    x=np.int32(960+(u*cos+z*sin)*scale)
    y=np.int32(540+v*scale)
    ok=(x>=0)&(x<W)&(y>=0)&(y<H)
    a[y[ok],x[ok]]=dots[ok]
    return cv.dilate(a,np.ones((2,2),np.uint8))
def frame(i):
    t=i/30
    if t<4:
        p=t/4
        w=1120+545*p
        a=crop(menu,730+135*p,w*9/32+5,w)
        a=cv.multiply(a,low,scale=1/255)
        a=cv.addWeighted(a,.92,blank(),.24,0)
        e=ease(t/.48)
        title(a,'WELCOME BACK,',133,120,587+90*(1-e),white,3,alpha=e)
        e=ease((t-.48)/.42)
        title(a,'GENERAL.',246,115,724+100*(1-e),orange,1,alpha=e)
        line(a,120,536,120+540*ease(t/.7),536,orange,5)
        if t>2:
            tag(a,'COMMAND & CONQUER',120,478)
    elif t<8:
        j=int(t>=6)
        p=t-4-2*j
        a=blank()
        grid(a,t)
        y=int(210*p+480*ease(p/.6))
        a=cv.addWeighted(a,1,[cpp,rust][j][y:y+H],.18,0)
        label=['C++','RUST'][j]
        k=1.02-.07*p+.46*(1-ease(p/.36))
        title(a,label,512,960,540-207*k,orange if j else white,8,center=True,k=k)
        title(a,['ORIGINAL ENGINE','PORT IN PROGRESS'][j],32,960,854,white,8,True,True)
        line(a,105,120,105+1710*ease(p/.7),120)
        tag(a,['GameEngine.cpp','run_loop.rs'][j],110,154)
    elif t<12:
        p=t-8
        a=cloud(min(1,p/1.6)) if p<1.75 else blank()
        if p>1:
            b=crop(base,642,358,1150-60*(p-1))
            b=cv.multiply(b,vign,scale=1/255)
            x=int(W*sat((p-1)/.75))
            a[:,:x]=b[:,:x]
            if x<W:line(a,x,0,x,H,orange,6)
        if p>.45:
            e=ease((p-.45)/.45)
            cv.rectangle(a,(102,849),(int(102+482*e),976),ink,-1)
            title(a,'LONE EAGLE',95,128,874,white,2,alpha=e)
            line(a,102,849,102,976,orange,9)
    elif t<16:
        p=t-12
        a=blank()
        grid(a,t)
        k=1+.18*(1-ease(p/.65))+.012*p
        b=cv.resize(base,None,fx=k,fy=k,interpolation=cv.INTER_LINEAR)
        x=int(685-165*ease(p/.55))
        y=(H-len(b))//2
        a[max(0,y):min(H,y+len(b)),x:min(W,x+b.shape[1])]=b[max(0,-y):min(len(b),H-y),:W-x]
        line(a,x-8,0,x-8,H,orange,3)
        tag(a,'RUST BUILD',74,235)
        for n,s in enumerate(['BACK','TO','BASE.']):
            e=ease((p-.125*n)/.4)
            title(a,s,166,70-80*(1-e),310+155*n,white if n<2 else orange,1,alpha=e)
    else:
        p=t-16
        a=crop(menu,925,815,1600+p*35)
        a=cv.addWeighted(cv.multiply(a,vign,scale=1/255),.26,blank(),.82,0)
        e=ease(p/.5)
        k=1+.34*(1-e)+.01*p
        title(a,'COMMAND & CONQUER',54,960,198,white,14,center=True)
        title(a,'GENERALS',325,960,444-136*k,white,5,center=True,k=k)
        title(a,'ZERO HOUR',112,960,615,orange,16,center=True)
        for side in [-1,1]:
            line(a,960+side*345,660,960+side*(345+315*e),660,orange,4)
        e=ease((p-.45)/.38)
        title(a,'RUST PORT IN DEVELOPMENT',32,960,791,white,7,True,True,alpha=e)
        title(a,'github.com/bernaferrari/CnC_Generals_Rust',34,960,879,white,1,True,True,alpha=e)
    for cut in [4,6,8,12,16]:
        if cut-.2<t<cut:
            x=int((t-cut+.2)*5*2180)-200
            cv.fillConvexPoly(a,np.int32([[x,0],[x+170,0],[x-60,H],[x-230,H]]),orange)
    g=grain[i*17%100:i*17%100+H,i*31%100:i*31%100+W]
    a=cv.addWeighted(a,1,cv.cvtColor(g,cv.COLOR_GRAY2BGR),.58,-5.8)
    return cv.convertScaleAbs(a,alpha=min(sat((t+.03)/.26),sat((21-t)/.68)))
if 'proof' in sys.argv:
    frames=[cv.resize(frame(i),(480,270),interpolation=cv.INTER_AREA) for i in (42,100,144,205,253,284,323,401,468,501,550,604)]
    cv.imwrite('/tmp/cncproof.jpg',np.vstack([np.hstack(frames[i:i+3]) for i in range(0,12,3)]))
else:
    proc=subprocess.Popen('ffmpeg -y -loglevel error -f rawvideo -pix_fmt bgr24 -s 1920x1080 -r 30 -i - -i score.wav -c:v libx264 -preset veryfast -crf 16 -pix_fmt yuv420p -c:a aac -b:a 256k -movflags +faststart Zero-Hour-Rust.mp4'.split(),stdin=subprocess.PIPE)
    for i in range(630):
        f=frame(i)
        if i==550:cv.imwrite('Cover.jpg',f,[cv.IMWRITE_JPEG_QUALITY,96])
        proc.stdin.write(f.tobytes())
    proc.stdin.close()
    sys.exit(proc.wait())
