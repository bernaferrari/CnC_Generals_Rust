import numpy as np
from scipy.signal import butter,sosfilt
from scipy.io.wavfile import write
sr=48000
mix=np.zeros((sr*21,2))
rng=np.random.default_rng(37)
pi=np.pi
def note(start,length,hz,kind,vol,pan=0):
    t=np.arange(round(sr*length))/sr
    noise=rng.normal(size=len(t))
    def filt(f):return sosfilt(butter(2,f,fs=sr,output='sos'),noise)
    phase=t*hz*2*pi
    if kind=='kick':
        s=np.sin(phase+34*(1-np.exp(-38*t)))*np.exp(-7*t)+.25*noise*np.exp(-170*t)
    if kind=='snare':
        s=(filt(5900)-filt(1050)+.55*np.sin(phase))*np.exp(-13*t)
    if kind=='tick':s=(noise-filt(9000))*np.exp(-65*t)
    if kind=='pad':
        s=sum(np.sin(phase*k+t*d)*k**-1.3 for k in range(1,8) for d in [-2.6,2.6])*.5*np.sin(pi*t/length)**.65
    if kind=='pulse':
        s=np.tanh(1.6*np.sin(phase)+.45*np.sin(phase*2)+.35*np.sin(phase*3.01))*np.exp(-5*t)
    if kind=='bell':
        s=sum(np.sin(phase*k)*a for k,a in [(1,1),(2.002,.45),(3.98,.17),(6.7,.08)])*np.exp(-3.8*t)
    if kind=='rush':s=(filt(1600)-filt(180))*np.exp(-3.7*(length-t))
    if kind=='hit':s=(filt(900)*2+np.sin(phase+27*(1-np.exp(-6*t))))*np.exp(-1.85*t)
    s*=np.minimum(1,t*500)*np.clip((length-t)*30,0,1)*vol
    i=round(start*sr)
    n=min(len(s),len(mix)-i)
    mix[i:i+n]+=s[:n,None]*np.sqrt([1-pan,1+pan])
for bar,root in enumerate([36.71,36.71,36.71,30.87,36.71,43.65,32.7,30.87,36.71,36.71]):
    b=bar*2
    for k,p in [(2,-.55),(3,.55),(4,.2)]:note(b,3.2,root*k,'pad',.105,p)
    if bar in [0,2,4,6,8]:note(b,2,root,'hit',.49)
    if bar<8:
        for j in range(8):
            note(b+j*.25,.42,root*[2,2,3,2,2,4,3,2][j],'pulse',(.08 if bar<2 else .24)*[1,.4,.6,.9,.5,.8,.65,.4][j])
            note(b+j*.25,.12,0,'tick',.04 if j%2 else .018,(-1)**j*.55)
        for j in ([0,1.5] if bar<2 else [0,.75,1.5]):note(b+j,.48,49,'kick',.58)
        if bar>=2:note(b+1,.55,174,'snare',.31)
    for j,h in enumerate(([293.66,440,587.33,659.25] if bar%2==0 else [523.25,440,329.63,293.66])):
        if bar==9 or (bar<2 and j%2):continue
        for r in range(4):note(b+j*.5+r*.375,1.3,h,'bell',.12*.43**r,(-1)**r*.55)
for b in [1,4,6,8,10,12,16]:note(b-1,1,0,'rush',.46)
for dt in [.071,.117,.177]:
    i=round(sr*dt)
    mix[i:]+=mix[:-i,::-1]*.115
mix*=np.clip((21-np.arange(len(mix))/sr)/1.65,0,1)[:,None]
write('score.wav',sr,(np.tanh(mix*1.33)*29000).astype('int16'))
