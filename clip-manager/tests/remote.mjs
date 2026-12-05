// Drives the gaming PC build while a second copy of the app serves its library.
import {existsSync, readdirSync, readFileSync, writeFileSync} from "node:fs";
import {writeFile} from "node:fs/promises";
import {fileURLToPath} from "node:url";
import path from "node:path";
import os from "node:os";
import {DatabaseSync} from "node:sqlite";
import assert from "node:assert/strict";
import {setTimeout as delay} from "node:timers/promises";

const [port, serverData, clientData] = process.argv.slice(2);
async function until(fn, label) {
  let last;
  for (let i = 0; i < 120; i++) {
    try { last = await fn(); if (last) return last; } catch (e) { last = e.message; }
    await delay(250);
  }
  throw Error(label + " timed out: " + String(last));
}
const target = await until(async () => (await (await fetch("http://127.0.0.1:" + port + "/json/list")).json())
  .find(t => t.type === "page" && t.url.includes("tauri.localhost")), "Companion window");
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((resolve, reject) => { ws.onopen = resolve; ws.onerror = reject; });
const pending = new Map(), crashes = [];
let next = 0;
ws.onmessage = e => {
  const m = JSON.parse(e.data);
  if (m.method === "Runtime.exceptionThrown") crashes.push(String(m.params.exceptionDetails.exception?.description||m.params.exceptionDetails.text).slice(0,900));if(m.method==="Runtime.consoleAPICalled")console.error(m.params.args.map(a=>a.value||a.description).join(" ").slice(0,900));
  if (m.id) pending.get(m.id)?.(m);
};
const send = (method, params) => new Promise(resolve => {
  const id = ++next;
  pending.set(id, m => { pending.delete(id); resolve(m); });
  ws.send(JSON.stringify({method, params, id}));
});
async function evaluate(expression) {
  const m = await send("Runtime.evaluate", {expression, returnByValue: true, awaitPromise: true, userGesture: true});
  if (m.result?.exceptionDetails) throw Error(m.result.exceptionDetails.exception?.description || m.result.exceptionDetails.text);
  return m.result?.result?.value;
}
const q = selector => "document.querySelector(" + JSON.stringify(selector) + ")";
const click = name => evaluate(q("[data-test='" + name + "']") + ".click()");
const tiles = () => evaluate("document.querySelectorAll('.tile').length");
await send("Runtime.enable", {});

const db = new DatabaseSync(path.join(serverData, "library.sqlite"));
db.exec("DELETE FROM details WHERE clip IN (SELECT id FROM clips WHERE digest='synthetic'); DELETE FROM clips WHERE digest='synthetic'");
const total = db.prepare("SELECT count(*) AS n FROM clips WHERE path<>''").get().n;
const fileOf = id => db.prepare("SELECT path FROM clips WHERE id=?").get(id)?.path;

try {
  await until(() => evaluate("window.__TAURI__.core.invoke('app_mode').then(m=>m==='remote')"), "Remote mode");
  await until(() => evaluate("!!document.querySelector('.latest .poster img')"), "Home from the other PC");
  await click("nav-Library");
  await click("refresh");
  await until(async () => (await tiles()) === total, "The other PC's library");
  await until(() => evaluate("!!document.querySelector(\"[data-test='view-Vertical clips']\")"), "Category tabs from the other PC");
  assert(!(await evaluate("document.querySelector('main').classList.contains('setup')")), "No setup on the gaming PC");
  await until(() => evaluate("document.querySelectorAll('.tile .poster img').length>=6"), "Thumbnails over the network");
  await until(() => evaluate("!!document.querySelector('.link-pill.on')"), "Connection status");

  // Open a clip that exists, by name.
  await evaluate("Array.from(document.querySelectorAll('.tile .open')).find(b=>b.title==='Overtime.mp4').click()");
  await until(() => evaluate("document.querySelector('#clip-player')?.readyState>=1"), "Video metadata from the other PC");
  assert((await evaluate("document.querySelector('#clip-player').src")).startsWith("http://clipdeck.localhost/clip/"));
  await until(() => evaluate("!document.querySelector('#clip-player').paused"), "Playback");
  await click("play");
  await evaluate("document.querySelector('#clip-player').currentTime=2");
  await until(() => evaluate("document.querySelector('#clip-player').currentTime>=1.9 && !document.querySelector('#clip-player').seeking"), "Seeking");
  await click("mix");
  await until(() => evaluate("document.querySelectorAll('audio').length===2 && Array.from(document.querySelectorAll('audio')).every(a=>a.readyState>=1)"), "Audio tracks over the network");

  const id = db.prepare("SELECT id FROM clips WHERE path LIKE '%Overtime.mp4'").get().id;
  await click("favorite");
  await until(() => db.prepare("SELECT favorite FROM clips WHERE id=?").get(id).favorite === 1, "Favorite saved on the other PC");

  await click("share");
  await click("share-save");
  await until(() => existsSync(path.join(clientData, "downloads", "Overtime [" + id + "].mp4")), "Downloaded copy");

  await click("mode-Editor");
  await until(() => evaluate("document.querySelectorAll('.filmstrip img').length>=10"), "Timeline frames from the other PC");
  await evaluate("(()=>{for(const [n,v] of [['trim-start','0'],['trim-end','1.4']]){const el=document.querySelector('[data-test='+n+']');el.value=v;el.dispatchEvent(new Event('input',{bubbles:true}));}})()");
  // The viewing computer trims the clip on the computer that has it.
  await click("save-trim");
  await delay(800);
  await click("save-trim");
  const root = path.dirname(path.dirname(path.dirname(fileOf(id))));
  await until(() => db.prepare("SELECT duration FROM details WHERE clip=?").get(id).duration < 3, "Trimmed on the streaming PC");
  await until(() => evaluate("document.querySelector('#clip-player')?.readyState>=1"), "Trimmed clip plays");
  await click("mode-Details");

  const leaked = await evaluate("document.body.innerText.toLowerCase().includes(" + JSON.stringify(os.userInfo().username.toLowerCase()) + ")");
  if (!leaked) {
    const shot = await Promise.race([send("Page.captureScreenshot", {format: "png"}), delay(8000)]);
    if (shot?.result?.data) await writeFile(fileURLToPath(new URL("../screenshots/viewer-remote.png", import.meta.url)), Buffer.from(shot.result.data, "base64"));
  }

  // Delete needs two clicks and removes the file on the other PC.
  const file = fileOf(id);
  await click("delete");
  assert(existsSync(file), "One click must not delete");
  await click("delete");
  await until(() => !existsSync(file), "Deleted on the other PC");
  await until(async () => (await tiles()) >= total - 1 && !(await evaluate("Array.from(document.querySelectorAll('.tile .open')).some(b=>b.title==='Overtime.mp4')")), "Gallery updated");
  // The library computer keeps one entry per computer, and says what version it is.
  assert.equal(readdirSync(path.join(serverData, "peer", "trusted")).length, 1, "One trusted computer");
  await click("link-status");
  await until(() => evaluate("document.querySelector('.computer.on')?.textContent.includes('Version ')"), "Computers page");
  // The viewing computer changes the setup of the one that has the clips.
  const saved = () => JSON.parse(readFileSync(path.join(serverData, "settings.json"), "utf8"));
  const invoke = (command, args) => evaluate("window.__TAURI__.core.invoke(" + JSON.stringify(command) + "," + JSON.stringify(args || {}) + ").then(()=>'ok',e=>String(e))");
  await click("nav-Settings");
  await click("tab-Clips and folders");
  await until(async () => (await evaluate("document.querySelector(\"[data-test='library-folder']\")?.value")) === saved().library, "Their folders shown here");
  await evaluate("(()=>{const el=document.querySelector(\"[data-test='game-folders']\");el.value='each';el.dispatchEvent(new Event('change',{bubbles:true}));})()");
  await click("preview");
  await until(() => evaluate("document.querySelector(\"[data-test='apply']\")?.disabled===false"), "Review over the network");
  await click("apply");
  await until(() => saved().options.game_folders === true, "Sorting changed on the other computer");
  assert.equal(await invoke("set_library_preference", {key: "notify", value: false}), "ok");
  for (const key of ["remote_delete", "remote_settings"])
    assert.notEqual(await invoke("set_library_preference", {key, value: true}), "ok", key + " is only changed there");
  // Switched off at the computer with the clips, nothing can be changed from here.
  const off = saved();
  off.preferences = {...off.preferences, remote_settings: false};
  writeFileSync(path.join(serverData, "settings.json"), JSON.stringify(off));
  assert((await invoke("stop")).includes("turned off"), "The switch there is obeyed");
  await click("nav-Library");
  await click("nav-Settings");
  await click("tab-Clips and folders");
  await until(() => evaluate("document.querySelector(\"[data-test='blocked']\")?.textContent.includes('turned off')"), "Says why");
  assert(!(await evaluate("!!document.querySelector(\"[data-test='apply']\")")), "No controls when switched off");
  if(crashes.length)console.error("CRASH",crashes);
  assert.deepEqual(crashes, [], "The interface threw an error");
  console.log("Remote smoke passed: browse, thumbnails, playback, seek, audio, favorite, download, trim, delete and settings.");
} finally {
  db.close();
  ws.close();
}
