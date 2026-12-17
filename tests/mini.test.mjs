import {test} from "node:test";
import assert from "node:assert/strict";
import {miniArgument,marker,actionLabel} from "../src/miniLogic.ts";
import {appCommand} from "../src/voiceLogic.ts";
import {matchingComposerCommands} from "../src/composerCommands.ts";
test("Mini commands stay local and require an explicit prefix",()=>{
  for(const name of ["mini","skydive","Skydive Mini","skydive-mini"])assert.equal(miniArgument("/"+name+" Meine Aufgabe"),"Meine Aufgabe");
  for(const other of ["/minimal","/mini/folder","/skydive2","Teste /mini"])assert.equal(miniArgument(other),null);
  assert.equal(appCommand("Öffne James Mini"),"mini");
  assert.equal(matchingComposerCommands("sky",true)[0].action,"mini");
  assert.deepEqual(matchingComposerCommands("sky",false),[]);
});
test("Mini positions map to pixel centres",()=>{
  const frame={width:100,height:50};
  assert.deepEqual(marker({frame,action:{x:12,y:12}}),{left:"12.5%",top:"25%"});
  assert.equal(marker({frame,action:{x:100,y:1}}),null);
  assert.equal(marker({frame,action:{type:"type",text:"x"}}),null);
  assert.match(actionLabel({type:"scroll",scroll_y:-120}),/oben/);
});
