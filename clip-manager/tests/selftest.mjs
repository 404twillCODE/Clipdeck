// Runs the app's built-in self-test (see SELFTEST.md) on any system. Needs only Node.
//   node selftest.mjs <clipdeck program> <ffmpeg program> [--out dir] [--timeout seconds] [--show] [--screenshots] [--place x,y,w,h]
// It makes made-up clips in a temporary folder, starts the real app on them with the
// self-test switched on, waits for the app to finish, prints the report (failures as
// ::error:: annotations) and copies the report and screenshots to --out.
// It never touches real clips or an installed Clipdeck: everything is in one temporary folder.
import {mkdirSync,mkdtempSync,writeFileSync,readFileSync,existsSync,readdirSync,copyFileSync,realpathSync} from "node:fs";
import {spawn,execFileSync} from "node:child_process";
import {createServer} from "node:net";
import path from "node:path";
import os from "node:os";
const args=process.argv.slice(2);
const flag=(name,fallback)=>{const i=args.indexOf(name);if(i<0)return fallback;const v=args[i+1];args.splice(i,2);return v;};
const shots=args.includes("--screenshots");if(shots)args.splice(args.indexOf("--screenshots"),1);
const show=args.includes("--show");if(show)args.splice(args.indexOf("--show"),1);
const placeFlag=flag("--place",null);
const out=path.resolve(flag("--out","selftest-out"));
const timeout=Number(flag("--timeout","420"))*1000;
const [app,ffmpeg]=args.map(a=>path.resolve(a));
if(!app||!ffmpeg){console.error("usage: selftest.mjs <clipdeck program> <ffmpeg program> [--out dir] [--timeout s] [--show]");process.exit(2);}
const windows=process.platform==="win32";
const root=realpathSync(mkdtempSync(path.join(os.tmpdir(),"clipdeck-selftest-")));
const source=path.join(root,"source"),data=path.join(root,"data");
for(const d of [".Clips/Horizontal",".Clips/Vertical",".Recordings/2025-10-16"])mkdirSync(path.join(source,d),{recursive:true});
mkdirSync(data,{recursive:true});
// Where the window is put: the right half of the owner's 30-inch monitor on Windows, an
// ordinary spot elsewhere (a runner's screen is small).
const [px,py,pw,ph]=(placeFlag||"").split(",").map(Number);
const place=placeFlag?{x:px,y:py,width:pw,height:ph}:windows?{x:1600,y:-940,width:1280,height:800}:{x:60,y:80,width:1100,height:700};
writeFileSync(path.join(data,"window.json"),JSON.stringify(place));
// No "video sorted" pop-ups (they play a chime).
writeFileSync(path.join(data,"settings.json"),JSON.stringify({preferences:{notify:false}}));
const run=(...a)=>execFileSync(ffmpeg,["-v","error","-y",...a],{windowsHide:true});
const first=path.join(source,"replay.mp4");
run("-f","lavfi","-i","testsrc2=s=640x360:r=10","-f","lavfi","-i","sine=frequency=440","-f","lavfi","-i","sine=frequency=880","-map","0:v","-map","1:a","-map","2:a","-t","3","-c:a","aac","-c:v","libopenh264","-pix_fmt","yuv420p",first);
for(const n of ["game Backtrack.mp4","long session.mp4",".Recordings/2025-10-16/001.mp4"])copyFileSync(first,path.join(source,n));
const port=await new Promise(r=>{const s=createServer();s.listen(0,"127.0.0.1",()=>{const p=s.address().port;s.close(()=>r(p));});});
const env={...process.env,
  CLIP_MANAGER_SMOKE_DATA:data,CLIPDECK_SELFTEST:"walkthrough",CLIPDECK_SELFTEST_SOURCE:source,
  CLIPDECK_SELFTEST_FFMPEG:ffmpeg,CLIPDECK_SELFTEST_WINDOW:[place.x,place.y,place.width,place.height].join(","),
  CLIPDECK_TEST_PORT:String(port),...(shots?{CLIPDECK_SELFTEST_SCREENSHOTS:"1"}:{}),
  // WebKitGTK's GPU paths do not exist on a virtual screen.
  WEBKIT_DISABLE_DMABUF_RENDERER:"1",LIBGL_ALWAYS_SOFTWARE:"1",
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:"--mute-audio",WEBVIEW2_USER_DATA_FOLDER:path.join(root,"webview")};
// On Windows the window stays hidden unless asked (it is silent and out of the way either way).
if(windows&&!show)env.CLIPDECK_TEST_HIDDEN="1";
if(process.platform==="linux")env.GDK_BACKEND=process.env.GDK_BACKEND||"x11";
console.log("Self-test fixtures:",root);
const child=spawn(app,[],{env,stdio:["ignore","pipe","pipe"],windowsHide:true});
let log="";child.stdout.on("data",d=>log+=d);child.stderr.on("data",d=>log+=d);
const exit=new Promise(r=>child.on("exit",(code,signal)=>r({code,signal})));
const reportFile=path.join(data,"selftest-report.txt");
let shown=0;
const flush=()=>{if(!existsSync(reportFile))return;const lines=readFileSync(reportFile,"utf8").split("\n");lines.pop();for(;shown<lines.length;shown++)console.log(lines[shown].slice(0,400));};
const ticker=setInterval(flush,1000);
const result=await Promise.race([exit,new Promise(r=>setTimeout(()=>r({timeout:true}),timeout))]);
clearInterval(ticker);
if(result.timeout){child.kill();console.log("::error::Self-test timed out after "+timeout/1000+" seconds");}
flush();
const report=existsSync(reportFile)?readFileSync(reportFile,"utf8"):"";
mkdirSync(out,{recursive:true});
writeFileSync(path.join(out,"selftest-report.txt"),report);
writeFileSync(path.join(out,"app-output.txt"),log);
for(const f of ["activity.log","window.json"])if(existsSync(path.join(data,f)))copyFileSync(path.join(data,f),path.join(out,f));
const shotDir=path.join(data,"screenshots");
if(existsSync(shotDir))for(const f of readdirSync(shotDir)){copyFileSync(path.join(shotDir,f),path.join(out,f));console.log("Screenshot:",path.join(out,f));}
// Failures as annotations: readable on the run page without signing in.
for(const line of report.split("\n")){
  if(line.startsWith("FAIL "))console.log("::error title=Self-test step failed::"+line.slice(5).replace(/[\r\n]/g," "));
  else if(line.startsWith("WARN "))console.log("::warning title=Self-test step warned::"+line.slice(5).replace(/[\r\n]/g," "));
  else if(shots&&line.startsWith("NOSHOT "))console.log("::notice title=No screenshot::"+line.slice(7));
}
const passed=!result.timeout&&result.code===0&&/^RESULT PASS/m.test(report);
if(!passed){
  if(!result.timeout)console.log("::error title=Self-test failed::The app exited with "+(result.code??result.signal)+(report?"":" and wrote no report. Output: "+log.slice(-600).replace(/[\r\n]+/g," | ")));
  console.log("--- app output (tail)\n"+log.slice(-1500));
}
console.log(passed?"Self-test passed":"Self-test FAILED");
process.exit(passed?0:1);
