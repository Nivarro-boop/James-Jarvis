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
const [oldSetup, updatedSetup] = process.argv.slice(2);
const cfg=join(process.env.APPDATA,"local.jarvis.assistant");
const root=join(process.env.RUNNER_TEMP,"JamesTest");
const app=join(root,"James.exe");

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
{
  assert.ok(!existsSync(file) && !existsSync(dbfile));
  mkdirSync(cfg,{recursive:true});
  writeFileSync(file, JSON.stringify({setup_done:true, provider:"lmstudio", models:{lmstudio:"test-model"}, lmstudio_port:23541,
    telemetry:"off", speak:false, mic_enabled:false, hotkey:"", self_learning:false, save_history:true, user_name:"Installtest"}));
}
function install(version, setup) {
  console.log("Installiere",version);
  execFileSync(resolve(setup),["/S","/D="+root],{timeout:100000,stdio:"inherit"});
  assert.ok(existsSync(app), "James.exe fehlt in "+root);
  const product=execFileSync("powershell.exe",["-NoProfile","-Command","(Get-Item -LiteralPath '"+app+"').VersionInfo.ProductVersion"],{encoding:"utf8"}).trim();
  assert.equal(product,version);
  assert.equal(JSON.parse(readFileSync(file,"utf8")).user_name,"Installtest");
  console.log("Installiert",product,"Einstellungen erhalten");
}
install("1.1.3",oldSetup);
let requests=0;
let counter=0, planning=0, review=0, summaries=0, paused=false, resumed=false, transient=false;
let webTest=false, webSteps=0, budgetTest=false, budgetRequests=0;
const server=createServer(async (req,res)=>{
 let raw=""; for await(const chunk of req)raw+=chunk;
 const reply=(value,status=200)=>{res.writeHead(status,{"Content-Type":"application/json"});res.end(JSON.stringify(value));};
 if(req.url==="/v1/models")return reply({data:[{id:"test-model"}]});
 if(req.url!=="/v1/chat/completions")return reply({},404);
 requests++;
 const body=JSON.parse(raw);
 const system=body.messages[0].content;
 let message={role:"assistant",content:"Normal erfolgreich"};
 if(budgetTest){
   budgetRequests++;
   assert.ok(system.includes("Ausdauer – Planung")&&!body.tools);
   message.content="x".repeat(180000);
 }else if(webTest){
   if(system.includes("Ausdauer – Planung")) message.content="Nur angefragte Seiten vergleichen.";
   else if(system.includes("Ausdauer – Schlussprüfung")) message.content="Seiten nicht gelesen.";
   else if(system.includes("Ausdauer – Umsetzung")){
     assert.ok(body.tools.some(t=>t.function.name==="read_webpage"));
     if(!webSteps++){
       message={role:"assistant",content:"",tool_calls:["a","b","c"].map(s=>({id:"seite_"+s,type:"function",function:{name:"read_webpage",arguments:JSON.stringify({url:"https://example.org/"+s})}}))};
     }else{
       const denied=body.messages.filter(m=>m.role==="tool"&&m.tool_call_id?.startsWith("seite_"));
       assert.equal(denied.length,3);
       assert.ok(denied.every(m=>/abgelehnt/i.test(m.content)));
       message.content="Zugriff abgelehnt.";
     }
   }else throw new Error("Unbekannte Phase");
 }else if(system.includes("Ausdauer – Planung")){
   assert.ok(!body.tools);
   planning++;
   message.content="Zahlen vergleichen und Ergebnis prüfen.";
 }else if(system.includes("Ausdauer – Zwischenstand")){
   assert.ok(!body.tools);
   summaries++;
   message.content="Zwischenstand "+counter+" Berechnungen.";
 }else if(system.includes("Ausdauer – Schlussprüfung")){
   assert.ok(!body.tools);
   assert.ok(raw.includes("Entwurf Testrechnung"));
   review++; message.content="Schlussprüfung erfolgreich";
 }else if(system.includes("Ausdauer – Umsetzung")){
   assert.ok(body.tools.some(t=>t.function.name==="calc"));
   assert.ok(raw.includes("Zahlen vergleichen und Ergebnis prüfen."));
   if(!transient){transient=true;return reply({error:{message:"Temporärer Testfehler"}},503);}
   if(counter===6&&!resumed) {
      paused=true;
      return;
   }
   if(counter<13){
     counter++;
     message={role:"assistant",content:"",tool_calls:[{id:"rechnung_"+counter,type:"function",function:{name:"calc",arguments:JSON.stringify({expr:counter+"+1"})}}]};
   }else{
     message.content="Entwurf Testrechnung";
   }
 }
 reply({choices:[{index:0,message,finish_reason:message.tool_calls?"tool_calls":"stop"}]});
});
await new Promise(r=>server.listen(23541,"127.0.0.1",r));
let child;
async function start(){
 child=spawn(app,[],{cwd:root,stdio:"inherit"});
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
 assert.equal(initial,0);
 send("Ein kurzer Funktionstest");
 await until(()=>read("select id from jobs where status='completed'").length>initial,"Kein Auftrag gespeichert");
 assert.equal(read("select text from messages order by id desc limit 1")[0].text,"Normal erfolgreich");
 console.log("Standardchat über die echte Oberfläche und den Rust-Kern erfolgreich");
 {
   send("/ausdauer");
   await delay(500);
   input(["^k","+{TAB}","+{TAB}","+{TAB}","+{TAB}","{END}","+{TAB}","{END}"]);
   send("Vergleiche Testzahlen");
   await until(()=>paused,"Kein Zwischenstand");
   input(["{ESC}"]);
   await until(()=>read("select id from jobs where kind='endurance' and current_step='Pausiert'").length===1,"Pause fehlt");
   const saved=JSON.parse(read("select checkpoint from job_endurance")[0].checkpoint);
   console.log("Limits",saved.limits);
   assert.ok(saved.summary && saved.plan && saved.tokens_used>0);
   assert.deepEqual(saved.limits,{minutes:240,tokens:2000000});
   console.log("Zwischenstand mit Plan, Zusammenfassung und Budget gesichert. Neustart.");
   await stop();
   const before=requests;
   const pausedId=read("select id from jobs where kind='endurance'")[0].id;
   const workBefore=read("select id,step_key from job_steps where tool_name='calc' and status='done' and step_key not like 'context-%' order by id");
   assert.equal(workBefore.length,6);
   install("1.3.1",updatedSetup);
   {
     // Ab 1.3.0 schaltet ein Update den Selbstständig-Modus einmalig ein. Hier werden Rückfragen geprüft,
     // also gilt die bewusste Wahl „Fragt nach“.
     const chosen=JSON.parse(readFileSync(file,"utf8"));
     writeFileSync(file,JSON.stringify({...chosen,proactive:true,tool_permissions:{...chosen.tool_permissions,auto:false}}));
   }
   assert.deepEqual(JSON.parse(read("select checkpoint from job_endurance")[0].checkpoint),saved);
   await start();
   assert.equal(requests,before,"Ein pausierter Auftrag darf nicht von selbst weiterlaufen.");
   assert.equal(read("select id from jobs where kind='endurance' and current_step='Pausiert'")[0].id,pausedId);
   assert.deepEqual(JSON.parse(read("select checkpoint from job_endurance")[0].checkpoint),saved);
   assert.equal(planning,1);
   console.log("B1.1.3 → B1.3.1. Zwischenstand und sechs fertige Schritte erhalten. Kein automatischer Neustart.");
   resumed=true;
   send("/jobs");
   await delay(1200);
   input(["{TAB}","{ENTER}"]);
   await delay(500);
   input(["{TAB}","{TAB}","{TAB}","{TAB}","{TAB}","{ENTER}"]);
   await until(()=>read("select id from jobs where kind='endurance' and status='completed'").length===1,"Fortsetzung nicht als abgeschlossen markiert");
   assert.equal(read("select text from messages order by id desc limit 1")[0].text,"Schlussprüfung erfolgreich");
   assert.equal(planning,1);assert.equal(review,1);assert.ok(summaries>=2);
   assert.equal(read("select id from job_steps where tool_name='calc' and status='done' and step_key not like 'context-%'").length,13);
   assert.equal(read("select retry_of from jobs where kind='endurance' and status='completed'")[0].retry_of,pausedId);
   assert.equal(read("select id from jobs where kind='endurance' and status='retried'")[0].id,pausedId);
   assert.deepEqual(read("select id,step_key from job_steps where tool_name='calc' and status='done' and step_key not like 'context-%' order by id limit 6"),workBefore);
   console.log("13 Rechnungen, Neustart, Fortsetzung, Wiederholung nach HTTP 503 und Schlussprüfung erfolgreich");
   webTest=true;
   send("/ausdauer Vergleiche drei Seiten");
   await until(()=>webSteps===1,"Keine Freigabe angefordert");
   await delay(1100);
   input(["{ESC}"]);
   await until(()=>read("select text from messages order by id desc limit 1")[0]?.text==="Seiten nicht gelesen.","Ablehnung nicht verarbeitet");
   assert.equal(webSteps,2);
   assert.deepEqual(read("select status from job_steps where tool_name='read_webpage'").map(x=>x.status),["denied"]);
   console.log("Eine Ablehnung für drei Seiten, alle drei blockiert.");
   webTest=false;budgetTest=true;
   send("/ausdauer");
   await delay(500);
   input(["^k","+{TAB}","+{TAB}","+{TAB}","+{TAB}","{HOME}","+{TAB}","{HOME}"]);
   send("Kontrolliere das Budget");
   await until(()=>read("select id from jobs where last_error like '%Tokenbudget%'").length===1,"Tokenlimit nicht durchgesetzt");
   const restricted=JSON.parse(read("select checkpoint from job_endurance order by job_id desc limit 1")[0].checkpoint);
   assert.deepEqual(restricted.limits,{minutes:5,tokens:50000});
   assert.equal(budgetRequests,1);
   console.log("Kleinstes Budget unterbricht Testantwort ohne Folgeschritte.");
 }
} catch(error) {
 console.log("Modell", {counter,planning,review,summaries,paused,resumed,transient,webSteps,budgetRequests});
 console.error(error);
 if(existsSync(dbfile)) console.log(read("select id,title,status,current_step,last_error from jobs order by id"));
 throw error;
} finally {
 await stop(); server.closeAllConnections();server.close();
}
