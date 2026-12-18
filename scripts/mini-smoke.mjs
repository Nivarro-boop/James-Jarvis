import {execFileSync} from "node:child_process";
import {spawn} from "node:child_process";
import {resolve} from "node:path";
import {writeFileSync,existsSync,statSync,mkdirSync} from "node:fs";
import assert from "node:assert/strict";
import {setTimeout as delay} from "node:timers/promises";

if(process.argv[2]==="--gguf") {
  assert.equal(process.env.GITHUB_ACTIONS,"true");
  const config=resolve(process.env.APPDATA,"local.jarvis.assistant","settings.json");
  writeFileSync(config,JSON.stringify({setup_done:false,provider:"local",models:{local:"Qwen3.5-2B-Q4_K_M.gguf"},telemetry:"off",speak:false,mic_enabled:false,hotkey:""}));
  const root=resolve(process.env.RUNNER_TEMP,"JamesTest");
  const proc=spawn(resolve(root,"James.exe"),[],{cwd:root,stdio:"inherit",env:{...process.env, WEBVIEW2_USER_DATA_FOLDER:resolve(process.env.RUNNER_TEMP,"model-view"),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:"--force-renderer-accessibility"}});
  try {
    await delay(5500);
    execFileSync("powershell.exe",["-NoProfile","-File",resolve("check-mini.ps1"),String(proc.pid),"gguf"],{stdio:"inherit",timeout:140000});
  } finally {proc.kill();}
}

if(process.argv[2]==="--audio") {
  assert.equal(process.env.GITHUB_ACTIONS,"true");
  const cfg=resolve(process.env.APPDATA,"local.jarvis.assistant");
  mkdirSync(cfg,{recursive:true});
  writeFileSync(resolve(cfg,"settings.json"),JSON.stringify({setup_done:false,provider:"local",models:{},telemetry:"off",speak:false,mic_enabled:false,hotkey:""}));
  const root=resolve(process.env.RUNNER_TEMP,"JamesTest");
  execFileSync(resolve("James_1.1.5_x64-setup.exe"),["/S","/D="+root],{timeout:100000,stdio:"inherit"});
  const env={...process.env, WEBVIEW2_USER_DATA_FOLDER:resolve(process.env.RUNNER_TEMP,"dictation-test"), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:"--force-renderer-accessibility --use-fake-ui-for-media-stream --use-fake-device-for-media-stream --use-file-for-fake-audio-capture="+resolve("speech.wav")};
  const proc=spawn(resolve(root,"James.exe"),[],{cwd:root,stdio:"inherit",env});
  try {
    await delay(5500);
    execFileSync("powershell.exe",["-NoProfile","-File",resolve("check-mini.ps1"),String(proc.pid),"speech"],{stdio:"inherit",timeout:140000});
  } finally {proc.kill();}
}
