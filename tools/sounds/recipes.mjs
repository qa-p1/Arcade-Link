// Sound recipes copied verbatim from the approved sound bench (bench.html, v2).
// Only two things differ: the audio context is passed in, and Math.random is
// replaced by a seeded PRNG so every render is byte-identical.
let ac, nbuf, fam = 'glass';
function mulberry32(a) {
  return function () {
    a |= 0; a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
let rnd = mulberry32(0xa2cade);
const Math_ = { random: () => rnd(), min: Math.min, max: Math.max };
export function bind(ctx) {
  ac = ctx; rnd = mulberry32(0xa2cade);
  const n = ac.sampleRate; nbuf = ac.createBuffer(1, n, n);
  const d = nbuf.getChannelData(0);
  for (let i = 0; i < n; i++) d[i] = Math_.random() * 2 - 1;
}
const V={glass:{t:'sine',o:0,d:.32,lp:9000,h:.2},soft:{t:'triangle',o:-12,d:.2,lp:1700,h:0},pluck:{t:'sawtooth',o:-12,d:.15,lp:2400,h:0,sw:1}};
const hz=m=>440*2**((m-69)/12);
function tone(b,m,t,len=1,g=.15){const f=V[fam],dec=f.d*len;
 const mk=(mul,gg)=>{const o=ac.createOscillator(),e=ac.createGain(),l=ac.createBiquadFilter();o.type=f.t;o.frequency.value=hz(m+f.o)*mul;l.type='lowpass';l.frequency.value=f.lp;
  if(f.sw){l.frequency.setValueAtTime(f.lp*2.5,t);l.frequency.exponentialRampToValueAtTime(300,t+dec)}
  e.gain.setValueAtTime(0,t);e.gain.linearRampToValueAtTime(gg,t+.004);e.gain.exponentialRampToValueAtTime(.0001,t+dec);
  o.connect(l);l.connect(e);e.connect(b);o.start(t);o.stop(t+dec+.03)};
 mk(1,g);if(f.h)mk(2.01,g*f.h)}
function sine(b,f,t,dec,g){const o=ac.createOscillator(),e=ac.createGain();o.frequency.value=f;e.gain.setValueAtTime(0,t);e.gain.linearRampToValueAtTime(g,t+.002);e.gain.exponentialRampToValueAtTime(.0001,t+dec);o.connect(e);e.connect(b);o.start(t);o.stop(t+dec+.02)}
function noise(b,t,len,g,f0,f1,type='bandpass',q=1.2){const s=ac.createBufferSource(),bp=ac.createBiquadFilter(),e=ac.createGain();s.buffer=nbuf;bp.type=type;bp.Q.value=q;bp.frequency.setValueAtTime(f0,t);bp.frequency.exponentialRampToValueAtTime(f1,t+len);
 e.gain.setValueAtTime(0,t);e.gain.linearRampToValueAtTime(g,t+Math.min(.01,len*.3));e.gain.exponentialRampToValueAtTime(.0001,t+len);s.connect(bp);bp.connect(e);e.connect(b);s.start(t,Math_.random()*.5);s.stop(t+len+.02)}
/* shelf building blocks */
const tock=(b,t,m,g)=>{noise(b,t,.05,g*4,hz(m),hz(m),'bandpass',9);sine(b,hz(m),t,.09,g*.7)};
const slap=(b,t,g,lp=2600)=>noise(b,t,.05,g,lp,lp*.6,'lowpass',.7);
const swish=(b,t,len,g,f0,f1)=>noise(b,t,len,g,f0,f1,'bandpass',2);
const clink=(b,t,m,g)=>{noise(b,t,.012,g*1.5,7000,7000,'highpass',.7);sine(b,hz(m),t,.18,g*.5);sine(b,hz(m)*2.76,t,.08,g*.25)};
const SH={
wood:{
 sshow:(b,t)=>{swish(b,t,.16,.05,500,1600);tock(b,t+.08,84,.05)},
 swake:(b,t)=>tock(b,t,89,.035),
 sdrop:(b,t)=>{tock(b,t,72,.14);tock(b,t+.045,79,.05)},
 sstack:(b,t)=>{tock(b,t,72,.12);tock(b,t+.06,77,.1);tock(b,t+.11,84,.06)},
 slift:(b,t)=>{tock(b,t,79,.08);tock(b,t+.04,84,.05)},
 sout:(b,t)=>{swish(b,t,.14,.06,1000,4000);tock(b,t+.02,84,.06)},
 sclear:(b,t)=>[84,79,77,72,68].forEach((m,i)=>tock(b,t+i*.05,m,.09-i*.012))},
paper:{
 sshow:(b,t)=>{swish(b,t,.2,.06,400,2400);tone(b,84,t+.1,.4,.04)},
 swake:(b,t)=>swish(b,t,.1,.035,1800,2600),
 sdrop:(b,t)=>{slap(b,t,.22);tone(b,77,t+.01,.35,.06)},
 sstack:(b,t)=>{slap(b,t,.18);slap(b,t+.07,.14,3200);tone(b,84,t+.08,.35,.05)},
 slift:(b,t)=>{swish(b,t,.09,.07,1500,4500);tone(b,84,t+.03,.25,.04)},
 sout:(b,t)=>{swish(b,t,.2,.07,1200,6000);tone(b,89,t+.08,.4,.04)},
 sclear:(b,t)=>[0,1,2].forEach(i=>swish(b,t+i*.06,.1,.07-i*.015,3000,900))},
magnet:{
 sshow:(b,t)=>{noise(b,t,.15,.03,3000,6000,'highpass',.7);clink(b,t+.08,96,.05)},
 swake:(b,t)=>clink(b,t,101,.025),
 sdrop:(b,t)=>{clink(b,t,89,.14);sine(b,hz(65),t,.12,.08)},
 sstack:(b,t)=>{clink(b,t,89,.12);clink(b,t+.05,94,.1)},
 slift:(b,t)=>{clink(b,t,96,.07);sine(b,hz(84),t+.02,.1,.04)},
 sout:(b,t)=>{noise(b,t,.16,.05,2000,8000,'bandpass',3);clink(b,t+.1,101,.05)},
 sclear:(b,t)=>[96,94,89,84].forEach((m,i)=>clink(b,t+i*.04,m,.09-i*.015))}};
const R={
open:(b,t)=>{noise(b,t,.14,.1,600,3000);tone(b,72,t+.03,.6,.1);tone(b,77,t+.07,.8,.12)},
close:(b,t)=>{noise(b,t,.12,.08,2500,500);tone(b,77,t,.6,.09);tone(b,72,t+.05,.6,.07)},
tick:(b,t,x)=>tone(b,x==null?89:77+[0,3,5,7,10,12][x],t,.15,.07),
nav:(b,t)=>tone(b,91,t,.12,.04),
select:(b,t)=>{tone(b,77,t,.9,.17);tone(b,84,t,.9,.11)},
sub:(b,t)=>{noise(b,t,.08,.05,1500,3000);tone(b,84,t,.5,.08);tone(b,89,t+.04,.5,.06)},
nope:(b,t)=>{tone(b,65,t,.35,.08);tone(b,65,t+.08,.35,.07)},
success:(b,t)=>{tone(b,80,t,.8,.12);tone(b,84,t+.06,.8,.12);tone(b,89,t+.12,1.2,.14)},
error:(b,t)=>{tone(b,68,t,.9,.16);tone(b,65,t+.09,1.2,.15)},
none:(b,t)=>tone(b,65,t,.6,.08),
pop:(b,t)=>tone(b,84,t,.35,.08),
dip:(b,t)=>tone(b,80,t,.3,.06),
arm:(b,t)=>{noise(b,t,.07,.04,2000,5000);tone(b,89,t+.02,.25,.05)},
capture:(b,t)=>{noise(b,t,.05,.22,4000,4000);tone(b,84,t+.03,.5,.1)},
detect:(b,t)=>{tone(b,84,t,.5,.08);tone(b,87,t+.07,.6,.08)},
go:(b,t)=>{tone(b,72,t,.5,.08);tone(b,77,t+.04,.6,.09)},
undo:(b,t)=>{tone(b,84,t,.5,.08);tone(b,77,t+.05,.6,.08)},
copy:(b,t)=>tone(b,87,t,.3,.05),
synced:(b,t)=>{tone(b,84,t,.7,.08);tone(b,89,t+.08,1,.08)},
received:(b,t)=>{tone(b,89,t,.7,.09);tone(b,84,t+.08,1,.09)},
pin:(b,t)=>{tone(b,80,t,.4,.08);tone(b,87,t,.3,.05)},
del:(b,t)=>{noise(b,t,.08,.06,3000,800);tone(b,68,t,.3,.06)},
paired:(b,t)=>{noise(b,t,.3,.06,400,4000);[77,80,84,89].forEach((m,i)=>tone(b,m,t+.05+i*.07,2.2,.11));tone(b,65,t+.05,2.6,.07)},
switch:(b,t,x)=>tone(b,x===false?77:84,t,.15,.07),
sweep:(b,t)=>{noise(b,t,.25,.1,3000,300);tone(b,72,t+.05,.6,.06)},
snip:(b,t)=>{noise(b,t,.04,.2,2000,2000);tone(b,68,t+.02,.5,.11)},
notify:(b,t)=>{tone(b,84,t,.6,.08);tone(b,89,t+.1,.8,.08)}};
export { R, SH };
