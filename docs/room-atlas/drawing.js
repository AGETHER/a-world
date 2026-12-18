// All artwork is drawn locally. Geometry uses horizontal x/y and vertical z in street units.
const ink='#394443', cream='#fff0cd', slate='#52686c', brass='#dfaa63', tau=Math.PI*2;
function polygon(c,points,fill,edge=ink,width=1){c.beginPath();points.forEach(([x,y],i)=>i?c.lineTo(x,y):c.moveTo(x,y));c.closePath();c.fillStyle=fill;c.fill();if(edge){c.strokeStyle=edge;c.lineWidth=width;c.stroke()}}
function stroke(c,points,col=ink,width=1){c.beginPath();points.forEach(([x,y],i)=>i?c.lineTo(x,y):c.moveTo(x,y));c.strokeStyle=col;c.lineWidth=width;c.stroke()}
function oval(c,x,y,rx,ry,fill,edge=null,width=.7){c.beginPath();c.ellipse(x,y,rx,ry,0,0,tau);c.fillStyle=fill;c.fill();if(edge){c.strokeStyle=edge;c.lineWidth=width;c.stroke()}}
function rect(c,x,y,w,h,fill,edge=null,line=.65){c.fillStyle=fill;c.fillRect(x,y,w,h);if(edge){c.strokeStyle=edge;c.lineWidth=line;c.strokeRect(x,y,w,h)}}
function random(seed){return ()=>{seed=(Math.imul(1664525,seed)+1013904223)>>>0;return seed/4294967296}}
function surface(width,height){
  if(typeof OffscreenCanvas==='function')return new OffscreenCanvas(width,height);
  const a=document.createElement('canvas');a.width=width;a.height=height;return a;
}
function frozen(a){return a.transferToImageBitmap?a.transferToImageBitmap():a}
function texture(w,h,paint,density=4){
  const a=surface(Math.ceil(w*density),Math.ceil(h*density)),c=a.getContext('2d');
  c.scale(a.width/w,a.height/h);c.lineJoin='round';c.lineCap='round';paint(c);return frozen(a);
}
function resample(pic,w,h){
  const a=surface(w,h),c=a.getContext('2d');c.imageSmoothingQuality='high';
  c.drawImage(pic,0,0,w,h);return frozen(a);
}
const wallLevels=new WeakMap(),spriteLevels=new WeakMap();
function reduced(pic,level,cache,columnsOnly=false){
  let levels=cache.get(pic);if(!levels)cache.set(pic,levels=[pic]);
  while(levels.length<=level){const prev=levels.at(-1);
    levels.push(resample(prev,Math.max(1,Math.ceil(prev.width/2)),columnsOnly?prev.height:Math.max(1,Math.ceil(prev.height/2))))}
  return levels[level];
}
const colors={library:['#e8bb7d','#527d7a','#386163','#d28b65'],workshop:['#e7af88','#b85f42','#944d3c','#54827d'],sage:['#e3ce99','#718b76','#546d60','#8fa69b'],rose:['#de9a8a','#626f85','#465567','#a8b696'],blue:['#a6c6c1','#c58864','#a46d4d','#567c81']};
function windowArt(c,x,y,w,h,kind){
  rect(c,x-1,y-1,w+2,h+2,'#f8ddad',ink);rect(c,x,y,w,h,'#52676b',ink);
  if(kind==='library'){for(let row=0;row<2;row++){for(let i=0;i<6;i++){let bh=2+(i*3+row)%4;rect(c,x+1+i*(w-2)/6,y+h*(row+1)/2-bh-1,(w-3)/6-.3,bh,['#ddad72','#aa7666','#aeb6a1','#c6ad80'][i%4])}rect(c,x,y+h*(row+1)/2-1,w,.8,'#9e7654')}}
  else if(kind==='workshop'){rect(c,x+.5,y+.5,w-1,h-1,'#809698');for(let i=0;i<4;i++){const u=x+1+i*(w-2)/4;rect(c,u,y+h*.61,(w-3)/4,h*.35,['#b38b6a','#c8ab6e','#98756b','#a5b6a4'][i],ink,.28)}
    const u=x+w*.33,v=y+h*.38,r=Math.min(h,w)*.22;oval(c,u,v,r,r,'#d1b278',ink,.5);oval(c,u,v,r*.66,r*.66,'#768580',ink,.35);stroke(c,[[u-r,v],[u+r,v]],ink,.45);stroke(c,[[u,v-r],[u,v+r]],ink,.45)}
  else{polygon(c,[[x+1,y+1],[x+w-1,y+1],[x+1,y+h*.7]],'#a9c7bc',null);stroke(c,[[x+2,y+h*.55],[x+w*.65,y+2]],'#e2e5cc',.5)}
  rect(c,x+w*.46,y,1,h,'#e6c69c');rect(c,x,y+h*.44,w,1,'#e6c69c');rect(c,x-2,y+h,w+4,1.7,'#efc897',ink);
}
function facade(w,h,kind,front,side){
  const [wall,roof,shadow,trim]=colors[kind],civic=kind==='library'||kind==='workshop';
  return texture(w,h,c=>{rect(c,0,0,w,h,wall);const rnd=random(321+side);
    for(let j=3;j<h;j+=3.4){for(let x=-4+(j%2)*3;x<w;x+=8){if(rnd()>.56)rect(c,x,j,5+rnd()*2,.55,'#8963483a')}}
    rect(c,0,h-3,w,3,'#ac997e',ink);rect(c,0,0,w,2.1,cream,ink);
    for(const x of [0,w-2.4]){rect(c,x,0,2.4,h-3,'#f3d9b0',ink);for(let y=4;y<h-3;y+=5)rect(c,x,y,2.4,.5,'#ad937a')}
    const door=front?w*.5:-30, n=front?2:Math.max(2,Math.floor(w/17));
    for(let i=0;i<n;i++){const cx=front?w*(i?.78:.22):w*(i+.5)/n;const ww=front?w*.26:Math.min(w/n-5,12);
      windowArt(c,cx-ww/2,h*.39,ww,h*.39,kind);
      if(!civic){for(const x of [cx-ww/2-2.7,cx+ww/2+.2]){rect(c,x,h*.39,2.4,h*.38,trim,ink);for(let j=0;j<4;j++)rect(c,x+.4,h*.41+j*2,1.5,.4,cream)}}
    }
    if(front){rect(c,door-4.5,h*.38,9,h*.62,cream,ink);rect(c,door-3.4,h*.43,6.8,h*.57,trim,ink);rect(c,door-2.5,h*.47,5,5,'#58777c',ink);rect(c,door-2.5,h*.73,5,h*.18,trim,ink);oval(c,door+2,h*.69,.55,.55,brass);
      if(civic){rect(c,4,4,w-8,7.5,kind==='library'?'#335d59':'#754b42',ink);rect(c,5,5,w-10,5.5,kind==='library'?'#335d59':'#754b42','#e6c899',.35);
        c.fillStyle=cream;c.font='bold 4.8px Georgia';c.textAlign='center';c.fillText(kind.toUpperCase(),w/2,9.5);
        for(const x of [7,w-7])oval(c,x,7.8,.65,.65,brass)}
      else{rect(c,door-2,4,4,4,cream,ink);polygon(c,[[door,4.6],[door+1.2,6],[door,7.4],[door-1.2,6]],trim,null)}}
    if(!civic){for(let i=0;i<n;i++){const cx=front?w*(i?.78:.22):w*(i+.5)/n,ww=front?w*.26:Math.min(w/n-5,12);
      rect(c,cx-ww*.54,h*.8,ww*1.08,1.9,'#b17a61',ink);for(let j=0;j<9;j++){const u=cx-ww*.5+j*ww/9;oval(c,u+.7,h*.78,.9,1.1,'#6e8b65');if(j%2===0)oval(c,u+.5,h*.76,.65,.68,j%3?'#e9ae89':'#f4d172')}}}
    if(!front&&kind==='workshop'){for(let x=4;x<w-1;x+=8){rect(c,x,4,5,5,'#647b76',ink);for(let j=1;j<5;j++)rect(c,x+.4,4+j,4,.3,cream)}}
  });
}
function roofArt(w,d,kind){
  const [,roof,shadow]=colors[kind];return texture(w,d,c=>{rect(c,0,0,w,d,roof);const rnd=random(15);
    for(let y=0,row=0;y<d;y+=3.3,row++){for(let x=-(row%2)*3.5;x<w;x+=7){rect(c,x+.45,y+.4,6.25,2.5,rnd()>.6?'#fff1c622':'#292f3617');stroke(c,[[x,y],[x,y+2.5],[x+.9,y+3.1],[x+6.2,y+3.1],[x+7,y+2.6]],shadow,.45)}}
    if(kind==='workshop'){for(const x of [w*.24,w*.55]){rect(c,x,3,w*.18,d*.64,'#c2d8d3',ink,.9);rect(c,x+.8,4,w*.18-1.6,d*.64-2,'#80a3a5');stroke(c,[[x+2,d*.55],[x+w*.11,5]],'#e3e8d6',1);rect(c,x+w*.085,3,.8,d*.64,cream)}}
  });
}
const structures=[
  [-63,-42,72,42,40,20,'library'],[37,-57,65,40,36,19,'workshop'],
  [-132,9,41,36,33,21,'rose'],[111,-35,43,34,39,19,'blue'],[118,40,39,32,31,19,'sage']
].map(([x,y,w,d,h,r,kind])=>({x,y,w,d,h,r,kind,walls:[facade(w,h,kind,true,0),facade(w,h,kind,false,1),facade(d,h,kind,false,2),facade(d,h,kind,false,3)],roof:roofArt(w+4,d/2+2,kind)}));
const pw=328,ph=213;
const ground=texture(pw,ph,c=>{const rnd=random(126);c.translate(164,108);rect(c,-164,-108,pw,ph,'#a4ad77');
  for(let j=0;j<40;j++){const x=rnd()*pw-164,y=rnd()*ph-108;for(let i=0;i<12;i++){const u=x+(rnd()-.5)*13,v=y+(rnd()-.5)*6;oval(c,u,v,1.1,.65,'#91a16d');if(i%3===0)oval(c,u,v-.35,.48,.42,'#f0dba3')}}
  for(let i=0;i<4400;i++){const x=rnd()*pw-164,y=rnd()*ph-108;stroke(c,[[x,y],[x+.5,y-1],[x+.9,y]],i%3?'#7e975f':'#cad09a',.35)}
  function pave(x,y,w,h,brick){c.save();c.beginPath();c.rect(x,y,w,h);c.clip();rect(c,x,y,w,h,brick?'#cba188':'#dbc8a8');
    for(let j=0;j<h+4;j+=brick?2.8:7){const height=brick?2.8:7,width=brick?5.8:10;for(let i=-width+((Math.round(j/height)%2)*width/2);i<w;i+=width){rect(c,x+i+.25,y+j+.25,width-.45,height-.45,brick?['#deb79b','#cda68e','#d3b095'][Math.floor(rnd()*3)]:['#ebd9b8','#e3d0af','#ead6b9'][Math.floor(rnd()*3)])}}
    c.restore();c.strokeStyle='#9c907a';c.lineWidth=.7;c.strokeRect(x,y,w,h)}
  pave(-163,-24,326,75,false);pave(-164,-15,328,12,true);pave(-164,39,328,11,true);pave(-115,-103,14,205,true);pave(78,-104,14,207,true);
  pave(-83,51,160,31,false);pave(-20,-102,15,95,true);
  for(const b of structures){pave(b.x-b.w/2-3,b.y-b.d/2-3,b.w+6,b.d+10,false);pave(b.x-5,b.y+b.d/2,10,Math.max(7,Math.min(39,42-b.y-b.d/2)),false)}
  for(let i=0;i<96;i++){const a=tau*i/96;oval(c,-10+Math.cos(a)*26,13+Math.sin(a)*24,1.7,1.2,'#9e9e83')}
  for(const b of structures)polygon(c,[[b.x-b.w/2,b.y-b.d/2],[b.x+b.w/2+6,b.y-b.d/2+5],[b.x+b.w/2+8,b.y+b.d/2+7],[b.x-b.w/2+5,b.y+b.d/2+6]],'#62594230',null);
},3);
const scenery=[];
function add(x,y,w,d,paint){scenery.push({x,y,w,d,paint})}
// Compare solids on the same projected ray. Independent center/edge comparisons
// are not transitive for a wide facade beside a small object.
function visibleOrder(items,co,si,P,W,H,s){
  const nodes=[];
  for(const item of items){
    const [u,v]=P(item.x,item.y),bill=item.billboard||0;
    const hw=bill?bill/2:(Math.abs(co)*item.w+Math.abs(si)*item.d)/2;
    const hd=bill?0:(Math.abs(si)*item.w+Math.abs(co)*item.d)/2;
    if(u+(hw+3)*s<0||u-(hw+3)*s>W||v+(hd*.49+4)*s<0||v-(hd*.49+(item.height||32)+4)*s>H)continue;
    const center=co*item.x-si*item.y,depth=si*item.x+co*item.y,cuts=[-hw,hw];
    // A broad crown can straddle the corner of a building even if its trunk is
    // outside. Split at the actual intersections of its upright plane and the lot.
    if(bill)for(const b of items){if(!b.solid||Math.abs(item.x-b.x)>b.w/2+hw||Math.abs(item.y-b.y)>b.d/2+hw)continue;
      let from=-hw,to=hw;
      for(const [offset,dir,radius] of [[item.x-b.x,co,b.w/2],[item.y-b.y,-si,b.d/2]]){
        if(Math.abs(dir)<1e-9){if(Math.abs(offset)>radius)to=-Infinity;continue}
        const a=(-radius-offset)/dir,z=(radius-offset)/dir;
        from=Math.max(from,Math.min(a,z));to=Math.min(to,Math.max(a,z));
      }
      if(to>from){cuts.push(from,to)}
    }
    cuts.sort((a,b)=>a-b);
    for(let k=1;k<cuts.length;k++){const lo=cuts[k-1],hi=cuts[k];if(hi-lo<1e-7)continue;
      nodes.push({item,center:center+(lo+hi)/2,depth,hw:(hi-lo)/2,hd,clip:cuts.length>2?[u+lo*s,u+hi*s]:null,after:[],incoming:0})}

  }
  nodes.sort((a,b)=>a.depth-b.depth);
  function nearFar(n,ray){
    if(n.item.billboard)return [n.depth,n.depth];
    let lo=-Infinity,hi=Infinity;
    const du=ray-n.center;
    for(const [offset,dir,half] of [[co*du,si,n.item.w/2],[-si*du,co,n.item.d/2]]){
      if(Math.abs(dir)<1e-10)continue;
      const a=(-half-offset)/dir,b=(half-offset)/dir;
      lo=Math.max(lo,Math.min(a,b));hi=Math.min(hi,Math.max(a,b));
    }
    return [n.depth+lo,n.depth+hi];
  }
  for(let i=0;i<nodes.length;i++)for(let j=i+1;j<nodes.length;j++){
    const a=nodes[i],b=nodes[j],left=Math.max(a.center-a.hw,b.center-b.hw),right=Math.min(a.center+a.hw,b.center+b.hw);
    if(right-left<1e-5)continue;
    let back=a,front=b;
    if(a.depth+a.hd>b.depth-b.hd){const ray=(left+right)/2,A=nearFar(a,ray),B=nearFar(b,ray);
      if(B[1]<A[0]||(b.item.billboard&&a.item.solid&&B[0]<=A[1])){back=b;front=a}}
    back.after.push(front);front.incoming++;
  }
  const order=[];
  while(order.length<nodes.length){const n=nodes.find(o=>!o.done&&!o.incoming)||nodes.find(o=>!o.done);
    n.done=true;order.push(n);for(const nearer of n.after)nearer.incoming--}
  return order;
}
let sceneItems;
function renderWorld(c,cam,W,H,s){
  const co=Math.cos(cam.yaw),si=Math.sin(cam.yaw),pitch=.49,lift=Math.sqrt(1-pitch*pitch);
  const depth=(x,y)=>si*(x-cam.x)+co*(y-cam.y);
  const P=(x,y,z=0)=>[W/2+s*((x-cam.x)*co-(y-cam.y)*si),H*.55+s*(depth(x,y)*pitch-z*lift)];
  const face=(pts,col,edge=ink,lw=.42)=>polygon(c,pts.map(p=>P(...p)),col,edge,Math.max(.65,s*lw));
  const line=(pts,col=ink,lw=.5)=>stroke(c,pts.map(p=>P(...p)),col,Math.max(.5,s*lw));
  function plane(pic,a,b,d,wall=false){
    const A=P(...a),B=P(...b),D=P(...d);c.save();c.transform((B[0]-A[0])/pic.width,(B[1]-A[1])/pic.width,(D[0]-A[0])/pic.height,(D[1]-A[1])/pic.height,...A);
    // A grazing facade compresses book spines and mullions horizontally. Blend
    // adjacent prefiltered widths so texture detail changes continuously with yaw.
    const lod=wall?Math.min(6,Math.max(0,Math.log2(pic.width/Math.max(1,Math.abs(B[0]-A[0])*dpr)))):0;
    const level=Math.floor(lod),blend=lod-level;
    c.drawImage(level?reduced(pic,level,wallLevels,true):pic,0,0,pic.width,pic.height);
    if(blend>.002){c.globalAlpha=blend;c.drawImage(reduced(pic,level+1,wallLevels,true),0,0,pic.width,pic.height)}
    c.restore();
  }
  function box(x,y,z,w,d,h,top,light,dark=light){const a=x-w/2,b=x+w/2,f=y+d/2,k=y-d/2,t=z+h;
    const sideY=co>=0?f:k,sideX=si>=0?b:a;if(Math.abs(co)*w*s>.02)face([[a,sideY,z],[b,sideY,z],[b,sideY,t],[a,sideY,t]],light);
    if(Math.abs(si)*d*s>.02)face([[sideX,k,z],[sideX,f,z],[sideX,f,t],[sideX,k,t]],dark);if(top)face([[a,k,t],[b,k,t],[b,f,t],[a,f,t]],top)}
  function ring(x,y,z,r,n=40){return Array.from({length:n},(_,i)=>[x+r*Math.cos(i*tau/n),y+r*Math.sin(i*tau/n),z])}
  function disk(x,y,z,r,h,col,side){
    const [u,v]=P(x,y,z),rx=r*s,ry=rx*pitch,top=v-h*s*lift;
    c.beginPath();c.moveTo(u-rx,top);c.lineTo(u-rx,v);c.ellipse(u,v,rx,ry,0,Math.PI,0,true);c.lineTo(u+rx,top);c.closePath();
    c.fillStyle=side;c.fill();c.strokeStyle=ink;c.lineWidth=Math.max(.65,s*.42);c.stroke();oval(c,u,top,rx,ry,col,ink,c.lineWidth);
  }
  function sprite(pic,x,y,z,w,h,baseline=1){const [u,v]=P(x,y,z);const level=Math.max(0,Math.min(5,Math.floor(Math.log2(pic.height/(h*s*dpr)))));c.drawImage(reduced(pic,level,spriteLevels),u-w*s/2,v-h*s*baseline,w*s,h*s)}
  function building(b){const {x,y,w,d,h,r,kind}=b,[wall,roof,shade,trim]=colors[kind],a=x-w/2,k=y-d/2;
    const fy=co>=0?y+d/2:k,sx=si>=0?x+w/2:a,front=co>=0;
    if(!front)b.porch?.(c,env);
    if(Math.abs(co)*w*s>.02)plane(b.walls[front?0:1], [front?a:x+w/2,fy,h],[front?x+w/2:a,fy,h],[front?a:x+w/2,fy,0],true);
    if(Math.abs(si)*d*s>.02)plane(b.walls[si>=0?2:3],[sx,si>=0?y+d/2:k,h],[sx,si>=0?k:y+d/2,h],[sx,si>=0?y+d/2:k,0],true);
    if(Math.abs(si)*d*s>.02){face([[sx,k,h],[sx,y,h+r],[sx,y+d/2,h]],wall);const gable=P(sx,y,h+r*.4);
    const gWidth=Math.abs(si);c.save();c.translate(...gable);c.scale(s*gWidth,s);
    if(kind==='workshop'){for(let i=0;i<8;i++){c.rotate(tau/8);rect(c,-.65,-5.2,1.3,2.2,trim,ink,.25)}oval(c,0,0,4,4,trim,ink,.45);oval(c,0,0,2,2,wall,ink,.45)}
    else if(kind==='library'){path(c,'M -6 -2 Q -3 -3 0 -1 Q 3 -3 6 -2 L 6 2 Q 2 1 0 3 Q -3 1 -6 2 Z',cream,ink,.5);stroke(c,[[0,-1],[0,2]],ink,.4)}
    else{oval(c,0,0,2.6,2.6,cream,ink,.5);oval(c,0,0,1.7,1.7,trim);stroke(c,[[-1.6,0],[1.6,0]],cream,.4)}c.restore()}
    if(front)b.porch?.(c,env);
    const rw=w/2+2,rd=d/2+2;
    for(const sign of (front?[-1,1]:[1,-1])){const A=[x-rw,y,h+r],B=[x+rw,y,h+r],D=[x-rw,y+sign*rd,h-.5],C=[x+rw,y+sign*rd,h-.5];
      if(pitch*rd+sign*co*lift*(r+.5)>0){plane(b.roof,A,B,D);line([A,B,C,D,A],ink,.62);line([D,C],cream,.45)}}
    line([[x-rw,y,h+r+.4],[x+rw,y,h+r+.4]],shade,1);
    if(kind==='library'){box(x,y,h+r-2,14,12,10,'#ddc69f','#f7dfa9','#cea573');const [u,v]=P(x,front?y+6:y-6,h+r+3);
      if(Math.abs(co)>.00001){c.save();c.translate(u,v);c.scale(s*Math.abs(co),s);oval(c,0,0,3.3,3.6,cream,ink,.5);stroke(c,[[0,-2.5],[0,0],[1.8,.7]],ink,.55);c.restore()}
      const cap=[[x-9,y-8],[x+9,y-8],[x+9,y+8],[x-9,y+8]];for(let i=0;i<4;i++){const p=cap[i],q=cap[(i+1)%4];const triangle=[[...p,h+r+8],[...q,h+r+8],[x,y,h+r+20]];
        const [A,B,C]=triangle.map(v=>P(...v));if((B[0]-A[0])*(C[1]-A[1])>(B[1]-A[1])*(C[0]-A[0]))face(triangle,i%2?shade:roof)}line([[x,y,h+r+20],[x,y,h+r+23]],ink,.6)}
    else{box(x+w*.27,y,h+r-3,4,5,9,'#a9816b','#c5977d','#b38370');box(x+w*.27,y,h+r+6,5.5,6.5,1.5,'#685f55','#ca977b')}

  }
  box(0,-1.5,-5,pw,ph,5,null,'#c0a78b','#aa9684');
  const edgeY=co>=0?105:-108,edgeX=si>=0?164:-164;if(Math.abs(co)>.00001)for(let x=-158;x<164;x+=12)line([[x,edgeY,-.6],[x-1,edgeY,-4.8]],'#998a78',.24);
  if(Math.abs(si)>.00001)for(let y=-100;y<105;y+=12)line([[edgeX,y,-.6],[edgeX,y-1,-4.8]],'#968575',.24);plane(ground,[-164,-108,0],[164,-108,0],[-164,105,0]);
  const env={P,s,co,si,plane,face,line,box,ring,disk,sprite,building};
  if(!sceneItems){
    const buildings=structures.map(b=>{
      const front=b.kind==='library'?9:b.kind==='workshop'?6:2;
      return {solid:true,x:b.x,y:b.y+(front-2)/2,w:b.w+4,d:b.d+2+front,height:b.h+b.r+23,paint:(c,e)=>e.building(b)};
    });
    for(const a of residents){a.billboard=agentSize[a.type][0];a.height=agentSize[a.type][1];a.paint=(c,e)=>paintAgent(c,e,a)}
    sceneItems=[...scenery,...buildings,...residents]}
  for(const {item,clip} of visibleOrder(sceneItems,co,si,P,W,H,s)){
    if(!clip){item.paint(c,env);continue}
    const left=Math.round(clip[0]*dpr)/dpr,right=Math.round(clip[1]*dpr)/dpr;
    c.save();c.beginPath();c.rect(left,0,right-left,H);c.clip();item.paint(c,env);c.restore();
  }
  return P;
}
function path(c,d,color,outline=ink,width=1){const p=new Path2D(d);c.fillStyle=color;c.fill(p);if(outline){c.lineWidth=width;c.strokeStyle=outline;c.stroke(p)}}
// Enamel housings share a glass-and-brass instrument language. Each chassis is drawn
// independently; only hardware, display glyphs and the ambient light are shared.
const agentSize=[[22,31,80],[28,23,74],[19,35,74],[26,27,69],[23,34,75],[26,26,71]];
function character(type,paused){
  const dark='#273d42', glass='#2d5156', mint='#b6fff0', amber='#ffd58b', shell='#f5dfaf';
  return texture(72,80,c=>{
    const shape=(d,color,edge=ink,width=1.15)=>path(c,d,color,edge,width);
    const dot=(x,y,r,color,edge=ink)=>oval(c,x,y,r,r,color,edge,1);
    const wire=(points,color,width)=>stroke(c,points,color,width);
    function bolt(x,y){dot(x,y,1.45,'#eed29e');wire([[x-.6,y+.4],[x+.6,y-.4]],dark,.55)}
    function lens(x,y,r){dot(x,y,r,'#d5ac72');dot(x,y,r*.77,dark);dot(x,y,r*.54,'#67acac',null);dot(x-r*.13,y-r*.19,r*.22,mint,null)}
    function display(x,y,width,height){
      c.beginPath();c.roundRect(x,y,width,height,[height*.34,height*.42,height*.35,height*.27]);c.fillStyle=glass;c.fill();c.strokeStyle=dark;c.lineWidth=1.6;c.stroke();
      wire([[x+width*.16,y+2],[x+width*.53,y+1.4]],'#86a9a3',.85);
      const mid=x+width*.53,cy=y+height*.55;
      if(paused){for(const dx of [-.13,.07])rect(c,mid+width*dx,cy-height*.22,width*.09,height*.46,amber)}
      else{for(const dx of [-.19,.12])wire([[mid+width*dx-1.6,cy+1.6],[mid+width*dx,cy-1.6],[mid+width*dx+1.8,cy+.5]],mint,1.7)}
    }
    if(type===0){ // Floating lantern with a forked aerial and a suspended ballast.
      shape('M29 60 Q32 72 36 74 Q41 69 43 58 Z','#b4e3d7','#789e99',.8);
      oval(c,36,58,11,5,'#7c8171',ink);oval(c,36,61,8,2.4,brass,ink);
      wire([[32,20],[28,10],[21,8]],dark,2.6);wire([[37,19],[44,7],[49,5]],dark,2.4);dot(21,8,2.6,amber);dot(49,5,2.4,mint);
      shape('M14 36 Q14 20 29 17 Q46 12 56 26 Q64 43 54 53 Q48 61 34 60 Q19 59 14 48 Z','#d77962');
      shape('M16 42 Q24 54 40 54 Q51 54 59 40 Q57 60 37 60 Q18 60 16 47 Z','#ae5f52',null);
      shape('M16 31 Q22 18 34 18 Q41 17 48 21 L42 24 Q29 21 18 34 Z','#f6c897',null);
      oval(c,13,40,4.2,8.4,brass,ink);oval(c,59,38,3.6,7.5,shell,ink);display(21,27,31,18);
      for(const x of [27,32,37])wire([[x,49],[x+1.4,51]],dark,1.1);lens(47,51,3.5);bolt(18,48);
    }else if(type===1){ // A long caterpillar tread below a low canted cab.
      shape('M9 53 Q4 55 5 65 Q6 73 14 74 L54 73 Q66 72 67 61 Q68 52 57 51 Z',dark);
      for(const [x,r] of [[15,6.1],[29,4.5],[43,4.5],[57,6.4]]){dot(x,63,r,'#8e9d8b');dot(x,63,r*.42,'#dbbe8b')}
      for(let x=14;x<59;x+=6)wire([[x,72],[x+2,70]],'#9aaf9e',.8);
      shape('M10 50 L14 30 L28 23 L49 23 L56 32 L64 36 L65 51 L57 56 L16 57 Z','#719786');
      shape('M11 48 L61 45 L65 50 L57 56 L16 57 Z','#467567');shape('M15 31 L28 24 L49 24 L52 28 L26 29 Z',shell);
      shape('M13 30 L11 19 L15 14 L19 15 L18 29 Z','#b69165');oval(c,16,15,3.8,1.8,dark,ink);display(21,31,30,13);
      for(let k=0;k<3;k++)wire([[54,35+k*3],[59,36+k*3]],dark,1);bolt(16,48);bolt(54,49);rect(c,21,49,12,2,amber);
      wire([[6,49],[8,41],[13,40]],dark,2.5);
    }else if(type===2){ // A suspended optical crystal in a tall open brass yoke.
      for(const [x,y] of [[14,73],[53,73],[36,68]]){wire([[36,54],[x,y]],dark,4);wire([[35,54],[x,y-1]],'#bba583',1.7);oval(c,x,y,4.1,1.5,'#6c6873',ink)}
      shape('M25 45 L46 44 L43 59 L37 64 L28 58 Z','#95879f');display(28,48,14,7);
      shape('M27 45 Q13 39 16 25 Q17 16 24 11 L28 12 Q19 24 21 32 Q22 38 30 40 Z','#cca873');
      shape('M42 44 Q56 36 54 23 Q53 14 47 9 L43 10 Q50 22 48 31 Q47 37 40 39 Z','#d9bc8c');
      shape('M27 24 L36 7 L45 23 L36 38 Z','#9bc8c8');shape('M36 7 L45 23 L36 38 L39 23 Z','#68949e');
      wire([[28,24],[36,19],[43,23]],'#f2f3cf',.9);lens(36,24,3.8);dot(24,12,2.1,'#b4a3b9');dot(47,10,2.1,'#b4a3b9');
    }else if(type===3){ // Folding triangular survey shell with low side skids.
      for(const x of [15,52]){wire([[x+2,53],[x-2,65]],dark,3.5);shape('M '+(x-7)+' 65 l 10 -3 4 4 -2 3 -13 0 z','#708178')}
      shape('M7 53 L32 16 L39 14 L64 51 L60 57 L37 65 L12 59 Z','#dfae5c');
      shape('M38 16 L64 51 L37 65 L44 47 Z','#b7884f');shape('M8 53 L32 17 L29 34 L15 52 Z','#f7d59a',null);
      wire([[10,54],[35,61],[61,52]],'#fce1a6',1.2);display(25,35,23,15);dot(36,17,3.1,amber);bolt(16,54);bolt(55,52);
      wire([[18,40],[21,35]],'#8e6440',1.1);
    }else if(type===4){ // A long asymmetric camera on two jointed measuring legs.
      for(const [x,knee,foot] of [[29,19,16],[41,48,55]]){wire([[x,45],[knee,55],[foot,72]],dark,5);wire([[x,45],[knee,55],[foot,71]],'#8ba8a6',2.5);dot(knee,55,3.2,'#d6ad6d');oval(c,foot,73,5,1.8,slate,ink)}
      shape('M23 33 L44 30 L47 44 L38 50 L25 47 Z','#6889a1');lens(35,41,4);wire([[35,32],[32,24]],dark,4);
      shape('M13 15 L49 10 L57 14 L56 28 L22 32 L12 26 Z','#7d9cae');shape('M16 16 L49 11 L52 14 L20 19 Z',shell);
      display(19,19,22,9);oval(c,53,20,7,10,'#c8a15f',ink,1.2);oval(c,55,20,4.3,7.5,dark,ink);oval(c,56,18,1.8,3.2,mint);
      wire([[14,19],[9,16],[7,9]],dark,1.8);dot(7,8,2.4,amber);bolt(19,28);
    }else{ // One large open wheel with a suspended instrument cradle and outrider.
      const hoop=(r,color,width)=>{c.beginPath();c.ellipse(33,45,r*.85,r,.14,0,tau);c.strokeStyle=color;c.lineWidth=width;c.stroke()};
      hoop(23,dark,8);hoop(23,'#ba8d68',5.3);hoop(23,'#f1c58a',1.1);
      for(const a of [-2.4,-.65,.82]){const x=33+19*Math.cos(a),y=45+22*Math.sin(a);wire([[34,44],[x,y]],'#647777',2.2);dot(x,y,1.7,shell)}
      shape('M17 33 Q17 27 25 26 L40 27 L46 33 L45 41 L25 44 L16 39 Z','#72a49c');display(22,30,18,10);
      shape('M28 43 L42 42 L38 52 L31 54 Z',slate);lens(35,48,3.4);
      wire([[50,47],[58,54],[60,61]],dark,3);oval(c,60,62,4,5.3,'#859891',ink);dot(60,62,1.8,brass);
      wire([[23,24],[20,16],[23,13]],dark,1.7);dot(23,12,2.2,amber);
    }
  },6);
}
const residents=[
  {name:'Tavi',type:0,x:19,y:47,place:'Plaza',say:'See you by the fountain.'},{name:'Moss',type:1,x:31,y:26,place:'Plaza'},
  {name:'Rue',type:2,x:-79,y:1,place:'Library'},{name:'Pip',type:3,x:-35,y:45,place:'Plaza',paused:true},
  {name:'Kit',type:4,x:55,y:-18,place:'Workshop'},{name:'Finch',type:5,x:54,y:53,place:'Plaza',paused:true}
];
for(const a of residents)a.pic=character(a.type,!!a.paused);
function paintAgent(c,e,a){
  const [u,v]=e.P(a.x,a.y),[width,height,baseline]=agentSize[a.type];
  oval(c,u+e.s,v,e.s*width*.28,e.s*1.2,'#5d60563d');e.sprite(a.pic,a.x,a.y,0,width,height,baseline/80);
}
function foliage(seed,bloom){return texture(48,57,c=>{const rnd=random(seed);
  path(c,'M 20 55 Q 22 45 22 35 L 12 26 L 15 24 L 23 31 L 24 16 L 27 17 L 26 32 L 36 22 L 38 24 L 27 38 L 27 49 L 30 56 Z','#a08161',ink,.9);
  for(const [x,y,r] of [[13,27,8],[31,27,9],[35,20,9],[10,19,8],[22,20,13],[18,10,8],[28,12,9]]){
    const dots=Array.from({length:13},(_,i)=>{const a=i*tau/13,k=r*(.88+rnd()*.2);return [x+k*Math.cos(a),y+k*Math.sin(a)]});
    polygon(c,dots,bloom?'#bf917c':'#759366',ink,.75);
    path(c,'M '+(x-r*.83)+' '+(y+r*.25)+' Q '+x+' '+(y+r*.67)+' '+(x+r*.82)+' '+(y-r*.24)+' Q '+(x+r*.78)+' '+(y+r*.50)+' '+(x+r*.18)+' '+(y+r*.85)+' Q '+(x-r*.45)+' '+(y+r*.85)+' '+(x-r*.83)+' '+(y+r*.25)+' Z',bloom?'#ad8074':'#638260',null);
    for(let i=0;i<17;i++){const a=rnd()*tau,k=rnd()*r*.82,u=x+Math.cos(a)*k,v=y+Math.sin(a)*k;oval(c,u,v,1.2+rnd(),.75+rnd(),bloom?['#e7b59b','#f1cbb0','#c88e80'][i%3]:['#a6b97c','#8fa967','#577c64'][i%3]);}
    if(!bloom){oval(c,x+2,y+2,1.25,1.4,'#e5a74d','#967345',.4);oval(c,x+1.7,y+1.7,.4,.4,cream)}
  }},3)}
const trees=[foliage(91,false),foliage(37,true),foliage(51,false)];
for(const [x,y,size,id] of [[-149,-49,41,0],[-103,-78,45,1],[88,-83,47,0],[148,12,36,1],[-87,56,31,1],[90,74,33,0],[-145,76,35,0],[5,-95,46,2]]){
  add(x,y,8,8,(c,e)=>{e.disk(x,y,.1,5.5,1.2,'#a39e77','#bb997a');e.sprite(trees[id],x,y,1,size*.84,size)});Object.assign(scenery.at(-1),{billboard:size*.84,height:size+2})}
function bench(x,y){add(x,y,17,5,(c,e)=>{for(const dx of [-6,6])e.box(x+dx,y,0,1.4,4,3,slate,ink);e.box(x,y,3,16,4,1,'#d1a072','#a67b57');e.box(x,y-2,4,16,.85,3.7,'#d4a578','#b58861');e.line([[x-7.8,y-1.5,6],[x+7.8,y-1.5,6]],'#f1cf9d',.35)})}
bench(-46,18);bench(15,-10);bench(68,65);
function bed(x,y,w,d){
  const rnd=random(48),layers=[[],[],[]],pad=2;
  for(let i=0;i<w*2;i++)layers[i%3].push([(rnd()-.5)*(w-1),(rnd()-.5)*(d-1),rnd(),i%2?null:i%3?'#dd8b71':'#f5d481']);
  const imgs=layers.map(plants=>texture(w+2*pad,d+2*pad,c=>{
    c.translate(w/2+pad,d/2+pad);
    for(const [u,v,size,color] of plants){oval(c,u,v,1.5,1.45,'#6d8962');if(color)oval(c,u,v-size,.85,.85,color)}
  },5));
  add(x,y,w,d,(c,e)=>{e.box(x,y,0,w,d,2.4,'#796c50','#c49576','#b0836b');
    for(let j=0;j<imgs.length;j++){const z=3+j*.8,l=x-w/2-pad,k=y-d/2-pad;
      e.plane(imgs[j],[l,k,z],[x+w/2+pad,k,z],[l,y+d/2+pad,z])}});
}

bed(-63,56,27,5);bed(42,71,26,5);bed(-140,33,16,5);bed(113,-12,17,5);bed(-81,-18,14,3);
const libraryWindowBox=scenery.pop();
for(const [x,y] of [[-95,18],[65,13],[-36,72],[105,-9]])add(x,y,3,3,(c,e)=>{e.disk(x,y,0,2.5,1.2,slate,ink);e.box(x,y,1,1.1,1.1,19,brass,slate);const [u,v]=e.P(x,y,21);const s=e.s;
  polygon(c,[[u-2*s,v],[u-2.5*s,v-4*s],[u,v-6*s],[u+2.5*s,v-4*s],[u+2*s,v]],'#ffe7aa',ink,s*.55);stroke(c,[[u,v-4.8*s],[u,v]],'#9d895f',s*.4);polygon(c,[[u-3*s,v-4.2*s],[u,v-7*s],[u+3*s,v-4.2*s]],slate,ink,s*.5)});
add(-10,13,25,25,(c,e)=>{const {disk,face,ring,line,P,s}=e;disk(-10,13,0,14,1.4,'#dfc89f','#b19c83');disk(-10,13,1.4,12.8,3,'#ead7b6','#c2b69e');face(ring(-10,13,4.55,11.3),'#7dbdbc','#638e8c');
  for(let i=0;i<8;i++){const a=i*tau/8;const ripple=[];for(let j=0;j<8;j++){let k=a+j*.075;ripple.push([-10+Math.cos(k)*9,13+Math.sin(k)*9,4.7])}line(ripple,'#daece0',.4)}
  disk(-10,13,4.7,2.4,6,'#dbc6a7','#a8ad99');disk(-10,13,10.7,5.8,1.5,'#d9ddbb','#98a88e');face(ring(-10,13,12.3,4.6),'#9dcfc3');
  for(let i=0;i<6;i++){const a=i*tau/6,jet=[];for(let j=0;j<=12;j++){const t=j/12,r=3+5.6*t;jet.push([-10+r*Math.cos(a),13+r*Math.sin(a),12.2+4*t-11.7*t*t])}line(jet,'#e9f5e0',.65)}
  const [u,v]=P(-10,13,12.5);c.save();c.translate(u,v);c.scale(s*.6,s*.6);path(c,'M -8 -11 Q -4 -8 0 -10 Q 3 -12 2 -16 Q 1 -22 5 -22 L 11 -20 L 6 -19 Q 5 -18 6 -13 Q 8 -7 2 -5 L 1 -1 L 5 0 L -2 0 L -1 -5 Q -5 -5 -8 -11 Z','#799588',ink,.85);c.restore()});
// The Library's low portico and the print tables occupy the same ground as the street.
structures.find(b=>b.kind==='library').porch=(c,e)=>{const x=-63,y=-17;
  for(let i=0;i<3;i++)e.box(x,y+2-i,0,24-i,6-i,1+i*.7,'#e3ceb0','#c3af94');
  for(const dx of [-10,10]){e.box(x+dx,y+1,2,3.8,3.8,1.3,cream,'#c8ac89');e.box(x+dx,y+1,3.3,2.4,2.4,16,'#efdaad','#d8be9c','#c8aa8a');e.box(x+dx,y+1,19.3,3.9,3.9,1.2,cream,'#c8ac89')}
  e.box(x,y,20.5,25,7.9,1.7,'#e0c79b',cream,'#bba284');e.face([[x-13,y+3,22],[x+13,y+3,22],[x,y+3,26.5]],'#eccc9d');e.line([[x-14,y+3,22],[x,y+3,27],[x+14,y+3,22]],ink,.7);
  for(const dx of [-1,1])e.face([[x+dx*14,y+3.5,22],[x,y+3.5,27],[x,y-3.96,27],[x+dx*14,y-3.96,22]],dx<0?'#60847c':'#7c9790');
};
add(13,-31,11,5,(c,e)=>{for(const dx of [-4,4])e.box(13+dx,-31,0,1.2,3,5,'#ab8664','#917456');e.box(13,-31,5,12,5.4,1,'#cdac7d','#9f8262');
  for(let i=0;i<3;i++){const x=9+i*3.7;e.face([[x,-31,6.1],[x+3,-31,6.1],[x+3,-31,11],[x,-31,11]],cream);e.face([[x+.4,-30.96,7],[x+2.7,-30.96,7],[x+1.5,-30.96,9.8]],['#b06c58','#56807b','#bb9852'][i],null)}});
const proofTable=scenery.pop();
for(const [x,y,length] of [[-137,47,22],[115,67,23],[-75,76,17]])add(x,y,length,1.5,(c,e)=>{for(const z of [2,4])e.box(x,y,z,length,1,.8,'#e5d5b4','#b7a588');for(let dx=-length/2;dx<=length/2;dx+=4.3){e.box(x+dx,y,0,1.5,1.5,5.5,'#e9dbbf','#d5c7a9');e.face([[x+dx-.75,y+.8,5.5],[x+dx+.75,y+.8,5.5],[x+dx,y+.8,6.7]],cream)}});

// Draw the projecting awning and proof table on the street side of the facade.
const shop=structures.find(b=>b.kind==="workshop");
shop.porch=(c,env)=>{proofTable.paint(c,env);const {face,line}=env;const w=shop.w,a=shop.x-w/2,fy=shop.y+shop.d/2,h=shop.h;
for(let i=0;i<12;i++){const x0=a+3+i*(w-6)/12,x1=x0+(w-6)/12;face([[x0,fy,h*.64],[x1,fy,h*.64],[x1,fy+5,h*.55],[x0,fy+5,h*.55]],i%2?'#fcdfac':'#af5640',null);face([[x0,fy+5,h*.55],[x1,fy+5,h*.55],[x1,fy+5,h*.55-1.3],[x0,fy+5,h*.55-1.3]],i%2?'#f0cca0':'#944b3d',null)}line([[a+3,fy+5,h*.55],[a+w-3,fy+5,h*.55]],ink,.4)
};

const library=structures.find(b=>b.kind==='library'),portico=library.porch;
library.porch=(c,e)=>{
  const boxFirst=(libraryWindowBox.x+63)*e.si+(libraryWindowBox.y+17)*e.co<0;
  if(boxFirst)libraryWindowBox.paint(c,e);portico(c,e);if(!boxFirst)libraryWindowBox.paint(c,e);
};
