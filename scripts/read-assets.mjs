import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { brotliDecompressSync } from 'node:zlib';
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';
// Check the read-only Tauri asset table inside our own James release build.
const binary = readFileSync(process.argv[2]);
const bundle = resolve('test-assets');
const pe = binary.readUInt32LE(60);
const sectionCount=binary.readUInt16LE(pe+6);
const segments=pe+24+binary.readUInt16LE(pe+20);
const imageBase=Number(binary.readBigUInt64LE(pe+48));
const sections=Array.from({length:sectionCount},(_,i)=>segments+i*40).map(x=>({
  begin:binary.readUInt32LE(x+20), length:binary.readUInt32LE(x+16), address:binary.readUInt32LE(x+12)+imageBase
}));
function offset(p) {
 const n=Number(binary.readBigUInt64LE(p));
 const s=sections.find(s=>n>=s.address && n<s.address+s.length);
 return s ? s.begin+(n-s.address) : -1;
}
const at=binary.indexOf('/mini-voice/whisper-tiny/onnx/encoder_model_quantized.onnx');
const block=sections.find(s=>at>=s.begin && at<s.begin+s.length);
const bytes=Buffer.alloc(8);
bytes.writeBigUInt64LE(BigInt(at-block.begin+block.address));
const entry=binary.indexOf(bytes);
assert(entry>0);
function asset(i){
 const key=offset(i), len=Number(binary.readBigUInt64LE(i+8)), val=offset(i+16), size=Number(binary.readBigUInt64LE(i+24));
 if(key<0 || val<0 || len>512 || !len || size>60e6 || val+size>binary.length)return;
 const path=binary.toString('utf8',key,key+len);
 if(!path.startsWith('/'))return;
 return {path, data:binary.subarray(val,val+size)};
}
let start=entry;
while(start>32 && asset(start-32))start-=32;
const files=new Map();
for(let i=start;asset(i);i+=32) {
 const {path,data}=asset(i);
 if(!/^\/(assets|mini-voice)\/[\w.\/-]+$/.test(path)||path.includes('..'))continue;
 const target=resolve(bundle,'.'+path);
 const plain=brotliDecompressSync(data);
 mkdirSync(dirname(target),{recursive:true});
 writeFileSync(target,plain);
 files.set(path,createHash('sha256').update(plain).digest('hex'));
}
const spec=readFileSync(new URL('./mini-voice-assets.mjs',import.meta.url),'utf8');
const checks=[...spec.matchAll(/"([^" ]+)": "([0-9a-f]{64})"/g)];
assert.equal(checks.length,7);
for(const [,file,hash] of checks)assert.equal(files.get('/mini-voice/whisper-tiny/'+file),hash);
const worker=[...files.keys()].find(k=>k.startsWith('/assets/voiceWorker-')&&k.endsWith('.js'));
assert(worker);
console.log("Alle 7 Whisper-Dateien aus James.exe per SHA256 verifiziert.",worker,files.size);
const html=`<!doctype html><html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'"><script src="/fixture.js"></script></html>`;
writeFileSync(resolve(bundle,"index.html"),html);
writeFileSync(resolve(bundle,"fixture.js"),`
const reply = text=>window.chrome.webview.postMessage(String(text));
(async()=>{
  const response=await fetch('/speech.wav');
  const ctx=new AudioContext({sampleRate:16000});
  const sample=await ctx.decodeAudioData(await response.arrayBuffer());
  const audio=sample.getChannelData(0);
  await ctx.close();
  const worker=new Worker("${worker}",{type:"module"});
  worker.onerror=event=>reply("ERROR " +event.message+" "+event.filename);
  worker.onmessage=event=>{const {id,result,error}=event.data;if(id===1)reply(error?"ERROR "+error:"RESULT "+result);};
  worker.postMessage({id:0,op:"gpu",args:[false]});
  worker.postMessage({id:1,op:"mini.recognize",args:[audio]});
})().catch(e=>reply("ERROR "+e));
`);
