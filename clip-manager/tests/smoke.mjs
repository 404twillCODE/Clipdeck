import {mkdir,writeFile} from "node:fs/promises";
import {fileURLToPath} from "node:url";
import {execFileSync} from "node:child_process";
import path from "node:path";
import {DatabaseSync} from "node:sqlite";
import assert from "node:assert/strict";
import {setTimeout as delay} from "node:timers/promises";
const [port,source,library]=process.argv.slice(2);
async function until(fn, label){let last;for(let i=0;i<120;i++){try{last=await fn();if(last)return last;}catch(e){last=e.message;}await delay(250);}throw Error(label+" timed out: "+String(last));}
const target=await until(async()=> (await(await fetch("http://127.0.0.1:"+port+"/json/list")).json()).find(t=>t.type==="page"&&t.url.includes("tauri.localhost")),"WebView2");
const ws=new WebSocket(target.webSocketDebuggerUrl);
await new Promise((resolve,reject)=>{ws.onopen=resolve;ws.onerror=reject});
const pending=new Map();let next=0;
ws.onmessage=e=>{const message=JSON.parse(e.data);if(["Log.entryAdded","Runtime.exceptionThrown"].includes(message.method)) console.error(JSON.stringify(message.params).slice(0,1600));if(message.id)pending.get(message.id)?.(message);};
function send(method,params){const id=++next;return new Promise(resolve=>{pending.set(id,m=>{pending.delete(id);resolve(m)});ws.send(JSON.stringify({method,params,id}));});}
async function evaluate(expression){const m=await send("Runtime.evaluate",{expression,returnByValue:true,awaitPromise:true});if(m.result?.exceptionDetails)throw Error(m.result.exceptionDetails.exception?.description||m.result.exceptionDetails.text);return m.result?.result?.value;}
const click=label=>evaluate("Array.from(document.querySelectorAll('button')).find(b=>b.textContent==="+JSON.stringify(label)+").click()");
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
function displayFixturePaths(root) {
 const replacements=[];
 const walker=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT);
 for(let node=walker.nextNode();node;node=walker.nextNode()){
    if(node.nodeValue.includes(root)){
      replacements.push([node,"nodeValue",node.nodeValue]);
      node.nodeValue=node.nodeValue.replaceAll(root,"D:\\Sample session");
    }
 }
 for(const el of document.querySelectorAll("input,textarea")){
   if(el.value.includes(root)){
     replacements.push([el,"value",el.value]);
     el.value=el.value.replaceAll(root,"D:\\Sample session");
   }
 }
 window.restoreFixtureLabels=()=>{for(const [el,key,value] of replacements)el[key]=value;delete window.restoreFixtureLabels;};
}
async function screenshot(screen) {
 const dir = new URL("../screenshots/", import.meta.url);
 await mkdir(dir, {recursive:true});
 await evaluate("("+displayFixturePaths.toString()+")("+JSON.stringify(path.dirname(source))+")");
 let previousColumns=0;
 try {
 for (const [width,height] of [[1280,720],[2560,1440]]) {
   await send("Emulation.setDeviceMetricsOverride",{width,height,deviceScaleFactor:1,mobile:false});
   await evaluate("new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))");
   if(screen==="library"){
     const columns=await evaluate("getComputedStyle(document.querySelector('.grid')).gridTemplateColumns.split(' ').length");
     assert(columns>previousColumns,"Gallery column count should grow with the viewport");
     previousColumns=columns;
   }
   const reply = await send("Page.captureScreenshot",{format:"png",fromSurface:true});
   assert(reply.result?.data,"Screenshot unavailable");
   await writeFile(fileURLToPath(new URL(screen+"-"+width+"x"+height+".png",dir)),Buffer.from(reply.result.data,"base64"));
 }
 } finally {await evaluate("window.restoreFixtureLabels()");}
}
try {
 await until(()=>evaluate("document.querySelector('h1')?.textContent==='SpliceWren'"),"Rust UI mount");
 await until(()=>evaluate("!document.querySelector('#capture').closest('[hidden]')"),"Setup");
 await screenshot("setup");
 const input=(selector,value)=>evaluate("(()=>{const el=document.querySelector("+JSON.stringify(selector)+");if(!el.getClientRects().length)throw Error('Hidden input');el.value="+JSON.stringify(value)+";el.dispatchEvent(new Event('input',{bubbles:true}));})()");
 await input("#capture textarea",source);await click("Continue");
 await input("#library-folder",library);await click("Continue");
 await click("Preview");
 await until(()=>evaluate("document.querySelector('footer').textContent.includes('replay.mp4')"),"Dry run");
 await click("Apply and start");
 await until(()=>evaluate("!document.querySelector('main').classList.contains('setup')"),"Wizard completion");
 await click("All"); await screenshot("empty-library");
 await click("Settings");
 for (const section of ["Naming","Vault","OBS","Companion","Cleanup","Startup","Advanced","Sorting"]) {
   await evaluate("Array.from(document.querySelectorAll('.settings-tabs button')).find(b=>b.textContent==="+JSON.stringify(section)+").click()");
   assert.equal(await evaluate("document.querySelector('main').dataset.section"),section);
 }
 await screenshot("settings");
 await click("Activity");
 await until(async()=>{await click("Recent clips");return evaluate("document.querySelector('footer').textContent.includes('001.mp4')")},"Verified copy");
 await screenshot("activity");
 await click("All");
 await click("Search / refresh");await until(()=>evaluate("document.querySelector('.grid button')?.textContent.includes('001.mp4')"),"Gallery");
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
    execFileSync(ffmpeg,["-v","error","-loop","1","-framerate","10","-i",png,"-i",original,"-map","0:v","-map","1:a","-t","3","-c:v","libopenh264","-pix_fmt","yuv420p","-c:a","copy",clip],{windowsHide:true});
    const row=insert.run(clip,clip,"fictional");
    db.prepare("INSERT INTO details VALUES(?,?,?,?)").run(row.lastInsertRowid,"2026-11-27","Summit Rally",3);
 }
 await click("Search / refresh");
 await until(()=>evaluate("document.querySelectorAll('.grid article').length===7"),"Sample library");
 await until(()=>evaluate("document.querySelectorAll('.poster img').length===7"),"Sample thumbnails");
 await screenshot("library");
 await evaluate("document.querySelector('.grid button').click()");
 await until(()=>evaluate("document.querySelector('#clip-player')?.readyState>=1"),"Metadata");
 await evaluate("document.querySelector('#clip-player').currentTime=1");
 assert(await until(()=>evaluate("document.querySelector('#clip-player').currentTime>=0.9 && !document.querySelector('#clip-player').seeking"),"Video seek"));
 await screenshot("inspector");
 await click("Player");await screenshot("player");
 await evaluate("Array.from(document.querySelectorAll('.inspector button')).find(b=>b.textContent==='Editor').click()");await screenshot("editor");
 await click("Mix audio tracks");await until(()=>evaluate("document.querySelectorAll('audio').length===2"),"Two independent audio tracks");
 await click("Details");
 await click("Toggle favorite");
 await until(()=>db.prepare("SELECT count(*) AS n FROM clips WHERE favorite=1").get().n===1,"Inspector favorite");
 await click("Close inspector");
 await click("Favorites");
 await until(()=>evaluate("document.querySelectorAll('.grid article').length===1"),"Favorites filter");
 await click("All");
 db.exec("BEGIN");
 for(let i=0;i<10000;i++) {
   const clip=path.join(path.dirname(original),"Fixture "+i+".mp4");
   const {lastInsertRowid}=insert.run(clip,clip,"synthetic");
   db.prepare("INSERT INTO details VALUES(?,?,?,?)").run(lastInsertRowid,"2026-11-28","Fixture League",30);
 }
 db.exec("COMMIT"); db.close();
 const before=performance.now();
 await click("Search / refresh");
 await until(()=>evaluate("document.querySelector('.grid button')?.textContent.includes('Fixture')"),"Large library");
 const loaded=performance.now();
 await evaluate("(()=>{const e=document.querySelector('.scroll-grid');e.scrollTop=e.scrollHeight/2;e.dispatchEvent(new Event('scroll'));})()");
 await until(()=>evaluate("!document.querySelector('.grid button').textContent.includes('9999')"),"Virtual scroll");
 console.log("10,007 indexed entries. First rendered window:",Math.round(loaded-before),"ms. Scroll and render:",Math.round(performance.now()-loaded),"ms. Mounted tiles:",await evaluate("document.querySelectorAll('.grid article').length"));
 await click("Settings");
 await click("Pause");console.log("UI smoke passed: preview, watcher copy, gallery, playback and seek.");
} finally {ws.close();}



