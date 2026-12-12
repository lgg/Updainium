import test from "node:test";
import assert from "node:assert/strict";
import {BatchGate} from "../src/lib/batchGate.ts";
import {runBatchOperation} from "../src/lib/batchOperations.ts";

const control=(gate:BatchGate)=>({gate,cancelled:()=>"cancelled",skipped:()=>"skipped"});
test("stopping selected batch does not interrupt claimed mutation or dispatch later targets",async()=>{
 const gate=new BatchGate(),called:string[]=[];
 let finish!:()=>void;
 const run=runBatchOperation(["a","b","c"],async id=>{
   called.push(id);
   await new Promise<void>(resolve=>{finish=resolve;});
   return {sourceId:id,ok:true,outcome:"installer-opened"};
 },undefined,control(gate));
 assert.deepEqual(called,["a"]);
 gate.cancel();finish();
 const result=await run;
 assert.deepEqual(called,["a"]);
 assert.deepEqual(result.results.map(row=>row.outcome),["installer-opened","cancelled","cancelled"]);
 assert.equal(result.skipped,2);
});
test("paused batch resumes and retains explicit skip decisions",async()=>{
 const gate=new BatchGate(),called:string[]=[];
 gate.pause();
 const run=runBatchOperation(["a","b"],async id=>{called.push(id);return {sourceId:id,ok:true,outcome:"downloaded-only"};},undefined,control(gate));
 await Promise.resolve();assert.deepEqual(called,[]);
 gate.skip("a");gate.resume();
 const result=await run;
 assert.deepEqual(called,["b"]);
 assert.deepEqual(result.results.map(row=>row.outcome),["skipped","downloaded-only"]);
});
