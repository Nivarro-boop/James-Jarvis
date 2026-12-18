// Nur auf dem kurzlebigen Windows-Runner. Lokales Modellprotokoll mit festen Testantworten.

import {spawn,execFileSync} from "node:child_process";
import {setTimeout as delay} from "node:timers/promises";
import {createServer} from "node:http";
import {readFileSync,writeFileSync,mkdirSync,existsSync} from "node:fs";
import {join,resolve} from "node:path";
import {DatabaseSync} from "node:sqlite";
import assert from "node:assert/strict";
assert.equal(process.platform,"win32");
assert.equal(process.env.GITHUB_ACTIONS,"true");
const [version,setup] = process.argv.slice(2);
const cfg=join(process.env.APPDATA,"local.jarvis.assistant");
const root=join(process.env.RUNNER_TEMP,"JamesTest");
const app=join(root,"James.exe");
const baseline=version==="1.1.3";
const file=join(cfg,"settings.json");
const ps = command=>execFileSync("powershell.exe",["-NoProfile","-Command",command],{encoding:"utf8",timeout:14000});
function checkProcess(pid){
 console.log("App-Status",pid,"Datenbank vorhanden",existsSync(dbfile));
 console.log(ps(`
   Get-Process -Name James,msedgewebview2 -ErrorAction SilentlyContinue | Select-Object ProcessName,Id,SessionId,MainWindowTitle,Responding | Format-Table
   $app = Get-Process -Id ${pid} -ErrorAction SilentlyContinue
   if($app -and $app.MainWindowHandle -ne 0){
     Add-Type -AssemblyName UIAutomationClient
     Add-Type -AssemblyName UIAutomationTypes
     $win = [System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
     $all = $win.FindAll([System.Windows.Automation.TreeScope]::Children,[System.Windows.Automation.Condition]::TrueCondition)
     foreach($el in $all) { $el.Current.Name }
   }
   Get-ChildItem -Path "${'$'}{env:ProgramFiles(x86)}\\Microsoft\\EdgeWebView\\Application" -Name -ErrorAction SilentlyContinue
   exit 0`));
}
const dbfile=join(cfg,"jarvis.db");
if (baseline) {
  assert.ok(!existsSync(file) && !existsSync(dbfile));
  mkdirSync(cfg,{recursive:true});
  writeFileSync(file, JSON.stringify({setup_done:true, provider:"lmstudio", models:{lmstudio:"test-model"}, lmstudio_port:23541,
    telemetry:"off", speak:false, mic_enabled:false, hotkey:"", self_learning:false, save_history:true, user_name:"Installtest"}));
} else {
  assert.ok(existsSync(dbfile));
}
console.log("Installiere",version);
execFileSync(resolve(setup),["/S","/D="+root],{timeout:100000,stdio:"inherit"});
assert.ok(existsSync(app), "James.exe fehlt in "+root);
const product=execFileSync("powershell.exe",["-NoProfile","-Command","(Get-Item -LiteralPath '"+app+"').VersionInfo.ProductVersion"],{encoding:"utf8"}).trim();
assert.equal(product,version);
assert.equal(JSON.parse(readFileSync(file,"utf8")).user_name,"Installtest");
console.log("Installiert",product,"Einstellungen erhalten");
let requests=0;
const server=createServer(async (req,res)=>{
 let raw=""; for await(const chunk of req)raw+=chunk;
 const reply=(value,status=200)=>{res.writeHead(status,{"Content-Type":"application/json"});res.end(JSON.stringify(value));};
 if(req.url==="/v1/models")return reply({data:[{id:"test-model"}]});
 if(req.url!=="/v1/chat/completions")return reply({},404);
 requests++;
 const message={role:"assistant",content:"Normal erfolgreich"};
 reply({choices:[{index:0,message,finish_reason:"stop"}]});
});
await new Promise(r=>server.listen(23541,"127.0.0.1",r));
let child;
async function start(){
 const env={...process.env};
 if(!baseline){
   env.WEBVIEW2_USER_DATA_FOLDER = join(process.env.RUNNER_TEMP,"mini-test-"+Date.now());
   env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=23241 --force-renderer-accessibility --use-fake-ui-for-media-stream --use-fake-device-for-media-stream";
   if(existsSync("speech.wav"))env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS+=" --use-file-for-fake-audio-capture="+resolve("speech.wav");
 }
 child=spawn(app,[],{cwd:root,stdio:"inherit",env});
 child.on("error",console.error);
 await until(()=>existsSync(dbfile),"Startfehler");
 await delay(4500);
 assert.equal(child.exitCode,null);
 checkProcess(child.pid);
}
function input(keys){
 const command=`
 $ErrorActionPreference = 'Stop'
 Add-Type -AssemblyName System.Windows.Forms
 $shell = New-Object -ComObject WScript.Shell
 if(!$shell.AppActivate(${child.pid})){throw 'James nicht aktiv'}
 Start-Sleep -Milliseconds 250
 foreach($key in @(${keys.map(s=>"'"+s+"'").join(",")})){
   [System.Windows.Forms.SendKeys]::SendWait($key)
   Start-Sleep -Milliseconds 170
 }
 `;
 ps(command);
}
async function stop(){
 if(child && child.exitCode==null){
   try {execFileSync("taskkill",["/PID",String(child.pid),"/T","/F"],{stdio:"ignore"});}catch{}
 }
 child=null;await delay(1100);
}
function send(prompt){
 input(["^k","^a",prompt,"{ENTER}"]);
}
const read=(sql)=>{const db=new DatabaseSync(dbfile,{readOnly:true,timeout:6500});try{return db.prepare(sql).all()}finally{db.close()}};
async function until(test,label){
 for(let i=0;i<100;i++){if(test())return;await delay(200);}
 throw new Error(label);
}
try{
 await start();
 const initial=read("select id from jobs where status='completed'").length;
 assert.equal(initial,baseline?0:1);
 send("Ein kurzer Funktionstest");
 await until(()=>read("select id from jobs where status='completed'").length>initial,"Kein Auftrag gespeichert");
 assert.equal(read("select text from messages order by id desc limit 1")[0].text,"Normal erfolgreich");
 console.log("Standardchat über die echte Oberfläche und den Rust-Kern erfolgreich");
 if(!baseline) {
   const {run}=await import("./mini-smoke.mjs");
   const before=requests;
   send("/mini Zeige Merken");
   await delay(1200);
   console.log("Steuerelemente der App",ps(`
     Add-Type -AssemblyName UIAutomationClient
     Add-Type -AssemblyName UIAutomationTypes
     $app=Get-Process -Id ${child.pid}
     $win=[System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
     $els=$win.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
     $els | Select-Object -Last 56 | ForEach-Object {$_.Current.ControlType.ProgrammaticName + " " + $_.Current.Name.Substring(0,[Math]::Min(48,$_.Current.Name.Length))}
     $focus=[System.Windows.Automation.AutomationElement]::FocusedElement
     Write-Output ("Fokus " + $focus.Current.Name)
   `));
   input(["{ESC}"]);
   await delay(500);
   const savedCount=read("select count(*) as amount from messages")[0].amount;
   await run({pid:child.pid,input,ps,send,read,talk:false});
   assert.equal(requests,before);
   assert.equal(read("select id from jobs").length,2);
   assert.equal(read("select count(*) as amount from messages")[0].amount,savedCount);
   console.log("James Mini hat den eingestellten Modellserver nicht kontaktiert und nichts im Chat gespeichert.");
   await stop();
   const fresh={...JSON.parse(readFileSync(file,"utf8")),provider:"local",setup_done:false,models:{},speak:false,mic_enabled:false};
   writeFileSync(file,JSON.stringify(fresh));
   await start();
   await run({pid:child.pid,input,ps,send,read,talk:true});
   assert.equal(requests,before);
 }
} finally {
 await stop(); server.closeAllConnections();server.close();
}
