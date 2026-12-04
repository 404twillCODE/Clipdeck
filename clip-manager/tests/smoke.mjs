import {mkdir,writeFile} from "node:fs/promises";
import {existsSync,readdirSync,statSync} from "node:fs";
import {fileURLToPath} from "node:url";
import {execFileSync} from "node:child_process";
import path from "node:path";
import os from "node:os";
import {DatabaseSync} from "node:sqlite";
import assert from "node:assert/strict";
import {setTimeout as delay} from "node:timers/promises";
const [port,source,library]=process.argv.slice(2);
async function until(fn, label){let last;for(let i=0;i<120;i++){try{last=await fn();if(last)return last;}catch(e){last=e.message;}await delay(250);}throw Error(label+" timed out: "+String(last));}
const target=await until(async()=> (await(await fetch("http://127.0.0.1:"+port+"/json/list")).json()).find(t=>t.type==="page"&&t.url.includes("tauri.localhost")),"WebView2");
const ws=new WebSocket(target.webSocketDebuggerUrl);
await new Promise((resolve,reject)=>{ws.onopen=resolve;ws.onerror=reject});
const pending=new Map();let next=0;const crashes=[];
ws.onmessage=e=>{const message=JSON.parse(e.data);if(["Log.entryAdded","Runtime.exceptionThrown"].includes(message.method)) console.error(JSON.stringify(message.params).slice(0,1600));if(message.method==="Runtime.exceptionThrown")crashes.push(String(message.params.exceptionDetails.exception?.description||message.params.exceptionDetails.text).slice(0,900));if(message.method==="Runtime.consoleAPICalled"&&message.params.type==="error")console.error("CONSOLE",message.params.args.map(a=>a.value||a.description).join(" ").slice(0,900));if(message.id)pending.get(message.id)?.(message);};
function send(method,params){const id=++next;return new Promise(resolve=>{pending.set(id,m=>{pending.delete(id);resolve(m)});ws.send(JSON.stringify({method,params,id}));});}
async function evaluate(expression){const m=await send("Runtime.evaluate",{expression,returnByValue:true,awaitPromise:true,userGesture:true});if(m.result?.exceptionDetails)throw Error(m.result.exceptionDetails.exception?.description||m.result.exceptionDetails.text);return m.result?.result?.value;}
const q=selector=>"document.querySelector("+JSON.stringify(selector)+")";
const click=name=>evaluate(q("[data-test='"+name+"']")+".click()");
function drawScene(i) {
 const c=document.createElement("canvas");c.width=640;c.height=360;
 const g=c.getContext("2d"), sky=["#686389","#68a6a7","#5998ac","#cc8692","#91a8bb","#bb927c"][i];
 const grad=g.createLinearGradient(0,0,0,360);grad.addColorStop(0,sky);grad.addColorStop(1,"#f4cb90");g.fillStyle=grad;g.fillRect(0,0,640,360);
 g.fillStyle="#ffe5aa";g.beginPath();g.arc(100+70*i,83,20+i,0,2*Math.PI);g.fill();
 function polygon(points,color){g.fillStyle=color;g.beginPath();points.forEach(([x,y],n)=>n?g.lineTo(x,y):g.moveTo(x,y));g.closePath();g.fill();}
 for (let layer=0;layer<3;layer++){const pts=[[0,360]];for(let x=-30;x<690;x+=32)pts.push([x,150+layer*34+35*Math.sin(x*.017+i+layer)+22*Math.cos(x*.049+layer)]);pts.push([680,360]);polygon(pts,["#737e8a","#546d75","#324e53"][layer]);}
 const h=182,b=310+60*Math.sin(i);polygon([[b,h],[b+7,h],[600,360],[52,360]],"#53565c");
 polygon([[b,h],[b+2,h],[81,360],[65,360]],"#e7dfbd");polygon([[b+6,h],[b+7,h],[594,360],[574,360]],"#e7dfbd");
 for(let j=0;j<5;j++){const y=h+4+(j*j)*7;polygon([[b,y],[b+2+j,y],[b+2+j*2,y+j*4],[b,y+j*4]],"#ead1a6");}
 g.fillStyle="#f6f5dd";g.font="bold 16px monospace";g.fillText("SPLIT  0"+(i+1),20,31);g.font="12px monospace";g.fillText("LAP  02 / 03",20,50);
 return c.toDataURL("image/png");
}
function displayFixturePaths(root, host) {
 const replacements=[];
 const walker=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT);
 for(let node=walker.nextNode();node;node=walker.nextNode()){
    if(node.nodeValue.includes(root)){
      replacements.push([node,"nodeValue",node.nodeValue]);
      node.nodeValue=node.nodeValue.replaceAll(root,"D:\\Sample session");
    }
 }
 for(const el of document.querySelectorAll("input,textarea")){
   // The options JSON holds the same paths with escaped backslashes.
   const escaped=JSON.stringify(root).slice(1,-1);
   if(el.value.includes(root)||el.value.includes(escaped)){
     replacements.push([el,"value",el.value]);
     el.value=el.value.replaceAll(escaped,"D:\\\\Sample session").replaceAll(root,"D:\\Sample session");
   }
 }
 window.restoreFixtureLabels=()=>{for(const [el,key,value] of replacements)el[key]=value;delete window.restoreFixtureLabels;};
}
async function screenshot(screen) {
 const dir = new URL("../screenshots/", import.meta.url);
 await mkdir(dir, {recursive:true});
 await delay(600);
 await evaluate("("+displayFixturePaths.toString()+")("+JSON.stringify(path.dirname(source))+")");
 // Screenshots are published, so this computer's own name is not shown in them.
 await evaluate("document.querySelectorAll('.computer h3').forEach(e=>{if(e.textContent==="+JSON.stringify(process.env.COMPUTERNAME||os.hostname())+")e.textContent='STREAM-PC'})");
 let previousColumns=0;
 try {
 for (const [width,height] of [[1280,720],[2560,1440]]) {
   await send("Emulation.setDeviceMetricsOverride",{width,height,deviceScaleFactor:1,mobile:false});
   await evaluate("new Promise(r=>{requestAnimationFrame(()=>requestAnimationFrame(r));setTimeout(r,500)})");
   if(screen==="library"){
     const columns=await evaluate("getComputedStyle(document.querySelector('.grid')).gridTemplateColumns.split(' ').length");
     assert(columns>previousColumns,"Gallery column count should grow with the viewport");
     previousColumns=columns;
   }
   await delay(600);
   await until(()=>evaluate("Array.from(document.querySelectorAll('.poster')).every(p=>p.querySelector('img')?.complete)"),"Thumbnails after resize");
   const leaked = await evaluate("[document.body.innerText,...Array.from(document.querySelectorAll('input,textarea'),e=>e.value)].join(' ').toLowerCase().includes("+JSON.stringify(os.userInfo().username.toLowerCase())+")");
   assert(!leaked, "A screenshot of "+screen+" would show the Windows user name");
   let reply;
   for(let attempt=0;attempt<4 && !reply?.result?.data;attempt++){
     reply = await Promise.race([send("Page.captureScreenshot",{format:"png",fromSurface:true}),delay(8000)]);
   }
   assert(reply?.result?.data,"Screenshot unavailable");
   await writeFile(fileURLToPath(new URL(screen+"-"+width+"x"+height+".png",dir)),Buffer.from(reply.result.data,"base64"));
 }
 } finally {await evaluate("window.restoreFixtureLabels()");}
}
try {
 await until(()=>evaluate("!!document.querySelector('.wordmark img.brand')"),"Rust UI mount");
 // Screenshots must not catch things half way through an animation.
 await send("Emulation.setEmulatedMedia",{features:[{name:"prefers-reduced-motion",value:"reduce"}]});
 // A fresh install asks what this computer does, once.
 await until(()=>evaluate("!!document.querySelector('[data-test=role-library]')"),"First launch");
 await screenshot("welcome");
 await click("role-library");
 await until(()=>evaluate("!!document.querySelector('[data-test=source-input]')"),"Setup");
 const input=(selector,value)=>evaluate("(()=>{const el="+q(selector)+";if(!el.getClientRects().length)throw Error('Hidden input');el.value="+JSON.stringify(value)+";el.dispatchEvent(new Event('input',{bubbles:true}));})()");
 const has=(selector,text)=>evaluate("!!"+q(selector)+"?.textContent.includes("+JSON.stringify(text)+")");
 await screenshot("setup");
 await input("[data-test=source-input]",source);await click("source-add");
 await until(()=>has(".folder-list",source),"Folder listed");
 await click("continue");
 // The main folder starts as the capture folder, with the existing folders picked up.
 const names={horizontal:"Horizontal clips",vertical:"Vertical clips",recordings:"Recordings"};
 const folder=kind=>evaluate(q("[data-test='category-"+names[kind]+"'] [data-test=category-folder]")+"?.value");
await until(async()=>(await folder("horizontal"))?.endsWith(".Clips\\Horizontal"),"Horizontal folder suggested");
 assert((await folder("vertical")).endsWith(".Clips\\Vertical"));
 assert((await folder("recordings")).endsWith(".Recordings"));
 assert.equal(await evaluate(q("[data-test=move-choice]")+".value"),"move");
 // Categories are the user's own: one can be added, renamed and removed again.
 const count=()=>evaluate("document.querySelectorAll('.wizard .rule').length");
 await click("add-category");await until(async()=>await count()===4,"Category added");
 await evaluate("(()=>{const el="+q("[data-test='category-Category 1'] [data-test=category-name]")+";el.value='Funny moments';el.dispatchEvent(new Event('change',{bubbles:true}));})()");
 await until(()=>evaluate("!!"+q("[data-test='category-Funny moments']")),"Category renamed");
 await evaluate(q("[data-test='category-Funny moments'] [aria-label='Remove category']")+".click()");
 await until(async()=>await count()===3,"Category removed");
 await screenshot("setup-folders");
 // Reaching the last step previews by itself.
 await click("continue");
 await until(()=>has("[data-test=output]","replay.mp4"),"Dry run");
 await until(()=>evaluate("!"+q("[data-test=apply]")+".disabled"),"Ready to confirm");
 await screenshot("setup-review");
 await click("apply");
 await until(()=>evaluate("!document.querySelector('main').classList.contains('setup')"),"Wizard completion");
 await click("nav-Library"); await screenshot("empty-library");
 await click("nav-Settings");
 for (const section of ["Games","Recording and OBS","Storage and cleanup","This computer","Updates and about","Clips and folders"]) {
   await click("tab-"+section);
   assert.equal(await evaluate("document.querySelector('main').dataset.section"),section);
 }
 // Every version's notes are kept under Updates; a fresh install is not shown them as news.
 await click("tab-Updates and about");await click("patch-notes");
 await until(()=>evaluate("document.querySelector('[data-test=\"patch-notes-list\"]')?.innerText.includes('Version 1.0.0')"),"Patch notes listed");
 assert.equal(await evaluate("!!document.querySelector('[data-test=\"whats-new\"]')"),false,"no news on a fresh install");
 await click("tab-Games");
 await screenshot("settings");
 const sorted=kind=>{const root=path.join(source,kind);return readdirSync(root).filter(day=>day!=="2025-10-16").some(day=>existsSync(path.join(root,day,"001.mp4")));};
 await until(()=>[".Clips/Horizontal",".Clips/Vertical",".Recordings"].every(sorted),"Each kind moved to its folder");
 await until(()=>!readdirSync(source).some(name=>name.endsWith(".mp4")),"Capture folder emptied");
 await click("nav-Settings");await click("tab-Storage and cleanup");
 await until(async()=>{await click("activity-recent");return has("[data-test=output]","001.mp4")},"Recent clips");
 await screenshot("activity");
 await click("nav-Library");
 await click("refresh");await until(()=>has(".tile .open","001.mp4"),"Gallery");
 await until(()=>evaluate("document.querySelector('.poster img')?.complete"),"Thumbnail");
 const db=new DatabaseSync(path.join(process.env.CLIP_MANAGER_SMOKE_DATA,"library.sqlite"));
 db.prepare("UPDATE details SET day='2026-11-27',game=?").run("Training Circuit");
 const original=db.prepare("SELECT path FROM clips ORDER BY id LIMIT 1").get().path;
 const insert=db.prepare("INSERT INTO clips(source,path,digest) VALUES(?,?,?)");
 for (const name of ["Night Circuit","Pine Valley","Breakwater","Last Light","Ridge Run","Overtime"]) {
    const clip=path.join(path.dirname(original),name+".mp4");
    const index=["Night Circuit","Pine Valley","Breakwater","Last Light","Ridge Run","Overtime"].indexOf(name);
    const image=await evaluate("("+drawScene.toString()+")("+index+")");
    const png=path.join(process.env.CLIP_MANAGER_SMOKE_DATA,name+".png");
    await writeFile(png,Buffer.from(image.split(",")[1],"base64"));
    const ffmpeg=fileURLToPath(new URL("../target/release/media/ffmpeg.exe",import.meta.url));
    execFileSync(ffmpeg,["-v","error","-loop","1","-framerate","10","-i",png,"-i",original,"-map","0:v","-map","1:a","-vf",name==="Overtime"?"scale=640:272,pad=640:360:0:44":"null","-t","3","-c:v","libopenh264","-pix_fmt","yuv420p","-c:a","copy",clip],{windowsHide:true});
    const row=insert.run(clip,clip,"fictional");
    db.prepare("INSERT INTO details VALUES(?,?,?,?)").run(row.lastInsertRowid,"2026-11-27","Summit Rally",3);
 }
 await click("refresh");
 await until(()=>evaluate("document.querySelectorAll('.tile').length===10"),"Sample library");
 await until(()=>evaluate("document.querySelectorAll('.tile .poster img').length===10"),"Sample thumbnails");
 assert(await evaluate("Array.from(document.querySelectorAll('.tile .poster img')).every(i=>i.getBoundingClientRect().width>180 && i.getBoundingClientRect().height>120)"), "Thumbnails must be visible");
 await screenshot("library");
 // Home shows the newest video large, and the sorted ones wait in Review.
 await click("nav-Home");
 await until(()=>evaluate("!!document.querySelector('.latest .poster img')&&document.querySelectorAll('.cards .card').length>=3"),"Home");
 await until(()=>evaluate("Array.from(document.querySelectorAll('.cards .poster img')).every(i=>i.complete)"),"Home cards");
 await screenshot("home");
const look=()=>evaluate("document.querySelector('[data-test=search-input]').focus()");
 await look();
 await input("[data-test=search-input]","Ridge");
 await until(()=>has(".search-results","Ridge Run"),"Search finds a video");
 await screenshot("search");
 await evaluate("document.querySelector('[data-test=search-input]').dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))");
 await until(()=>evaluate("!document.querySelector('.search-results')"),"Search closes");
 await click("home-review");
 await until(()=>evaluate("!!document.querySelector('#review-player')"),"Review");
 await until(()=>evaluate("document.querySelector('#review-player').readyState>=1"),"Review plays the video");
 await screenshot("review");
 // Sound is on, and Trim is one press from here, coming back to the same clip.
 assert.equal(await evaluate("document.querySelector('#review-player').muted"),false,"Sound on in review");
 await click("review-sound");
 await until(()=>evaluate("document.querySelector('#review-player').muted"),"Mute");
 await click("review-sound");
 const reviewing=await evaluate("document.querySelector('[data-test=review-rename]').textContent");
 await click("review-trim");
 await until(()=>evaluate("!!document.querySelector('.inspector.editing .trim')"),"Trim from review");
 await until(()=>evaluate("document.querySelector('#clip-player')?.readyState>=1"),"Clip to trim");
 await click("close-inspector");
 await until(()=>evaluate("document.querySelector('[data-test=review-rename]')?.textContent==="+JSON.stringify(reviewing)),"Back to the same clip");
 await until(()=>evaluate("document.querySelector('#review-player')?.readyState>=1"),"Review plays again");
 const waiting=()=>evaluate("document.querySelector('.review-count').textContent");
 const first=await waiting();
 await click("review-keep");
 await until(async()=>(await waiting())!==first,"Keep moves on");
 await until(()=>db.prepare("SELECT count(*) AS n FROM tags WHERE tag='reviewed'").get().n===1,"Kept clip is tagged");
 const kept=db.prepare("SELECT count(*) AS n FROM clips WHERE path<>''").get().n;
 await click("review-delete");
 await until(()=>has(".marked","1 marked"),"Delete only marks");
 assert.equal(db.prepare("SELECT count(*) AS n FROM clips WHERE path<>''").get().n,kept,"Nothing is deleted before confirming");
 await evaluate(q(".marked button.quiet")+".click()");
 await until(()=>evaluate("document.querySelector('.marked').hidden"),"Marks cleared");
 await click("nav-Library");
 await until(()=>evaluate("document.querySelectorAll('[data-test^=view-]').length>=6"),"Tabs from the categories");
 await click("view-Vertical clips");
 await until(()=>evaluate("document.querySelectorAll('.tile').length===1"),"Category tab filters");
 await click("view-All");
 await until(()=>evaluate("document.querySelectorAll('.tile').length===10"),"All videos again");
 await evaluate("document.querySelector('.tile .open').dispatchEvent(new MouseEvent(`dblclick`,{bubbles:true}))");
 await until(()=>evaluate("document.querySelector('#clip-player')?.readyState>=1"),"Metadata");
 // Opening a clip starts it, filling the window beside the sidebar.
 await until(()=>evaluate("!document.querySelector('#clip-player').paused"),"Starts playing");
 await click("play");
 await until(()=>evaluate("document.querySelector('#clip-player').paused"),"Pause button");
 await click("play");
 await until(()=>evaluate("!document.querySelector('#clip-player').paused"),"Play button");
 await click("play");
 await until(()=>evaluate("document.querySelector('#clip-player').paused"),"Paused again");
 const choose=(name,value)=>evaluate("(()=>{const el="+q("[data-test='"+name+"']")+";el.value="+JSON.stringify(value)+";el.dispatchEvent(new Event('change',{bubbles:true}));})()");
 await click("speed");
 await until(()=>evaluate("document.querySelector('#clip-player').playbackRate===1.5"),"Playback speed");
 for (let i = 0; i < 4; i++) await click("speed");
 await send("Emulation.setDeviceMetricsOverride",{width:1600,height:720,deviceScaleFactor:1,mobile:false});
 await evaluate("window.dispatchEvent(new Event('resize'))");
 // The black bars are left out: the video is drawn larger than it would fit whole.
 await until(()=>evaluate("(()=>{const v=document.querySelector('#clip-player').getBoundingClientRect(),s=document.querySelector('.stage').getBoundingClientRect();return v.height>Math.min(s.height,s.width*360/640)*1.05})()"),"Black bars removed");
 // A web view that ignores the full screen request (the Mac's) still gets full screen: the window does it.
 await evaluate("window.__realFull=Element.prototype.requestFullscreen;Element.prototype.requestFullscreen=function(){return Promise.resolve()};document.querySelector('.stage').dispatchEvent(new MouseEvent('dblclick',{bubbles:true}))");
 await until(()=>evaluate("!!document.querySelector('.player.faux-full')"),"Own full screen when the browser ignores the request");
 await until(()=>evaluate("getComputedStyle(document.querySelector('.controls')).opacity==='0'"),"Controls hide in own full screen");
 await until(()=>evaluate("(()=>{const p=document.querySelector('.player').getBoundingClientRect();return Math.abs(p.height-window.innerHeight)<2&&Math.abs(p.width-window.innerWidth)<2})()"),"Player fills the window");
 await evaluate("window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))");
 await until(()=>evaluate("!document.querySelector('.player.faux-full')"),"Escape leaves own full screen");
 await evaluate("Element.prototype.requestFullscreen=window.__realFull");
 // Full screen gives the whole screen to the video and hides the controls while the mouse rests.
 await evaluate("document.querySelector('.player').requestFullscreen().then(()=>true)");
 await until(()=>evaluate("document.fullscreenElement?.classList.contains('player')"),"Full screen");
 await until(()=>evaluate("getComputedStyle(document.querySelector('.controls')).opacity==='0'"),"Controls hide in full screen");
 await until(()=>evaluate("(()=>{const p=document.querySelector('.player').getBoundingClientRect(),s=document.querySelector('.stage').getBoundingClientRect();return Math.abs(s.height-p.height)<2})()"),"Video fills the screen");
 await screenshot("fullscreen");
 await evaluate("document.querySelector('.player').dispatchEvent(new MouseEvent('mousemove',{bubbles:true}))");
 await until(()=>evaluate("getComputedStyle(document.querySelector('.controls')).opacity==='1'"),"Controls return when the mouse moves");
 await evaluate("document.exitFullscreen()");
 await until(()=>evaluate("!document.fullscreenElement"),"Left full screen");
 // Back and next walk through the library, and the name is edited by clicking it.
 const named=()=>evaluate("document.querySelector('[data-test=rename]')?.textContent");
 const opened=await named();
 await click("next-clip");
 await until(async()=>(await named())!==opened,"Next clip");
 await click("prev-clip");
 await until(async()=>(await named())===opened,"Previous clip");
 const retitle=async name=>{await click("rename");await until(()=>evaluate("!!document.querySelector('[data-test=rename-input]')"),"Name box");await input("[data-test=rename-input]",name);await evaluate("document.querySelector('[data-test=rename-input]').dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}))");await until(async()=>(await named())===name,"Renamed to "+name);};
 await retitle("Photo finish");
 assert(existsSync(path.join(path.dirname(original),"Photo finish.mp4")),"The file was renamed");
 await retitle(opened);
 await until(()=>evaluate("document.querySelector('#clip-player')?.readyState>=1"),"Playing after rename");
 await click("share");
 await until(()=>evaluate("!!document.querySelector('[data-test=share-copy]')"),"Share");
 await screenshot("share");
 await evaluate("window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}))");
 await until(()=>evaluate("!document.querySelector('.dialog')&&!!document.querySelector('.inspector')"),"Share closes");
 await evaluate("document.querySelector('#clip-player').currentTime=1");
 assert(await until(()=>evaluate("document.querySelector('#clip-player').currentTime>=0.9 && !document.querySelector('#clip-player').seeking"),"Video seek"));
 await screenshot("player");
 await click("mode-Editor");
 await input("[data-test=trim-start]","0.5");await input("[data-test=trim-end]","2.5");
 await until(()=>has(".trim .selection","0:02.0"),"Trim handles");
 await until(()=>evaluate("document.querySelectorAll('.filmstrip img').length>=10"),"Timeline frames");
 await click("play-cut");
 await until(()=>evaluate("(()=>{const v=document.querySelector('#clip-player');return v.paused&&v.currentTime>=2.4})()"),"Selection stops at its end");
 await screenshot("editor");
 await click("mix");await until(()=>evaluate("document.querySelectorAll('audio').length===2"),"Two independent audio tracks");
 await click("mode-Details");await screenshot("details");
 await click("favorite");
 await until(()=>db.prepare("SELECT count(*) AS n FROM clips WHERE favorite=1").get().n===1,"Inspector favorite");
 await until(()=>evaluate("document.querySelector('[data-test=favorite]').getAttribute('aria-pressed')==='true'"),"Favorite shown");
 await click("close-inspector");
 await click("view-Favorites");
 await until(()=>evaluate("document.querySelectorAll('.tile').length===1"),"Favorites filter");
 await click("view-All");
 await until(()=>evaluate("document.querySelectorAll('.tile').length===10"),"All clips again");
 // Choosing another sidebar item leaves the open clip.
 await evaluate("document.querySelector('.tile .open').dispatchEvent(new MouseEvent(`dblclick`,{bubbles:true}))");
 await until(()=>evaluate("!!document.querySelector('.inspector')"),"Viewer open");
 await click("nav-Home");
 await until(()=>evaluate("!document.querySelector('.inspector')&&!document.querySelector('#clip-player')"),"Sidebar leaves the clip");
 await click("nav-Library");
 await until(()=>evaluate("document.querySelectorAll('.tile').length===10"),"Back to all clips");
 // Closing a clip while its requests are still running must not break the interface.
 await evaluate("document.querySelector('.tile .open').dispatchEvent(new MouseEvent(`dblclick`,{bubbles:true}))");
 await until(()=>evaluate("!!document.querySelector(\"[data-test='mix']\")"),"Inspector reopened");
 await click("mix");await click("close-inspector");
 await delay(4000);
 await evaluate("document.querySelectorAll('.tile .open')[1].dispatchEvent(new MouseEvent(`dblclick`,{bubbles:true}))");
 await click("close-inspector");
 await delay(1500);
 // A game's name is corrected once, for every clip that has it.
 await click("nav-Settings");await click("tab-Games");
 await until(()=>evaluate("!!document.querySelector('[data-test=\"game-Training Circuit\"]')"),"Games listed");
 // The game being played now can be named here; what it is depends on what is in front.
 const playing=await evaluate("window.__TAURI__.core.invoke('game_now')");
 assert(typeof playing.name==="string"&&typeof playing.picked==="boolean","game_now answers");
 await until(()=>evaluate("document.body.innerText.includes('Playing now')"),"Playing now box");
 await evaluate("(()=>{const el=document.querySelector('[data-test=\"game-Training Circuit\"]');el.value='Practice Track';el.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));})()");
 await until(()=>db.prepare("SELECT count(*) AS n FROM details WHERE game='Practice Track'").get().n===4,"Game renamed everywhere");
 await screenshot("games");
 // The Games page lists each game with its clips; the top bar has no Computers tab any more.
 await click("nav-Home");await click("nav-Library");await click("all-games");
 await until(()=>evaluate("!!document.querySelector('[data-test=\"games-Practice Track\"]')"),"Games page lists the game");
 assert.equal(await evaluate("!document.querySelector('[data-test=\"nav-Computers\"]')"),true,"no Computers tab");
 await screenshot("games-page");
 // Trimming replaces the clip itself, after a second press.
 await click("nav-Library");
 await until(()=>evaluate("document.querySelectorAll('.tile').length===10"),"Library before trimming");
 await evaluate("Array.from(document.querySelectorAll('.tile .open')).find(b=>b.title==='Pine Valley.mp4').dispatchEvent(new MouseEvent(`dblclick`,{bubbles:true}))");
 await until(()=>evaluate("document.querySelector('#clip-player')?.readyState>=1"),"Clip to trim for good");
 await click("mode-Editor");
 await input("[data-test=trim-end]","1.5");
 const target=db.prepare("SELECT id,path FROM clips WHERE path LIKE '%Pine Valley.mp4'").get();
 const wasLength=statSync(target.path).size;
 await click("save-trim");
 await delay(500);
 assert.equal(statSync(target.path).size,wasLength,"One press must not trim");
 await delay(300);
 await click("save-trim");
 await until(()=>db.prepare("SELECT duration FROM details WHERE clip=?").get(target.id).duration<3,"Clip trimmed in place");
 assert(statSync(target.path).size<wasLength,"The file itself is shorter");
 assert.equal(db.prepare("SELECT count(*) AS n FROM clips WHERE path<>''").get().n,10,"No extra copy was made");
 await until(()=>evaluate("document.querySelector('#clip-player')?.readyState>=1&&document.querySelector('#clip-player').duration<2.8"),"Player shows the trimmed clip");
 // A recording shaped like OBS writes them: 60 fps, keyframes two seconds apart, two
 // audio tracks, in MKV.
 await click("close-inspector");
 const long=path.join(path.dirname(target.path),"Obs shaped.mkv");
 execFileSync(fileURLToPath(new URL("../target/release/media/ffmpeg.exe",import.meta.url)),["-v","error","-f","lavfi","-i","testsrc2=s=640x360:r=60","-f","lavfi","-i","sine=frequency=300","-f","lavfi","-i","sine=frequency=600","-map","0:v","-map","1:a","-map","2:a","-t","60","-c:v","libopenh264","-g","120","-c:a","aac",long],{windowsHide:true});
 await evaluate("window.__TAURI__.core.invoke('index_library')");
 await click("refresh");
 await until(()=>evaluate("Array.from(document.querySelectorAll('.tile .open')).some(b=>b.title==='Obs shaped.mkv')"),"MKV listed");
 await evaluate("Array.from(document.querySelectorAll('.tile .open')).find(b=>b.title==='Obs shaped.mkv').dispatchEvent(new MouseEvent(`dblclick`,{bubbles:true}))");
 await until(()=>evaluate("document.querySelector('#clip-player')?.duration>59"),"MKV plays");
 await click("mode-Editor");await evaluate("(()=>{const e=document.querySelector('[data-test=trim-start]');e.value=document.querySelector('#clip-player').duration-5;e.dispatchEvent(new Event('input',{bubbles:true}))})()");await click("save-trim");await delay(800);await click("save-trim");
 await until(()=>evaluate("/Trimmed to [5-8] seconds/.test(document.querySelector('.toast')?.textContent||'')"),"MKV trimmed to about five seconds");
 await until(()=>evaluate("document.querySelector('#clip-player')?.duration<8.5"),"Player shows the short MKV");
 console.log("OBS shaped MKV, last 5 seconds kept:",await evaluate("document.querySelector('.toast span').textContent"));
 await click("delete");await click("delete");
 await until(()=>!existsSync(long),"Deleted straight after opening a long clip");
 await click("link-status");await until(()=>evaluate("!!document.querySelector('.computer.mine h3')?.textContent"),"This computer");
 await screenshot("computers");
 await click("nav-Settings");await until(()=>evaluate("!!document.querySelector('.settings-tabs')"),"Interface still responds");
 assert.deepEqual(crashes,[],"The interface threw an error");
 await click("nav-Library");
 db.exec("BEGIN");
 for(let i=0;i<10000;i++) {
   const clip=path.join(path.dirname(original),"Fixture "+i+".mp4");
   const {lastInsertRowid}=insert.run(clip,clip,"synthetic");
   db.prepare("INSERT INTO details VALUES(?,?,?,?)").run(lastInsertRowid,"2026-11-28","Fixture League",30);
 }
 db.exec("COMMIT"); db.close();
 const before=performance.now();
 await click("refresh");
 await until(()=>has(".tile .open","Fixture"),"Large library");
 const loaded=performance.now();
 const scrollTo=expression=>evaluate("(()=>{const e=document.querySelector('.scroll-grid');e.scrollTop="+expression+";e.dispatchEvent(new Event('scroll'));})()");
 await evaluate("window.firstTile=document.querySelector('.tile')");
 await scrollTo("12");await delay(250);
 assert(await evaluate("window.firstTile===document.querySelector('.tile')"),"A small scroll must not rebuild tiles");
 await scrollTo("e.scrollHeight/2");
 await until(()=>evaluate("!document.querySelector('.tile .open').textContent.includes('9999')"),"Virtual scroll");
 console.log("10,007 indexed entries. First rendered window:",Math.round(loaded-before),"ms. Scroll and render:",Math.round(performance.now()-loaded),"ms. Mounted tiles:",await evaluate("document.querySelectorAll('.tile').length"));
 await click("nav-Settings");await click("tab-Clips and folders");
 await click("pause");assert.deepEqual(crashes,[],"The interface threw an error");
 // Start serving this library to the gaming PC build for the second half of the test.
 await evaluate("window.__TAURI__.core.invoke('enable')");console.log("UI smoke passed: setup, preview, watcher copy, gallery, playback, trim and seek.");
} finally {ws.close();}
