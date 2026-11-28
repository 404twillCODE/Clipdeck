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
try {
 await until(()=>evaluate("document.querySelector('h1')?.textContent==='Clip Manager'"),"Rust UI mount");
 await evaluate("(()=>{let s=document.querySelector('textarea'),l=document.querySelector('#library-folder');s.value="+JSON.stringify(source)+";s.dispatchEvent(new Event('input',{bubbles:true}));l.value="+JSON.stringify(library)+";l.dispatchEvent(new Event('input',{bubbles:true}));})()");
 await click("Preview");
 await until(()=>evaluate("document.querySelector('pre').textContent.includes('replay.mp4')"),"Dry run");
 await click("Apply and start");
 await until(async()=>{await click("Recent clips");return evaluate("document.querySelector('pre').textContent.includes('001.mp4')")},"Verified copy");
 await click("Search / refresh");await until(()=>evaluate("document.querySelector('.grid button')?.textContent.includes('001.mp4')"),"Gallery");
 await evaluate("document.querySelector('.grid button').click()");
 await until(()=>evaluate("document.querySelector('#clip-player')?.readyState>=1"),"Metadata");
 await evaluate("document.querySelector('#clip-player').currentTime=1");
 assert(await until(()=>evaluate("document.querySelector('#clip-player').currentTime>=0.9 && !document.querySelector('#clip-player').seeking"),"Video seek"));
 await click("Mix audio tracks");await until(()=>evaluate("document.querySelectorAll('audio').length===2"),"Two independent audio tracks");
 await click("Pause");console.log("UI smoke passed: preview, watcher copy, gallery, playback and seek.");
} finally {ws.close();}



