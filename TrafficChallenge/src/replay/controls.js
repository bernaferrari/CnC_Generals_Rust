let playing=false, clock=0, last=0, request=0;
function play(on) {
  cancelAnimationFrame(request);
  playing=on;
  el("play").textContent=on ? "Pause" : "Play";
  last=performance.now();
  if (on && !document.hidden) request=requestAnimationFrame(animate);
}

// Hidden time is not playback time. Keep the user's play/pause preference.
document.addEventListener("visibilitychange",()=>play(playing));

function animate(now) {
  clock+=Math.max(0,now-last)*hz*Number(el("rate").value)/1000;
  last=now;
  const before=frame;
  while (frame<frames.length-1 && frames[frame+1].tick<=clock) frame++;
  if (before!==frame) {
    timingTick=frames[frame].tick;
    draw();
  }
  if (frame===frames.length-1) play(false);
  else request=requestAnimationFrame(animate);
}

function seek(index,exactTick=null) {
  play(false);
  frame=Math.min(frames.length-1,Math.max(0,index));
  timingTick=exactTick??frames[frame].tick;
  clock=frames[frame].tick;
  draw();
}

function seekTick(tick, afterEvent=false) {
  const cursor=Math.max(0, Math.min(ticks, Math.round(tick)));
  seek(frameForTick(cursor,afterEvent),cursor);
}

function fit() {
  camera.zoom=1;
  camera.x=width/2;
  camera.y=height/2;
}

function chooseUnit(id) {
  selected=id;
  el("unit").value=selected??"";
  el("clear").hidden=selected===null;
  if (id!==null && filter!==null && filter!==agents[id].group) chooseGroup(null);
  else draw();
}

function chooseGroup(group) {
  filter=group;
  el("formation").value=group??"all";
  refreshHeat();
  if (selected!==null && group!==null && agents[selected].group!==group) chooseUnit(null);
  else draw();
}

function focusUnit(id) {
  if (!Number.isInteger(id) || id<0 || id>=count) return chooseUnit(null);
  const p=frames[frame].poses;
  if (!present(p,id)) return chooseUnit(id);
  camera.x=p[3*id]/10;
  camera.y=p[3*id+1]/10;
  camera.zoom=Math.max(camera.zoom,Math.min(10,Math.max(width,height)/400));
  chooseUnit(id);
}

function zoomBy(factor) {
  camera.zoom=Math.max(1,Math.min(48,camera.zoom*factor));
  if (camera.zoom===1) fit();
  draw();
}

function installCamera(pane) {
  const canvas=pane.canvas;
  let drag=null;
  canvas.onwheel=e=>{
    if (camera.zoom===1 || e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    const old=transform(canvas), zoom=camera.zoom;
    camera.zoom=Math.max(1,Math.min(48,zoom*Math.exp(-e.deltaY*0.002)));
    const adjust=(1-zoom/camera.zoom)/old.scale;
    camera.x+=(e.offsetX-canvas.clientWidth/2)*adjust;
    camera.y+=(e.offsetY-canvas.clientHeight/2)*adjust;
    if (camera.zoom===1) fit();
    draw();
  };
  canvas.onpointerdown=e=>{
    if(!e.isPrimary || e.button!==0) return;
    canvas.setPointerCapture(e.pointerId);
    drag={x:e.clientX,y:e.clientY,startX:camera.x,startY:camera.y,moved:false};
  };
  canvas.onpointermove=e=>{
    if (!drag || !e.isPrimary) return;
    const dx=e.clientX-drag.x, dy=e.clientY-drag.y;
    if (!drag.moved && Math.hypot(dx,dy)<3) return;
    drag.moved=true;
    if(camera.zoom===1) return;
    const scale=transform(canvas).scale;
    camera.x=Math.max(0,Math.min(width,drag.startX-dx/scale));
    camera.y=Math.max(0,Math.min(height,drag.startY-dy/scale));
    draw();
  };
  canvas.onpointerup=e=>{
    if (!e.isPrimary || !drag || drag.moved) return;
    const view=transform(canvas), poses=pane.frames[frame].poses;
    let best=Infinity, winner=null;
    for (const id of visible()) {
      if (!present(poses,id)) continue;
      const x=view.x+poses[id*3]/10*view.scale;
      const y=view.y+poses[id*3+1]/10*view.scale;
      const dist=Math.hypot(e.offsetX-x,e.offsetY-y);
      if (dist<best && dist<=Math.max(9,actors[id][0]*view.scale)) {
        winner=id;
        best=dist;
      }
    }
    chooseUnit(winner);
  };
  canvas.onlostpointercapture=()=>drag=null;
  pane.peaks=[0,1,2].map(metric=>peak(pane,metric));
}

function bookmark(label,tick,pane=null,{point=null,group=null,metric=null}={}) {
  const button=document.createElement("button");
  text(button,(pane ? pane.letter+" · " : "")+seconds(tick),pane?.accent??"#b9c7cb");
  text(button,label);
  button.onclick=()=>{
    if (point) {
      camera.x=point[0];
      camera.y=point[1];
      camera.zoom=Math.max(1,Math.min(10,Math.max(width,height)/430));
    } else fit();
    if (metric!==null) el("metric").value=metric;
    if (selected!==null) chooseUnit(null);
    if (filter!==group) chooseGroup(group);
    seekTick(tick,true);
  };
  el("marks").append(button);
}

function refreshBookmarks() {
  el("marks").replaceChildren();
  for (const pane of panes) {
    const secured=pane.out.field.capture_at_s;
    if (secured!=null) bookmark("Drop secured",Math.round(secured*hz),pane,{point:scene.rules.capture.center});
    const events=pane.out.incidents||[];
    const first=events.reduce((a,b)=>!a||b.started_at_seconds<a.started_at_seconds?b:a,null);
    const largest=events.reduce((a,b)=>!a||b.affected_units*b.duration_seconds>a.affected_units*a.duration_seconds?b:a,null);
    for (const e of new Set([first,largest])) {
      if (!e) continue;
      const label=(e===first?"First ":"Largest ")+e.event+" · G"+e.formation+" · "+e.affected_units+" units";
      bookmark(label,Math.round(e.started_at_seconds*hz),pane,{point:e.location});
    }
    const [cost,,overlap]=pane.peaks;
    if (overlap.value) bookmark(format(overlap.value)+" overlaps",overlap.tick,pane,{metric:2});
    bookmark("Peak tick",cost.tick,pane,{metric:0});
    const planner=pane.peaks[1];
    if (planner.tick!==cost.tick && planner.value) bookmark("Peak planner",planner.tick,pane,{metric:1});
    const weakest=pane.out.formations.reduce((a,b)=>!a||b.settled/b.ordered<a.settled/a.ordered?b:a,null);
    if (weakest && weakest.settled<weakest.ordered) {
      bookmark("Weakest G"+weakest.group+" · "+weakest.settled+"/"+weakest.ordered,ticks,pane,{group:weakest.group});
    }
  }
  // A changing exposure circle can generate hundreds of cell events.
  // Bookmark its beginning and end, never every redraw of the boundary.
  if (groundEvents.length) {
    const first=groundEvents[0], last=groundEvents.at(-1);
    bookmark(first.ground==="Mud" ? "Low grip" : "Exposure begins", first.tick+1);
    if (last.ground==="Firm" && last.tick>first.tick) bookmark("Ground clears",last.tick+1);
  }
  for (const life of lifetimes.values()) {
    if (life.spawn>0) bookmark("Spawn requested G"+life.group,life.spawn+1);
    if (life.remove<ticks) bookmark((scene.rules.leave_wrecks ? "Wreck" : "Removal")+" G"+life.group,life.remove+1);
  }
  for (const order of scene.rules.orders) {
    const label=order.from.every((v,i)=>v===order.to[i]) ? "Waypoint" : "Moving post";
    bookmark(label+" G"+order.group,order.start+1,null,{group:order.group});
  }
  if (scene.redirect) bookmark("New orders",scene.redirect.tick+1);
  for (const [g,t] of scene.rules?.releases??[]) bookmark("Release G"+g,t+1);
  for (const e of scene.rules?.changes??[]) bookmark(e.blocked?"Closure requested":"Road open",e.tick+1);
  if (scene.rules?.deadline) bookmark("Deadline",scene.rules.deadline);
}

function syncLayout() {
  const paired=panes.length===2;
  el("panes").classList.toggle("paired",paired);
  el("remove").hidden=!paired;
  el("compare").textContent=paired?"Replace B":"Compare replay";
  el("message").hidden=true;
  refreshBookmarks();
  refreshHeat();
  draw();
}

function removeComparison() {
  if (panes.length===2) panes.pop().root.remove();
}

el("compare").onclick=()=>el("file").click();
el("remove").onclick=()=>{
  removeComparison();
  syncLayout();
};
function compareTo(data,label) {
  const pane=makePane(data,label,1);
  installCamera(pane);
  removeComparison();
  panes.push(pane);
  syncLayout();
}

el("file").onchange=async e=>{
  const file=e.target.files[0];
  if (!file) return;
  play(false);
  const message=el("message");
  message.hidden=false;
  message.textContent="Checking case and actor order…";
  el("compare").disabled=true;
  try {
    if (file.size>128*1024*1024) throw Error("Choose a replay under 128 MiB.");
    const data=readComparison(await file.text());
    compareTo(data,readableName(file.name));
  } catch(error) {
    message.textContent=error instanceof SyntaxError || error instanceof TypeError ?
      "Could not read the comparison. Choose a complete HTML replay." : error.message;
  } finally {
    el("file").value="";
    el("compare").disabled=false;
  }
};

el("name").textContent=scene.name.replaceAll("_"," ")+" · "+format(count)+" units";
el("case").textContent=recording.report.benchmark+" · Seed "+recording.seed+" · Order "+recording.order+" · "+hz+" Hz";
el("seek").max=frames.length-1;
el("seek").oninput=e=>seek(Number(e.target.value));
el("play").onclick=()=>{
  if (frame===frames.length-1) seek(0);
  play(!playing);
};
el("zoom-in").onclick=()=>zoomBy(2);
el("zoom-out").onclick=()=>zoomBy(.5);
el("analytics").ontoggle=()=>{if (el("analytics").open) drawChart()};
el("fit").onclick=()=>{fit();draw()};
el("chart").onclick=e=>seekTick(e.offsetX/el("chart").clientWidth*ticks);
el("metric").onchange=drawChart;
el("layer").onchange=()=>{refreshHeat();draw()};
el("trails").checked=count<=2000;
el("posts").checked=count<=100;
for (const key of ["posts","trails"]) el(key).onchange=draw;
el("unit").max=count-1;
el("unit").onchange=e=>focusUnit(e.target.valueAsNumber);
el("clear").onclick=()=>chooseUnit(null);
for (const group of [...groups.keys()].sort((a,b)=>a-b)) {
  const name=describeGroup(group);
  el("formation").add(new Option(name,group));
  text(el("legend"),"● "+name,agents[groups.get(group)[0]].goal?color(group):"#a5b1ad");
}
if (grid.ground.includes("Mud") || groundEvents.some(e=>e.ground==="Mud")) text(el("legend"),"■ Mud · reduced speed and grip","#dfa77e");
if (grid.ground.includes("Exposed") || groundEvents.some(e=>e.ground==="Exposed")) text(el("legend"),"■ Exposure costs points","#ff9ca4");
if (scene.rules.rally_radius) text(el("legend"),"◯ Settle inside the rally zone","#c8f592");
if (scene.rules.facility) {
  const {kind,dwell,capacity}=scene.rules.facility;
  const detail=capacity ? "Capacity "+format(capacity)+" · "+seconds(dwell)+" dwell" : "Separate crossing layers";
  text(el("legend"),"◯ "+kind+" · "+detail,"#ffc68d");
}
if (scene.rules.capture) {
  const z=scene.rules.capture;
  text(el("legend"),"◯ Hold with "+z.quorum+" units for "+seconds(z.hold_ticks)+" by "+seconds(z.closes),"#d9ed7f");
}
el("formation").onchange=e=>chooseGroup(e.target.value==="all"?null:Number(e.target.value));
window.onkeydown=e=>{
  if (e.target.closest("[data-slot=select-content]") || e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return;
  if (e.key==="Escape") {
    if (selected!==null) chooseUnit(null);
    else if (window.parent!==window) window.parent.postMessage("traffic:close","*");
    return;
  }
  if (e.target.closest("input,select,summary,button,a,[contenteditable]")) return;
  if (e.code==="Space") el("play").click();
  else if (e.key==="ArrowLeft" || e.key==="ArrowRight") seek(frame+(e.key==="ArrowLeft"?-1:1));
  else if (e.key==="+" || e.key==="=") zoomBy(2);
  else if (e.key==="-") zoomBy(.5);
  else if (e.key==="0") el("fit").click();
  else return;
  e.preventDefault();
};
window.onresize=draw;
if(window.parent!==window) {
  document.body.classList.add("embedded");
  // Keep the dialog’s comparison choice and share link in sync.
  document.querySelector("header").hidden=true;
}
installCamera(panes[0]);
if(paired)compareTo(checkedComparison(peers[second]),second);
else syncLayout();

// Embedded previews are opened by an explicit play action on the release site.
if (query.get("play") === "1" && !matchMedia("(prefers-reduced-motion: reduce)").matches) play(true);
