// Nur für das kurzlebige Windows-Testsystem. Feste Beispieldaten, kein Modellserver.
import {spawn,execFileSync} from "node:child_process";
import {setTimeout as delay} from "node:timers/promises";
import {readFileSync,writeFileSync,mkdirSync,existsSync} from "node:fs";
import {join} from "node:path";
import {DatabaseSync} from "node:sqlite";
import assert from "node:assert/strict";
assert.equal(process.platform,"win32");
assert.equal(process.env.GITHUB_ACTIONS,"true");
const configDir=join(process.env.APPDATA,"local.jarvis.assistant");
const root=join(process.env.RUNNER_TEMP,"JamesTest");
const app=join(root,"James.exe");
const dbfile=join(configDir,"jarvis.db");
const settings=join(configDir,"settings.json");
const model="Qwen3.5-2B-Q4_K_M.gguf";
assert.ok(existsSync(app));
assert.ok(existsSync(join(process.env.LOCALAPPDATA,"James","models",model)));
mkdirSync(configDir,{recursive:true});
writeFileSync(settings,JSON.stringify({
  setup_done:true, provider:"local", auto_cloud:"", models:{local:model}, telemetry:"off",
  speak:false,mic_enabled:false,hotkey:"",self_learning:false,save_history:true,
  tool_permissions:{web:false,pc:false,music:false,notes:false,business:false,memory:false,
    google_read:false,google_write:false,connectors:false,shell:false,quick:false}
}));
const read=(sql)=>{const db=new DatabaseSync(dbfile,{readOnly:true,timeout:6500});try{return db.prepare(sql).get()}finally{db.close()}};
const child=spawn(app,[],{cwd:root,stdio:"inherit",env:{...process.env,
  WEBVIEW2_USER_DATA_FOLDER:join(process.env.RUNNER_TEMP,"offline-view"),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:"--disable-background-networking --proxy-server=http://127.0.0.1:1"}});
try {
  await delay(6000);
  assert.equal(child.exitCode,null);
  const lastId=read("select coalesce(max(id),0) as last from jobs").last;
  execFileSync("powershell.exe",["-NoProfile","-Command",[
   "$ErrorActionPreference = 'Stop'",
   "Add-Type -AssemblyName System.Windows.Forms",
   "$shell = New-Object -ComObject WScript.Shell",
   "if(!$shell.AppActivate("+child.pid+")){throw 'James nicht aktiv'}",
   "Start-Sleep -Milliseconds 350",
   "foreach($key in @('^k','^a','/ausdauer Welcher Ort ist das Ziel im folgenden Satz? Wir reisen von Wien nach Graz. Nenne nur den Zielort. Nutze keine Werkzeuge.','{ENTER}')){[System.Windows.Forms.SendKeys]::SendWait($key);Start-Sleep -Milliseconds 230}"
  ].join("\n")],{timeout:15000});
  let job,lastStep;
  for(let i=0;i<510;i++){
    job=read("select id,kind,status,current_step,last_error from jobs where id>"+lastId+" order by id desc limit 1");
    if(!job&&i>15)throw new Error("Auftrag fehlt");
    if(job && job.current_step!==lastStep){lastStep=job.current_step;console.log("Ausdauer",lastStep);}
    if(job && (job.status==="completed"||job.status==="failed"))break;
    await delay(1000);
  }
  assert.equal(job.kind,"endurance");
  console.log("Status",job.status,job.last_error);
  assert.equal(job.status,"completed");
  const check=JSON.parse(read("select checkpoint from job_endurance where job_id="+job.id).checkpoint);
  console.log("GGUF",check.provider,check.phase,check.rounds,"Runden",check.tools,"Werkzeuge",check.tokens_used,"geschätzte Tokens");
  assert.equal(check.provider,"local");
  assert.ok(check.rounds>=3&&check.plan.length&&check.tokens_used>0);
  assert.equal(check.phase, "Prüfen");
  assert.equal(check.draft,"","Nach der Schlussprüfung wird nur die fertige Antwort benötigt.");
  assert.equal(check.tools,0);
  const answer=read("select text from messages order by id desc limit 1").text;
  assert.ok(!answer.includes("Welcher Ort ist das Ziel"),"Es fehlt die Antwort von James.");
  console.log("Antwort",answer.slice(0,200));
  assert.match(answer,/\bGraz\b/i);
  console.log("Ausdauer mit Qwen 3.5 2B erfolgreich, ohne Konto und ohne Modellserver.");
} finally {
  if(child.exitCode===null){try{execFileSync("taskkill",["/PID",String(child.pid),"/T","/F"],{stdio:"ignore"})}catch{}}
}
