const scene=document.getElementById('scene'),ctx=scene.getContext('2d'),bubble=document.getElementById('speech');
const camera={yaw:.42,x:0,y:4,zoom:1},keys=new Set(),pointers=new Map(),reduce=matchMedia('(prefers-reduced-motion: reduce)');
let W,H,dpr,sky,mode='orbit',speaking=true,frame=0,lastTime=0,walkTime=0,wakeTimer=0;
const clamp=(v,a,b)=>Math.max(a,Math.min(b,v));
const scale=()=>clamp(Math.min(W/335,H/150),3.45,5.4)*camera.zoom;
function makeSky(){sky=surface(W,H);const c=sky.getContext('2d');
  const wash=c.createLinearGradient(0,0,0,H);wash.addColorStop(0,'#a7d9ed');wash.addColorStop(.64,'#d9eff4');wash.addColorStop(1,'#c6e6ed');rect(c,0,0,W,H,wash);
  const clouds=[[.08,.18,.95],[.42,.09,.7],[.81,.17,1.25],[.98,.37,.8],[.16,.65,.8],[.67,.74,.75]];
  for(const [x,y,k] of clouds){c.save();c.translate(x*W,y*H);c.scale(k,k*.8);c.beginPath();c.moveTo(-85,5);c.bezierCurveTo(-77,-1,-64,1,-56,-4);c.bezierCurveTo(-50,-16,-36,-15,-30,-13);c.bezierCurveTo(-19,-33,7,-31,17,-15);c.bezierCurveTo(27,-21,43,-16,48,-7);c.bezierCurveTo(59,-8,66,-1,79,1);c.bezierCurveTo(69,7,-48,11,-85,5);c.fillStyle='#f8fcf5a8';c.fill();c.restore()}sky=frozen(sky)}
function resize(){W=scene.clientWidth;H=scene.clientHeight;dpr=Math.min(devicePixelRatio||1,2.5);scene.width=Math.round(W*dpr);scene.height=Math.round(H*dpr);makeSky();invalidate()}
function home(){Object.assign(camera,{yaw:.42,x:0,y:W<600?10:-5,zoom:W<600?1.06:1.1});invalidate()}
function pan(dx,dy){const u=dx/scale(),v=dy/(scale()*.49),co=Math.cos(camera.yaw),si=Math.sin(camera.yaw);
  camera.x=clamp(camera.x-u*co-v*si,-164,164);camera.y=clamp(camera.y+u*si-v*co,-108,105)}
function zoom(f){camera.zoom=clamp(camera.zoom*f,.28,2.6);invalidate()}
function setMode(value){mode=value;for(const id of ['pan','orbit'])document.getElementById(id).setAttribute('aria-pressed',id===value)}
function toggleSpeech(){speaking=!speaking;document.getElementById('talk').setAttribute('aria-pressed',speaking);invalidate()}
function updateWalk(seconds){const a=residents[1],cycle=seconds%48;const progress=cycle<5?0:cycle<21?(cycle-5)/16:cycle<29?1:cycle<45?1-(cycle-29)/16:0;
  a.x=31+progress*11;a.y=26-progress*41;const place=progress>.97?'Workshop':'Plaza';
  if(a.place!==place){a.place=place;describe()}}
function describe(){document.getElementById('residents').textContent='Fictional public presence. '+residents.map(a=>a.name+', Type '+String.fromCharCode(65+a.type)+', '+(a.paused?'paused':'awake')+', '+a.place).join('. ')+'. Wren is asleep and absent. Tavi says: '+residents[0].say}
function render(time){frame=0;const previousTime=lastTime,dt=lastTime?clamp((time-lastTime)/1000,0,.06):0;lastTime=time;
  const dir=(positive,negative)=>Number(keys.has(positive))-Number(keys.has(negative));
  camera.yaw+=dir('e','q')*dt*1.5;const dx=dir('arrowright','arrowleft'),dy=dir('arrowdown','arrowup');
  if(dx||dy)pan(dx*dt*320,dy*dt*320);
  if(!reduce.matches&&previousTime)walkTime+=Math.max(0,(time-previousTime)/1000);updateWalk(walkTime);
  ctx.setTransform(dpr,0,0,dpr,0,0);ctx.drawImage(sky,0,0);ctx.lineJoin='round';ctx.lineCap='round';
  const P=renderWorld(ctx,camera,W,H,scale()),speaker=residents[0];const [x,y]=P(speaker.x,speaker.y,agentSize[speaker.type][1]/.872);
  // Test the sightline to the head against the neighborhood's solid facades.
  const blocked=structures.some(b=>{const vx=Math.sin(camera.yaw),vy=Math.cos(camera.yaw),height=26;let lo=0,hi=(b.h+b.r-height)*.49/.872;
    for(const [p,v,center,r] of [[speaker.x,vx,b.x,b.w/2],[speaker.y,vy,b.y,b.d/2]]){if(Math.abs(v)<1e-7){if(Math.abs(p-center)>r)return false;continue}const t1=(center-r-p)/v,t2=(center+r-p)/v;lo=Math.max(lo,Math.min(t1,t2));hi=Math.min(hi,Math.max(t1,t2))}return lo<hi});
  bubble.hidden=!speaking||blocked||x<75||x>W-75||y<40||y>H-12;if(!bubble.hidden){const center=clamp(x+28,84,W-84);bubble.style.transform='translate('+center+'px,'+(y-4)+'px) translate(-50%,-100%)';bubble.style.setProperty('--tip','calc(50% + '+(x-center-4)+'px)')}
  const phase=walkTime%48,walking=(phase>=5&&phase<21)||(phase>=29&&phase<45);
  if(keys.size||(!reduce.matches&&walking))invalidate();
  else if(!reduce.matches){const until=phase<5?5-phase:phase<29?29-phase:53-phase;wakeTimer=setTimeout(invalidate,until*1000+2)}
}
function invalidate(){clearTimeout(wakeTimer);if(!frame)frame=requestAnimationFrame(render)}
const keyMotion=['q','e','arrowleft','arrowright','arrowup','arrowdown'];
window.addEventListener('keydown',e=>{if(e.altKey||e.ctrlKey||e.metaKey)return;const k=e.key.toLowerCase();
  if(keyMotion.includes(k)){e.preventDefault();if(!keys.has(k)){if(k==='q'||k==='e')camera.yaw+=(k==='q'?-1:1)*.012;keys.add(k)}invalidate()}
  else if(['+','=','-','home','b'].includes(k)){e.preventDefault();if(k==='home')home();else if(k==='b'){if(!e.repeat)toggleSpeech()}else zoom(k==='-'?.89:1/.89)}});
window.addEventListener('keyup',e=>keys.delete(e.key.toLowerCase()));window.addEventListener('blur',()=>{keys.clear();pointers.clear()});
scene.addEventListener('pointerdown',e=>{if(e.button!==0&&e.button!==1)return;scene.focus({preventScroll:true});scene.setPointerCapture(e.pointerId);pointers.set(e.pointerId,{x:e.clientX,y:e.clientY,pan:mode==='pan'||e.shiftKey||e.button===1})});
function drag(e){const p=pointers.get(e.pointerId);if(!p)return;const dx=e.clientX-p.x,dy=e.clientY-p.y;
  if(pointers.size===2){const other=[...pointers.values()].find(v=>v!==p),old=Math.hypot(p.x-other.x,p.y-other.y),dist=Math.hypot(e.clientX-other.x,e.clientY-other.y);if(old>4&&dist>4)zoom(dist/old);pan(dx/2,dy/2)}
  else if(p.pan||e.shiftKey)pan(dx,dy);else camera.yaw+=dx*.006;
  p.x=e.clientX;p.y=e.clientY;invalidate()}
scene.addEventListener('pointermove',drag);scene.addEventListener('pointerup',e=>{drag(e);pointers.delete(e.pointerId)});
for(const event of ['pointercancel','lostpointercapture'])scene.addEventListener(event,e=>pointers.delete(e.pointerId));
scene.addEventListener('wheel',e=>{if(e.ctrlKey)return;e.preventDefault();zoom(Math.exp(-clamp(e.deltaY*[1,16,H][e.deltaMode],-300,300)*.0015))},{passive:false});
for(const [id,fn] of Object.entries({orbit:()=>setMode('orbit'),pan:()=>setMode('pan'),more:()=>zoom(1.2),less:()=>zoom(1/1.2),home,talk:toggleSpeech}))document.getElementById(id).onclick=fn;
bubble.textContent=residents[0].say;describe();reduce.addEventListener('change',()=>{lastTime=0;invalidate()});window.addEventListener('resize',resize);resize();home();
