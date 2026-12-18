import {execFileSync} from "node:child_process";
import {spawn} from "node:child_process";
import {resolve} from "node:path";
import {writeFileSync} from "node:fs";
import assert from "node:assert/strict";
import {setTimeout as delay} from "node:timers/promises";

if (["--gguf","--download"].includes(process.argv[2])) {
  assert.equal(process.env.GITHUB_ACTIONS,"true");
  const config=resolve(process.env.APPDATA,"local.jarvis.assistant","settings.json");
  writeFileSync(config,JSON.stringify({setup_done:false,provider:"local",models:{local:"Qwen3.5-2B-Q4_K_M.gguf"},telemetry:"off",speak:false,mic_enabled:false,hotkey:""}));
  const root=resolve(process.env.RUNNER_TEMP,"JamesTest");
  const proc=spawn(resolve(root,"James.exe"),[],{cwd:root,stdio:"inherit",env:{...process.env, WEBVIEW2_USER_DATA_FOLDER:resolve(process.env.RUNNER_TEMP,"model-view"),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:"--force-renderer-accessibility"+(process.argv[2]==="--gguf"?" --disable-background-networking --proxy-server=http://127.0.0.1:1":"")}});
  try {
    await delay(5500);
    execFileSync("powershell.exe",["-NoProfile","-File",resolve("check-mini.ps1"),String(proc.pid),process.argv[2]==="--download"?"download":"gguf"],{stdio:"inherit",timeout:800000});
  } finally {proc.kill();}
}
