import test from "node:test";
import assert from "node:assert/strict";
import {BatchGate} from "../src/lib/batchGate.ts";
test("pause only gates future operations and resume releases the boundary",async()=>{
 const gate=new BatchGate();assert.equal(await gate.wait("first"),"proceed");
 gate.pause();let finished=false;const next=gate.wait("next").then(v=>{finished=true;return v;});
 await Promise.resolve();assert.equal(finished,false);
 gate.resume();assert.equal(await next,"proceed");assert.equal(gate.isPaused,false);
});
test("skip releases only the selected pending item without unpausing",async()=>{
 const gate=new BatchGate();gate.pause();
 const a=gate.wait("a"),b=gate.wait("b");assert.equal(gate.skip("a"),true);
 assert.equal(gate.skip("a"),false);assert.deepEqual(gate.skippedIds,["a"]);
 assert.equal(await a,"skip");assert.equal(gate.isPaused,true);
 gate.resume();assert.equal(await b,"proceed");assert.equal(await gate.wait("a"),"skip");
});
test("cancel releases paused operations and prevents subsequent resume/skip from granting execution",async()=>{
 const gate=new BatchGate();gate.pause();const pending=gate.wait("a");gate.cancel();
 assert.equal(await pending,"cancel");assert.equal(gate.pause(),false);assert.equal(gate.skip("b"),false);
 gate.resume();assert.equal(await gate.wait("b"),"cancel");
});

test("a paused queue observes legacy external cancellation without a resume request",async()=>{
 const gate=new BatchGate();gate.pause();let aborted=false;
 const pending=gate.wait("app",()=>aborted);
 aborted=true;
 assert.equal(await pending,"cancel");assert.equal(gate.isCancelled,true);
});

test("claim records ownership before an awaiting caller can skip or pause the item",async()=>{
 const gate=new BatchGate();let claimed=false;
 const pending=gate.claim("app",()=>true,()=>{claimed=true;});
 assert.equal(claimed,true);
 gate.pause();
 assert.equal(await pending,"proceed");
 assert.equal(gate.isPaused,true);
});
test("claim rechecks synchronous pause, skip and cancellation from eligibility observers",async()=>{
 const gate=new BatchGate();let calls=0,claimed=0;
 const pending=gate.claim("app",()=>{
   if(++calls===1){gate.pause();queueMicrotask(()=>gate.resume());}
   return true;
 },()=>claimed++);
 assert.equal(claimed,0);assert.equal(await pending,"proceed");assert.equal(claimed,1);
 const skip=new BatchGate();assert.equal(await skip.claim("app",()=>{skip.skip("app");return true;},()=>assert.fail()),"skip");
 const cancel=new BatchGate();assert.equal(await cancel.claim("app",()=>{cancel.cancel();return true;},()=>assert.fail()),"cancel");
 assert.equal(await new BatchGate().claim("app",()=>false,()=>assert.fail()),"ineligible");
 assert.equal(await new BatchGate().claim("app",()=>true,()=>assert.fail(),()=>{throw Error("unknown");}),"cancel");
});
