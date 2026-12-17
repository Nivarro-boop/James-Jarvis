import { useEffect, useRef, useState } from "react";
import { ScanEye, RefreshCw, X, Mic } from "lucide-react";
import { getBackend } from "./backend";
import { stopReading, useStore } from "./store";
import { useWorkspaceDialog } from "./workspaceDialog";
import { actionLabel, marker, type MiniWindow, type MiniView, type MiniModel } from "./miniLogic";
import { transcribeLocally } from "./voiceHost";
import "./mini.css";

export default function Mini({initial,onClose,onSettings}:{initial:string;onClose:()=>void;onSettings:(page:"general"|"privacy")=>void}) {
  const dialog=useWorkspaceDialog();
  const pc=useStore(s=>s.settings.tool_permissions?.pc!==false);
  const key=useStore(s=>!!s.secrets.openai);
  const mic=useStore(s=>!!s.settings.mic_enabled);
  const [windows,list]=useState<MiniWindow[]>([]);
  const [view,show]=useState<MiniView|null>(null);
  const [prompt,edit]=useState(initial);
  const [control,enable]=useState(false);
  const [model,choose]=useState<MiniModel>("gpt-5.4-mini");
  const [busy,status]=useState("");
  const [error,warn]=useState("");
  const session=useRef("");
  const recorder=useRef<MediaRecorder|null>(null);
  const generation=useRef(0);
  const lock=useRef(false);
  function release(){
    generation.current++;
    const id=session.current;
    session.current="";
    if(id) void getBackend().then(b=>b.miniCancel(id)).catch(()=>{});
    const rec=recorder.current;
    if(rec){rec.onstop=null;rec.stream.getTracks().forEach(t=>t.stop());recorder.current=null;}
    lock.current=false;
  }
  function stop(){
    release();show(null);status("");warn("");enable(false);
  }
  async function load(){
    stop();
    if(!pc)return;
    const token=generation.current;
    try{
      const items=await (await getBackend()).miniWindows();
      if(token===generation.current) list(items);
    }catch(e){if(token===generation.current)warn(String(e));}
  }
  useEffect(()=>{
    stopReading();
    void load();
    const hidden=()=>{if(document.hidden){release();onClose();}};
    document.addEventListener("visibilitychange",hidden);
    return ()=>{document.removeEventListener("visibilitychange",hidden);release();};
  },[pc,onClose]);
  async function run(windowId?:string){
    if(lock.current)return;
    if(windowId){stop();session.current=crypto.randomUUID();}
    const id=session.current;
    if(!id||(!windowId&&!view?.ticket))return;
    lock.current=true;
    const token=generation.current;
    status(windowId?"Lokale Vorschau …":view?.phase==="approval"?"Schritt wird geprüft …":"OpenAI prüft das Fenster …");
    warn("");
    try{
      const b=await getBackend();
      if(token!==generation.current)return;
      const next=windowId?await b.miniPreview(id,windowId):await b.miniStep(id,view!.ticket!,
        view!.phase==="preview"?{prompt:prompt.trim(),model,control}:null);
      if(token===generation.current)show(next);
    }catch(e){
      if(token===generation.current){stop();warn(String(e)+(view?.phase==="approval"?" Prüfe vor einem neuen Versuch den Stand im Fenster.":""));}
    }finally{if(token===generation.current){lock.current=false;status("");}}
  }
  async function dictate(){
    if(recorder.current){recorder.current.stop();status("Erkenne Sprache lokal …");return;}
    if(lock.current)return;
    lock.current=true;
    const token=generation.current;
    status("Mikrofon wird geöffnet …");warn("");
    let stream:MediaStream|undefined;
    const fail=(e:unknown)=>{
      stream?.getTracks().forEach(t=>t.stop());
      if(token===generation.current){status("");warn(String(e));lock.current=false;recorder.current=null;}
    };
    try{
      stream=await navigator.mediaDevices.getUserMedia({audio:true});
      if(token!==generation.current){stream.getTracks().forEach(t=>t.stop());return;}
      const rec=new MediaRecorder(stream);
      recorder.current=rec;
      const data:Blob[]=[];
      rec.ondataavailable=e=>data.push(e.data);
      rec.onerror=()=>fail("Aufnahme fehlgeschlagen.");
      rec.onstop=async()=>{
        rec.stream.getTracks().forEach(t=>t.stop());
        if(token!==generation.current)return;
        recorder.current=null;
        status("Erkenne Sprache lokal …");
        try{
          const text=await transcribeLocally(new Blob(data,{type:rec.mimeType}));
          if(!text.trim())throw new Error("Keine Sprache erkannt.");
          if(token===generation.current){edit(p=>(p+" "+text).trim());status("");lock.current=false;}
        }catch(e){fail(e);}
      };
      rec.start();status("Aufnahme läuft");
      window.setTimeout(()=>{if(rec.state==="recording")rec.stop();},45000);
    }catch(e){fail(e);}
  }
  const action=view?.action;
  const point=view&&marker(view);
  const preview=!view||view.phase==="preview";
  return <dialog className="jmini" ref={dialog} aria-labelledby="mini-heading" onCancel={e=>{e.preventDefault();release();onClose();}}>
    <header><ScanEye/><h2 id="mini-heading">James Mini</h2><small>OpenAI Computer Use</small>
      <button className="icon-btn" aria-label="Schließen" onClick={()=>{release();onClose();}}><X/></button></header>
    {!pc?<section>Aktiviere das Recht „PC“ für die Fensterwahl. <button onClick={()=>onSettings("privacy")}>Datenschutz öffnen</button></section>:
    <div className="mini-grid">
      <section>
        <div className="mini-row"><select aria-label="Fenster wählen" disabled={!!busy} value={view?.frame.target.id??""} onChange={e=>e.target.value?void run(e.target.value):stop()}>
          <option value="">Fenster wählen …</option>
          {windows.map(w=><option key={w.id} value={w.id}>{w.program} · {w.title}</option>)}
        </select><button title="Fensterliste aktualisieren" disabled={!!busy} onClick={()=>void load()}><RefreshCw/></button></div>
        <div className="mini-stage">{view?<div style={{position:"relative",width:"fit-content"}}>
          <img alt="Aufnahme des ausgewählten Fensters" src={view.frame.image}/>
          {point&&<i style={point}/>}
        </div>:<p>{windows.length?"Wähle ein Fenster für die lokale Vorschau.":"Öffne ein Programm und aktualisiere die Liste."}</p>}</div>
        <small>{view&&!preview?`${view.requests} von 10 Modellaufrufen · ${view.executed} Eingaben`:"Die Vorschau bleibt bis zum Start auf diesem PC."}</small>
      </section>
      <section>
        {preview?<><div className="mini-row"><strong>Dein Auftrag</strong>{mic&&<button disabled={!!busy&&busy!=="Aufnahme läuft"} onClick={()=>void dictate()}><Mic/>{busy==="Aufnahme läuft"?"Aufnahme beenden":"Lokal diktieren"}</button>}</div>
          <textarea aria-label="Dein Auftrag" disabled={!!busy} rows={3} value={prompt} maxLength={2000} onChange={e=>edit(e.target.value)} placeholder="Zeig mir, wo ich die Schriftgröße ändere."/>
          <select aria-label="OpenAI-Modell" value={model} disabled={!!busy} onChange={e=>choose(e.target.value as MiniModel)}>
            <option value="gpt-5.4-mini">GPT-5.4 mini</option><option value="gpt-6.1-terra">GPT-6.1 Terra</option>
          </select>
          <label><input type="checkbox" checked={control} disabled={!view?.frame.target.control||!!busy} onChange={e=>enable(e.target.checked)}/> Bedienen mit Einzelfreigabe</label>
          <small>{control?"Prüfe jede Eingabe vor dem Freigeben.":"Nur zeigen. James gibt nichts ein."} {view&&!view.frame.target.control&&"Diese App erlaubt nur Hinweise."}</small>
          <small>Beim Start gehen Auftrag und Fensterbilder an OpenAI. Keine vertraulichen Daten zeigen. Kostenpflichtige API · bis 5 Minuten.</small>
          {key?<button className="primary" disabled={!view||!prompt.trim()||prompt.length>2000||!!busy} onClick={()=>void run()}>Mit OpenAI starten</button>:
          <button onClick={()=>onSettings("general")}>OpenAI API-Schlüssel einrichten</button>}
        </>:<>
          <strong>{view.phase==="done"?"Antwort":view.phase==="guide"?"Hinweis · keine Eingabe":"Nächste Eingabe prüfen"}</strong>
          {view.message&&<p>{view.message}</p>}
          {action&&<div className="mini-proposal">{actionLabel(action)}
            {action.type==="type"?<pre>{JSON.stringify(action.text)}</pre>:action.type==="keypress"?<pre>{action.keys.join(" ")}</pre>:<p>Position {action.x}, {action.y}</p>}</div>}
          {!busy&&<button onClick={()=>void run(view.frame.target.id)}>{view.phase==="approval"?"Ablehnen und ändern":"Neue Vorschau"}</button>}
          {view.phase==="approval"&&!busy&&<button key={view.ticket} className="primary" onClick={()=>void run()}>Einmal erlauben und Folgebild teilen</button>}
        </>}
        {busy&&<p role="status">{busy}</p>}
        {(busy||view?.phase==="approval")&&<button onClick={stop}>Stoppen</button>}
        {error&&<p role="alert">{error}</p>}
      </section>
    </div>}
  </dialog>;
}
