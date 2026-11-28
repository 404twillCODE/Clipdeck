import {link,mkdir,writeFile} from "node:fs/promises";
import {fileURLToPath} from "node:url";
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
async function screenshot(screen) {
 const dir = new URL("../screenshots/", import.meta.url);
 await mkdir(dir, {recursive:true});
 for (const [width,height] of [[1280,720],[2560,1440]]) {
   await send("Emulation.setDeviceMetricsOverride",{width,height,deviceScaleFactor:1,mobile:false});
   await evaluate("new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))");
   const reply = await send("Page.captureScreenshot",{format:"png",fromSurface:true});
   assert(reply.result?.data,"Screenshot unavailable");
   await writeFile(fileURLToPath(new URL(screen+"-"+width+"x"+height+".png",dir)),Buffer.from(reply.result.data,"base64"));
 }
}
try {
 await until(()=>evaluate("document.querySelector('h1')?.textContent==='SpliceWren'"),"Rust UI mount");
 await until(()=>evaluate("!document.querySelector('#capture').closest('[hidden]')"),"Setup");
 await screenshot("setup");
 await click("Library");
 await screenshot("empty-library");
 await click("Settings");
 await screenshot("settings");
 await evaluate("(()=>{let s=document.querySelector('textarea'),l=document.querySelector('#library-folder');s.value="+JSON.stringify(source)+";s.dispatchEvent(new Event('input',{bubbles:true}));l.value="+JSON.stringify(library)+";l.dispatchEvent(new Event('input',{bubbles:true}));})()");
 await click("Preview");
 await until(()=>evaluate("document.querySelector('footer').textContent.includes('replay.mp4')"),"Dry run");
 await click("Apply and start");
 await click("Activity");
 await until(async()=>{await click("Recent clips");return evaluate("document.querySelector('footer').textContent.includes('001.mp4')")},"Verified copy");
 await screenshot("activity");
 await click("Library");
 await click("Search / refresh");await until(()=>evaluate("document.querySelector('.grid button')?.textContent.includes('001.mp4')"),"Gallery");
 await until(()=>evaluate("document.querySelector('.poster img')?.complete"),"Thumbnail");
 const db=new DatabaseSync(path.join(process.env.CLIP_MANAGER_SMOKE_DATA,"library.sqlite"));
 const original=db.prepare("SELECT path FROM clips ORDER BY id LIMIT 1").get().path;
 const insert=db.prepare("INSERT INTO clips(source,path,digest) VALUES(?,?,?)");
 for (const name of ["Night Circuit","Pine Valley","Breakwater","Last Light","Ridge Run","Overtime"]) {
    const clip=path.join(path.dirname(original),name+".mp4");
    await link(original,clip);
    insert.run(clip,clip,"fictional");
 }
 await click("Search / refresh");
 await until(()=>evaluate("document.querySelectorAll('.grid article').length===7"),"Sample library");
 await screenshot("library");
 await evaluate("document.querySelector('.grid button').click()");
 await until(()=>evaluate("document.querySelector('#clip-player')?.readyState>=1"),"Metadata");
 await evaluate("document.querySelector('#clip-player').currentTime=1");
 assert(await until(()=>evaluate("document.querySelector('#clip-player').currentTime>=0.9 && !document.querySelector('#clip-player').seeking"),"Video seek"));
 await screenshot("inspector");
 await click("Player");await screenshot("player");
 await click("Editor");await screenshot("editor");
 await click("Mix audio tracks");await until(()=>evaluate("document.querySelectorAll('audio').length===2"),"Two independent audio tracks");
 await click("Details"); await click("Close inspector");
 db.exec("BEGIN");
 for(let i=0;i<10000;i++) {
   const clip=path.join(path.dirname(original),"Fixture "+i+".mp4");
   insert.run(clip,clip,"synthetic");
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



