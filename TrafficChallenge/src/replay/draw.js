// The camera stays in world units so a location always lines up across panes.
const camera = {x:width/2, y:height/2, zoom:1};
function transform(canvas) {
  const w=canvas.clientWidth, h=canvas.clientHeight;
  const scale=camera.zoom*Math.min((w-20)/width, (h-20)/height);
  return {scale, x:w/2-camera.x*scale, y:h/2-camera.y*scale};
}

function setup(canvas) {
  const ratio=Math.min(devicePixelRatio,2);
  const w=canvas.clientWidth, h=canvas.clientHeight;
  if (canvas.width!==Math.round(w*ratio)) canvas.width=Math.round(w*ratio);
  if (canvas.height!==Math.round(h*ratio)) canvas.height=Math.round(h*ratio);
  const ctx=canvas.getContext("2d");
  ctx.setTransform(ratio,0,0,ratio,0,0);
  ctx.clearRect(0,0,w,h);
  return ctx;
}

function paintTerrain(pane) {
  const canvas=pane.terrain;
  const density=Math.max(1, Math.min(8, Math.floor(2048/Math.max(grid.width,grid.height))));
  canvas.width=grid.width*density;
  canvas.height=grid.height*density;
  const ctx=canvas.getContext("2d");
  ctx.fillStyle="#202a32";
  ctx.fillRect(0,0,canvas.width,canvas.height);
  pane.ground.cells.forEach((ground,i)=>{
    if (!groundInk[ground]) return;
    ctx.fillStyle=groundInk[ground];
    ctx.fillRect((i%grid.width)*density,Math.floor(i/grid.width)*density,density,density);
  });
  ctx.fillStyle="#303e48";
  for (let i=0; i<canvas.width; i+=5*density) ctx.fillRect(i,0,1,canvas.height);
  for (let i=0; i<canvas.height; i+=5*density) ctx.fillRect(0,i,canvas.width,1);
  ctx.fillStyle="#de9c49";
  for (const i of pane.closing) {
    ctx.fillRect((i%grid.width)*density,Math.floor(i/grid.width)*density,density,density);
  }
  pane.blocked.forEach((b,i) => {
    if (!b) return;
    const col=i%grid.width, x=col*density, y=Math.floor(i/grid.width)*density;
    ctx.fillStyle="#0f151c";
    ctx.fillRect(x,y,density,density);
    if (density<3) return;
    ctx.fillStyle="#758697";
    if (!pane.blocked[i-grid.width]) ctx.fillRect(x,y,density,1);
    if (!pane.blocked[i+grid.width]) ctx.fillRect(x,y+density-1,density,1);
    if (!col || !pane.blocked[i-1]) ctx.fillRect(x,y,1,density);
    if (col===grid.width-1 || !pane.blocked[i+1]) ctx.fillRect(x+density-1,y,1,density);
  });
}

// Each cell accumulates sampled actor-seconds over the complete recording.
// The scale is shared across A and B, with a square-root ramp for sparse roads.
function heatSamples(pane, layer) {
  const values = new Float32Array(grid.blocked.length);
  const goals = agents.map(a => a.goal);
  const ground = new GroundTimeline();
  const members = visible();
  let cursor=0, maximum=0;
  for (let i=1; i<pane.frames.length; i++) {
    const {tick,poses} = pane.frames[i];
    const prev=pane.frames[i-1], dt=(tick-prev.tick)/hz;
    const {orders}=pane.data;
    if (layer==="congestion") ground.seek(tick);
    while (cursor<orders.length && orders[cursor][0]<=tick) {
      const [,id,goal]=orders[cursor++];
      goals[id]=goal;
    }
    for (const id of members) {
      if (!present(poses,id) || !present(prev.poses,id)) continue;
      const k=id*3, x=poses[k]/10, y=poses[k+1]/10;
      if (layer==="congestion") {
        const goal=goals[id];
        const [,,tolerance,speed]=actors[id];
        if (!goal || Math.hypot(goal[0]-x, goal[1]-y) <= (scene.rules.rally_radius ?? tolerance)) continue;
        // 10% of the speed limit, with positions quantized in tenths.
        const local=ground.cells[Math.floor(y/grid.cell)*grid.width+Math.floor(x/grid.cell)];
        const pace=local==="Mud" ? {Infantry:.85,Car:.38,Tank:.68,LightTank:.68,HeavyTank:.68}[agents[id].kind] : 1;
        if (Math.hypot(poses[k]-prev.poses[k],poses[k+1]-prev.poses[k+1])>=dt*speed*pace) continue;
      }
      const pixel=Math.floor(y/grid.cell)*grid.width+Math.floor(x/grid.cell);
      values[pixel]+=dt;
      maximum=Math.max(values[pixel], maximum);
    }
  }
  return {values, maximum};
}

function refreshHeat() {
  const layer=el("layer").value;
  const note=el("layer-note");
  note.hidden=layer==="units";
  if (note.hidden) {
    panes.forEach(pane => pane.heat=null);
    return;
  }
  const all=panes.map(pane => heatSamples(pane,layer));
  const maximum=Math.max(...all.map(s => s.maximum));
  panes.forEach((pane,i) => {
    const image=document.createElement("canvas");
    image.width=grid.width;
    image.height=grid.height;
    const c=image.getContext("2d");
    const pixels=c.createImageData(grid.width,grid.height);
    all[i].values.forEach((value,pixel) => {
      if (value===0) return;
      const v=Math.sqrt(value/maximum);
      const k=4*pixel;
      pixels.data[k]=255;
      pixels.data[k+1]=220-147*v;
      pixels.data[k+2]=95-43*v;
      pixels.data[k+3]=65+180*v;
    });
    c.putImageData(pixels,0,0);
    pane.heat=image;
  });
  note.textContent="Whole run · " + (layer==="congestion" ? "Sampled speed below 10% of limit away from assigned posts" : "Time spent in each cell") +
      " · Yellow to red · Peak " + maximum.toFixed(1) + " actor-seconds per cell";
}

function trail(ctx, pane, id, first, last, ink) {
  ctx.strokeStyle=ink;
  ctx.beginPath();
  const k=3*id;
  let connected=false;
  for (let j=first; j<=last; j++) {
    const p=pane.frames[j].poses;
    if (!present(p,id)) { connected=false; continue; }
    if (connected) ctx.lineTo(p[k]/10,p[k+1]/10);
    else ctx.moveTo(p[k]/10,p[k+1]/10);
    connected=true;
  }
  ctx.stroke();
}

const facilityLabels = {
  Supply: ["Pickup","Delivery"], Repair: ["Repair"], Transport: ["Board","Unload"],
  Tunnel: ["Entrance","Exit"], Overpass: ["Overpass"]
};

// One area per shared goal, even when thousands of units have that order.
const rallyCenters = new Map();
if (scene.rules.rally_radius!=null) {
  for (const {goal} of agents) if (goal) rallyCenters.set(goal.join(","),goal);
}

function drawObjectives(ctx, tick, unit) {
  ctx.save();
  ctx.lineWidth=unit*1.5;
  ctx.textAlign="center";
  ctx.font="600 "+(12*unit)+"px system-ui";
  function mark(center,radius,label,ink) {
    ctx.beginPath();
    ctx.arc(...center,radius,0,Math.PI*2);
    ctx.fillStyle=ink+"25";
    ctx.fill();
    ctx.strokeStyle=ink;
    ctx.stroke();
    ctx.fillStyle=ink;
    ctx.fillText(label,center[0],center[1]-radius-6*unit);
  }
  const {capture,rally_radius,facility}=scene.rules;
  if (capture && tick<=capture.closes) mark(capture.center,capture.radius,"Hold","#d9ed7f");
  for (const goal of rallyCenters.values()) mark(goal,rally_radius,"Rally","#c8f592");
  if (facility) {
    const {entry,exit,kind,radius}=facility;
    const [a,b]=facilityLabels[kind];
    mark(entry,radius,a,"#ffc68d");
    if (b) mark(exit,radius,b,"#96e0ff");
  }
  ctx.restore();
}

function drawMap(pane) {
  const {canvas}=pane;
  const {tick,poses}=pane.frames[frame];
  syncState(pane,tick);
  const ctx=setup(canvas);
  const view=transform(canvas);
  const unit=1/view.scale;
  ctx.translate(view.x,view.y);
  ctx.scale(view.scale,view.scale);
  ctx.imageSmoothingEnabled=false;
  ctx.drawImage(pane.terrain,0,0,width,height);
  if (pane.heat) ctx.drawImage(pane.heat,0,0,width,height);
  drawObjectives(ctx,tick,unit);
  const members=visible();
  const tails=el("trails").checked && frame>0;
  const posts=el("posts").checked;
  ctx.lineWidth=unit;
  ctx.globalAlpha=pane.heat ? 0.38 : 1;
  const left=-view.x*unit-25, top=-view.y*unit-25;
  const right=left+canvas.clientWidth*unit+50, bottom=top+canvas.clientHeight*unit+50;
  for (const id of members) {
    if (!present(poses,id)) continue;
    const a=agents[id], goal=pane.goals[id], k=3*id;
    const x=poses[k]/10, y=poses[k+1]/10;
    const ink=goal ? color(a.group) : "#a5b1ad";
    if (posts && goal && scene.rules.rally_radius==null) {
      ctx.strokeStyle=ink;
      ctx.beginPath();
      ctx.arc(goal[0],goal[1],a.kind==="Infantry"?2.3:6,0,Math.PI*2);
      ctx.stroke();
      ctx.fillStyle=ink;
      ctx.fillRect(goal[0]-1,goal[1]-1,2,2);
    }
    if (x<left || x>right || y<top || y>bottom) continue;
    if (tails && selected===null) trail(ctx,pane,id,Math.max(0,frame-14),frame,ink+"80");
    ctx.fillStyle=ink;
    const [l,r]=actors[id];
    if (a.kind==="Infantry") {
      if (r<unit) ctx.fillRect(x-unit,y-unit,2*unit,2*unit);
      else {
        ctx.beginPath();
        ctx.arc(x,y,r,0,Math.PI*2);
        ctx.fill();
      }
    } else {
      ctx.save();
      ctx.translate(x,y);
      ctx.rotate(poses[k+2]/1000);
      ctx.scale((l-.9)/l,(r-.9)/r);
      ctx.fillRect(-l,-r,2*l,2*r);
      ctx.fillStyle="#111c26aa";
      if (a.kind==="Car") {
        ctx.fillRect(0,-r*.8,l*.46,r*1.6);
        ctx.fillRect(-l*.7,-r*.8,l*.26,r*1.6);
      } else if (r>=unit) {
        const tread=r*.3;
        ctx.fillRect(-l,-r+1,2*l,tread);
        ctx.fillRect(-l,r-1-tread,2*l,tread);
        ctx.fillRect(-l*.5,-r*.54,l*.85,r*1.08);
        ctx.fillStyle="#ffe6c5";
        ctx.fillRect(0,-tread/2,l,tread);
      }
      ctx.restore();
    }
  }
  ctx.globalAlpha=1;
  if (selected!==null && present(poses,selected)) {
    const k=selected*3, goal=pane.goals[selected];
    ctx.lineWidth=1.6*unit;
    trail(ctx,pane,selected,0,frame,"#fff");
    ctx.setLineDash([5*unit,4*unit]);
    trail(ctx,pane,selected,frame,frames.length-1,"#ffffff8c");
    ctx.setLineDash([]);
    ctx.beginPath();
    ctx.arc(poses[k]/10,poses[k+1]/10,Math.max(8*unit,actors[selected][0]+3),0,Math.PI*2);
    ctx.strokeStyle="#fff";
    ctx.stroke();
    if (goal) ctx.strokeRect(goal[0]-5,goal[1]-5,10,10);
  }
  pane.overlaps.textContent=format(timingTick?pane.data.measurements[timingTick-1][2]:0);
  inspect(pane);
}

function inspect(pane) {
  const box=pane.inspection;
  box.replaceChildren();
  if (selected!==null) {
    const {poses,tick}=pane.frames[frame], k=selected*3;
    const x=poses[k]/10, y=poses[k+1]/10;
    const prev=pane.frames[Math.max(0,frame-1)];
    const speed=frame && present(prev.poses,selected) ? hz*Math.hypot(poses[k]-prev.poses[k],poses[k+1]-prev.poses[k+1])/(10*(tick-prev.tick)) : 0;
    const goal=pane.goals[selected];
    const a=agents[selected];
    text(box,"#" + selected + " " + a.kind + " · G" + a.group, color(a.group),"strong");
    if (!present(poses,selected)) {
      const life=lifetimes.get(a.group);
      const status=life && tick>life.remove ? "Removed" :
        life && tick<=life.spawn ? "Awaiting production" :
        scene.rules.facility ? "In transit" : "Waiting for a clear spawn";
      text(box,status);
      return;
    }
    text(box,"(" + x.toFixed(1) + ", " + y.toFixed(1) + ")");
    text(box,speed.toFixed(1) + " units/s");
    if (goal) {
      const distance=Math.hypot(goal[0]-x,goal[1]-y);
      const radius=scene.rules.rally_radius;
      text(box,radius ? (distance<=radius ? "In rally zone" : (distance-radius).toFixed(1)+" to rally zone") :
        distance.toFixed(1)+" to post");
    } else text(box,"No active order");
    return;
  }
  const o=pane.out;
  const group=o.formations.find(f=>f.group===filter);
  if (filter!==null) {
    text(box, filter===scene.rules.independent ? "Neutral column · referee controlled" : group ? "G"+filter+" · "+group.settled+" / "+group.ordered+" settled" : "G"+filter+" · Parked");
  } else {
    text(box,"Weakest group "+(100*o.worst_formation).toFixed(1)+"%");
  }
  const field=o.field;
  if (field.service_fraction!=null) {
    text(box,format(field.services_completed)+" services · "+(100*field.service_fraction).toFixed(1)+"%");
  } else if (scene.rules.facility?.kind==="Tunnel") text(box,format(field.services_completed)+" tunnel exits");
  if (field.order_credits.length) {
    const credits=field.order_credits.map(x=>(100*x).toFixed(0)+"%");
    text(box,credits.length<=10 ? "Leg credit "+credits.join(" · ") :
      credits.length+" legs · "+(100*field.order_credits.reduce((a,b)=>a+b,0)/credits.length).toFixed(1)+"% mean");
  }
  if (scene.rules.capture) text(box,field.capture_at_s==null ?
    "Longest hold "+field.capture_hold_s.toFixed(1)+" s" : "Secured at "+field.capture_at_s.toFixed(1)+" s");
  if (scene.redirect) text(box,(field.first_order_fraction*100).toFixed(1)+"% initial response");
  if (field.independent) text(box,field.independent_settled+" / "+field.independent+" neutral arrivals");
  if (field.exposure_s_per_unit) text(box,field.exposure_s_per_unit.toFixed(1)+" s exposed per unit");
  if (scene.rules?.shuttle) text(box,format(o.jobs_completed)+" jobs · "+o.jobs_per_minute.toFixed(1)+"/min");
  if (scene.rules?.deadline) text(box,(100*o.on_time_fraction).toFixed(1)+"% on time");
  if (scene.rules?.priority!=null) text(box,(100*o.priority_fraction).toFixed(1)+"% priority credit");
  if (scene.rules?.escort) text(box,(100*o.escort_fraction).toFixed(1)+"% in escort range");
  text(box,o.jam_s_per_unit.toFixed(1)+" s stopped per unit");
  text(box,o.unproductive_s_per_unit.toFixed(1)+" s without progress per unit");
  text(box,Math.round(o.turn_deg_per_unit)+"° per unit");
  if (pane.data.report.resources?.peak_memory_bytes) {
    text(box,(pane.data.report.resources.peak_memory_bytes/1048576).toFixed(1)+" MiB peak");
    text(box,format(pane.data.report.resources.peak_tick_fuel)+" peak fuel per tick");
  }
}

function drawChart() {
  const canvas=el("chart"), ctx=setup(canvas);
  const w=canvas.clientWidth, h=canvas.clientHeight;
  const metric=Number(el("metric").value);
  const max=Math.max(1,...panes.map(p=>p.peaks[metric].value));
  const display=value=>metric===2 ? format(value) : (value/1000).toFixed(3)+" ms";
  const values=el("values");
  values.replaceChildren();
  const tick=timingTick;
  for (const pane of panes) {
    const samples=pane.data.measurements;
    ctx.beginPath();
    // Retain isolated spikes even when several ticks map to one pixel.
    for (let x=0; x<w; x++) {
      const begin=Math.floor(x*ticks/w);
      let value=samples[begin][metric];
      for (let j=begin+1;j<Math.floor((x+1)*ticks/w);j++) value=Math.max(value,samples[j][metric]);
      ctx.lineTo(x,h-3-(h-8)*value/max);
    }
    ctx.lineWidth=1.4;
    ctx.strokeStyle=pane.accent;
    ctx.stroke();
    text(values,pane.letter+" · "+display(tick?samples[tick-1][metric]:0)+" · Peak "+display(pane.peaks[metric].value),pane.accent);
  }
  ctx.fillStyle="#fff";
  ctx.fillRect(Math.min(w-1,tick*w/ticks),0,1,h);
  const sample=frames[frame].tick;
  text(values,"Tick "+tick+(sample===tick ? "" : " · Map sampled at "+sample));
}

function draw() {
  for (const pane of panes) drawMap(pane);
  if (el("analytics").open) drawChart();
  for (const pane of panes) pane.canvas.style.touchAction=camera.zoom===1?"pan-y":"none";
  el("zoom-out").disabled=camera.zoom===1;
  el("zoom-in").disabled=camera.zoom===48;
  el("time").textContent=seconds(frames[frame].tick)+" / "+seconds(ticks);
  el("seek").value=frame;
  el("seek").setAttribute("aria-valuetext", el("time").textContent);
  el("seek").style.setProperty("--played", (100*frame/Math.max(1,frames.length-1))+"%");
  document.dispatchEvent(new Event("replay:sync"));
}
