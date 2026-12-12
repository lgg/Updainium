import test from "node:test";
import assert from "node:assert/strict";
import {registerCommand,unregisterCommand,onCommandsChanged,findCommands,executeCommand} from "../src/lib/commands.ts";

test("registry changes invalidate palette snapshots and disposed registrations cannot erase replacements",async()=>{
 const id="fixture.reload";const changes=[];const executed=[];
 const stop=onCommandsChanged(()=>changes.push(findCommands("fixture").map(c=>c.title)));
 const original={id,title:"Fixture original",run:()=>executed.push("original")};
 const replacement={id,title:"Fixture replacement",run:()=>executed.push("replacement")};
 const disposeOriginal=registerCommand(original);
 const disposeReplacement=registerCommand(replacement);
 try{
  assert.deepEqual(changes,[["Fixture original"],["Fixture replacement"]]);
  await assert.rejects(executeCommand(id,original),/Command changed/);
  assert.deepEqual(executed,[]);
  disposeOriginal();disposeOriginal();
  assert.equal(findCommands("fixture")[0],replacement);
  await executeCommand(id,replacement);
  assert.deepEqual(executed,["replacement"]);
  disposeReplacement();
  assert.deepEqual(changes.at(-1),[]);
  await assert.rejects(executeCommand(id,replacement),/Unknown command/);
 }finally{stop();disposeOriginal();disposeReplacement();unregisterCommand(id);}
});

test("command eligibility is checked again immediately before dispatch",async()=>{
 const id="fixture.eligibility";let enabled=true,calls=0;
 const command={id,title:"Fixture eligibility",when:()=>enabled,run:()=>calls++};
 const dispose=registerCommand(command);
 try{
  assert.equal(findCommands("fixture")[0],command);
  enabled=false;
  await assert.rejects(executeCommand(id,command),/no longer available/);
  assert.equal(calls,0);
  enabled=true;await executeCommand(id);assert.equal(calls,1);
 }finally{dispose();}
});
