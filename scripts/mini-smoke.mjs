import {chromium} from "playwright-core";
import {spawn} from "node:child_process";
import {resolve} from "node:path";
import {writeFileSync,existsSync,statSync} from "node:fs";
import assert from "node:assert/strict";
import {setTimeout as delay} from "node:timers/promises";

export async function run({pid,input,ps,send,talk}){
 const browser=await chromium.connectOverCDP("http://127.0.0.1:23241",{timeout:15000});
 const ctx=browser.contexts()[0];
 const page=ctx.pages().find(p=>/tauri\.localhost|tauri:/i.test(p.url()));
 assert.ok(page,"Kein lokales James-WebView gefunden");
 page.setDefaultTimeout(10500);
 const errors=[],outgoing=[];
 page.on("pageerror",e=>errors.push(String(e.message).slice(0,200)));
 page.on("console",m=>{if(m.type()==="error")console.log("WebView",m.text().slice(0,200))});
 ctx.on("request",r=>{if(/^https?:/.test(r.url())&&!/^https?:\/\/(tauri|ipc)\.localhost\//.test(r.url()))outgoing.push(new URL(r.url()).hostname)});
 const dlg=page.locator("dialog.jmini");
 const b=t=>dlg.getByRole("button",{name:t,exact:true});
 const field=dlg.locator("#mini-goal");
 const selector=dlg.getByLabel("Fenster auswählen");
 const image=dlg.locator(".mini-picture img");
 const ready=async()=>{await field.waitFor();await image.waitFor();await image.evaluate(i=>i.decode());};
 const focus=()=>input([]);
 async function choose(label){
   const item=selector.locator("option").filter({hasText:label}).first();
   await item.waitFor({state:"attached"});
   const id=await item.getAttribute("value");
   await selector.selectOption(id);
   await dlg.locator(".mini-picture img[src^='data:image/jpeg']").waitFor();
   await ready();
   console.log("Fensteraufnahme geladen",label,await image.evaluate(i=>[i.naturalWidth,i.naturalHeight]));
 }
 async function start(prompt) {
   await field.fill(prompt);
   await field.press("Control+Enter");
 }
 let fixture,notepad;
 try{
   if(talk){
     await page.getByRole("button",{name:"Mini offline öffnen"}).click();
     await ready();
     console.log("Erststart ohne Konto und ohne heruntergeladenes Modell bestanden.");
     if(existsSync("speech.wav")&&statSync("speech.wav").size>1000){
       if (process.env.EXPECT_DOCK==="yes") {
         await field.focus();
         await page.keyboard.down("F8");
         await b("Fertig").waitFor();
         await delay(3900);
         await page.keyboard.up("F8");
         await b("Fertig").waitFor({state:"hidden",timeout:1800});
       } else {
         await b("Diktieren F8").click();
         await b("Fertig").waitFor();
         await delay(4100);
         await b("Fertig").click();
       }
       await field.waitFor();
       await dlg.locator("button.mini-go:enabled, [role=alert]").first().waitFor({timeout:95000});
       const result=await field.inputValue();
       console.log("Lokales Testdiktat",result);
       assert.ok(result.trim().length>0,"Kein Diktat im Installer.");
     }
   } else {
     send("/freefall Zeige Merken");
     await ready();
     assert.equal(await field.inputValue(),"Zeige Merken");
     if(process.env.EXPECT_DOCK==="yes"||await b("Mini anheften").count()){
       const size=()=>page.evaluate(()=>[innerWidth,innerHeight,screenX,screenY]);
       const original=await size();
       await b("Mini anheften").click();
       await b("Große Ansicht").waitFor();
       await delay(800);
       const pinned=await size();
       assert.ok(pinned[0]>340 && pinned[0]<535,"Kompakte Breite");
       await b("Große Ansicht").click();
       await b("Mini anheften").waitFor();
       await delay(800);
       const restored=await size();
       console.log("Fenstermaße und Position",original,pinned,restored);
       assert.ok(restored.every((n,i)=>Math.abs(n-original[i])<=4),"Ausgangsgröße wiederherstellen");
       await b("Mini anheften").click();
       await b("Große Ansicht").waitFor();
       await page.keyboard.press("Escape");
       await dlg.waitFor({state:"hidden"});
       await delay(800);
       assert.ok((await size()).every((n,i)=>Math.abs(n-original[i])<=4),"Layout nach Schließen");
       console.log("Anheften, Lösen und Schließen haben die Ansicht korrekt zurückgesetzt.");
       send("/freefall Zeige Merken");
       await ready();
     }
     await b("Bedienen").click();
     await start("Klicke auf Suche, dann tippe Alpen");
     await b("Einmal ausführen").click();
     await dlg.getByText("Text eingeben",{exact:true}).waitFor();
     await b("Einmal ausführen").click();
     await b("Neuer Auftrag").waitFor();
     assert.ok(Buffer.from((await image.getAttribute("src")).split(",")[1],"base64").toString().includes("Alpen"));
     await b("Neuer Auftrag").click();
     await start("Drücke Tab, dann scrolle nach unten");
     await b("Alle 2 Navigationsschritte ausführen").click();
     await b("Neuer Auftrag").waitFor();
     assert.ok(Buffer.from((await image.getAttribute("src")).split(",")[1],"base64").toString().includes("Küstenpfad"));
     console.log("Übung, zwei Einzelfreigaben und gemeinsame Navigation bestanden.");
     await b("Mini schließen").click();
     fixture=spawn(resolve("MiniFixture.exe"));
     await delay(1800);
     assert.equal(fixture.exitCode,null);
     send("/skydive Zeige Testziel");
     await ready();
     await choose("Fenster-Test");
     assert.ok(await b("Bedienen").isDisabled());
     await b("Hinweis zeigen").click();
     await b("Im Fenster zeigen").waitFor();
     const center=await dlg.locator(".mini-dot").evaluate(n=>[parseFloat(n.style.left),parseFloat(n.style.top)]);
     console.log("Erkanntes Fensterziel",center);
     assert.ok(center.every(n=>n>42&&n<58));
     focus();
     await b("Im Fenster zeigen").click();
     const ring=ps(`
       Add-Type -AssemblyName System.Drawing
       Add-Type -AssemblyName System.Windows.Forms
       $s=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds
       $b=New-Object System.Drawing.Bitmap($s.Width,$s.Height)
       $g=[System.Drawing.Graphics]::FromImage($b)
       $g.CopyFromScreen(0,0,0,0,$s.Size)
       $aqua=0
       for($x=[int]($b.Width/2)-110;$x -lt ($b.Width/2)+110;$x++){for($y=[int]($b.Height/2)-110;$y -lt ($b.Height/2)+110;$y++){
         $c=$b.GetPixel($x,$y)
         if($c.G -gt 220 -and $c.R -gt 60 -and $c.R -lt 110 -and $c.B -gt 180){$aqua++}
       }}
       Write-Output $aqua
     `);
     console.log("Türkise Pixel im nativen Zielring",ring.trim());
     await b("Weiter").waitFor();
     assert.ok(Number(ring)>85);
     assert.equal(ps("(Get-Process -Id "+fixture.pid+").MainWindowTitle").trim(),"Fenster-Test");
     await b("Mini schließen").click();
     fixture.kill();
     console.log("Win32-Fenster, lokale Erkennung und Markierung ohne Fremdeingabe bestanden.");
     writeFileSync("MiniEditor.txt","Hello from a local test fixture.\r\nAnother line.");
     notepad=spawn("notepad.exe",[resolve("MiniEditor.txt")]);
     await delay(2000);
     assert.equal(notepad.exitCode,null);
     send("/mini Tippe Offline115");
     await ready();
     await choose("MiniEditor");
     await b("Bedienen").click();
     await b("Eingabe vorbereiten").click();
     await b("Einmal ausführen").waitFor();
     const checkEditor=()=>ps(`
       Add-Type -AssemblyName UIAutomationClient
       Add-Type -AssemblyName UIAutomationTypes
       $h=(Get-Process -Id ${notepad.pid}).MainWindowHandle
       $app=[System.Windows.Automation.AutomationElement]::FromHandle($h)
       $elements=$app.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
       foreach($el in $elements){
         $pattern=$null
         if($el.TryGetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern,[ref]$pattern)){
          Write-Output $pattern.DocumentRange.GetText(-1)
         }elseif($el.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern,[ref]$pattern)){
          Write-Output $pattern.Current.Value
         }
       }
     `);
     const before=checkEditor();
     assert.ok(before.includes("Hello from a local test fixture.")&&!before.includes("Offline115"));
     focus();
     await b("Einmal ausführen").click();
     await b("Neuer Auftrag").waitFor();
     assert.equal(checkEditor().split("Offline115").length,2);
     console.log("Windows-Editor hat genau eine freigegebene Eingabe erhalten.");
     await b("Neuer Auftrag").click();
     await start("Drücke Ende, dann drücke Pos1");
     await b("Alle 2 Navigationsschritte ausführen").waitFor();
     focus();
     await b("Alle 2 Navigationsschritte ausführen").click();
     await b("Neuer Auftrag").waitFor();
     console.log("Gemeinsam freigegebene Navigation im Editor erfolgreich.");
     await b("Neuer Auftrag").click();
     await start("Tippe ungewollt");
     await b("Einmal ausführen").waitFor();
     ps(`Add-Type -AssemblyName System.Windows.Forms
       $s=New-Object -ComObject WScript.Shell
       if(-not $s.AppActivate(${notepad.pid})){throw "Editor nicht im Fokus"}
       Start-Sleep -Milliseconds 350
       [System.Windows.Forms.SendKeys]::SendWait('NEU')
       Start-Sleep -Milliseconds 500`);
     focus();
     await b("Einmal ausführen").click();
     await dlg.getByRole("alert").waitFor();
     assert.ok(!checkEditor().includes("ungewollt")&&checkEditor().includes("NEU"));
     console.log("Geändertes Fenster hat die alte Freigabe verworfen.");
     await page.keyboard.press("Escape");
     await dlg.waitFor({state:"hidden"});
   }
   assert.deepEqual(errors,[]);
   assert.deepEqual(outgoing,[]);
   console.log("Keine externen WebView-Anfragen mit Mini.");
 } catch(e) {
   console.log("Diagnose in der isolierten Test-App",await page.locator("body").innerText().then(s=>s.slice(-980)),errors,outgoing);
   throw e;
 } finally {
   if(fixture)fixture.kill();
   if(notepad)notepad.kill();
   await browser.close();
 }
}

if(process.argv[2]==="--gguf") {
  assert.equal(process.env.GITHUB_ACTIONS,"true");
  const config=resolve(process.env.APPDATA,"local.jarvis.assistant","settings.json");
  writeFileSync(config,JSON.stringify({setup_done:false,provider:"local",models:{local:"Qwen3.5-2B-Q4_K_M.gguf"},telemetry:"off",speak:false,mic_enabled:false,hotkey:""}));
  const root=resolve(process.env.RUNNER_TEMP,"JamesTest");
  const proc=spawn(resolve(root,"James.exe"),[],{cwd:root,stdio:"inherit",env:{...process.env, WEBVIEW2_USER_DATA_FOLDER:resolve(process.env.RUNNER_TEMP,"model-view"),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:"--remote-debugging-port=23242 --remote-debugging-address=127.0.0.1"}});
  let browser;
  try {
    await delay(5500);
    browser=await chromium.connectOverCDP("http://127.0.0.1:23242",{timeout:15000});
    const ctx=browser.contexts()[0];
    const page=ctx.pages().find(p=>/tauri\.localhost|tauri:/i.test(p.url()));
    assert.ok(page);
    const outgoing=[];
    ctx.on("request",r=>{if(/^https?:/.test(r.url())&&!/^https?:\/\/(tauri|ipc)\.localhost\//.test(r.url()))outgoing.push(new URL(r.url()).hostname)});
    await page.getByRole("button",{name:"Mini offline öffnen"}).click();
    const dlg=page.locator("dialog.jmini");
    await dlg.getByLabel("Lokale KI für freie Fragen").waitFor();
    await dlg.locator("#mini-goal").fill("Wie heißt die Schaltfläche, mit der ich den Bergsee als Favoriten speichern kann?");
    await dlg.getByRole("button",{name:"Hinweis zeigen"}).click();
    await dlg.locator(".mini-suggestion, .mini-text, [role=alert]").first().waitFor({timeout:84000});
    const output=await dlg.innerText();
    console.log("GGUF-Test mit Qwen 3.5 2B",output.slice(-520));
    assert.deepEqual(outgoing,[]);
    assert.equal(await dlg.getByRole("alert").count(),0);
    assert.ok(/Merken/i.test(output)||await dlg.locator(".mini-dot").count()>0);
    console.log("Lokaler GGUF-Aufruf im installierten James ohne Modellserver erfolgreich.");
  } finally {if(browser)await browser.close();proc.kill();}
}
